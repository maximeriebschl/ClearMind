# Architektur

Dieses Dokument beschreibt den Aufbau von ClearMind, die zentralen
Entscheidungen und die Grenzen der Implementierung. Maßgeblich ist der
Quellcode unter `src/`; das Dokument fasst ihn zusammen und nennt Abweichungen
bzw. nicht geprüfte Pfade ausdrücklich.

## Überblick

ClearMind ist eine native Windows-Anwendung in reinem Rust. Es gibt keine
Weboberfläche, keine Skriptlaufzeit und keinen Webserver. Die Anwendung besteht
aus zwei Schichten:

1. **Plattformunabhängige Logik** (`config`, `scheduler`, `state`,
   `overlay::keyboard`, `theme`): reine Rust-Module ohne Win32-Handles, die mit
   Unit- und Integrationstests abgedeckt sind.
2. **Dünne Win32-Schicht** (`app`, `overlay::window`, `overlay::render`,
   `settings`, `monitors`, `tray`, `startup`, `single_instance`, `platform`):
   Sie übersetzt Windows-Nachrichten in Ereignisse für `AppCore` und setzt
   dessen Entscheidungen in Fenster, Timer und GDI-Zeichnung um.

```text
                       +-----------------------------------+
                       |  Windows Message Queue (UI-Thread) |
                       +-----------------+-----------------+
                                         |
                   GetMessageW -> TranslateMessage -> DispatchMessageW
                                         |
        +--------------------------------+--------------------------------+
        |                    ClearMindController (versteckt)              |
        |  Tray-Callback, Timer 1/2, Session-/Power-Nachrichten,          |
        |  WM_APP-Nachrichten von Overlay und Einstellungsfenster         |
        +----------------+-------------------------------+----------------+
                         |                               |
              AppCore / ReminderScheduler      Overlay-Fenster (1 pro Monitor)
              (reine Logik, kein Win32)        ClearMindOverlay, Timer 3,
                         |                     Tastatur (Leertaste), GDI
                         |
              ClearMindSettings (bei Bedarf)
              native Controls, Timer 4, GDI/Owner-Draw
```

## Module

| Modul | Aufgabe |
| --- | --- |
| `src/main.rs` | GUI-Einstieg (`windows`-Subsystem im Release), zeigt bei einem Startfehler eine Fehlermeldung. |
| `src/app.rs` | `run()`, Controller-Fenster, einzige Nachrichtenschleife, alle Timer, Tray-Aktionen, Sitzungs-/Energiebehandlung, Speichern der Einstellungen, Herunterfahren. |
| `src/state.rs` | `AppCore`: verbindet `Settings`, `ReminderScheduler`, Sperrzustand und aktives Overlay; `OverlayPlan`, `OverlayTick`, `StatusSnapshot`, `format_countdown`. |
| `src/scheduler.rs` | `ReminderScheduler`: Fälligkeit, Pause, Intervallwechsel, neues Intervall nach Overlay-Schluss; `overlay_remaining`, `countdown_seconds`. |
| `src/config.rs` | `Settings`, PascalCase-JSON, Validierung, Normalisierung, atomares Speichern, Laden mit Wiederherstellung, Pfad-Helfer. |
| `src/overlay/keyboard.rs` | `HoldTracker`: Zustandsautomat für zehnsekündiges Halten der Leertaste, ohne Win32. |
| `src/overlay/window.rs` | Erzeugt ein Overlay-Fenster je Monitor, verarbeitet Tastatur, Fokus, Timer 3, `WM_PAINT`, `WM_DPICHANGED`, `WM_CLOSE`. |
| `src/overlay/render.rs` | Layoutberechnung (`OverlayLayout`) und GDI-Zeichnung (`paint_overlay`) mit Farben und Schriftgrößen. |
| `src/settings/window.rs` | Erzeugt und steuert das native Einstellungsfenster, liest/validiert das Formular, spricht per `SendMessageW` mit dem Controller. |
| `src/settings/controls.rs` | Control-IDs und Owner-Draw-Rendering der Schaltflächen. |
| `src/monitors.rs` | Monitor-Enumeration, volle Monitorfläche, Arbeitsbereich, Primärmonitor, effektive DPI. |
| `src/tray.rs` | Tray-Symbol (`Shell_NotifyIconW`) und Kontextmenü (`TrackPopupMenu`). |
| `src/startup.rs` | Autostart-Eintrag unter `HKCU\...\Run` lesen, schreiben, entfernen, abgleichen. |
| `src/single_instance.rs` | Mutex `Local\ClearMind.SingleInstance` und Benachrichtigung einer laufenden Instanz. |
| `src/platform/win32.rs` | UTF-16-Konvertierung, Modulhandle, Timer-Helfer, `GWLP_USERDATA`, Schriftarten, Fenstertext. |
| `src/platform/session.rs` | Registrierung für `WM_WTSSESSION_CHANGE` (nur aktuelle Sitzung) und Klassifikation von Sperren/Entsperren. |
| `src/platform/power.rs` | Klassifikation von `WM_POWERBROADCAST` (Suspend/Resume). |
| `src/theme.rs` | Farbpalette und Mischfunktion. |
| `build.rs` | Bindet `assets/clearmind.rc` mit `embed-resource` ein (nur Windows-Ziel). |

## Zustandsmodell

### `ReminderScheduler`

Invarianten:

- Im pausierten Zustand gibt es keine Deadline.
- Während ein **echtes** Erinnerungs-Overlay aktiv ist, gibt es keine Deadline.
- Eine Deadline in der Vergangenheit bedeutet „sofort fällig“; sie wird beim
  nächsten Synchronisieren genau einmal angezeigt.
- Ein Test-Overlay berührt den Scheduler nicht.

Regeln:

| Ereignis | Wirkung |
| --- | --- |
| Start | volle Intervallzeit ab jetzt |
| Ablauf / Öffnen der Erinnerung | `mark_shown()` setzt `overlay_active`, entfernt die Deadline |
| Schließen des echten Overlays (automatisch oder per Leertaste) | volle Intervallzeit ab Schließzeitpunkt |
| Pause | Deadline entfernt, kein Timer |
| Fortsetzen | volle Intervallzeit ab Fortsetzen |
| Intervalländerung | nur wenn das Intervall abweicht und nicht pausiert/Overlay aktiv: Neustart mit vollem neuen Intervall ab Änderungszeitpunkt |
| Text- oder Daueränderung | kein Neustart des laufenden Intervalls |
| Test-Overlay | Scheduler unverändert; wird die echte Erinnerung währenddessen fällig, bleibt die Deadline abgelaufen und wird nach Schließen des Test-Overlays einmal angezeigt |

### `AppCore`

`AppCore` kapselt zusätzlich:

- den Sperrzustand (`locked`),
- das aktive Overlay (`OverlayKind::Reminder` oder `OverlayKind::Test` mit
  Öffnungszeitpunkt und Dauer),
- die zusammengeführten Einstellungen (inklusive `paused`).

`timer_wait(now)` liefert `None`, solange gesperrt oder ein Overlay aktiv ist;
sonst die Zeit bis zur Deadline. `overlay_tick(now)` wird vom
Ein-Sekunden-Timer des Controllers aufgerufen und liefert `Remaining(n)`,
`Closed(kind)` oder `Idle`. `dismiss_overlay(now)` schließt ein Overlay; bei
einer echten Erinnerung wird ein neues volles Intervall gestartet. Ein
Doppelaufruf ist wirkungslos.

### Sperren, Entsperren, Standby

- **Sperren** (`WTS_SESSION_LOCK`): `AppCore::on_session_lock` setzt `locked`,
  schließt ein sichtbares Overlay (und startet bei einer echten Erinnerung ein
  neues Intervall), der Controller zerstört die Overlay-Fenster und entfernt
  den Erinnerungstimer. Während der Sperre wird kein Timer für Erinnerungen
  bewaffnet.
- **Entsperren** (`WTS_SESSION_UNLOCK`): `locked` wird zurückgesetzt;
  `sync_schedule()` prüft die Deadline. Ist sie überschritten, wird die
  Erinnerung sofort und genau einmal gezeigt; andernfalls läuft die Restzeit
  weiter.
- **Aufwachen** (`PBT_APMRESUMEAUTOMATIC`, `PBT_APMRESUMESUSPEND`): Ein noch
  aktives Overlay wird per `overlay_tick` neu bewertet (abgelaufen → schließen,
  sonst Countdown aktualisieren). Danach prüft `sync_schedule()` die Deadline:
  eine verpasste Erinnerung wird einmal gezeigt, keine Nachholserie. Ein
  Suspend-Ereignis benötigt keine Aktion, weil Windows die Timer nicht weiter
  laufen lässt und die Deadline auf `Instant`-Basis beim Aufwachen neu bewertet
  wird.

## Win32-Schicht

### Fensterklassen

| Klasse | Stil | Lebensdauer |
| --- | --- | --- |
| `ClearMindController` | verstecktes Top-Level-Fenster (`WS_OVERLAPPED`, nicht sichtbar) | gesamte Prozesslaufzeit |
| `ClearMindOverlay` | `WS_POPUP`, `WS_EX_TOOLWINDOW \| WS_EX_TOPMOST`; sekundäre zusätzlich `WS_EX_NOACTIVATE` | nur während eines Overlays, ein Fenster je Monitor |
| `ClearMindSettings` | `WS_OVERLAPPED \| WS_CAPTION \| WS_SYSMENU \| WS_MINIMIZEBOX`, `WS_EX_CONTROLPARENT` | bei Bedarf; Schließen beendet nicht die App |

Der Controller ist das einzige Fenster ohne Besitzer und zugleich Empfänger
aller anwendungsweiten Nachrichten. Die Fensterprozeduren sind
`unsafe extern "system"`-Funktionen; ihr Kontext (`App`, `OverlayCtx`,
`SettingsCtx`) liegt als `Box` hinter `GWLP_USERDATA` und wird in
`WM_NCDESTROY` freigegeben. Bei `WM_NCCREATE` wird der Zeiger noch nicht
verwendet, sondern nur gespeichert.

### Nachrichtenschleife, Threads, Timer

- Es gibt genau einen UI-Thread mit einer `GetMessageW`-Schleife. Der Code
  startet keine eigenen Threads, keine Thread-Pools und keine Timer-Threads.
  (Windows/Shell können intern Threads im Prozess anlegen; die Threadanzahl
  des Prozesses ist deshalb keine Aussage über ClearMind-Threads.)
- `IsDialogMessageW` wird nur für Nachrichten an das Einstellungsfenster bzw.
  dessen Kinder aufgerufen, damit Tab/Enter/Esc funktionieren.
- `TrackPopupMenu` läuft als modaler Menü-Loop auf demselben Thread. Deshalb
  wird die `App`-Ausleihe vor dem Menüaufruf beendet und der Zustand davor bzw.
  danach gelesen.
- Es gibt keine globalen Hooks und kein Polling.

| Timer-ID | Fenster | Intervall | Zweck | Lebensdauer |
| --- | --- | --- | --- | --- |
| 1 (`TIMER_REMINDER`) | Controller | Restzeit bis zur Deadline (mindestens 1 ms) | einmalige Erinnerung | in `WM_TIMER` sofort `KillTimer`; neu bewaffnet durch `sync_schedule()` |
| 2 (`TIMER_OVERLAY_COUNTDOWN`) | Controller | 1000 ms | Countdown und Auto-Schließen | nur solange ein Overlay aktiv ist |
| 3 (`TIMER_HOLD_PROGRESS`) | primäres Overlay | 50 ms | Fortschrittsanzeige und Sicherheits-Schließen nach 10 s | nur während die Leertaste gehalten wird |
| 4 (`TIMER_REFRESH`) | Einstellungsfenster | 1000 ms | Statuszeile aktualisieren | stirbt mit dem Fenster (Windows entfernt Timer beim Zerstören) |

`sync_schedule()` ist die einzige Stelle, die den Erinnerungstimer setzt oder
entfernt. Bei `Some(0)` (überfällig) wird sofort eine Erinnerung angezeigt,
sofern `AppCore` sie freigibt.

### Benutzerdefinierte Nachrichten (`WM_APP + n`)

| Konstante | Wert | Richtung / Bedeutung |
| --- | --- | --- |
| `TRAY_CALLBACK` | `WM_APP + 1` | Shell → Controller; `lParam` enthält das Mausereignis |
| `SHOW_SETTINGS` | `WM_APP + 2` | externe Instanz → Controller; Einstellungsfenster zeigen |
| `OVERLAY_REMAINING` | `WM_APP + 3` | Controller → Overlay; `wParam` = verbleibende Sekunden |
| `OVERLAY_HOLD_COMPLETE` | `WM_APP + 4` | primäres Overlay → Controller; Leertaste lang genug gehalten (per `PostMessageW`) |
| `GET_STATUS` | `WM_APP + 6` | Einstellungen → Controller (synchron); schreibt `StatusSnapshot` |
| `GET_SETTINGS` | `WM_APP + 7` | Einstellungen → Controller (synchron); schreibt `Settings` |
| `SAVE_SETTINGS` | `WM_APP + 8` | Einstellungen → Controller (synchron); Rückgabe 0 = OK, 1 = Autostartfehler, 2 = Schreibfehler |
| `SET_PAUSED` | `WM_APP + 9` | Einstellungen → Controller (synchron); `wParam != 0` pausiert |
| `TEST_OVERLAY` | `WM_APP + 10` | Einstellungen → Controller (synchron); `TestRequest` mit Text und Dauer |
| `SETTINGS_CLOSED` | `WM_APP + 11` | Einstellungen → Controller; Fensterhandle zurücksetzen |

Die synchronen Aufrufe übergeben Zeiger auf lokale Variablen des Aufrufers
nur für die Dauer von `SendMessageW`; der Controller kopiert die Daten sofort.
Rückrufe in den Controller während einer gehaltenen `App`-Ausleihe werden
vermieden.

## Overlay-Lebenszyklus

1. `sync_schedule()` oder eine Test-Anforderung ruft `App::show_overlay(plan)`.
2. `monitors::enumerate_monitors()` liefert alle Monitore über
   `EnumDisplayMonitors`/`GetMonitorInfoW`, inklusive voller `rcMonitor`-Fläche,
   Arbeitsbereich, Primärmarkierung und effektiver DPI (`GetDpiForMonitor`).
   Der Primärmonitor wird zuerst sortiert. Ist die Liste leer (defensiver
   Fallback), wird der Bildschirm über `GetSystemMetrics` verwendet.
3. `create_overlay_windows` erzeugt je Monitor ein Fenster über exakt dessen
   volle Fläche. Sekundäre Overlays werden zuerst mit `SWP_NOACTIVATE`
   angezeigt, danach das primäre Overlay mit `SWP_SHOWWINDOW` und
   `SetForegroundWindow`. ClearMind umgeht die Foreground-Regeln nicht; eine
   Ablehnung durch Windows ist zulässig.
4. Der Controller bewaffnet Timer 2 (1000 ms). Jeder Tick ruft
   `AppCore::overlay_tick`; bei `Remaining(n)` sendet er `OVERLAY_REMAINING` an
   alle Overlays, bei `Closed` zerstört er die Fenster und synchronisiert den
   Zeitplan.
5. Schließen per Leertaste: Das primäre Overlay postet `OVERLAY_HOLD_COMPLETE`;
   der Controller ruft `AppCore::dismiss_overlay`, zerstört die Fenster und
   synchronisiert den Zeitplan.
6. Schlägt die Fenstererzeugung komplett fehl, wird das Overlay im `AppCore`
   sofort wieder geschlossen, damit kein „aktives Overlay“ den Zeitplan
   blockiert.

### Overlay-Fensterprozedur

- `WM_ERASEBKGND` liefert 1; der gesamte Hintergrund wird in `WM_PAINT`
  gezeichnet, um Flackern zu vermeiden.
- `WM_PAINT`: `BeginPaint`, `paint_overlay`, Layout speichern (für gezielte
  Invalidierung), `EndPaint`. Schlägt die GDI-Erzeugung fehl, wird nichts
  gezeichnet und die Prozedur beendet sich sauber.
- `WM_KEYDOWN`/`WM_KEYUP`: nur im primären Overlay und nur für `VK_SPACE`.
  Das Auto-Repeat-Bit 30 in `lParam` wird ausgewertet.
- `WM_CHAR`/`WM_SYSCHAR`: werden geschluckt.
- `WM_KILLFOCUS`: bricht einen laufenden Hold ab, stoppt Timer 3 und
  invalidiert die Fortschrittsfläche.
- `WM_TIMER`: Timer 3 aktualisiert den Fortschritt oder schließt bei
  erreichten zehn Sekunden.
- `WM_MOUSEACTIVATE`: `MA_ACTIVATE`, damit ein Klick ins Overlay es fokussiert.
- `WM_CLOSE`: wird ignoriert (kein Schließen per Alt+F4 oder Systembefehl).
- `WM_DPICHANGED`: DPI und Layout werden aktualisiert; das von Windows
  vorgeschlagene Rechteck wird mit `SWP_NOZORDER | SWP_NOACTIVATE` übernommen
  und das Fenster neu gezeichnet.
- `WM_DESTROY`: Timer 3 stoppen, Hold zurücksetzen.
- `WM_NCDESTROY`: Kontextbox freigeben, danach `DefWindowProcW`.

### Tastatur-Halten

`HoldTracker` (in `overlay/keyboard.rs`) kennt nur `started_at: Option<Instant>`:

- `key_down(now, is_repeat)` startet nur bei nicht wiederholtem Tastendruck;
  läuft bereits ein Hold, bleibt er unverändert; ein wiederholtes `WM_KEYDOWN`
  ohne vorherigen Start wird ignoriert.
- `key_up(now)` beendet den Hold: ab 10 s `Completed`, sonst `Cancelled`
  (Rücksetzung), ohne aktiven Hold `NotHolding`.
- `tick(now)` wird vom 50-ms-Timer aufgerufen und liefert `true`, sobald 10 s
  erreicht sind, und setzt den Hold zurück. Dadurch schließt das Overlay auch
  dann, wenn das `WM_KEYUP` verloren geht; ein später eintreffendes `WM_KEYUP`
  ist wirkungslos.
- `cancel()` setzt bei Fokusverlust oder Zerstörung zurück.
- `progress_fraction(now)` liefert `None` ohne Hold und sonst einen auf
  `0.0..=1.0` begrenzten Anteil.

Die Fortschrittsanzeige wird nur gezeichnet, wenn `progress_fraction` `Some`
liefert; das Layout reserviert den Platz jedoch immer, damit der Text beim
Beginn des Haltens nicht springt.

## Darstellung

### Farben und Schrift

- Hintergrund: `#EAF6FF` (`BG`)
- Akzent: `#65B7F0` (`ACCENT`)
- Text: `#17324D` (`TEXT`)
- Fortschrittsspur: `#C5E4FB` (`TRACK`)
- Eingabefelder: Weiß
- Schrift: „Segoe UI“ über `CreateFontW`, ClearType, Gewicht 400 (regular)
  oder 600 (semibold).

`theme::rgb` baut `COLORREF` als `0x00BBGGRR`; `theme::mix` mischt Farben für
gedämpfte Texte und Button-Zustände.

### Overlay-Layout

`OverlayLayout::compute` verteilt eine zentrierte Spalte:

1. Erinnerungstext (umgebrochen, zentriert),
2. Hinweis `Leertaste 10 Sekunden gedrückt halten`,
3. Fortschrittsbalken (nur während des Haltens sichtbar),
4. Hinweis `Schließt sich automatisch`,
5. Countdown `Noch N s`.

Die Spaltenbreite ist `min(Breite − 2·48·scale, 980·scale)`, mindestens
`120·scale`; die Skalierung basiert auf `DPI / 96`. Der Balken ist 55 % der
Spalte breit, begrenzt auf 160–380 logische Pixel, und 6 logische Pixel hoch.
Alle Abstände und Höhen sind logische Pixel bei 96 DPI und werden mit `scale`
multipliziert.

Im Text wird die größte Schriftgröße zwischen 46 und 18 logischen Pixeln
(2er-Schritte) gewählt, bei der der umbrochene Text in die verfügbare Höhe
passt; bei der kleinsten Größe wird der Text notfalls beschnitten. Die
Schriftgröße wird pro Frame über `DrawTextW` mit `DT_CALCRECT` gemessen.

Der Countdown wird nur einmal pro Sekunde vom Controller geliefert. Bei
`OVERLAY_REMAINING` invalidiert das Overlay nur das Countdown-Rechteck (plus
2 px Rand); während des Haltens invalidiert Timer 3 nur das
Fortschritts-Rechteck (plus 1 px Rand). GDI beschneidet das Zeichnen auf den
ungültigen Bereich, sodass nicht das ganze Vollbild neu gezeichnet wird.

### Einstellungsfenster

Das Fenster hat eine logische Kundengröße von 620 × 648 Pixeln bei 96 DPI und
wird mit `GetDpiForWindow` skaliert; `AdjustWindowRectEx` berechnet den
Rahmen. Es wird im Arbeitsbereich des Primärmonitors zentriert. Die nativen
Steuerelemente (ComboBox, Edit-Felder, mehrzeiliges Edit, Checkbox, Buttons)
sind Kinderfenster; Buttons werden per `BS_OWNERDRAW` und `WM_DRAWITEM` in der
ClearMind-Palette gezeichnet. Der Fokus startet auf der Intervall-Auswahl.
`WM_CTLCOLORSTATIC`/`WM_CTLCOLORBTN` färben den Hintergrund ein; Eingabefelder
und Listen erhalten einen weißen Hintergrund. Schriften und Pinsel gehören zu
`SettingsCtx` und werden in `Drop` freigegeben, wenn das Fenster zerstört wird.

Die Statuszeile wird beim Öffnen und danach einmal pro Sekunde über
`GET_STATUS` aktualisiert; sie zeigt „Nächste Erinnerung in MM:SS“,
„Erinnerungen sind pausiert.“, „Der Bildschirm ist gesperrt.“,
„Erinnerung wird gerade angezeigt.“ oder „Keine Erinnerung geplant.“.

## Einstellungen und Persistenz

- **Datei:** `%APPDATA%\ClearMind\settings.json`; fällt `APPDATA` aus, wird
  `%USERPROFILE%\AppData\Roaming\ClearMind` verwendet. Ist beides nicht
  verfügbar, läuft die App mit Standards im Speicher; Speichern liefert dann
  einen Fehler.
- **Laden:** fehlende Datei → Standardwerte, nichts wird geschrieben. Gültige
  Datei → `Settings::normalized()` klemmt Zahlen in den erlaubten Bereich und
  ersetzt leeren/zu langen Text durch den Standardtext. Ungültige JSON-Datei →
  Kopie nach `settings.corrupt.json`, anschließend atomares Schreiben der
  Standardwerte; Rückgabestatus `Recovered`. Nicht lesbare Datei (z. B.
  Berechtigungsfehler) → Standardwerte, nichts wird geschrieben.
- **Speichern:** `Settings::validate()` prüft vor jedem Schreiben. Danach wird
  `settings.json.tmp` erstellt, der Inhalt geschrieben, `sync_all()` aufgerufen
  und die Datei per `fs::rename` (unter Windows `MoveFileExW` mit
  `MOVEFILE_REPLACE_EXISTING`) über `settings.json` bewegt.
- **Keine unnötigen Schreibvorgänge:** `App` hält `saved: Settings` (zuletzt
  geladener/geschriebener Stand). `persist_if_changed()` schreibt nur, wenn
  `core.settings() != saved`. Ein Speichern ohne Änderung berührt die Datei
  nicht.
- **Autostart-Kopplung:** Ändert sich `StartWithWindows`, wird zuerst
  `startup::sync(neu)` aufgerufen. Schlägt das fehl, wird nichts gespeichert
  (Rückgabe 1). Schlägt danach das Schreiben der Einstellungen fehl, wird der
  Registry-Eintrag auf den alten Stand zurückgesetzt, der `AppCore` auf die
  alten Einstellungen zurückgesetzt und Rückgabe 2 geliefert. Beim Start wird
  die Registry mit dem gespeicherten Flag abgeglichen; `sync` schreibt nur,
  wenn der gespeicherte Befehl vom aktuellen Exe-Pfad abweicht.
- **Pause:** Das Pausenflag gehört dem Scheduler. `apply_settings` übernimmt
  das Flag aus dem Formular nicht, sondern behält den aktuellen Zustand.
  Pause/Fortsetzen werden sofort persistiert; schlägt das Schreiben fehl,
  bleibt der neue Zustand im Speicher aktiv und die Oberfläche meldet den
  Fehler (Rückgabe 1). Ein Speichern des Einstellungsformulars ändert den
  Pausenzustand nicht.

## Autostart, Tray, Einzelinstanz

- **Autostart** (`startup.rs`): `RegCreateKeyExW`/`RegOpenKeyExW` auf
  `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` mit `KEY_QUERY_VALUE |
  KEY_SET_VALUE`, Wert `ClearMind` vom Typ `REG_SZ` mit
  `"<current_exe>"`. Entfernen nutzt `RegDeleteValueW`; ein fehlender Wert ist
  kein Fehler.
- **Tray** (`tray.rs`): `NOTIFYICONDATAW` mit `NIF_MESSAGE | NIF_ICON |
  NIF_TIP`, Callback-Nachricht `TRAY_CALLBACK`. Das Icon wird mit `LoadIconW`
  aus der eigenen Ressource (ID 1) geladen, mit Fallback auf
  `IDI_APPLICATION`. Linksklick/Doppelklick öffnet das Einstellungsfenster,
  Rechtsklick öffnet das Menü an der Cursorposition. Nach `TaskbarCreated` wird
  das Icon erneut hinzugefügt; beim Beenden wird es mit `NIM_DELETE` entfernt.
- **Einzelinstanz** (`single_instance.rs`): `CreateMutexW` mit
  `Local\ClearMind.SingleInstance`. Existiert der Mutex bereits
  (`ERROR_ALREADY_EXISTS`), sendet die neue Instanz `SHOW_SETTINGS` an das
  gefundene Controller-Fenster und beendet sich. Der Mutex bleibt bis zum Ende
  von `run()` gehalten; der Name ist sitzungsbezogen (`Local\`) und benötigt
  keine erhöhten Rechte.

## Branding, Manifest und Ressourcen

- `assets/branding/clearmind.svg` ist der Master: hellblaues abgerundetes
  Quadrat (`#65B7F0`), dunkelblauer offener Kreis (`#17324D`), reduzierter
  Horizont und ein Lichtpunkt in `#EAF6FF`.
- `assets/branding/render_branding.py` (Pillow, 4-faches Supersampling) rendert
  dieselbe Geometrie als `clearmind.png` (512 × 512), `clearmind-128.png` und
  `clearmind.ico` mit 16/24/32/48/64/128/256 px. Die ICO-Datei wird über
  `assets/clearmind.rc` als Icon-Ressource ID 1 eingebunden und vom Tray, vom
  Einstellungsfenster und als Anwendungssymbol verwendet.
- `assets/clearmind.rc` enthält zusätzlich `VS_VERSION_INFO` (0.1.0.0,
  Produktname, Beschreibung, Originalsymbolname).
- `assets/clearmind.exe.manifest`: Common Controls v6, `asInvoker` (keine
  Rechteausweitung), `supportedOS` Windows 7 bis Windows 11,
  `dpiAware=true/pm` und `dpiAwareness=PerMonitorV2, PerMonitor`.
- `build.rs` ruft `embed_resource::compile(..., embed_resource::NONE)` mit
  `.manifest_optional()` auf. Dadurch landen Manifest, Icon und
  Versionsinformation in der EXE; der Linker erhält das Manifest zusätzlich,
  falls die Ressource nicht eingebettet werden konnte.

## Unsafe-Kapselung

- Unmittelbare Win32-Aufrufe stehen in `platform/*`, `app.rs`, `overlay/window.rs`,
  `overlay/render.rs`, `settings/*`, `monitors.rs`, `tray.rs`, `startup.rs`,
  `single_instance.rs` und `build.rs` (nur Build).
- Jeder `unsafe`-Block trägt eine `// SAFETY:`-Begründung: Gültigkeit der
  Handle-/Zeigerargumente, Lebensdauer von UTF-16-Puffern, Pairing von
  `BeginPaint`/`EndPaint`, Freigabe von GDI-Objekten, `Box::from_raw` genau
  einmal in `WM_NCDESTROY`.
- Zeiger über `GWLP_USERDATA` werden nur auf demselben Thread und nur für
  eigene Fenster verwendet; die Ausleihen werden nicht über aufrufende
  Fensterprozeduren hinweg gehalten (deshalb z. B. kein `App`-Borrow über
  `TrackPopupMenu` oder `CreateWindowExW`).
- `not_unsafe_ptr_arg_deref` wird in einigen Modulen modulweit erlaubt, weil
  `HWND`, `HDC` und `HINSTANCE` undurchsichtige Handles sind, die nur an Win32
  zurückgegeben und von Rust nie dereferenziert werden. Die Safety-Kommentare
  an den Aufrufstellen bleiben bestehen.

## Fehlerverhalten

- Startfehler (z. B. Fensterklasse kann nicht registriert werden) führen in
  `main` zu einer Win32-MessageBox und Exit-Code 1.
- Konfigurationsfehler blockieren den Start nicht: Es wird mit
  Standardwerten gearbeitet; der Ladezustand wird intern festgehalten.
- Speicherfehler im Einstellungsfenster werden als deutsche Meldung in der
  Fehlerzeile angezeigt; bei Autostart-/Persistenzfehlern mit Rollback, wie
  oben beschrieben.
- `shutdown()` ist idempotent: Overlay-Fenster, Timer, Einstellungsfenster,
  Tray-Icon, Session-Registrierung und Controller werden freigegeben; sie läuft
  auch als Sicherheitsnetz nach dem Ende der Nachrichtenschleife.

## Bewusste Entscheidungen und Abgrenzungen

- **Kein eigener Thread, kein Polling:** Alle Abläufe werden durch
  Fensternachrichten und Timer angestoßen. Das hält die Anwendung klein und
  vermeidet Synchronisationsprobleme.
- **`Instant` statt `SystemTime`:** Zeitpunkte werden monoton gemessen; eine
  Systemzeitänderung beeinflusst den Zeitplan nicht. Die Umrechnung in
  „MM:SS“ erfolgt nur für die Anzeige.
- **Test-Overlay mit eigenem Zustand:** Es hat eine eigene Dauer und blockiert
  die Anzeige einer fälligen echten Erinnerung nur, solange es sichtbar ist.
- **Leertaste nur im fokussierten Overlay:** Es gibt keinen globalen Hook.
  Kann das Overlay nicht in den Vordergrund geholt werden, bleibt es sichtbar
  und topmost; ein Klick hinein fokussiert es. Das ist eine bewusste
  Einschränkung zugunsten der Sicherheitsregeln von Windows.
- **Keine Persistenz von Statistiken:** Es werden nur die fünf
  Konfigurationswerte gespeichert.

## Nicht auf diesem System geprüfte Pfade

Auf dem Testsystem (Windows 11 Pro Build 26300, ein Monitor 1920 × 1080 bei
150 %, Intel UHD Graphics 620) wurden der Einzelmonitor-, DPI-, Hold-, Timer-,
Session-/Power-Nachrichten- und Persistenzpfad geprüft. Nicht mit echter
Hardware bzw. realen Ereignissen geprüft wurden:

- Multi-Monitor-Anordnung mit zwei oder mehr Monitoren,
- gemischte DPI-Skalierung über mehrere Monitore und ein DPI-Wechsel zur
  Laufzeit (der `WM_DPICHANGED`-Pfad ist implementiert, aber nicht ausgelöst
  worden),
- echtes Sperren/Entsperren des Rechners (nur synthetische
  `WM_WTSSESSION_CHANGE`-Nachrichten und Integrationstests),
- echtes Standby/Aufwachen (nur synthetische `WM_POWERBROADCAST`-Nachrichten
  und Integrationstests),
- Windows 10 und ältere Windows-Versionen,
- realer Mausklick auf das Tray-Symbol und das native Kontextmenü (der
  Tray-Callback-Pfad wurde per Nachricht geprüft),
- Autostart nach einer echten Windows-Anmeldung (nur Registry-Schreiben und
  -Entfernen),
- Neustart von `explorer.exe` (`TaskbarCreated`).
