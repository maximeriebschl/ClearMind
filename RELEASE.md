# Release-Leitfaden

Stand: 29.12.2026, Version 0.1.0

## Status: kein Release-Paket

Für ClearMind gibt es derzeit **kein Release-Paket und keinen Git-Tag**. Das ist
beabsichtigt:

1. „ClearMind“ ist ein vorläufiger Projektname; eine Markenrecherche steht aus.
2. Es ist keine Projektlizenz festgelegt.
3. Es gibt noch keinen `THIRD_PARTY_NOTICES`-Text mit den Lizenzhinweisen der
   Drittanbieter-Crates.

Details stehen in [LEGAL-NOTES.md](LEGAL-NOTES.md). Der Release-Workflow
(`.github/workflows/release.yml`) ist deshalb so gebaut, dass er im
Standardfall nur die Prüfungen ausführt und **kein** Paket erzeugt.

## Voraussetzungen für ein echtes Release

Alle Punkte müssen vor der ersten Veröffentlichung erledigt sein:

- [ ] Markenrecherche für „ClearMind“ abgeschlossen und Name bestätigt oder
      geändert; danach ggf. Fenstertitel, Ressourcen, Tray-Tooltip, README und
      Branding-Dateien anpassen.
- [ ] Projektlizenz festgelegt; `LICENSE` anlegen, `license` in `Cargo.toml`
      eintragen, Hinweis in `README.md` und `LEGAL-NOTES.md` aktualisieren und
      `private = { ignore = true }` in `deny.toml` prüfen.
- [ ] `THIRD_PARTY_NOTICES.md` mit vollständigen Lizenztexten und
      Urheberrechts-/Attributionshinweisen der in `Cargo.lock` enthaltenen
      Drittanbieter-Crates erstellen (insbesondere `serde`, `serde_json`,
      `windows-sys`, `embed-resource` und deren transitive Abhängigkeiten).
- [ ] Offene manuelle Tests aus [TESTING.md](TESTING.md) auf Zielhardware
      durchführen (insbesondere Multi-Monitor/DPI, physische Tastatur/Maus,
      echtes Sperren/Standby, Windows 10, Autostart nach Neustart).
- [ ] Entscheidung über Code-Signierung und Verteilungskanal treffen.
- [ ] Repository-Variable `BRAND_REVIEW_APPROVED=true` setzen – erst nach
      Abschluss der Punkte oben.

## Versionierung

- Versionierung nach SemVer in `Cargo.toml` (`[package] version`).
- Dieselbe Version muss in `assets/clearmind.rc` (`VS_VERSION_INFO`,
  vierteilig z. B. `0.1.0.0`) und in `CHANGELOG.md` stehen.
- Vor einem Release: neuen Changelog-Abschnitt mit Datum anlegen und alle
  Änderungen seit dem letzten Stand aufführen.
- Die Version wird bisher nirgends automatisch erhöht; sie wird manuell im
  selben Commit in `Cargo.toml`, `Cargo.lock`, `assets/clearmind.rc`,
  `CHANGELOG.md` und bei Bedarf in den Dokumenten gepflegt.

## Lokaler Release-Build

Voraussetzungen: Windows 10/11 x64, Rust stable (geprüft mit 1.101.0), MSVC-
Toolchain und Windows SDK (für `embed-resource` / `rc.exe`).

```powershell
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
cargo build --release --locked
cargo deny check
```

Ergebnisse vom 29.12.2026: alle Schritte erfolgreich, 80 Tests bestanden,
`cargo deny check`: `advisories ok, bans ok, licenses ok, sources ok`.

### Artefakt

- `target\release\clearmind.exe` (264.704 Bytes beim Stand 0.1.0)
- SHA-256 beim Stand 0.1.0:
  `61A6D279657DC6F04A6E27CA1DF99EC186639B6ADDF899D8762AB9F386C93876`
- Eingebettet: Icon (ID 1), Manifest (Common Controls v6, `asInvoker`,
  Per-Monitor-V2-DPI) und `VS_VERSION_INFO` 0.1.0.0.
- Es gibt keinen Installer, keine portable ZIP im Repository und keine
  Code-Signatur. Ein Paket müsste bei Bedarf außerhalb des Workflows manuell
  geschnürt und geprüft werden.

### Prüfung des Artefakts

```powershell
$f = ".\target\release\clearmind.exe"
(Get-Item $f).VersionInfo | Format-List FileDescription, ProductName, FileVersion, ProductVersion, CompanyName
(Get-FileHash $f -Algorithm SHA256).Hash
```

Zusätzlich auf einem echten Desktop:

- Start ohne Konsole, Tray-Symbol sichtbar, keine Taskleistenschaltfläche.
- Einstellungen öffnen, Test-Overlay auf allen Monitoren, Schließen per
  Leertaste und per Ablauf.
- Konfigurationsdatei landete in `%APPDATA%\ClearMind\settings.json`;
  Autostart-Eintrag nur bei aktivierter Checkbox.
- Nach dem Test: Autostart deaktivieren, Test-Konfiguration entfernen.

## CI- und Release-Workflows

### `.github/workflows/ci.yml`

Läuft auf `windows-latest` bei jedem Push auf einen Branch (`**`) sowie bei
Pull Requests gegen `main`:

1. `cargo fmt --check`
2. `cargo clippy --all-targets --locked -- -D warnings`
3. `cargo test --locked`
4. `cargo build --release --locked`
5. `cargo-deny` 0.22.3: Installation aus dem offiziellen GitHub-Release
   (Windows-Binary, SHA-256 gegen die mitgelieferte Prüfsummendatei
   verifiziert), danach `cargo deny --locked check`. Keine
   Container-Action, damit der Schritt auf `windows-latest` läuft.
6. Bei Push-Events: Hochladen von `target/release/clearmind.exe` als
   Workflow-Artefakt `ClearMind-windows-x64` (`actions/upload-artifact@v4`,
   30 Tage Aufbewahrung). Bei Pull Requests wird kein Artefakt erzeugt.

Das Artefakt ist ein internes Build-Ergebnis für den jeweiligen Workflow-Lauf
und kein GitHub-Release; es enthält nur `clearmind.exe` und unterliegt damit
nicht dem Paket-Gate des Release-Workflows (kein `LICENSE`/`THIRD_PARTY_NOTICES`
im ZIP). Für eine Weitergabe an Dritte gelten die Voraussetzungen oben
(Lizenz, Markenprüfung, `THIRD_PARTY_NOTICES.md`).

Der CI-Lauf auf GitHub für Commit `bb8583f` war am 29.12.2026 erfolgreich
(Run 52549948925, alle Schritte grün) und stellte das Artefakt
`ClearMind-windows-x64` bereit. Der vorherige Lauf für `64ef9f5` war im
`cargo-deny`-Schritt gescheitert, weil die ursprünglich verwendete
Container-Action nicht auf `windows-latest` läuft; seit `bb8583f` wird
`cargo-deny` als Windows-Binary aus dem offiziellen Release installiert.

### `.github/workflows/release.yml`

Nur manuell startbar (`workflow_dispatch`) mit Eingabe `create_release`
(`"false"` als Standard, `"true"` als ausdrückliche Freigabe).

- **Job `checks`:** führt immer dieselben Prüfungen wie die CI aus. Ohne
  Freigabe ist das der einzige Job, der läuft; es entsteht kein Paket.
- **Job `package`:** läuft nur, wenn **alle** Bedingungen erfüllt sind:
  1. `inputs.create_release == 'true'`,
  2. Repository-Variable `BRAND_REVIEW_APPROVED == 'true'`,
  3. `LICENSE` und `THIRD_PARTY_NOTICES.md` sind im Repository vorhanden
     (zweite Prüfung im Job; fehlt eine Datei, bricht der Job ab).

  Der Job baut die Release-EXE, schnürt
  `ClearMind-<version>-windows-x64.zip` mit EXE und den Dokumenten
  (`README.md`, `CHANGELOG.md`, `PRIVACY.md`, `LEGAL-NOTES.md`, `LICENSE`,
  `THIRD_PARTY_NOTICES.md`) und legt mit dem `GITHUB_TOKEN` ein
  Vorab-Release (`--prerelease`) mit Tag `v<version>` an. Existiert der Tag
  bereits, bricht der Job ab.

Die Freigabe erfolgt in den GitHub-Repository-Einstellungen unter *Variables*
(`BRAND_REVIEW_APPROVED=true`). Sie darf erst gesetzt werden, wenn die
Voraussetzungen oben erfüllt sind. Der Release-Workflow wurde bislang nicht
auf GitHub ausgeführt (weder im Standardfall noch mit Freigabe).

## Ablauf eines späteren Releases

1. Offene Punkte aus „Voraussetzungen“ abarbeiten.
2. Version und Changelog aktualisieren, lokale Prüfläufe wie oben ausführen.
3. Änderungen über einen Pull Request oder direkt auf `main` committen und
   pushen (kein Force-Push).
4. Warten, bis `ci.yml` grün ist.
5. `release.yml` manuell mit `create_release=true` starten.
6. Ergebnis prüfen: Tag `v<version>`, Release-Eintrag, ZIP-Inhalt,
   SHA-256 der EXE, keine unerwarteten Dateien.
7. Bei Fehlern: Ursache beheben, Version/Tag nur nach Absprache ändern; keinen
   bestehenden Tag stillschweigend überschreiben.

## Rollback

Da Releases nur als Vorab-Release mit angehängtem ZIP erzeugt werden, genügt
im Fehlerfall:

1. Release auf GitHub als fehlerhaft kennzeichnen oder löschen, Tag löschen
   (nur wenn kein Force-Push auf `main` nötig ist).
2. Korrigierte Version mit neuer Versionsnummer veröffentlichen.
3. Bestehende Prüfsummen in Release-Notizen aktualisieren.

## Sicherheitsregeln für den Prozess

- Keine Tokens, Passwörter oder Zugangsdaten im Repository oder in Workflows.
- Kein Force-Push auf `main`.
- Keine automatische Veröffentlichung bei Push; Releases nur über den
  ausdrücklich freigegebenen manuellen Pfad.
- Keine erfundenen Prüf- oder Testergebnisse in Release-Notizen oder
  Dokumentation; nicht durchgeführte Tests werden als offen benannt.
