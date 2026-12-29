# Anforderungen

Stand: 29.12.2026, Version 0.1.0

Dieses Dokument fasst die Anforderungen an ClearMind und deren Umsetzungs-
sowie Prüfstatus zusammen. „Umgesetzt“ bedeutet, dass der Code vorhanden ist;
„geprüft“ nennt, wie und auf welchem System tatsächlich geprüft wurde. Nicht
auf dem Testsystem prüfbare Punkte sind ausdrücklich als offen markiert.

## Randbedingungen

| ID | Anforderung | Status |
| --- | --- | --- |
| R1 | Reines Rust mit Win32-API (`windows-sys`); kein Electron, Tauri, WebView2, Qt, GTK, Slint, Python oder Node zur Laufzeit, kein Webserver. | Umgesetzt. Laufzeitabhängigkeiten: `serde`, `serde_json`, `windows-sys`. Python/Pillow nur zum einmaligen Rendern der Branding-Dateien, nicht zur Laufzeit. |
| R2 | Zielplattform Windows 10/11, x64, keine Administratorrechte. | Manifest `asInvoker`, Ziel x64. Geprüft auf Windows 11 Pro Build 26300; Windows 10 nicht getestet. |
| R3 | Projektname vorläufig, keine Markenrecherche, keine Projektlizenz festlegen. | Umgesetzt: keine `LICENSE`-Datei, `publish = false`, Hinweise in `LEGAL-NOTES.md`; Release-Workflow gesperrt. |
| R4 | Keine Tokens oder Geheimnisse im Repository, keine Force-Pushes. | Keine Geheimnisse im Projekt; `.gitignore` schützt Build-Artefakte. Force-Push ist nicht Teil des Vorgehens. |
| R5 | `Cargo.lock` wird eingecheckt. | Umgesetzt. |

## Funktionale Anforderungen

| ID | Anforderung | Umsetzung | Prüfstatus |
| --- | --- | --- | --- |
| F1 | Tray-Symbol mit deutschem Kontextmenü (Öffnen, Test, Pause/Fortsetzen, Einstellungen, Beenden). | `tray.rs`, `app.rs`; `Shell_NotifyIconW`, `TrackPopupMenu`; Icon auch nach `TaskbarCreated`. | Icon-Registrierung und Callback-Pfad implementiert; links-Callback per `PostMessageW` geprüft (öffnet Einstellungen). Echter Mausklick, sichtbares Menü, `TaskbarCreated` nicht manuell geprüft. |
| F2 | Nur eine Instanz; ein zweiter Start zeigt das Einstellungsfenster. | Mutex `Local\ClearMind.SingleInstance`, `FindWindowW` + `PostMessageW(SHOW_SETTINGS)`. | Laufzeit geprüft: zweiter Start beendete sich sofort, Einstellungsfenster der ersten Instanz wurde sichtbar. |
| F3 | Einstellungsfenster mit Intervall 5/15/30/45/60 oder individuell 1–240 min, Dauer 10–600 s, editierbarem Erinnerungstext (Umbruch, dynamische Größe), Autostart, Speichern, Test-Overlay, Pause/Fortsetzen, Zeit bis zur nächsten Erinnerung. | `settings/window.rs`, `settings/controls.rs`, `config.rs`, `state.rs`. | Formular, Speichern, Validierungsfehler, Test-Overlay, Pause/Fortsetzen, Status-Countdown und Autostart-Schalter zur Laufzeit per UI-Nachrichten geprüft; Layout per Screenshot geprüft. Tastaturbedienung (Tab/Enter/Esc) implementiert, nicht manuell durchgespielt. |
| F4 | Vollbild-Overlay pro Monitor: rahmenlos, topmost, Taskleiste überdeckt, keine Taskleistenschaltfläche, DPI-aware, gleicher Text auf allen Monitoren. | `monitors.rs`, `overlay/window.rs`; ein `WS_POPUP`-Fenster pro Monitor, `WS_EX_TOPMOST`, `WS_EX_TOOLWINDOW`, sekundär `WS_EX_NOACTIVATE`; `EnumDisplayMonitors`/`GetMonitorInfoW`, `PerMonitorV2`. | Ein Monitor geprüft: Overlay 0,0–1920×1080 bei 150 % Skalierung, überdeckt Taskleiste, topmost sichtbar per Screenshot. Multi-Monitor nicht auf Hardware geprüft; DPI-Wechsel zur Laufzeit nicht ausgelöst. |
| F5 | Primäres Overlay per `SetForegroundWindow` ohne Umgehung der Foreground-Regeln. | `create_overlay_windows`; keine AttachThreadInput-/Foreground-Hacks; `WM_MOUSEACTIVATE` erlaubt Fokussierung per Klick. | Implementiert. In Tests war `SetForegroundWindow` teils erfolgreich, teils von Windows abgelehnt; Overlay blieb sichtbar. Klick-Fokus nicht mit realer Maus geprüft. |
| F6 | Leertaste 10 s halten schließt das Overlay; nur im fokussierten Overlay; Wiederholungen ignorieren; Reset bei Loslassen/Fokusverlust; verlorenes KeyUp darf nicht blockieren. | `overlay/keyboard.rs` (`HoldTracker`), `overlay/window.rs` (`WM_KEYDOWN`/`WM_KEYUP`, `WM_KILLFOCUS`, Timer 3), `PostMessageW(OVERLAY_HOLD_COMPLETE)`. | Hold-Logik per Unit-Tests (Fokusverlust, Auto-Repeat, verlorenes KeyUp, 10-s-Grenze) und Integrationstest geprüft. Laufzeit per synthetischen `WM_KEYDOWN`/`WM_KEYUP`: Fortschritt sichtbar, frühes Loslassen setzt zurück, 10 s schließen. Physische Tastatur nicht geprüft. |
| F7 | Auto-Schließen nach Ablauf der Anzeigedauer; danach volles neues Intervall. | Timer 2, `AppCore::overlay_tick`, `ReminderScheduler::overlay_closed`. | Laufzeit mit 12 s, 15 s, 25 s und 33 s Dauer geprüft; danach Status „Nächste Erinnerung in 00:59“ bei 1-min-Intervall. Unit-/Integrationstests decken den Zyklus ab. |
| F8 | Overlay-Inhalt: Text, Hinweis „Leertaste 10 Sekunden gedrückt halten“, dezente Fortschrittsanzeige nur während des Haltens, Hinweis auf automatische Schließung, dezenter Countdown 1×/s. | `overlay/render.rs`, `overlay/window.rs`, `app.rs` (`broadcast_remaining`). | Screenshot bei 1920×1080/150 % geprüft: Farben, Textumbruch, Hinweise, Countdown. Fortschrittsbalken per Pixelanalyse: ohne Halten 0 px, während Halten sichtbar, nach Loslassen 0 px. |
| F9 | Overlay nicht über dem Sperrbildschirm; nach Entsperren fällige Erinnerung genau einmal; Standby/Fortsetzen neu bewerten; keine mehrfachen Nachhol-Erinnerungen. | `platform/session.rs`, `platform/power.rs`, `AppCore::on_session_lock/on_session_unlock`, `App::on_session_change/on_power_broadcast`, `sync_schedule`. | Unit-/Integrationstests für Sperren/Entsperren, Standby/Aufwachen und Mehrfachfälligkeit. Laufzeit mit synthetischen `WM_WTSSESSION_CHANGE` und `WM_POWERBROADCAST`: während Sperre kein Overlay; nach Entsperren genau eines; danach volles Intervall; Resume schließt sichtbares Overlay nicht. Echtes Sperren/Standby nicht ausgeführt. |
| F10 | Branding: selbst erstelltes Logo (abgerundetes Quadrat, hellblau, dunkelblauer offener Kreis, reduzierter Horizont mit Lichtpunkt) als SVG, PNG, ICO; Nutzung in App/Tray. | `assets/branding/clearmind.svg`, `render_branding.py`, PNG/ICO; `assets/clearmind.rc`; `load_app_icon`, Tray, Fensterklasse. | SVG visuell geprüft, ICO/PNG erzeugt; EXE enthält Versionsinfo 0.1.0 und extrahierbares Icon (32×32 geprüft); Tray-/Fenstericon im Betrieb nicht separat visuell geprüft. |
| F11 | Einstellungen unter `%APPDATA%\ClearMind\settings.json`, Schlüssel `IntervalMinutes`, `OverlayDurationSeconds`, `ReminderText`, `StartWithWindows`, `Paused`; Validierung; atomares Speichern; Wiederherstellung bei defekter JSON (`settings.corrupt.json`); keine unnötigen Schreibvorgänge; Abwärtskompatibilität. | `config.rs`, `app.rs` (`persist_if_changed`). | 10 Integrationstests (`tests/config_tests.rs`) plus Unit-Tests: fehlende Datei, Roundtrip, atomares Überschreiben, ungültige Eingaben, defekte JSON, falsche Typen, Klemmen, Textgrenzen, unbekannte Schlüssel, nicht lesbarer Pfad. Laufzeit: Datei geschrieben, kein Schreiben bei unverändertem Speichern, Fehlermeldungen im Formular. |
| F12 | Optionaler Autostart über `HKCU\...\Run`, nur auf ausdrücklichen Wunsch. | `startup.rs`, Checkbox im Einstellungsfenster, `startup::sync` beim Start. | Laufzeit geprüft: Aktivieren schreibt `"…\clearmind.exe"`, Deaktivieren entfernt den Wert; Einstellungsdatei entsprechend `true`/`false`. Anmeldung nach echtem Windows-Neustart nicht geprüft. |
| F13 | Pause/Fortsetzen aus Tray und Einstellungen; Pause wird persistiert; Fortsetzen startet volles Intervall. | `AppCore::pause/resume`, `App::set_paused`, `ReminderScheduler`; Tray-Menü und Button. | UI-Button geprüft (Status, Buttontext, `Paused` in Datei), Unit-/Integrationstests für volle Intervallzeit nach Fortsetzen. Tray-Menüaktion nicht mit realem Menü geprüft, nutzt dieselbe `set_paused`-Funktion. |
| F14 | Test-Overlay berührt den Erinnerungszeitplan nicht; fällige echte Erinnerung folgt danach einmal. | `AppCore::show_test_overlay`, `App::start_test_overlay`; `timer_wait` liefert `None`, solange ein Overlay aktiv ist. | Integrationstests decken den Ablauf ab. Laufzeit: Test-Overlay mit Formularwerten, währenddessen blockiert zweites Test-Overlay mit Meldung; danach normaler Zeitplan. |

## Nichtfunktionale Anforderungen

| ID | Anforderung | Umsetzung / Prüfstatus |
| --- | --- | --- |
| N1 | Ein zentraler Message-Loop; keine eigenen Threads, keine Hooks, kein Polling; `SetTimer` nur bei Bedarf; in `WM_TIMER` sofort `KillTimer` für die einmalige Erinnerung; keine Netzwerk-/Telemetriefunktionen. | Umgesetzt in `app.rs`, `overlay/window.rs`, `settings/window.rs`. Kein Code startet Threads; keine Socket-/HTTP-Aufrufe; Timer nur wie in `docs/ARCHITECTURE.md` beschrieben. |
| N2 | Geringer Ressourcenverbrauch; flüssiges, flackerfreies Overlay ohne Animationen. | Gemessen: ca. 11,3 MB Working Set im Leerlauf, 15,7 MB während des Overlays, 0,406 s CPU-Zeit über 77,4 s Gesamtlauf (Details in `PERFORMANCE.md`). Kein Langzeit-Dauertest. |
| N3 | Sicherheit/Privacy: keine Screenshots, keine Keylogger, keine Adminrechte, keine Telemetrie. | Architektonisch umgesetzt; siehe `PRIVACY.md`. Keine globalen Hooks, keine Capture-APIs, `asInvoker`. |
| N4 | Unsichere Win32-Aufrufe in wenigen Plattformmodulen kapseln; jeder nicht offensichtliche `unsafe`-Block mit Safety-Kommentar. | Win32-Aufrufe sind in den genannten Modulen konzentriert; `// SAFETY:`-Kommentare an den Blöcken vorhanden. |
| N5 | Tests: Unit-Tests plus Integrationstests in `tests/scheduler_tests.rs`, `tests/config_tests.rs`, `tests/state_tests.rs`. | 53 Unit-Tests + 27 Integrationstests = 80 Tests, alle bestanden am 29.12.2026. |
| N6 | Qualitätswerkzeuge: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`, `cargo build --release`, `cargo deny check`. | Lokal alle erfolgreich am 29.12.2026; `cargo deny check`: `advisories ok, bans ok, licenses ok, sources ok`. CI-Lauf auf GitHub für Commit `bb8583f` erfolgreich (Run 52549948925, inkl. Artefakt `ClearMind-windows-x64`); Release-Workflow noch nicht ausgeführt. |
| N7 | Dokumentation auf Deutsch: README, CHANGELOG, Architektur, Anforderungen, Performance, Privacy, Legal Notes, Testing, Release; CI-/Release-Workflows und PR-Vorlage. | Vorhanden. `PERFORMANCE.md` nennt echte Messwerte und ausdrücklich nicht gemessene Punkte. |
| N8 | Keine erfundenen Funktionen oder Messwerte; offene Punkte klar kennzeichnen. | In allen Dokumenten so gehandhabt; nicht geprüfte Pfade sind in `TESTING.md`, `PERFORMANCE.md`, `README.md` und hier aufgeführt. |
| N9 | Release-Workflow erzeugt kein automatisches Release-Paket, solange die Markenprüfung offen ist. | `release.yml` ist nur manuell startbar (`workflow_dispatch`) und der Package-Job ist an `create_release=true` **und** die Repository-Variable `BRAND_REVIEW_APPROVED=true` **und** eine vorhandene `LICENSE`-Datei gebunden. Standardfall: nur Prüfungen, kein Paket. |

## Abnahmekriterien

Der Entwicklungsstand 0.1.0 gilt als umgesetzt, wenn:

1. die genannten Qualitätswerkzeuge lokal fehlerfrei laufen,
2. die automatisierten Tests alle bestehen,
3. der manuelle Kernablauf (Start, Einstellungen, Test-Overlay, Halten der
   Leertaste, Auto-Schließen, Pause/Fortsetzen, Persistenz, Autostart-Registry)
   auf einem echten Windows-Desktop funktioniert,
4. verbleibende Hardware-/Plattformlücken (Multi-Monitor, echtes
   Sperren/Standby, Windows 10) dokumentiert und nicht als geprüft ausgegeben
   werden,
5. Marken- und Lizenzfragen vor einer Veröffentlichung geklärt werden.

Punkte 1–4 sind für den vorliegenden Stand erfüllt (mit den in `TESTING.md`
genannten Einschränkungen). Punkt 5 ist ausdrücklich offen und blockiert ein
Release-Paket.
