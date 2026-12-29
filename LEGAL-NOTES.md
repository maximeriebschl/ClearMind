# Rechtliche Hinweise

Stand: 29.12.2026, Version 0.1.0

Dieses Dokument hält den rechtlichen Status des Projekts fest. Es ist keine
Rechtsberatung; vor einer öffentlichen Veröffentlichung sollte fachkundiger
Rat eingeholt werden.

## Vorläufiger Projektname

„ClearMind“ ist ein **vorläufiger Arbeitstitel**. Eine Markenrecherche – weder
für Deutschland/EU noch international – wurde nicht durchgeführt. Es ist
möglich, dass Rechte Dritter an dieser Bezeichnung bestehen. Bis zur Klärung
sollte der Name nicht als Marke beansprucht und kein Release-Paket unter diesem
Namen veröffentlicht werden.

## Keine Projektlizenz

Für das Projekt ClearMind ist derzeit **keine Lizenz festgelegt**. Es wurde
bewusst keine `LICENSE`-Datei angelegt und keine Lizenz in `Cargo.toml`
eingetragen. Insbesondere wurde nicht eigenmächtig die MIT-Lizenz oder eine
andere Lizenz gewählt.

Ohne ausdrückliche Lizenzgewährung behält der Rechteinhaber alle Rechte vor;
eine öffentliche Bereitstellung des Quellcodes allein stellt keine
Nutzungserlaubnis dar. `Cargo.toml` enthält daher `publish = false`, damit das
Paket nicht versehentlich bei crates.io veröffentlicht wird.

Vor einer Freigabe zu klären und festzulegen:

1. Ergebnis der Markenrecherche für den Namen „ClearMind“.
2. Wahl einer Projektlizenz (z. B. eine anerkannte Open-Source- oder
   proprietäre Lizenz) durch den Rechteinhaber.
3. Anlegen einer `LICENSE`-Datei, Eintrag in `Cargo.toml` und Ergänzung in
   README sowie im Release-Paket.
4. Prüfung, ob der gewählte Name und die Lizenz mit den Lizenzpflichten der
   verwendeten Drittanbieter-Komponenten vereinbar sind.

## Drittanbieter-Komponenten

### Direkte Abhängigkeiten

| Crate | Version | Verwendung | Lizenz laut `Cargo.lock` |
| --- | --- | --- | --- |
| `serde` (mit `derive`) | 1.0.230 | Serialisierung der Einstellungen | MIT OR Apache-2.0 |
| `serde_json` | 1.0.157 | JSON-Konfigurationsdatei | MIT OR Apache-2.0 |
| `windows-sys` | 0.101.0 | Win32-API-Bindings | MIT OR Apache-2.0 |
| `embed-resource` (nur Build) | 3.0.12 | Einbetten von Icon, Manifest und Versionsressourcen | MIT |

### Transitive Laufzeit-Abhängigkeiten (in der EXE enthalten)

| Crate | Version | Lizenz |
| --- | --- | --- |
| `serde_core` | 1.0.230 | MIT OR Apache-2.0 |
| `itoa` | 1.0.19 | MIT OR Apache-2.0 |
| `memchr` | 2.8.4 | Unlicense OR MIT |
| `zmij` | 1.0.23 | MIT |
| `windows-link` | 0.101.0 | MIT OR Apache-2.0 |

### Prozedurale Makro-Abhängigkeiten (nur zur Build-Zeit auf dem Host)

| Crate | Version | Lizenz |
| --- | --- | --- |
| `serde_derive` | 1.0.230 | MIT OR Apache-2.0 |
| `proc-macro2` | 1.0.113 | MIT OR Apache-2.0 |
| `quote` | 1.0.47 | MIT OR Apache-2.0 |
| `syn` | 3.0.12 | MIT OR Apache-2.0 |
| `unicode-ident` | 1.0.27 | (MIT OR Apache-2.0) AND Unicode-3.0 |

### Weitere Build-Abhängigkeiten (nicht in der EXE enthalten)

| Crate | Version | Lizenz |
| --- | --- | --- |
| `vswhom` | 0.1.0 | MIT |
| `vswhom-sys` | 0.1.3 | MIT |
| `cc` | 1.16.0 | MIT OR Apache-2.0 |
| `cfg-if` | 1.0.5 | MIT OR Apache-2.0 |
| `find-msvc-tools` | 0.1.18 | MIT OR Apache-2.0 |
| `shlex` | 2.0.1 | MIT OR Apache-2.0 |
| `libc` | 0.2.192 | MIT OR Apache-2.0 |
| `toml` | 1.2.3+spec-1.1.0 | MIT OR Apache-2.0 |
| `toml_datetime` | 1.1.3+spec-1.1.0 | MIT OR Apache-2.0 |
| `toml_parser` | 1.1.7+spec-1.1.0 | MIT OR Apache-2.0 |
| `toml_writer` | 1.2.0+spec-1.1.0 | MIT OR Apache-2.0 |
| `serde_spanned` | 1.1.3 | MIT OR Apache-2.0 |
| `winnow` | 1.0.5 | MIT |
| `indexmap` | 2.15.0 | Apache-2.0 OR MIT |
| `hashbrown` | 0.17.2 | MIT OR Apache-2.0 |
| `equivalent` | 1.0.3 | Apache-2.0 OR MIT |
| `winreg` | 0.56.0 | MIT |
| `rustc_version` | 0.4.1 | MIT OR Apache-2.0 |
| `semver` | 1.0.28 | MIT OR Apache-2.0 |
| `windows-sys` | 0.61.2 | MIT OR Apache-2.0 |
| `windows-link` | 0.2.1 | MIT OR Apache-2.0 |

Die vollständige, versionierte Liste steht in `Cargo.lock`. Die
Lizenzprüfung mit `cargo-deny` (`deny.toml`) erlaubt ausschließlich `MIT`,
`Apache-2.0`, `Unicode-3.0` und `Unlicense`; der letzte lokale Lauf am
29.12.2026 meldete `advisories ok, bans ok, licenses ok, sources ok`. Das
Projekt-Crate selbst ist über `private = { ignore = true }` von der
Lizenzprüfung ausgenommen, solange keine Projektlizenz festgelegt ist.

**Pflichten bei einer späteren Verteilung:** Die MIT- und Apache-2.0-Lizenzen
verlangen unter anderem die Beilage der Lizenztexte bzw. Urheberrechts- und
Attributionshinweise. Vor einem Release-Paket müssen die entsprechenden
Lizenztexte und ein `THIRD_PARTY_NOTICES`-Dokument beigefügt werden. Die
Apache-2.0-Lizenz enthält zudem Regelungen zu Patenten und zum Umgang mit
Änderungen. Die Lizenztexte sind in den jeweiligen Crate-Quellen unter
`%USERPROFILE%\.cargo\registry\src\...` bzw. auf crates.io einsehbar.

## Branding

Das Logo in `assets/branding/` (SVG-Master, PNG-/ICO-Renderings und
Render-Skript) wurde für dieses Projekt selbst erstellt. Es verwendet keine
Drittlogos. Die Schriftart „Segoe UI“ wird ausschließlich über die
Windows-API angesprochen; sie wird nicht mitgeliefert. „Windows“ und „Segoe“
sind Bezeichnungen der Microsoft Corporation; es besteht keine Verbindung zu
Microsoft.

## Gewährleistung und Haftung

ClearMind wird als Entwicklungsstand ohne Zusicherung von Eignung oder
Fehlerfreiheit bereitgestellt. Soweit gesetzlich zulässig, ist jede Haftung für
Schäden aus der Nutzung ausgeschlossen. Eine abschließende Regelung muss im
Rahmen der noch festzulegenden Projektlizenz erfolgen.

## Offene Punkte vor Veröffentlichung

- [ ] Markenrecherche für „ClearMind“ und Entscheidung über den endgültigen
      Namen.
- [ ] Wahl und Anlegen der Projektlizenz.
- [ ] `THIRD_PARTY_NOTICES` mit vollständigen Lizenztexten.
- [ ] Prüfung der Datenschutzhinweise und ggf. Erstellung einer
      Datenschutzerklärung für die Veröffentlichungsplattform.
- [ ] Entscheidung über Code-Signierung und Verteilungskanal.
- [ ] Freigabe des Release-Workflows (Repository-Variable
      `BRAND_REVIEW_APPROVED=true`) erst nach Abschluss der Punkte oben.
