<div align="center">

# Dynamo

**A native dynamic island for Windows 11.**
Media, lyrics, notifications, calls, battery, timers, and a gaming overlay in one pill at the top of your screen.

![Platform](https://img.shields.io/badge/platform-Windows%2011-0078D4?logo=windows11&logoColor=white)
![Language](https://img.shields.io/badge/built%20with-Rust-DEA584?logo=rust&logoColor=white)
![Version](https://img.shields.io/badge/version-0.3.8-8A2BE2)
![Portable](https://img.shields.io/badge/install-none%20(portable)-2EA043)

[**Download Island.exe**](Island.exe) · [Features](#-features) · [Settings](#-settings) · [Build](#-build-from-source) · [Privacy](#-privacy)

</div>

---

## Why Dynamo

Dynamo is a single portable `Island.exe`. It has no installer, no runtime, and no embedded browser. It is written in Rust against the native Windows APIs and draws with GDI+, so it stays small and light on resources.

## Quick start

1. [Download `Island.exe`](Island.exe) and run it.
2. **Hover** the pill at the top of your screen to expand it.
3. **Right-click** the pill or tray icon for settings or to exit.

> [!TIP]
> Run `Island.exe --settings` to open preferences directly. Turn on **Start with Windows** to launch Dynamo at sign-in.

## ✨ Features

| | |
| --- | --- |
| 🎵 **Media** | Album art player with blurred backdrop, progress and seeking, master volume, mute, audio output switching |
| 🎤 **Synced lyrics** | Inline in the pill, or as a side panel or stacked layout, with adjustable timing |
| 🔔 **Notifications** | Live toasts plus recent history, Clear all, per-app exclusions, and app icons |
| 🔋 **Battery** | Laptop, headset, and Bluetooth accessory charge, with a device you can pin |
| ⏱️ **Tools** | Download progress, countdown timer, stopwatch |
| 📞 **Calls** | WhatsApp, Discord, Teams, and Telegram detection and controls, with caller name and avatar when available |
| 🚀 **Shortcuts** | Pinned apps with icons and paging. Add them from the built-in file picker |
| 🖥️ **Smart placement** | Follows the active monitor, optional auto-hide (touch the top edge to bring it back), hides over fullscreen apps, and dodges floating call windows |
| 🎮 **Gaming overlay** | FPS, frame time, 1% low, CPU, RAM, and AMD GPU load, power, temperature, and clock |

To pin an accessory's battery, click the charge indicator or open **Tools → Headset & devices**.

## 🎨 Settings

A dark, tabbed window with a live preview of the island. Preferences are saved to `%LOCALAPPDATA%\Island\settings.json`.

| Category | Options |
| --- | --- |
| **Themes** | OLED, animated Shorekeeper and Red Rose gradients, ornate Genshin, resonant WuWa and pirate One Piece styles, custom color pickers |
| **Motion** | Spring, smooth, or crisp styles, plus animation speed |
| **Scale** | UI and text size |
| **Opacity** | Idle opacity (100% turns dimming off) |
| **Lyrics** | Layout and timing |
| **System** | Windows startup, feature switches, notification filters |
| **Tools** | Pinned shortcuts and timer duration |

## 🎤 Lyrics

Toggle **Lyrics** in the player, or **Show lyrics** in the right-click menu. Lines come from [LRCLIB](https://lrclib.net/docs).

- **Inline** (default) lengthens the pill and shows the current line beside the disc, title, and battery.
- **Side panel** and **stacked** layouts are available in settings.
- If a track drifts out of sync, nudge the timing in 0.5 s steps from either expanded lyrics panel.
- The pill fades to your idle opacity, and stays fully opaque while showing lyrics or expanded.

## 🎮 Gaming overlay

| Shortcut | Action |
| --- | --- |
| `Ctrl` + `Numpad ×` or `Ctrl` + `Shift` + `8` | Show or dismiss the overlay |

Click outside to dismiss. The normal island stays hidden over fullscreen games. Capture runs only while the overlay is visible, and it follows the current foreground application.

<details>
<summary>How it works and what it needs</summary>

- A native topmost window, for windowed and borderless-fullscreen games.
- Frame capture uses the embedded official [PresentMon 2.6.1](https://github.com/GameTechDev/PresentMon/releases/tag/v2.6.1) console executable (MIT), extracted on demand to `%LOCALAPPDATA%\Island\telemetry`.
- AMD metrics use the installed driver's read-only ADL monitoring API.
- Exclusive fullscreen and some protected display modes can block desktop overlays. Some processes or machine policies need extra ETW permissions. Readings show only when available.

</details>

## 🔨 Build from source

**Requires** the stable x64 MSVC Rust toolchain and the Windows SDK (Visual Studio Build Tools).

```powershell
./build.ps1          # optimized portable Island.exe in the repo root
./build.ps1 -Test    # build and run the regression tests
```

## 🔒 Privacy

- **Notifications** stay on your machine. Dynamo uses the Windows listener when available. Otherwise it reads your local notification history read-only, subject to your Windows privacy settings. Nothing is transmitted.
- **Lyrics** are the only network lookup. While lyrics are enabled and shown, the current track's title, artist, album, and duration are sent to LRCLIB.

<details>
<summary>Windows integration details and known limits</summary>

- Media controls use the Windows global media session API.
- Bluetooth charge appears for devices that report it to Windows.
- Download activity follows temporary files in your Downloads folder, and shows bytes received when the total is unknown.
- Audio output switching uses the Windows audio policy service, with a Sound Settings shortcut.
- Call controls depend on the accessible control names each app exposes. Updates, languages, or calling modes may expose fewer controls or only a notification. Dynamo uses what it finds and keeps the source app accessible. When native controls are missing, the call card offers an app shortcut.

</details>
