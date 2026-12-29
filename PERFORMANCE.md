# Performance

Stand: 29.12.2026, Version 0.1.0

Dieses Dokument enthält ausschließlich tatsächlich gemessene Werte. Was nicht
gemessen wurde, steht ausdrücklich unter „Noch nicht gemessen“.

## Messobjekt

- **Binary:** `target\release\clearmind.exe`, 264.704 Bytes, SHA-256
  `61A6D279657DC6F04A6E27CA1DF99EC186639B6ADDF899D8762AB9F386C93876`.
- **Profil:** `opt-level = "s"`, `lto = true`, `codegen-units = 1`,
  `panic = "abort"`, `strip = true` (siehe `Cargo.toml`).
- **System:** Windows 11 Pro, Build 26300, x64, 8 logische Prozessoren, ein
  Monitor mit 1920 × 1080 Pixeln bei 150 % Skalierung (144 DPI).

## Messmethode

- Start über `Start-Process` mit einem isolierten Test-`APPDATA`; die echte
  Konfiguration des Benutzers wurde nicht berührt.
- Werte über `Get-Process` (PowerShell 5): `WorkingSet64` (Working Set),
  `PrivateMemorySize64` (Private Bytes), `HandleCount`, `Threads.Count` und
  `TotalProcessorTime`; Zeit über `System.Diagnostics.Stopwatch`.
- „% eines Kerns“ = CPU-Zeitdifferenz ÷ Wanduhr-Zeitdifferenz; „% gesamt“ =
  zusätzlich geteilt durch die 8 logischen Prozessoren.
- Die CPU-Zeit von Windows wird in Schritten von 1/64 s (15,625 ms) fortgeschrieben.
  Eine Differenz von `0,0000 s` bedeutet daher „unterhalb der Auflösungsgrenze“,
  nicht mathematisch null. Für kurze Abschnitte ist zusätzlich zur
  Absolutzeit die obere Schranke angegeben.
- Speicherwerte stammen aus einzelnen Stichproben (kein Langzeit-Mittel).
- Jede Messreihe lief in einem frisch gestarteten Prozess. Der Testprozess
  wurde danach beendet.

## Testeinstellungen

- **Messreihe B (Hauptreihe):** Intervall 5 Minuten (während der Messung
  greift kein automatischer Erinnerungstimer), Anzeigedauer 20 Sekunden,
  Standardtext. Test-Overlay über „Test-Overlay“ im Einstellungsfenster
  gestartet; das Einstellungsfenster wurde vor der Messung wieder geschlossen
  und war während der Overlay- und Hold-Messung nicht geöffnet.
- **Messreihe A (Vergleich, realer Erinnerungszyklus):** Intervall 1 Minute,
  Anzeigedauer 15 Sekunden, Einstellungsfenster geschlossen, Erinnerung durch
  den regulären Timer; die Messung endete 1,5 s nach dem automatischen
  Schließen.

## Ergebnisse Messreihe B (empfohlene Referenzwerte)

| Phase | Dauer | Working Set | Private Bytes | Handles | Threads | CPU-Zeit | Anteil |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Start (nach 1,8 s ab Startaufruf) | – | 11,28 MB | 1,73 MB | 149 | 4 | 0,0625 s kumuliert | – |
| Leerlauf, kein Fenster/Overlay | 30,02 s | 11,24 MB | 1,66 MB | 149 | 2 | Δ 0,0000 s (unter 15,6 ms) | < 0,052 % eines Kerns, < 0,007 % gesamt |
| Overlay sichtbar (Test-Overlay, 20 s) | 19,42 s gesamt | 16,77 MB | 2,38 MB | 197 | 2 | Δ 0,0312 s | 0,161 % eines Kerns, 0,020 % gesamt |
| Leertaste gehalten (Fortschrittsbalken, 50-ms-Timer) | 5,03 s | 16,79 MB | 2,38 MB | 197 | 2 | Δ 0,3125 s | 6,208 % eines Kerns, 0,776 % gesamt |

Beobachtungen:

- Im Leerlauf war über 30 s keine CPU-Zeit messbar; der Prozess wartet in
  `GetMessageW`, ohne Polling und ohne laufenden Timer.
- Während des 20-sekündigen Test-Overlays werden Sekunden-Countdown und
  Auto-Schließen über einen 1000-ms-Timer gesteuert. Das Overlay-Fenster maß
  exakt `0,0–1920×1080` (voller Monitor inklusive Taskleistenbereich). Der
  Speicherbedarf stieg um etwa 5,5 MB Working Set bzw. 0,7 MB Private Bytes,
  die Handle-Anzahl um 48 (Fenster, GDI-Objekte, Fonts, Pinsel).
- Das Halten der Leertaste ist mit Abstand die rechenintensivste Phase: Der
  50-ms-Timer zeichnet etwa 20-mal pro Sekunde einen kleinen Fortschritts-
  ausschnitt neu. Das ist nur für höchstens zehn Sekunden der Fall und lag in
  dieser Einzelmessung bei 6,2 % eines Kerns (0,78 % der Gesamt-CPU). Die
  absolute CPU-Zeit betrug 0,31 s für 5 s Halten. Nach dem frühen Loslassen
  blieb das Overlay geöffnet (erwartetes Verhalten).
- Nach dem automatischen Schließen des Overlays fiel der Speicher in
  Messreihe A nicht sofort auf den Startwert zurück (siehe unten); ein
  Langzeit-Leak-Test wurde nicht durchgeführt.

## Ergebnisse Messreihe A (realer Erinnerungszyklus, Vergleich)

Intervall 1 Minute, Anzeigedauer 15 Sekunden, Start bei `t = 0`:

| Zeitpunkt / Phase | Wert |
| --- | --- |
| Start nach 2,57 s | Working Set 11,28 MB, Private 1,74 MB, 149 Handles, 4 Threads, 0,0938 s CPU kumuliert |
| Leerlauf über 12,04 s | Δ CPU 0,0000 s; Working Set unverändert 11,28 MB |
| Overlay erkannt bei `t = 60,9 s` (Abfrage alle 200 ms, 60,9 s ab `Start-Process` inklusive Startzeit; zweiter Lauf: 60,25 s) | 1 Overlay-Fenster, Rect `0,0,1920,1080`, Working Set 15,68 MB, Private 2,30 MB, 194 Handles, 2 Threads |
| Erste 6,02 s des Overlays | Δ CPU 0,0626 s → 1,04 % eines Kerns, 0,13 % gesamt; Working Set 15,69 MB |
| Overlay automatisch geschlossen bei `t = 75,87 s`; 1,5 s danach | Working Set 15,69 MB, Private 2,30 MB, 194 Handles, 2 Threads, CPU kumuliert 0,4062 s |
| Gesamt bis `t = 77,38 s` | 0,4062 s CPU → durchschnittlich 0,525 % eines Kerns (0,066 % gesamt) |

Abweichung zur Hauptreihe: In Messreihe A war die CPU-Zeit während des
Overlays höher als in Messreihe B. Beide Reihen sind Einzelmessungen mit
grober 15,625-ms-Auflösung; die Ursache der Abweichung (z. B. Fokusierung des
realen Overlays, Treiber- oder Systemaktivität) wurde nicht untersucht. Eine
frühere Messung mit 12 s Leerlauf direkt nach dem Start ergab für das Overlay
Δ 0,0000 s in 6 s und insgesamt 0,0781 s CPU über 76,9 s (0,102 % eines Kerns).
Die Werte schwanken also von Lauf zu Lauf; belastbar sind Größenordnungen:
**rund 11–17 MB Speicher, im Leerlauf praktisch keine CPU-Last, während des
Overlays deutlich unter 1 % eines Kerns im Mittel, beim Halten der Leertaste
kurzzeitig einige Prozent eines Kerns.**

## Threads, Timer und Nachrichten

- Der Quellcode startet keine eigenen Threads. Die in der Anzeige sichtbaren
  2–4 Threads gehören zu vom Windows-Loader bzw. der Shell verwalteten
  Prozessstrukturen und wurden nicht weiter aufgeschlüsselt.
- Timer werden nur bei Bedarf gesetzt: Erinnerung (einmalig, in `WM_TIMER`
  sofort beendet), Overlay-Countdown (1000 ms, nur während eines Overlays),
  Hold-Fortschritt (50 ms, nur während die Leertaste gehalten wird) und
  Statuszeile (1000 ms, nur solange das Einstellungsfenster offen ist).
- Es gibt keine Schleifen mit Wartebedingung oder Schlafphasen im
  Anwendungscode; der Prozess wartet blockierend auf Fensternachrichten.

## Noch nicht gemessen

- Langzeitverhalten über Stunden (Speicherwachstum, Handle- oder
  GDI-Leck-Verdacht, Fragmentation).
- Verhalten mit mehreren Monitoren (Speicher, CPU, Zeit für das Erzeugen und
  Zerstören mehrerer Overlay-Fenster).
- DPI-Wechsel zur Laufzeit (`WM_DPICHANGED`).
- Kaltstartzeit bis zum sichtbaren Tray-Symbol (gemessen wurde nur der
  Prozessstart bis zum ersten Stichprobenwert nach 1,8 s, nicht die Zeit bis
  zur Tray-Registrierung).
- Reale Sperrbildschirm-/Standby-Übergänge und Windows 10.
- CPU-/GPU-Last der tatsächlichen Bildschirmausgabe (gemessen wurde
  Prozess-CPU-Zeit, nicht die Auslastung von Desktop Window Manager oder GPU).
- Vergleich mit anderen Erinnerungswerkzeugen; es handelt sich um
  Einzelmessungen auf einem Rechner, nicht um eine Benchmark-Reihe mit
  Wiederholungen und Konfidenzintervallen.
