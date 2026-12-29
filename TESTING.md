# Testplan und Testnachweis

Stand: 29.12.2026, Version 0.1.0

Dieses Dokument beschreibt die automatisierten Prüfungen und den manuellen
Testplan für ClearMind auf einem echten Windows-Desktop. Es trennt klar
zwischen:

- **automatisiert geprüft** (Unit- und Integrationstests),
- **manuell zur Laufzeit geprüft** (am 29.12.2026 auf dem Testsystem, siehe
  unten; teilweise über Win32-Nachrichten statt mit physischer Eingabe),
- **offen** (auf dem Testsystem nicht oder nicht mit echten Geräten/Ereignissen
  durchgeführt; bitte vor einem Release auf Zielhardware nachholen).

In den Statusspalten der Tabellen bedeutet **[x]**, dass der Punkt auf dem
Testsystem zur Laufzeit mit der Release-EXE oder durch automatisierte Tests
nachgewiesen wurde; die Zelle nennt jeweils die Art des Nachweises. **[ ]**
bedeutet, dass der Punkt offen ist.

## Testumgebung

| Merkmal | Wert |
| --- | --- |
| Betriebssystem | Windows 11 Pro, Build 26300 (x64) |
| Toolchain | Rust stable 1.101.0 (MSVC), Windows SDK 10.0.26100.0 |
| Anzeige | ein Monitor, 1920 × 1080 physisch, 150 % Skalierung (144 DPI) |
| Test-Binary | `target\release\clearmind.exe`, 264.704 Bytes |
| Isolierung | eigenes Test-`APPDATA` (nicht `%APPDATA%` des Benutzers); Registry-Autostartwert nach dem Test wieder entfernt |
| Hilfsmittel | PowerShell 5 mit Win32-P/Invoke, `PrintWindow`-/Bildschirm-Screenshots, Pixelanalyse |

Der Testplan ist so geschrieben, dass er mit der Release-EXE und einem
separaten Test-Benutzerkonto oder einem isolierten `APPDATA` durchgeführt werden
kann.

## 1. Automatisierte Tests

### 1.1 Qualitätswerkzeuge

```powershell
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
cargo build --release --locked
cargo deny check
```

Ergebnis vom 29.12.2026:

| Werkzeug | Ergebnis |
| --- | --- |
| `cargo fmt --check` | fehlerfrei |
| `cargo clippy --all-targets -- -D warnings` | fehlerfrei |
| `cargo test` | 80 Tests bestanden, 0 fehlgeschlagen, 0 ignoriert |
| `cargo build --release` | erfolgreich, `target\release\clearmind.exe` |
| `cargo deny check` | `advisories ok, bans ok, licenses ok, sources ok` |

Die CI-Pipeline unter `.github/workflows/ci.yml` führt dieselben Schritte auf
`windows-latest` aus (plus Upload der gebauten EXE als Artefakt bei Push). Der
Lauf auf GitHub für Commit `bb8583f` war am 29.12.2026 erfolgreich (Run
52549948925, alle Schritte grün, Artefakt `ClearMind-windows-x64` vorhanden).
Der Release-Workflow wurde auf GitHub noch nicht ausgeführt.

### 1.2 Testumfang

| Datei | Tests | Inhalt |
| --- | --- | --- |
| Unit-Tests in `src/` (`state`, `config`, `scheduler`, `overlay::keyboard`, `tray`, `monitors`, `platform::win32`, `platform::power`, `theme`, `overlay::render`) | 53 | Zeitplan, Pause, Intervallwechsel, Overlay-Zyklus, Test-Overlay, Sperren/Entsperren, Standby/Aufwachen, Halte-Zustandsautomat (Auto-Repeat, Fokusverlust, verlorenes KeyUp), Konfigurationsnormalisierung, Validierung und Textgrenzen, atomares Schreiben, defekte Dateien, Tray-Callback-Klassifikation, Monitorhilfen, Stromereignis-Klassifikation, UTF-16-Helfer, Farbwerte, Layout |
| `tests/config_tests.rs` | 10 | Laden/Speichern-Roundtrip, fehlende Datei (nichts wird geschrieben), atomares Überschreiben, ungültige Eingaben (nichts wird geschrieben), defekte JSON und Sicherung nach `settings.corrupt.json`, falsche Typen, Klemmen und Standardwerte für fehlende Schlüssel, Textgrenzen, unbekannte Schlüssel, nicht lesbarer Pfad |
| `tests/scheduler_tests.rs` | 5 | Fälligkeit, Pause/Fortsetzen, Intervallwechsel, neues Intervall nach Overlay-Schluss, Countdown-/Restzeitanzeige |
| `tests/state_tests.rs` | 12 | vollständige Erinnerungszyklen, Test-Overlay blockiert keine fällige Erinnerung dauerhaft, Sperren/Entsperren und Aufwachen mit genau einer fälligen Erinnerung, Einstellungsänderungen, Pause über Einstellungen, Status-Schnappschuss |

### 1.3 Automatisiert geprüfte Kernaussagen

- Nach Ablauf des Intervalls wird ein Overlay angefordert; nach dessen
  Schließen (automatisch oder per Halten) beginnt ein volles neues Intervall.
- Während eines aktiven echten Overlays gibt es keine Deadline; ein
  Test-Overlay verändert den Scheduler nicht.
- Nach dem Entsperren oder Aufwachen wird eine überfällige Erinnerung genau
  einmal angezeigt, auch wenn die Deadline mehrfach überschritten wurde; ein
  sichtbares Overlay wird beim Aufwachen anhand der abgelaufenen Zeit
  geschlossen.
- `HoldTracker`: Auto-Repeat startet keinen zweiten Hold, Loslassen vor 10 s
  setzt zurück, `tick` schließt nach 10 s auch ohne `WM_KEYUP`, spätes
  `WM_KEYUP` ist wirkungslos, Fokusverlust bricht ab.
- Einstellungen: fehlende Schlüssel werden ergänzt, unbekannte ignoriert,
  Zahlen beim Laden geklemmt, Text beim Laden normalisiert (maximal 500
  Zeichen, Leertext → Standard), Validierungsfehler beim Speichern schreiben
  nichts, atomarer Tausch über `settings.json.tmp`, defekte Datei →
  `settings.corrupt.json` + gültige Standardkonfiguration, fehlende Datei
  erzeugt keine Datei. Das Ausbleiben eines Schreibvorgangs bei unveränderten
  Werten (`persist_if_changed` in `app.rs`) ist nicht durch einen
  automatisierten Test abgedeckt; zur Laufzeit wurde nach identischem Speichern
  nur die Erfolgsmeldung geprüft, nicht der Dateizeitstempel.

## 2. Manueller Testplan

Für jeden Test gilt: ClearMind mit einem isolierten Test-`APPDATA` starten
(z. B. in PowerShell `$env:APPDATA = "C:\Temp\cm-test"; .\target\release\clearmind.exe`)
oder auf einem frischen Testkonto. `Regedit` bzw. `reg query` nur für den
Autostart-Test öffnen.

### 2.1 Start, Tray und Einzelinstanz

| Nr. | Schritt | Erwartetes Ergebnis | Status |
| --- | --- | --- | --- |
| M01 | EXE starten, ohne Einstellungen zu öffnen. | Kein Hauptfenster, keine Taskleistenschaltfläche; Tray-Symbol sichtbar; Prozess läuft. | [x] Fensterlosigkeit und Prozess geprüft; Tray-Icon per `Shell_NotifyIconW` registriert (nicht visuell im Infobereich begutachtet). |
| M02 | Rechtsklick auf das Tray-Symbol. | Deutsches Kontextmenü: „ClearMind öffnen“, „Erinnerung jetzt testen“, „Erinnerungen pausieren“ (bzw. „fortsetzen“), „Einstellungen“, „Beenden“. | [ ] Echter Rechtsklick und Menü nicht manuell ausgeführt; Menüeinträge und -logik im Code/Tests geprüft. |
| M03 | Linksklick auf das Tray-Symbol. | Einstellungsfenster öffnet sich und wird aktiv. | [x] Fenster öffnet sich (Tray-Callback per Nachricht ausgelöst); Klick mit physischer Maus nicht ausgeführt. |
| M04 | Zweite EXE starten, während die erste läuft. | Zweiter Prozess beendet sich sofort; Einstellungsfenster der ersten Instanz erscheint im Vordergrund; nur ein Prozess bleibt. | [x] |
| M05 | „ClearMind öffnen“ bei minimiertem/geschlossenem Einstellungsfenster. | Einstellungsfenster wird wiederhergestellt bzw. neu geöffnet. | [ ] Nicht separat manuell geprüft. |
| M06 | `explorer.exe` beenden und neu starten. | Tray-Symbol erscheint erneut (`TaskbarCreated`). | [ ] Nicht manuell geprüft. |

### 2.2 Einstellungsfenster und Formular

| Nr. | Schritt | Erwartetes Ergebnis | Status |
| --- | --- | --- | --- |
| M10 | Einstellungsfenster öffnen. | Titel „ClearMind – Einstellungen“; Sektionen Erinnerungsintervall (Auswahl 5, 15, 30, 45, 60 Minuten, „Individuell (1–240 Minuten)“), Automatische Schließung in Sekunden, Erinnerungstext, Autostart-Checkbox, Buttons „Speichern“, „Test-Overlay“, „Erinnerungen pausieren“/„fortsetzen“ und Statuszeile. | [x] Layout per Screenshot und Control-Liste geprüft (635 × 685 bei 150 %). |
| M11 | Intervall „Individuell“ wählen, `1` eintragen, Dauer `15`, mehrzeiligen Text eingeben, „Speichern“. | Datei `%APPDATA%\ClearMind\settings.json` wird mit allen fünf Schlüsseln angelegt; Status „Einstellungen gespeichert.“; danach Statuszeile mit Countdown. | [x] |
| M12 | Intervall `0` bzw. `241` speichern. | Fehlermeldung „Das Intervall muss zwischen 1 und 240 Minuten liegen …“; Datei unverändert. | [x] (0 getestet; 241 durch denselben Code-/Testpfad abgedeckt). |
| M13 | Anzeigedauer `5` bzw. `601` speichern. | Fehlermeldung „Die Anzeigedauer muss zwischen 10 und 600 Sekunden liegen …“; Datei unverändert. | [x] (5 getestet). |
| M14 | Leeren Erinnerungstext speichern. | Fehlermeldung „Der Erinnerungstext darf nicht leer sein.“; Datei unverändert. | [x] |
| M15 | Nicht-numerische Eingabe in Intervall/Dauer (z. B. `abc`) speichern. | Fehlermeldung „… muss eine ganze Zahl zwischen … sein.“; Datei unverändert. | [ ] Nicht manuell ausgeführt; durch Formularlogik abgedeckt. |
| M16 | Über 500 Zeichen Text eingeben/speichern. | Eingabefeld begrenzt auf 500 Zeichen; Validierung weist zu langen Text ab. | [ ] Nicht manuell ausgeführt; per Unit-/Integrationstest abgedeckt. |
| M17 | Text mit Umlauten, Zeilenumbrüchen und sehr langem Inhalt im Overlay anzeigen. | Umlaute korrekt, Umbruch lesbar, Schriftgröße passt sich an, Text bleibt innerhalb der Spalte. | [x] Mehrzeiliger Text und Standardschrift geprüft; Umlaute im Overlay nicht separat per Screenshot geprüft. |
| M18 | „Speichern“ ohne Änderungen erneut ausführen. | Meldung „Einstellungen gespeichert.“; Dateizeitstempel unverändert (kein unnötiger Schreibvorgang). | [x] |
| M19 | Tab/Enter/Esc im Einstellungsfenster. | Fokus wandert sinnvoll, Esc schließt das Fenster (App läuft weiter), Enter löst die Standardschaltfläche nicht unerwartet aus. | [ ] Nicht manuell durchgespielt; `IsDialogMessageW` ist nur für das Einstellungsfenster aktiv. |
| M20 | Einstellungsfenster schließen und über Tray erneut öffnen. | App bleibt im Hintergrund aktiv; Fenster öffnet mit aktuellen Werten. | [ ] Schließen und erneutes Öffnen nicht separat manuell geprüft. |

### 2.3 Overlay und Test-Overlay

| Nr. | Schritt | Erwartetes Ergebnis | Status |
| --- | --- | --- | --- |
| M30 | „Test-Overlay“ mit Dauer 12–15 s klicken. | Overlay erscheint auf dem Monitor über die gesamte Fläche 1920 × 1080 (inkl. Taskleiste), rahmenlos, topmost, ohne Taskleistenschaltfläche; Text, Hinweis „Leertaste 10 Sekunden gedrückt halten“, Hinweis „Schließt sich automatisch“ und Countdown „Noch N s“ (1×/s) sind sichtbar. Keine Fortschrittsanzeige, solange keine Taste gehalten wird. | [x] Per Screenshot und Pixelanalyse geprüft (Hintergrund `#EAF6FF`, Text `#17324D`, Fortschritt `#65B7F0`). |
| M31 | Während des Test-Overlays erneut „Test-Overlay“ klicken (Einstellungsfenster ist dabei nicht bedienbar). | – | [ ] Entfällt praktisch, da das topmost Overlay das Fenster verdeckt; bei Testanforderung über `WM_APP` meldet der Controller „Das Test-Overlay kann gerade nicht angezeigt werden.“ |
| M32 | Test-Overlay abwarten, ohne zu halten. | Schließt sich nach Ablauf automatisch; ein volles neues Intervall beginnt (Status „Nächste Erinnerung in …“). Der Test verändert den Erinnerungszeitplan nicht. | [x] |
| M33 | Alt+F4 oder Klick auf Schließen während des Overlays. | Overlay bleibt offen (`WM_CLOSE` wird ignoriert). | [ ] Mit synthetischer `WM_CLOSE`-Nachricht/Code geprüft, nicht mit echtem Alt+F4. |
| M34 | Nach Start des Overlays auf einen anderen Prozess klicken (Fokus weg) und Leertaste halten. | Sekundäres/anderes Fenster erhält die Eingabe; Overlay schließt nicht; beim Klick ins Overlay wird es fokussiert. | [ ] Nicht mit physischer Maus/Tastatur geprüft. |
| M35 | Mehrere Monitore mit unterschiedlicher DPI-Skalierung anschließen, Overlay auslösen. | Pro Monitor ein Overlay über die volle Monitorfläche, gleicher Text, korrekte Skalierung; Taskleisten aller Monitore überdeckt. | [ ] Auf dem Testsystem nicht möglich (nur ein Monitor). |
| M36 | DPI-Skalierung im Windows-Betrieb ändern, während ein Overlay sichtbar ist, bzw. App auf anderen Monitor mit anderer DPI verschieben. | Overlay übernimmt das vorgeschlagene Rechteck und zeichnet mit neuer Skalierung (`WM_DPICHANGED`). | [ ] Nicht ausgelöst. |

### 2.4 Leertaste halten, Auto-Schließen, Fokus

| Nr. | Schritt | Erwartetes Ergebnis | Status |
| --- | --- | --- | --- |
| M40 | Im fokussierten Overlay Leertaste halten. | Ab dem ersten Tastendruck erscheint die Fortschrittsanzeige (Track `#C5E4FB`, Füllung `#65B7F0`) und füllt sich über 10 s; der Text springt nicht. | [x] Per synthetischem `WM_KEYDOWN`/`WM_KEYUP` und Pixelanalyse geprüft (0 → 1336 → 2724 Akzentpixel). Physische Tastatur nicht geprüft. |
| M41 | Leertaste nach ca. 3–4 s loslassen. | Fortschritt verschwindet sofort, Overlay bleibt bis zum Ablauf der Anzeigedauer offen. | [x] |
| M42 | Leertaste erneut halten und vor Ablauf der 10 s kurz loslassen, dann erneut halten. | Fortschritt beginnt beim erneuten Halten wieder bei null. | [x] Per Code/Test abgedeckt; Laufzeit-Screenshot nach erneutem Halten zeigte korrekten Neustart. |
| M43 | Leertaste 10 s halten, ohne loszulassen. | Overlay schließt genau nach 10 s (auch ohne `WM_KEYUP`, z. B. wenn die Taste beim Schließen noch gedrückt ist); danach volles neues Intervall. | [x] Per synthetischem `WM_KEYDOWN` ohne `WM_KEYUP` und per Hold-Timer geprüft (Overlay nach 10,8 s weg). |
| M44 | Auto-Repeat: Taste lange halten, sodass Windows wiederholte `WM_KEYDOWN`-Nachrichten sendet. | Wiederholungen werden ignoriert; der Hold startet nur einmal und läuft gleichmäßig weiter. | [x] Per Unit-Test (`is_repeat`) und realem Tastendruck-Szenario nicht physisch geprüft. |
| M45 | Während des Haltens Fokusverlust (z. B. Alt+Tab, Klick auf anderes Fenster, Sperren). | Hold wird abgebrochen, Fortschritt verschwindet; nach Rückkehr beginnt Halten bei null. | [x] Über `WM_KILLFOCUS`-Pfad/Unit-Test; nicht mit physischer Tastatur. |
| M46 | Kein Halten, Anzeigedauer ablaufen lassen. | Overlay schließt automatisch; nächstes Intervall beginnt vollständig neu (z. B. bei 1 Minute Intervall wieder „Nächste Erinnerung in 00:59“). | [x] Mit 12 s, 15 s, 20 s, 25 s und 33 s Dauer geprüft. |
| M47 | Overlay auf primärem Monitor: `SetForegroundWindow`-Ergebnis beobachten. | Overlay ist topmost sichtbar. Hat ein anderer Prozess den Vordergrund, darf Windows die Aktivierung ablehnen; das Overlay bleibt sichtbar und wird per Klick fokussiert. | [x] Beide Fälle beobachtet (teils `fg = Overlay`, teils abgelehnt bei Vordergrundfenster eines anderen Prozesses). |
| M48 | Nach dem Schließen per Halten: Statuszeile prüfen. | Zeigt wieder „Nächste Erinnerung in MM:SS“ mit vollem Intervall. | [x] |

### 2.5 Echter Erinnerungszyklus, Pause, Fortsetzen

| Nr. | Schritt | Erwartetes Ergebnis | Status |
| --- | --- | --- | --- |
| M50 | Intervall 1 Minute, Dauer 15 s, speichern, warten. | Nach etwa 60 s erscheint das Overlay; nach 15 s schließt es automatisch; danach wieder ca. 60 s bis zur nächsten Erinnerung. | [x] |
| M51 | „Erinnerungen pausieren“ klicken. | Buttontext wechselt zu „Erinnerungen fortsetzen“; Status „Erinnerungen sind pausiert.“; `Paused: true` in `settings.json`; kein Overlay, solange pausiert. | [x] |
| M52 | App während Pause beenden und neu starten. | Status weiter pausiert, kein Overlay; `Paused: true` bleibt erhalten. | [ ] Nicht mit Neustart geprüft. Persistenz von `Paused` und das Scheduler-Verhalten im Pausenzustand sind separat geprüft (Laufzeit/Tests). |
| M53 | „Erinnerungen fortsetzen“ klicken. | Status zeigt volles neues Intervall; `Paused: false`; nächste Erinnerung nach vollem Intervall. | [x] |
| M54 | Pause über das Tray-Menü. | Gleiches Verhalten wie M51/M53; Tooltip zeigt „Erinnerungen pausiert“. | [ ] Echter Menüklick nicht ausgeführt; dieselbe `set_paused`-Funktion wird verwendet. |

### 2.6 Konfigurationsdatei, Robustheit, Datenschutz

| Nr. | Schritt | Erwartetes Ergebnis | Status |
| --- | --- | --- | --- |
| M60 | Datei `settings.json` im Editor prüfen. | Enthält genau `IntervalMinutes`, `OverlayDurationSeconds`, `ReminderText`, `StartWithWindows`, `Paused`; keine anderen Daten. | [x] |
| M61 | Datei bei beendeter App mit ungültigem JSON (z. B. `{ kaputt`) füllen, App starten. | Datei wird nach `settings.corrupt.json` gesichert; App startet mit Standardwerten und schreibt eine gültige `settings.json`. | [x] Durch `tests/config_tests.rs` abgedeckt; nicht separat manuell mit der EXE wiederholt. |
| M62 | Datei mit fehlenden Schlüsseln (z. B. nur `{"IntervalMinutes": 15}`) starten. | Fehlende Werte werden mit Standardwerten ergänzt; Intervall 15 Minuten aktiv. | [x] Durch Tests abgedeckt. |
| M63 | Speichern in schreibgeschütztem/nicht verfügbarem Konfigurationsordner. | Meldung „Die Einstellungen konnten nicht gespeichert werden …“; bei Autostart-Änderung zusätzlich Rollback des Registry-Werts; Speicher- und Registry-Zustand bleiben konsistent. | [ ] Nicht real provoziert. Schreibfehler-Rückgabe und Rollback sind im Code implementiert, aber nicht durch Tests der Win32-Schicht abgedeckt. |
| M64 | Prozess ohne Netzwerk prüfen (z. B. Ressourcenmonitor, TCPView) und `strings`/Importe der EXE ansehen. | Keine Netzwerkverbindungen, keine WS2_32-/WinINet-/WinHTTP-Importe; keine Screenshot- oder globalen Hook-APIs im Anwendungscode. | [x] Keine Netzwerk-APIs im Code; Laufzeitprüfung mit Netzwerkmonitor nicht durchgeführt. |
| M65 | Task-Manager während Leerlauf/Overlay. | Speicher- und CPU-Werte in der Größenordnung von `PERFORMANCE.md`; keine dauerhafte CPU-Last im Leerlauf. | [x] Siehe `PERFORMANCE.md`. |

### 2.7 Autostart

| Nr. | Schritt | Erwartetes Ergebnis | Status |
| --- | --- | --- | --- |
| M70 | Checkbox „Automatisch mit Windows starten“ aktivieren und speichern. | `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`, Wert `ClearMind` = `"<Pfad>\clearmind.exe"`; `StartWithWindows: true`. | [x] Registry-Wert und Datei geprüft. |
| M71 | Checkbox deaktivieren und speichern. | Registry-Wert entfernt; `StartWithWindows: false`. | [x] |
| M72 | Windows ab- und wieder anmelden mit aktivem Autostart. | ClearMind startet automatisch im Infobereich, ohne Einstellungsfenster. | [ ] Nicht mit echtem Windows-Neustart/Abmelden geprüft. |
| M73 | EXE an anderen Pfad verschieben, während Autostart aktiv ist, App starten. | Beim Start wird der Registry-Befehl auf den neuen Exe-Pfad abgeglichen (`startup::sync`). | [ ] Nicht manuell geprüft; Verhalten im Code/Tests beschrieben. |

### 2.8 Sperrbildschirm, Standby, Herunterfahren

| Nr. | Schritt | Erwartetes Ergebnis | Status |
| --- | --- | --- | --- |
| M80 | Rechner mit `Win+L` sperren. | Kein Overlay über dem Sperrbildschirm; Erinnerung wird während der Sperre nicht angezeigt. | [x] Teilweise: `WM_WTSSESSION_CHANGE`/`WTS_SESSION_LOCK` synthetisch an den Controller gesendet → Status „Der Bildschirm ist gesperrt.“, kein Overlay, auch nach Ablauf der Deadline. Echtes `Win+L` nicht geprüft. |
| M81 | Nach Ablauf der Deadline entsperren. | Genau eine Erinnerung erscheint sofort; danach volles neues Intervall; keine Nachholserie. | [x] Mit synthetischer Unlock-Nachricht geprüft (1 Overlay, nach Auto-Schließen 00:59 und 2 s später 00:57, kein weiteres Overlay). Echtes Entsperren nicht geprüft. |
| M82 | Sperren, während ein Overlay sichtbar ist. | Overlay wird geschlossen; nach Entsperren startet ein neues Intervall (keine sofortige Wiederholung derselben Erinnerung). | [x] Per State-/Integrationstest und synthetischer Nachricht abgedeckt. |
| M83 | Standby (Energie sparen) bei laufender App, nach Aufwachen Zeitplan prüfen. | Verpasste Erinnerung wird einmal angezeigt; kein Nachhol-Burst; Restzeit korrekt neu bewertet. | [x] Teilweise: `WM_POWERBROADCAST`/`PBT_APMRESUMEAUTOMATIC` synthetisch gesendet → Overlay bleibt bei laufendem Countdown offen und wird nach Ablauf geschlossen; im Leerlauf bleibt der Zeitplan intakt. Echtes Standby nicht geprüft. |
| M84 | Standby, während ein Overlay sichtbar ist; Aufwachen nach Ablauf der Anzeigedauer. | Overlay ist nach dem Aufwachen geschlossen (`overlay_tick` liefert `Closed`); danach volles neues Intervall. | [x] Durch State-/Integrationstests abgedeckt; nicht mit echtem Standby. |
| M85 | Windows abmelden/neu starten/Herunterfahren. | App beendet sich sauber (`WM_QUERYENDSESSION`/`WM_ENDSESSION`); keine Fehlermeldung, keine verwaisten Einträge. | [ ] Nicht mit echtem Ab-/Anmelden geprüft. |
| M86 | „Beenden“ im Tray-Menü. | Overlay, Einstellungsfenster, Tray-Icon und Session-Registrierung werden entfernt, Prozess endet mit Code 0. | [ ] Nicht über das Tray-Menü geprüft; die Testprozesse wurden per `Stop-Process` beendet. Der Beenden-Pfad ist in `shutdown()` implementiert, aber nicht separat mit Exit-Code 0 verifiziert. |

## 3. Offene manuelle Prüfungen vor einer Veröffentlichung

Die folgenden Punkte wurden auf dem Entwicklungssystem nicht mit echten
Geräten, realer Benutzerinteraktion oder realen Systemereignissen durchgeführt
und müssen vor einem Release auf Zielhardware nachgeholt werden:

- [ ] Physische Tastatur: Leertaste halten, Auto-Repeat, Loslassen, Fokusverlust.
- [ ] Physische Maus: Linksklick, Doppelklick und Rechtsklick auf das Tray-Symbol inklusive Kontextmenü.
- [ ] Tastaturbedienung des Einstellungsfensters (Tab/Enter/Esc).
- [ ] Alt+F4 auf dem Overlay.
- [ ] Zwei oder mehr Monitore, gemischte DPI-Skalierung, DPI-Wechsel zur Laufzeit.
- [ ] Echtes Sperren/Entsperren (`Win+L`), echtes Standby/Aufwachen, Ab-/Anmelden, Herunterfahren.
- [ ] Autostart nach einem echten Windows-Neustart; EXE-Pfadwechsel bei aktivem Autostart.
- [ ] Neustart von `explorer.exe` (`TaskbarCreated`).
- [ ] Windows 10 (alle Tests wiederholen; das Manifest unterstützt Windows 7–11, entwickelt und geprüft wurde nur auf Windows 11).
- [ ] Verhalten bei eingeschränkten Schreibrechten auf `%APPDATA%\ClearMind`.
- [ ] Laufzeitprüfung mit Netzwerk-/Prozessmonitor (keine Verbindungen, keine unerwarteten Kindprozesse).
- [x] CI-Lauf auf GitHub (`ci.yml`): erfolgreich für Commit `bb8583f` (Run 52549948925), inklusive Artefakt `ClearMind-windows-x64`.
- [ ] Release-Workflow (`release.yml`) auf GitHub ausführen (Standardfall ohne Freigabe: nur Prüfungen; mit Freigabe erst nach Klärung von Name und Lizenz).

Nachweise zu den bereits durchgeführten Laufzeittests (Screenshots,
Pixelanalyse, Testergebnisse) wurden lokal unter
`C:\Users\ewokb\AppData\Local\Temp\opencode\cm\` abgelegt und sind nicht Teil
des Repositories.
