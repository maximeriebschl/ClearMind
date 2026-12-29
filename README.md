# ClearMind

![ClearMind Logo](assets/branding/clearmind-128.png)

ClearMind ist ein minimalistischer Erinnerungsassistent für Windows: In einem
frei wählbaren Intervall erscheint ein ruhiges Vollbild-Overlay auf allen
Monitoren, das an eine kurze Pause erinnert. Das Overlay schließt sich nach
einer einstellbaren Dauer automatisch oder sofort, wenn die Leertaste zehn
Sekunden lang gedrückt gehalten wird.

> **Hinweis zu Name und Lizenz:** „ClearMind“ ist ein vorläufiger Projektname;
> eine Markenrecherche steht noch aus. Für dieses Projekt ist derzeit keine
> Lizenz festgelegt. Siehe [LEGAL-NOTES.md](LEGAL-NOTES.md).

## Funktionen

- **Läuft im Hintergrund:** nach dem Start ohne sichtbares Fenster, mit
  Infobereich-Symbol (Tray) und deutschem Kontextmenü.
- **Eine Instanz:** ein benannter Mutex (`Local\ClearMind.SingleInstance`)
  verhindert doppelte Instanzen; ein zweiter Start holt das Einstellungsfenster
  nach vorn.
- **Vollbild-Overlay pro Monitor:** ein rahmenloses, topmost Fenster je Monitor
  über die gesamte Monitorfläche inklusive Taskleistenbereich, mit
  DPI-Skalierung und ohne Taskleistenschaltfläche.
- **Gestaltung:** Farbwelt `#EAF6FF` / `#65B7F0` / `#17324D`, Schriftart
  „Segoe UI“, zentrierter Erinnerungstext mit automatischem Umbruch und
  dynamischer Schriftgröße, Hinweis „Leertaste 10 Sekunden gedrückt halten“,
  dezente Fortschrittsanzeige nur während des Haltens, Hinweis auf die
  automatische Schließung und Countdown (Aktualisierung einmal pro Sekunde).
- **Schließen:** automatisch nach Ablauf der Anzeigedauer oder durch
  zehnsekündiges Halten der Leertaste im fokussierten Overlay. Danach beginnt
  ein volles neues Intervall.
- **Einstellungen:** Intervall (Voreinstellungen 5/15/30/45/60 Minuten oder
  individuell 1–240 Minuten), Anzeigedauer (10–600 Sekunden), editierbarer
  Erinnerungstext (mehrzeilig, maximal 500 Zeichen), Autostart, Speichern,
  Test-Overlay, Pause/Fortsetzen sowie Anzeige der Zeit bis zur nächsten
  Erinnerung.
- **Konfiguration:** `%APPDATA%\ClearMind\settings.json`, atomar gespeichert
  und bei defekter Datei über `settings.corrupt.json` wiederhergestellt.
- **Sperrbildschirm und Energieereignisse:** keine Overlays über dem
  Sperrbildschirm; nach dem Entsperren oder Aufwachen wird eine fällige
  Erinnerung genau einmal angezeigt, ohne Nachhol-Lawine.
- **Zurückhaltend:** kein Netzwerkzugriff, keine Telemetrie, keine Screenshots,
  keine globalen Tastatur-Hooks, keine Administratorrechte.

## Systemvoraussetzungen

- Windows 10 oder Windows 11 (x64). Entwickelt und geprüft wurde auf Windows 11
  Pro (Build 26300); Windows 10 wurde nicht separat getestet.
- Für den Build: Rust (stable; geprüft mit 1.101.0, `rust-version = "1.80"` im
  Manifest), MSVC-Toolchain und Windows SDK (wegen der eingebetteten
  `.rc`-Ressourcen).

## Build und Start

```powershell
cargo build --release --locked
.\target\release\clearmind.exe
```

Oder direkt:

```powershell
cargo run --release --locked
```

`cargo run` startet die App ohne Konsolenfenster im Release-Profil; sie meldet
sich nur über das Tray-Symbol. Das Release-Binary ist mit etwa 258 KiB
(264.704 Bytes) sehr klein.

## Bedienung

### Tray-Symbol

- **Linksklick / Doppelklick:** Einstellungsfenster öffnen.
- **Rechtsklick:** Kontextmenü mit „ClearMind öffnen“, „Erinnerung jetzt
  testen“, „Erinnerungen pausieren“ bzw. „Erinnerungen fortsetzen“,
  „Einstellungen“ und „Beenden“.
- Nach einem Neustart von `explorer.exe` wird das Symbol über die Nachricht
  `TaskbarCreated` erneut registriert.

### Einstellungsfenster

- Intervall über eine Auswahlliste (5, 15, 30, 45, 60 Minuten) oder
  „Individuell“ mit ganzzahliger Eingabe von 1 bis 240 Minuten.
- Anzeigedauer in Sekunden von 10 bis 600.
- Mehrzeiliger Erinnerungstext mit automatischem Umbruch; die Schriftgröße im
  Overlay passt sich an die Textmenge an.
- „Automatisch mit Windows starten“ legt den Eintrag in
  `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` an bzw. entfernt ihn.
- „Speichern“ prüft die Eingaben, übernimmt sie und schreibt die Konfiguration
  nur, wenn sich Werte geändert haben.
- „Test-Overlay“ zeigt das Overlay mit den aktuellen Formularwerten, ohne den
  Erinnerungszeitplan zu verändern.
- „Erinnerungen pausieren“ / „Erinnerungen fortsetzen“ wirkt sofort und wird
  in der Konfiguration gespeichert.
- Die Statuszeile aktualisiert einmal pro Sekunde die Zeit bis zur nächsten
  Erinnerung bzw. zeigt Pause, Sperrbildschirm oder ein aktives Overlay an.

### Overlay

- Erscheint auf jedem erkannten Monitor über die gesamte Monitorfläche
  (einschließlich Taskleiste), auf dem Primärmonitor mit Tastaturfokus.
- **Schließen per Tastatur:** Die Leertaste im fokussierten Overlay zehn
  Sekunden lang gedrückt halten. Auto-Repeat wird ignoriert, ein Loslassen vor
  zehn Sekunden setzt den Fortschritt zurück, Fokusverlust bricht das Halten ab.
  Geht das `WM_KEYUP` verloren, schließt ein 50-ms-Timer das Overlay nach
  Ablauf der zehn Sekunden trotzdem.
- **Schließen per Maus/Fenster:** `Alt+F4` und `WM_CLOSE` werden ignoriert; ein
  Klick ins Overlay gibt ihm den Fokus, damit die Leertaste danach wirkt.
- **Automatisch:** Nach Ablauf der Anzeigedauer schließt sich das Overlay und
  ein volles neues Intervall beginnt.

> **Hinweis zur Vordergrundaktivierung:** Windows kann `SetForegroundWindow`
> ablehnen, wenn ein anderer Prozess gerade den Vordergrund besitzt. ClearMind
> umgeht die Foreground-Regeln nicht. Das Overlay bleibt in diesem Fall
> sichtbar und topmost; ein Klick hinein fokussiert es, erst danach greift die
> Leertaste.

## Konfiguration

Datei: `%APPDATA%\ClearMind\settings.json` (Fallback über `USERPROFILE`, falls
`APPDATA` nicht gesetzt ist).

| Schlüssel | Typ | Standard | Bereich / Hinweis |
| --- | --- | --- | --- |
| `IntervalMinutes` | Zahl | `30` | 1–240 Minuten |
| `OverlayDurationSeconds` | Zahl | `60` | 10–600 Sekunden |
| `ReminderText` | Zeichenkette | Standard-Pausentext | nicht leer, maximal 500 Zeichen, Zeilenumbrüche erlaubt |
| `StartWithWindows` | Wahrheitswert | `false` | Autostart über `HKCU\...\Run` |
| `Paused` | Wahrheitswert | `false` | Erinnerungen pausiert |

Eigenschaften:

- **Abwärtskompatibel:** fehlende Schlüssel werden über `#[serde(default)]`
  ergänzt, unbekannte Schlüssel ignoriert.
- **Validierung:** Beim Speichern werden ungültige Werte abgelehnt und als
  deutsche Fehlermeldung im Einstellungsfenster angezeigt. Beim Laden werden
  Zahlen in den gültigen Bereich geklemmt; ein leerer oder zu langer Text fällt
  auf den Standardtext zurück.
- **Atomar:** Schreiben in `settings.json.tmp`, `sync_all`, anschließend
  `rename` über die Zieldatei.
- **defekte Datei:** Die kaputte Datei wird nach `settings.corrupt.json`
  kopiert; anschließend wird eine gültige Standardkonfiguration geschrieben.
- **keine unnötigen Schreibvorgänge:** Gespeichert wird nur, wenn sich die
  effektiven Einstellungen vom zuletzt geladenen/geschriebenen Stand
  unterscheiden.

## Autostart

Der Autostart ist optional und nutzt ausschließlich den benutzerbezogenen
`Run`-Schlüssel:

`HKCU\Software\Microsoft\Windows\CurrentVersion\Run`, Wert `ClearMind` =
`"<vollständiger Pfad>\clearmind.exe"`.

Es werden weder Dienste noch geplante Aufgaben noch Administratorrechte
verwendet.

## Datenschutz und Rechtliches

- [PRIVACY.md](PRIVACY.md) – welche Daten lokal gespeichert werden und was
  ClearMind ausdrücklich nicht tut.
- [LEGAL-NOTES.md](LEGAL-NOTES.md) – vorläufiger Name, fehlende Projektlizenz,
  Markenrecherche und Lizenzpflichten Dritter.

## Projektstruktur

```text
assets/
  branding/              SVG-Master, gerenderte PNG/ICO, Render-Skript
  clearmind.rc           Icon-, Manifest- und Versionsressourcen
  clearmind.exe.manifest Per-Monitor-V2-DPI, Common Controls v6, asInvoker
build.rs                 bindet die Ressourcen in die EXE ein
src/
  main.rs                GUI-Einstieg
  lib.rs                 Modulbaum
  app.rs                 Controller-Fenster, Nachrichtenschleife, Timer, Ablaufsteuerung
  state.rs               AppCore: plattformunabhängiger Anwendungszustand
  scheduler.rs           Erinnerungszeitplan (rein logisch)
  config.rs              Einstellungen, Validierung, atomare Persistenz
  theme.rs               Farbpalette
  overlay/
    window.rs            Overlay-Fenster und Tastaturereignisse
    render.rs            GDI-Layout und Zeichnen
    keyboard.rs          Hold-to-Dismiss-Zustandsautomat
  settings/
    window.rs            Win32-Einstellungsfenster
    controls.rs          Steuerelement-IDs und Owner-Draw-Schaltflächen
  platform/
    win32.rs             gemeinsame Win32-Helfer (Strings, Timer, Fonds)
    session.rs           WTS-Sitzungsbenachrichtigungen
    power.rs             Energieereignisse
  monitors.rs            Monitor- und DPI-Erkennung
  tray.rs                Tray-Symbol und Kontextmenü
  startup.rs             Autostart über die Registry
  single_instance.rs     Einzelinstanz-Mutex
tests/
  config_tests.rs        Integrationstests der Persistenz
  scheduler_tests.rs     Integrationstests des Zeitplans
  state_tests.rs         Integrationstests der Anwendungsabläufe
docs/ARCHITECTURE.md     Architektur und Technik
```

Weitere Dokumente: [Anforderungen](REQUIREMENTS.md),
[Architektur](docs/ARCHITECTURE.md), [Performance](PERFORMANCE.md),
[Testplan](TESTING.md), [Release](RELEASE.md), [Changelog](CHANGELOG.md).

## Tests und Qualitätssicherung

```powershell
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
cargo build --release --locked
cargo deny check
```

Stand der lokalen Prüfung (29.12.2026, Windows 11 Pro Build 26300, Rust
1.101.0): Formatierung und Clippy ohne Befund, 80 Tests bestanden (53 Unit-Tests
plus 27 Integrationstests), Release-Build erfolgreich, `cargo deny check`
meldet `advisories ok, bans ok, licenses ok, sources ok`.

Die CI-Pipeline (`.github/workflows/ci.yml`) läuft auf `windows-latest` bei
jedem Push auf einen Branch sowie bei Pull Requests gegen `main`. Sie führt
Formatierung, Clippy, Tests, Release-Build und `cargo-deny` aus. Nach einem
erfolgreichen Push baut sie die Windows-App und legt `clearmind.exe` als
Workflow-Artefakt `ClearMind-windows-x64` ab (in der Actions-Ansicht unter
„Artifacts“ als ZIP herunterladbar, 30 Tage Aufbewahrung). Bei Pull Requests
wird nur geprüft, kein Artefakt hochgeladen. Der CI-Lauf auf GitHub für Commit
`bb8583f` war erfolgreich (Run 52549948925 am 29.12.2026) und stellte das
Artefakt `ClearMind-windows-x64` bereit; der Release-Workflow wurde noch nicht
ausgeführt.

## Performance

Gemessen mit dem Release-Binary auf dem Testsystem (ein Monitor, 1920 × 1080 bei
150 % Skalierung): etwa 11,3 MB Working Set im Leerlauf und 15,7 MB während des
Overlays. Details, Messmethode und offene Messungen stehen in
[PERFORMANCE.md](PERFORMANCE.md).

## Bekannte Grenzen

- Auf dem Testsystem stand nur ein Monitor zur Verfügung. Die
  Multi-Monitor-Implementierung ist vorhanden, aber nicht mit echter
  Multi-Monitor-Hardware geprüft.
- Sperrbildschirm- und Energieereignisse wurden über echte Win32-Nachrichten an
  das Controller-Fenster sowie durch Integrationstests geprüft, nicht durch
  tatsächliches Sperren bzw. Versetzen des Testrechners in den Standby.
- Es gibt derzeit keinen Installer und kein signiertes Binary.
- Markenrecherche und Projektlizenz stehen noch aus; deshalb ist der
  Release-Workflow so gesperrt, dass ohne ausdrückliche Freigabe kein
  Release-Paket entsteht.
