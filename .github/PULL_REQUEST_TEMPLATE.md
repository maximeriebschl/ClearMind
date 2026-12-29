## Zusammenfassung

Was ändert dieser Pull Request und warum?

## Art der Änderung

- [ ] Fehlerbehebung
- [ ] Neue Funktion
- [ ] Dokumentation
- [ ] Refactoring / Wartung
- [ ] Build, CI oder Release

## Prüfung

- [ ] `cargo fmt --check` ohne Befund
- [ ] `cargo clippy --all-targets --locked -- -D warnings` ohne Befund
- [ ] `cargo test --locked` besteht
- [ ] `cargo build --release --locked` erfolgreich
- [ ] `cargo deny check` meldet `advisories ok, bans ok, licenses ok, sources ok`

## Randbedingungen

- [ ] Keine neuen Laufzeitabhängigkeiten mit Netzwerk-, Screenshot- oder Eingabe-Hook-Funktionen
- [ ] Keine Telemetrie, keine globalen Hooks, keine Administratoranforderungen ergänzt
- [ ] Keine Geheimnisse, Tokens oder Zugangsdaten enthalten
- [ ] `unsafe`-Blöcke nur in den vorgesehenen Plattformmodulen und mit `// SAFETY:`-Begründung
- [ ] Keine eigene Projektlizenz und keine Markenansprüche eigenmächtig ergänzt (siehe `LEGAL-NOTES.md`)

## Dokumentation und Tests

- [ ] Passende Unit- und/oder Integrationstests ergänzt bzw. begründet, warum keine nötig sind
- [ ] Dokumentation aktualisiert (`README.md`, `CHANGELOG.md`, `TESTING.md`, `PERFORMANCE.md` usw.), falls betroffen
- [ ] Nicht geprüfte manuelle Punkte klar benannt (Multi-Monitor, echtes Sperren/Standby usw.)
- [ ] Leistungsangaben nur als echte Messwerte oder ausdrücklich als „noch nicht gemessen“

## Manuelle Prüfung

Welche manuellen Schritte wurden auf welchem Windows-Stand durchgeführt bzw. waren nicht möglich?
