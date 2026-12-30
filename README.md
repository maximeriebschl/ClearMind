# ClearMind

ClearMind is a small Windows tray app that reminds you to take a short break by showing a fullscreen overlay.

## What you can do

- Remind you at an interval of 1–240 minutes (default: 30).
- Show the break overlay for 10–600 seconds (default: 60).
- Use your own reminder text of up to 500 characters.
- Pause and resume reminders at any time.
- Preview the overlay with a test reminder.
- Start automatically with Windows.
- Show the overlay on all connected monitors.

## Usage

ClearMind runs in the notification area.

- Left-click the tray icon to open the settings.
- Right-click the tray icon for the menu: open settings, test the overlay, pause/resume, or exit.
- To close the overlay early, click it if needed and hold the space bar for 10 seconds.

## Install

Download the ZIP from the [Releases page](https://github.com/maximeriebschl/ClearMind/releases), extract it and run `clearmind.exe`.

## Build

Requirements: Rust with the MSVC toolchain and the Windows SDK.

```powershell
cargo build --release --locked
```

The binary is written to `target\release\clearmind.exe`.

## Settings file

Settings are stored in `%APPDATA%\ClearMind\settings.json`.

ClearMind does not access the network and does not collect telemetry.

The app interface is in German.
