# Datenschutz und Privatsphäre

Stand: 29.12.2026, Version 0.1.0

ClearMind ist als lokale Windows-Anwendung konzipiert, die keine Daten an den
Entwickler oder an Dritte übermittelt. Dieses Dokument beschreibt transparent,
welche Daten auf dem eigenen Rechner gespeichert werden und welche Techniken
bewusst nicht eingesetzt werden. Es ist keine Rechtsberatung und ersetzt keine
Datenschutzerklärung für eine spätere Veröffentlichung.

## Kurzfassung

- Keine Netzwerkverbindungen, keine Telemetrie, keine Absturzberichte, keine
  Update-Prüfung.
- Keine Screenshots, keine Bildschirmaufzeichnung, keine globalen
  Tastatur-Hooks, kein Keylogger.
- Keine Speicherung von Tastendrücken, Erinnerungshistorien, Statistiken oder
  Zeitstempeln vergangener Erinnerungen.
- Keine Administratorrechte, keine Dienste, keine geplanten Aufgaben.

## Lokal gespeicherte Daten

### Konfigurationsdatei

Pfad: `%APPDATA%\ClearMind\settings.json`

Gespeichert werden ausschließlich die vom Benutzer eingestellten Werte:

| Schlüssel | Inhalt |
| --- | --- |
| `IntervalMinutes` | Erinnerungsintervall in Minuten |
| `OverlayDurationSeconds` | Anzeigedauer des Overlays in Sekunden |
| `ReminderText` | selbst eingegebener Erinnerungstext |
| `StartWithWindows` | gewünschter Autostart |
| `Paused` | Pausenzustand der Erinnerungen |

Die Datei wird erst angelegt, wenn der Benutzer Einstellungen speichert oder
den Pausenzustand ändert. Beim Start mit fehlender Datei werden nur
Standardwerte im Arbeitsspeicher verwendet.

### Sicherung einer defekten Datei

Kann `settings.json` nicht gelesen oder nicht als JSON interpretiert werden,
kopiert ClearMind die defekte Datei nach
`%APPDATA%\ClearMind\settings.corrupt.json` und legt anschließend eine gültige
Standardkonfiguration an. Diese Sicherung enthält ausschließlich den zuvor
vorhandenen Inhalt der Konfigurationsdatei.

### Autostart-Eintrag

Wenn der Benutzer „Automatisch mit Windows starten“ aktiviert, schreibt
ClearMind unter

`HKCU\Software\Microsoft\Windows\CurrentVersion\Run`

den Wert `ClearMind` mit dem zitierten Pfad zur ausführbaren Datei. Beim
Deaktivieren wird dieser Wert wieder entfernt. Weitere Registry-Bereiche werden
von ClearMind nicht verändert.

### Temporäre Datei beim Speichern

Während des Speicherns existiert kurzzeitig `settings.json.tmp` im selben
Verzeichnis. Nach erfolgreichem Schreiben und `rename` ist diese Datei nicht
mehr vorhanden.

## Was ClearMind nicht tut

- **Kein Netzwerk:** Der Anwendungscode enthält keine Socket-, HTTP- oder
  DNS-Aufrufe. Zur Laufzeit werden nur `serde`, `serde_json` und `windows-sys`
  benötigt; es gibt keine Update- oder Cloud-Funktion. Es werden keine
  Netzwerkverbindungen aufgebaut und keine Daten übertragen.
- **Keine Telemetrie:** Es werden keine Nutzungsdaten, Kennungen, Abstürze oder
  Diagnosedaten erfasst oder versendet. ClearMind schreibt keine eigenen
  Protokolldateien.
- **Keine Screenshots:** Der Bildschirminhalt wird weder gelesen noch
  gespeichert noch übertragen. ClearMind zeichnet nur das eigene Overlay und
  das Einstellungsfenster.
- **Keine globalen Eingabe-Hooks:** Es werden weder `SetWindowsHookEx` noch
  Raw Input oder ähnliche global mithörende Mechanismen verwendet. Die
  Leertaste wird ausschließlich über `WM_KEYDOWN`/`WM_KEYUP` im fokussierten
  Overlay-Fenster ausgewertet. ClearMind speichert keine Tastendrücke und
  zeichnet keine Tastatureingaben auf.
- **Keine Hintergrundüberwachung:** Es gibt keine Threads, kein Polling und
  keine periodische Prüfung anderer Programme. ClearMind reagiert nur auf
  Fensternachrichten, Timer und ausdrücklich registrierte
  Sitzungsbenachrichtigungen der aktuellen Windows-Sitzung
  (`NOTIFY_FOR_THIS_SESSION`).
- **Keine erweiterten Rechte:** Das Manifest fordert `asInvoker` an; die
  Anwendung läuft mit den Rechten des angemeldeten Benutzers.

## Interaktion mit Windows

ClearMind nutzt folgende Windows-Funktionen, die vom Betriebssystem selbst
verwaltet werden:

- Infobereich/Taskleiste über `Shell_NotifyIconW` (Anzeige des Tray-Symbols und
  Kontextmenüs),
- Sitzungsbenachrichtigungen für Sperren/Entsperren der aktuellen Sitzung,
- Energiebenachrichtigungen für Standby/Aufwachen,
- Monitor- und DPI-Abfragen sowie GDI zum Zeichnen der eigenen Fenster.

Welche Protokolle Windows dabei führt, liegt außerhalb des Einflusses von
ClearMind.

## Löschen der Daten

1. ClearMind über das Tray-Menü beenden.
2. Optional im Einstellungsfenster den Autostart deaktivieren und speichern
   oder den Wert `ClearMind` unter
   `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` entfernen.
3. Den Ordner `%APPDATA%\ClearMind` löschen. Damit sind Konfiguration und
   etwaige Sicherungskopien entfernt.
4. Die Datei `clearmind.exe` löschen.

Weitere Spuren hinterlässt ClearMind nicht.

## Änderungen

Diese Hinweise werden zusammen mit der Anwendung gepflegt. Da ClearMind keine
Daten übermittelt, ist keine gesonderte Benachrichtigung über Änderungen
vorgesehen; die jeweils mitgelieferte Fassung ist maßgeblich.
