<div align="center">

# Dynamo

**A native dynamic island for Windows 11.**
Media, lyrics, notifications, calls, battery, timers, and a gaming overlay in one pill at the top of your screen.

![Platform](https://img.shields.io/badge/platform-Windows%2011-0078D4?logo=windows11&logoColor=white)
![Language](https://img.shields.io/badge/built%20with-Rust-DEA584?logo=rust&logoColor=white)
![Version](https://img.shields.io/badge/version-1.0.1-8A2BE2)
![Portable](https://img.shields.io/badge/install-none%20(portable)-2EA043)

[**Download setup**](dynamo_setup.exe) · [Portable](Dynamo.exe) · [Screenshots](#%EF%B8%8F-screenshots) · [Features](#-features) · [Settings](#-settings) · [Build](#-build-from-source) · [Privacy](#-privacy)

</div>

---

## Why Dynamo

Dynamo is a single small program: `dynamo_setup.exe` installs it, and `Dynamo.exe` runs it portable. It needs no runtime and no embedded browser. It is written in Rust against the native Windows APIs and draws with GDI+, so it stays small and light on resources.

## Quick start

1. [Download `dynamo_setup.exe`](dynamo_setup.exe) and run it to install, or download [`Dynamo.exe`](Dynamo.exe) to run it portable.
2. **Hover** the pill at the top of your screen to expand it.
3. **Right-click** the pill or tray icon for settings or to exit.

> [!TIP]
> Run `Dynamo.exe --settings` to open preferences directly.

## 🖼️ Screenshots

Rendered by Dynamo's own drawing code with sample data.

### Themes

<table>
  <tr>
    <td align="center"><img src="assets/screenshots/theme-oled.png" alt="OLED" width="260"><br><b>OLED</b></td>
    <td align="center"><img src="assets/screenshots/theme-shorekeeper.png" alt="Shorekeeper" width="260"><br><b>Shorekeeper</b></td>
    <td align="center"><img src="assets/screenshots/theme-red-rose.png" alt="Red Rose" width="260"><br><b>Red Rose</b></td>
  </tr>
  <tr>
    <td align="center"><img src="assets/screenshots/theme-genshin.png" alt="Genshin" width="260"><br><b>Genshin</b></td>
    <td align="center"><img src="assets/screenshots/theme-one-piece.png" alt="One Piece" width="260"><br><b>One Piece</b></td>
  </tr>
</table>

### The pill

<p align="center">
  <img src="assets/screenshots/feature-pill.png" alt="Collapsed pill" width="335"><br><b>Collapsed</b>
</p>
<p align="center">
  <img src="assets/screenshots/feature-inline-lyrics.png" alt="Inline lyrics" width="635"><br><b>Inline lyrics</b>
</p>

### Features

<table>
  <tr>
    <td align="center"><img src="assets/screenshots/feature-inbox.png" alt="Notifications" width="260"><br><b>Notifications</b></td>
    <td align="center"><img src="assets/screenshots/feature-tools.png" alt="Tools" width="260"><br><b>Tools</b></td>
    <td align="center"><img src="assets/screenshots/feature-apps.png" alt="Shortcuts" width="260"><br><b>Shortcuts</b></td>
  </tr>
</table>

<p align="center">
  <img src="assets/screenshots/feature-lyrics-panel.png" alt="Lyrics side panel" width="730"><br><b>Lyrics side panel</b>
</p>
<p align="center">
  <img src="assets/screenshots/feature-gaming.png" alt="Gaming overlay" width="580"><br><b>Gaming overlay</b>
</p>

## 📦 Installed or portable

| | Installed | Portable |
| --- | --- | --- |
| Starts with Windows | Always | Optional |
| Updates | Checks GitHub every minute when online and installs the latest build on `main` | Manual |
| Closing it | Uninstall from **Windows Settings → Apps** | **Exit Dynamo** in the right-click menu |

Installing copies Dynamo to `%LOCALAPPDATA%\Programs\Dynamo` for your account only, so it needs no administrator rights. A portable copy can be installed later from its right-click menu.

## ✨ Features

| | |
| --- | --- |
| 🎵 **Media** | Album art player with a backdrop in the cover's colours, progress and seeking, master volume, mute, audio output switching |
| 🎤 **Synced lyrics** | Inline in the pill, or as a side panel or stacked layout, with adjustable timing |
| 🔔 **Notifications** | Live toasts plus recent history, Clear all, per-app exclusions, and app icons |
| 🔋 **Battery** | Laptop, headset, and Bluetooth accessory charge, with a device you can pin |
| ⏱️ **Tools** | Download progress, countdown timer, stopwatch |
| 📞 **Calls** | WhatsApp, Discord, Teams, and Telegram detection and controls, with caller name and avatar when available |
| 🚀 **Shortcuts** | Pinned apps with icons and paging. Add them from the built-in file picker |
| 🖥️ **Smart placement** | Follows the active monitor, optional auto-hide top dock (hover the dock to bring it back), hides over fullscreen apps, and dodges floating call windows |
| 🎮 **Gaming overlay** | FPS, frame time, 1% low, CPU, RAM, and AMD GPU load, power, temperature, and clock |

To pin an accessory's battery, click the charge indicator or open **Tools → Headset & devices**.

## 🎨 Settings

A dark, tabbed window with a live preview of the island. Preferences are saved to `%LOCALAPPDATA%\Dynamo\settings.json`.

| Category | Options |
| --- | --- |
| **Themes** | OLED, resonant Shorekeeper, ornate Red Rose, ornate Genshin and pirate One Piece styles, custom color pickers |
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
- Frame capture uses the embedded official [PresentMon 2.6.1](https://github.com/GameTechDev/PresentMon/releases/tag/v2.6.1) console executable (MIT), extracted on demand to `%LOCALAPPDATA%\Dynamo\telemetry`.
- AMD metrics use the installed driver's read-only ADL monitoring API.
- Exclusive fullscreen and some protected display modes can block desktop overlays. Some processes or machine policies need extra ETW permissions. Readings show only when available.

</details>

## 🔨 Build from source

**Requires** the stable x64 MSVC Rust toolchain and the Windows SDK (Visual Studio Build Tools).

```powershell
./build.ps1          # optimized Dynamo.exe and dynamo_setup.exe in the repo root
./build.ps1 -Test    # build and run the regression tests
```

## 🔒 Privacy

- **Notifications** stay on your machine. Dynamo uses the Windows listener when available. Otherwise it reads your local notification history read-only, subject to your Windows privacy settings. Nothing is transmitted.
- **Updates:** the installed app asks GitHub whether `Dynamo.exe` on `main` has changed. The portable app does not.
- **Lyrics:** while lyrics are enabled and shown, the current track's title, artist, album, and duration are sent to LRCLIB.

<details>
<summary>Windows integration details and known limits</summary>

- Media controls use the Windows global media session API.
- Bluetooth charge appears for devices that report it to Windows.
- Download activity follows temporary files in your Downloads folder, and shows bytes received when the total is unknown.
- Audio output switching uses the Windows audio policy service, with a Sound Settings shortcut.
- Call controls depend on the accessible control names each app exposes. Updates, languages, or calling modes may expose fewer controls or only a notification. Dynamo uses what it finds and keeps the source app accessible. When native controls are missing, the call card offers an app shortcut.

</details>
