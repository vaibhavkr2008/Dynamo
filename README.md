# Dynamo

A portable, native **dynamic island for Windows 11**. Dynamo (shipped as `Island.exe`) puts a pill at the top of your screen that expands on hover into media controls, synced lyrics, notifications, battery readings, timers, call controls, shortcuts, and a gaming performance overlay.

Written in Rust with the native Windows APIs and GDI+ rendering. There is no installer, runtime, or browser engine, only a single executable.

## Contents

- [Quick start](#quick-start)
- [Features](#features)
- [Settings](#settings)
- [Lyrics](#lyrics)
- [Gaming overlay](#gaming-overlay)
- [Build from source](#build-from-source)
- [Windows integration and privacy](#windows-integration-and-privacy)
- [Limitations](#limitations)

## Quick start

1. Download [Island.exe](Island.exe) and run it. No installation is needed.
2. Hover over the pill at the top of your active screen to expand it.
3. Right-click the pill or the tray icon to open settings or exit.

Run `Island.exe --settings` to open preferences directly. Turn on **Start with Windows** in settings to launch Dynamo when you sign in.

## Features

| Area | What you get |
| --- | --- |
| **Media** | Now playing with a rotating album disc, progress and seeking, master volume, mute, and audio output selection. |
| **Lyrics** | Synced lyrics inside the compact pill, with animated line changes, adjustable timing, and optional side-panel or stacked layouts. |
| **Notifications** | Incoming Windows toasts plus recent history, with per-app exclusions and app icons. |
| **Battery and devices** | Laptop and headset battery, Bluetooth accessory charge levels, and a pinned accessory of your choice. |
| **Activity** | Download progress, a countdown timer, and a stopwatch. |
| **Calls** | Detection and controls for WhatsApp, Discord, Teams, and Telegram, with the caller name and local notification avatar when available. |
| **Shortcuts** | Pinned app shortcuts with icons and paging. Use the **Add shortcut** tile to pick a file with the Windows file picker. |
| **Smart placement** | Follows the active monitor, hides over fullscreen apps, and moves away from detected floating call windows. |
| **Gaming overlay** | Presented FPS, frame time, estimated 1% low, CPU, RAM, and AMD GPU load, power, temperature, and clock. |

To pin an accessory's battery in the island, click the charge indicator or open **Tools → Headset & devices** and select the device.

## Settings

Preferences are saved to `%LOCALAPPDATA%\Island\settings.json`. The dark, tabbed settings window includes a live preview of the island and controls for:

- **Themes:** OLED, animated Shorekeeper and Red Rose gradients, and custom color pickers.
- **Scale:** UI and text size.
- **Motion:** spring, smooth, or crisp styles, plus animation speed.
- **Opacity:** idle opacity. Set it to 100% to turn off dimming.
- **Lyrics:** layout and timing.
- **System:** Windows startup, feature switches, and notification filters.
- **Tools:** pinned shortcuts (managed visually) and timer duration.

## Lyrics

Turn on **Lyrics** in the player, or **Show lyrics** in the right-click menu. Synced lines come from [LRCLIB](https://lrclib.net/docs).

- The default inline layout lengthens the compact pill and shows the current line next to the album disc, track title, and battery readings.
- The side panel and stacked rectangle layouts are available in settings.
- If a track is out of sync, adjust the timing in half-second steps from either expanded lyrics panel.
- The pill fades to your idle opacity when idle. It stays fully opaque while showing lyrics or expanded.

## Gaming overlay

| Action | Shortcut |
| --- | --- |
| Show or dismiss the overlay | **Ctrl + Numpad ×** (numeric keypad), or **Ctrl + Shift + 8** |

Click outside the overlay to dismiss it. The normal island stays hidden over a fullscreen game. The overlay tracks the current foreground application's process, and frame and telemetry capture runs only while the overlay is visible.

It is a native topmost window and works with windowed and borderless-fullscreen games. Frame capture uses the embedded official [PresentMon 2.6.1](https://github.com/GameTechDev/PresentMon/releases/tag/v2.6.1) console executable (MIT license). AMD metrics use the installed driver's read-only ADL monitoring API. PresentMon is extracted on demand to `%LOCALAPPDATA%\Island\telemetry`.

## Build from source

**Requirements:** the stable x64 MSVC Rust toolchain and the Windows SDK (via Visual Studio Build Tools).

```powershell
./build.ps1          # build the optimized, portable Island.exe in this directory
./build.ps1 -Test    # build and also run the regression tests
```

The script also supports the local minimal MSVC library environment used to build this version.

## Windows integration and privacy

- **Media:** uses the Windows global media session API.
- **Bluetooth:** charge levels appear for devices that report them to Windows.
- **Downloads:** follows temporary download files in your Downloads folder. It shows bytes received when the total size is unknown.
- **Audio output:** switching uses the Windows audio policy service. A Sound Settings button is included.
- **Notifications:** uses Windows' notification listener when available. Without listener access, it reads your local notification history read-only, subject to your Windows notification privacy settings and each app's exposure. Dynamo does not transmit notification data.
- **Lyrics lookup:** while lyrics are enabled and shown, the current track's title, artist, album, and duration are sent to LRCLIB. Nothing else is sent.

## Limitations

- **Calls** rely on the accessible control names each app exposes, so app updates, languages, or calling modes may expose fewer controls or only a notification. Dynamo uses what it can discover and keeps the source app accessible. When native controls are unavailable, the call card offers an app shortcut.
- **Gaming overlay:** exclusive fullscreen and some protected display modes can prevent desktop overlays from appearing. Some processes or machine policies need extra ETW permissions. Readings appear only when available.
- **Platform:** Windows 11 only.
