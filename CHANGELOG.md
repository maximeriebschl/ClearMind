# Changelog

Alle nennenswerten Änderungen an ClearMind werden in dieser Datei festgehalten.
Das Format orientiert sich an „Keep a Changelog“; die Versionierung folgt
SemVer, solange keine andere Regel festgelegt ist.

## [0.1.0] – 2026-12-29

Erster Entwicklungsstand. Kein öffentliches Release: Name und Lizenz sind noch
nicht abschließend geklärt (siehe [LEGAL-NOTES.md](LEGAL-NOTES.md)).

### Hinzugefügt

- Minimalistische Windows-GUI-Anwendung in reinem Rust mit Win32-API
  (`windows-sys`), ohne Electron/Tauri/WebView2, ohne Webserver und ohne
  Laufzeitabhängigkeiten außer den eingebetteten Windows-Ressourcen.
- Einzelinstanzschutz über den Mutex `Local\ClearMind.SingleInstance`; ein
  zweiter Start holt das Einstellungsfenster der laufenden Instanz nach vorn.
- Tray-Symbol über `Shell_NotifyIconW` mit deutschem Kontextmenü
  (Öffnen, Erinnerung testen, Pausieren/Fortsetzen, Einstellungen, Beenden) und
  erneuter Registrierung nach `TaskbarCreated`.
- Natives Einstellungsfenster mit Intervall-Presets (5/15/30/45/60 Minuten) und
  individuellem Bereich 1–240 Minuten, Anzeigedauer 10–600 Sekunden,
  mehrzeiligem Erinnerungstext (maximal 500 Zeichen), Autostart-Schalter,
  Speichern, Test-Overlay, Pause/Fortsetzen und Statusanzeige mit Countdown.
- Plattformunabhängige Logik (`config`, `scheduler`, `state`,
  `overlay::keyboard`) mit Unit- und Integrationstests für vollständige
  Erinnerungszyklen, Pause/Fortsetzen, Test-Overlays, Sperren/Entsperren,
  Standby/Aufwachen und Einstellungsänderungen.
- Persistente Konfiguration unter `%APPDATA%\ClearMind\settings.json` mit
  PascalCase-Schlüsseln, `#[serde(default)]`, Validierung, atomarem Speichern
  (temporäre Datei + `rename`) und Wiederherstellung bei defekter JSON über
  `settings.corrupt.json`.
- Optionaler Autostart über
  `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`, ohne Dienst und ohne
  Administratorrechte; bei einem Speicherfehler wird ein bereits geänderter
  Registry-Eintrag zurückgerollt.
- Vollbild-Overlay je Monitor über `EnumDisplayMonitors`/`GetMonitorInfoW`:
  rahmenlos, topmost, Taskleiste überdeckend, ohne Taskleistenschaltfläche,
  Per-Monitor-V2-DPI-fähig, primäres Overlay mit `SetForegroundWindow`
  (ohne Umgehung der Foreground-Regeln), sekundäre Overlays mit
  `WS_EX_NOACTIVATE`.
- Overlay-Gestaltung mit den Farben `#EAF6FF`, `#65B7F0`, `#17324D` und
  „Segoe UI“: zentrierter, umgebrochener Text mit dynamischer Schriftgröße,
  Hinweis „Leertaste 10 Sekunden gedrückt halten“, nur während des Haltens
  sichtbare Fortschrittsanzeige, Hinweis „Schließt sich automatisch“ und
  Countdown mit Aktualisierung einmal pro Sekunde.
- Schließen per zehnsekündigem Halten der Leertaste im fokussierten primären
  Overlay: Auto-Repeat wird ignoriert, frühes Loslassen und Fokusverlust setzen
  zurück, ein 50-ms-Fortschrittstimer stellt das Schließen auch bei verlorenem
  `WM_KEYUP` sicher; `WM_CLOSE`/`Alt+F4` werden ignoriert.
- Automatische Schließung nach Ablauf der Anzeigedauer; danach startet ein
  volles neues Intervall.
- Sitzungs- und Energiebehandlung: `WM_WTSSESSION_CHANGE` (Sperren/Entsperren)
  und `WM_POWERBROADCAST` (Standby/Aufwachen) ohne Timer im gesperrten Zustand,
  ohne Overlay über dem Sperrbildschirm und mit genau einer fälligen Erinnerung
  nach dem Entsperren/Aufwachen.
- Ein zentraler Message-Loop ohne eigene Threads, Hooks oder Polling; Timer nur
  bei Bedarf (`SetTimer` für Erinnerung, Overlay-Countdown, Hold-Fortschritt
  und Einstellungs-Refresh), Erinnerungstimer wird in `WM_TIMER` sofort
  beendet.
- Eigenes Branding: SVG-Master plus gerenderte PNG-/ICO-Dateien (16–256 px),
  eingebettet als Anwendungssymbol, Fenstericon und Versionsinformation;
  Manifest mit Common Controls v6, `asInvoker` und Per-Monitor-V2-DPI.
- Dokumentation: README, Architektur, Anforderungen, Performance-Messwerte,
  Datenschutz, rechtliche Hinweise, Testplan, Release-Leitfaden, Changelog,
  CI-/Release-Workflows und PR-Vorlage.
- `deny.toml` und `cargo-deny`-Prüfung für Lizenzen, Sicherheitsmeldungen,
  Quellen und Bans.
- CI-Pipeline auf `windows-latest`: Formatierung, Clippy, Tests,
  Release-Build und `cargo-deny` bei jedem Push auf einen Branch und bei Pull
  Requests gegen `main`; nach erfolgreichem Push wird die gebaute
  `clearmind.exe` als Artefakt `ClearMind-windows-x64` bereitgestellt.

### Sicherheit und Datenschutz

- Keine Netzwerkverbindungen, keine Telemetrie, keine Screenshots und keine
  globalen Tastatur-Hooks; Tastatureingaben werden ausschließlich im
  fokussierten Overlay über `WM_KEYDOWN`/`WM_KEYUP` der Leertaste ausgewertet.
- Keine Speicherung von Tastendrücken, Erinnerungshistorien oder Statistiken.
- Ausführung mit `asInvoker`, keine Administratorrechte, keine Dienste.

### Bekannte Einschränkungen

- Multi-Monitor-Betrieb und gemischte DPI-Skalierungen sind implementiert, aber
  auf dem Testsystem (ein Monitor, 1920 × 1080 bei 150 %) nicht mit echter
  Hardware geprüft.
- Sperrbildschirm und Standby wurden über die Win32-Nachrichten und
  Integrationstests, nicht durch reales Sperren oder Standby des Testsystems
  geprüft.
- Windows 10 und ältere Windows-Versionen sind nicht separat getestet.
- Kein Installer, keine Code-Signatur, keine automatische Aktualisierung.
- Name und Projektlizenz sind vorläufig; es gibt noch kein Release-Paket.
