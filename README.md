# Dynamo

**Dynamo** is a native Windows 11 dynamic-island utility. The application window is branded as **Island** and uses Rust, native Windows APIs, and GDI+ to display system information in a compact, top-of-screen pill.

<div align="center">

[![Windows 11](https://img.shields.io/badge/Windows-11-0078D4?logo=windows11&logoColor=white)](https://www.microsoft.com/windows/windows-11)
[![Rust](https://img.shields.io/badge/Rust-MSVC-orange?logo=rust&logoColor=white)](https://www.rust-lang.org/)
[![License](https://img.shields.io/badge/license-TBD-lightgrey)](#license)

</div>

## Features

- **Now playing** — current track, rotating album artwork, progress seeking, volume, mute, and audio-output selection
- **Synced lyrics** — LRCLIB-powered inline, side-panel, or rectangular lyrics layouts with timing adjustment
- **Notifications** — incoming Windows toasts and notification history, with per-app exclusions
- **System status** — laptop and accessory battery levels, download activity, timer, and stopwatch
- **Communication calls** — WhatsApp, Discord, Teams, and Telegram call detection and available controls
- **Pinned apps** — customizable shortcuts with icons and direct access to the Downloads folder
- **Gaming telemetry** — native, on-demand frame and performance data for supported games
- **Personalization** — OLED themes, custom colors, gradients, UI scale, opacity, and three animation styles

## Download and run

1. Download [`Island.exe`](Island.exe) from this repository.
2. Put it in a convenient folder and open it.
3. Optionally, run `Island.exe --settings` to open preferences immediately.

Island is a portable executable. Hover near the top of the active monitor to expand it, right-click the pill to open the quick menu, or right-click the tray icon for settings and exit.

For a desktop shortcut, open the launcher and use **Add shortcut**. Windows will open a file picker so you can choose what to pin.

## Controls

| Action | How |
| --- | --- |
| Expand / collapse the island | Hover over the pill |
| Open settings | Right-click the pill or tray icon |
| Open settings on launch | Run `Island.exe --settings` |
| Toggle the gaming overlay | `Ctrl + Numpad *`, or `Ctrl + Shift + 8` |
| Dismiss the gaming overlay | Click outside the overlay |

The island follows the active monitor by default. You can change monitor behavior and fullscreen hiding in Settings.

## Settings

Open Settings to customize:

- OLED, Shorekeeper, or Red Rose themes
- Custom accent and background colors
- Live gradients and idle opacity
- Island width and screen offset
- UI/text scale
- Spring, smooth, or crisp animations and animation speed
- Inline, side-panel, or stacked rectangular lyrics
- Windows startup
- Notifications, media, audio, battery, Bluetooth, calls, downloads, timer, and gaming modules
- Notification app exclusions
- Pinned applications and shortcut browser
- Countdown timer duration

Preferences are stored at:

```text
%LOCALAPPDATA%\Island\settings.json
```

Enable **Start with Windows** to launch Island automatically after sign-in. Set idle opacity to 100% to keep the pill fully opaque while idle.

## Gaming overlay

The gaming overlay is a native topmost window for windowed and borderless-fullscreen games.

- Press `Ctrl + Numpad *` or `Ctrl + Shift + 8` to toggle it.
- Frame and telemetry capture run only while the overlay is visible.
- Frame capture uses the bundled [PresentMon 2.6.1](assets/PresentMon-2.6.1-x64.exe).
- AMD GPU metrics use the installed driver's read-only ADL monitoring API.
- Exclusive fullscreen, protected rendering paths, and restrictive system policies may prevent overlay or telemetry readings.

PresentMon is extracted on demand to:

```text
%LOCALAPPDATA%\Island\telemetry
```

Its MIT license is also copied to that directory. Some devices or processes require additional ETW permissions or may not expose every metric.

## Privacy and permissions

Island accesses local Windows services only. It does not provide or include a remote sync or analytics service.

- **Lyrics:** When lyrics are enabled and visible, the current track title, artist, album, and duration are sent to [LRCLIB](https://lrclib.net/docs) for lookup.
- **Notifications:** Island uses Windows notification APIs and local notification history. Availability depends on Windows notification-access settings and each application's notification exposure.
- **Calls:** Call detection relies on accessibility control names exposed by the installed application. Available actions vary by app version, language, and calling state.
- **Downloads:** Download activity is determined by temporary files in the Downloads folder.
- **Gaming:** Frame capture and GPU telemetry are local. Protected or exclusive game modes may block them.

Notification data is read-only and is not transmitted by this application.

## Build from source

### Requirements

- Windows 11
- Stable x64 Rust toolchain using the MSVC ABI
- Visual Studio Build Tools or a compatible Windows SDK/MSVC library setup

The recommended Rust target is:

```powershell
rustup default stable-x86_64-pc-windows-msvc
```

### Compile

From the repository root:

```powershell
.\build.ps1
```

The script builds the locked release profile and copies the result to [`Island.exe`](Island.exe).

To run the tests before building:

```powershell
.\build.ps1 -Test
```

You can also run Cargo directly:

```powershell
cargo test --release --locked
cargo build --release --locked
```

Direct Cargo builds do not copy `target\release\island.exe` to the repository-level `Island.exe`.

## Project structure

```text
assets/             Bundled PresentMon executable and license
src/
  main.rs           Native window, tray, message loop, and app state
  system.rs         Windows media, battery, audio, and download integration
  drawing.rs        GDI+ rendering
  layout.rs         Island pages and hit-test layout
  settings_window.rs
                    Preferences interface
  notifications.rs  Windows notification access
  lyrics.rs         LRCLIB lookup and lyric parsing
  calls.rs          Accessible call-control integration
  performance.rs    Frame capture and GPU telemetry
  config.rs         Settings schema and persistence
build.ps1           Release build and portable executable copy
```

## Troubleshooting

- **No notification history:** Check Windows notification-access and privacy settings for the account and app.
- **Bluetooth charge is missing:** The device must report battery data to Windows.
- **The gaming overlay does not appear:** Try a windowed or borderless-fullscreen game and verify the game is not using an exclusive/protected display path.
- **PresentMon or GPU metrics are missing:** ETW permissions, device support, and installed driver APIs can limit availability.
- **Call controls are incomplete:** Microsoft Store or desktop app updates may change accessible control names.
- **Build fails with MSVC linker errors:** Install the Windows 10/11 SDK and MSVC C++ build tools, then open a new terminal before rebuilding.

## License

The repository does not currently include a license file. Until one is added, usage, redistribution, and modification rights are not expressly granted by a repository license.
