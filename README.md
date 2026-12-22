# Dynamo

Island is a portable Windows 11 dynamic-island utility written in Rust using the native Windows APIs and GDI+ rendering.

## Run

Download [Island.exe](Island.exe) and open it, or run `Island.exe --settings` to open preferences directly. Hover over the pill at the top of your active screen to expand it. Right-click the pill or tray icon to open settings or exit. The launcher has an **Add shortcut** tile that opens the Windows file picker.

The dark-themed tabbed settings window includes a live island preview, OLED, moving Shorekeeper and Red Rose gradients, custom color pickers, adjustable UI/text scale, spring/smooth/crisp motion styles and animation speed, idle opacity, lyric layout, Windows startup, feature switches, notification filters, visual pinned shortcut management, and timer duration. Preferences are saved to `%LOCALAPPDATA%\Island\settings.json`. Enable **Start with Windows** to launch Dynamo automatically when you sign in. Set idle opacity to 100% to disable dimming.

Click the accessory charge indicator or open **Tools → Headset & devices** and select the accessory whose battery should stay pinned in the island.

## Features

- Now playing with a rotating album disc, playback progress and seeking, master volume, mute, and audio output selection.
- Synced lyrics in the elongated compact pill, with animated line transitions, adjustable timing, and optional side-panel or stacked rectangular layouts.
- Incoming Windows toast notifications and recent notification history with per-app exclusions and Windows application icons.
- Laptop and headset battery readings, Bluetooth accessory charge levels, download activity, countdown timer, and stopwatch.
- WhatsApp, Discord, Teams, and Telegram call detection and controls where exposed through Windows accessibility. The call card displays a name and local notification avatar when available and provides an app shortcut when the native controls are unavailable.
- Active-monitor positioning, fullscreen hiding, and collision avoidance for detected floating call windows.
- User-defined application shortcuts with icons, direct file-browser pinning, and paging for lists.
- Gaming performance overlay with presented FPS, frame time, estimated 1% low, CPU, RAM, and AMD GPU load, power, temperature, and clock.

## Gaming overlay

Press **Ctrl + Numpad Multiply** using the numeric keypad, or **Ctrl + Shift + 8**, to show or dismiss the performance overlay. Clicking outside dismisses it and the normal island stays hidden over a fullscreen game. The overlay uses the current foreground application's process and runs the frame/telemetry capture only while visible.

The overlay is a native topmost window for windowed and borderless-fullscreen games. Exclusive fullscreen and some protected game display modes can prevent desktop overlays from appearing. Frame capture uses the embedded official [PresentMon 2.6.1](https://github.com/GameTechDev/PresentMon/releases/tag/v2.6.1) console executable, and AMD metrics use the installed driver's ADL read-only monitoring API. PresentMon is extracted on demand into `%LOCALAPPDATA%\Island\telemetry` with its MIT license. Some processes or machine policies require additional ETW permissions, and readings are displayed only when available.

## Lyrics

Toggle **Lyrics** in the player or **Show lyrics** in the right-click menu to retrieve synced lines using [LRCLIB](https://lrclib.net/docs). The default inline layout elongates the compact pill and shows the current lyric alongside the album disc, track title, and battery readings. The Settings menu also offers a side panel and a stacked rectangle. The current track's title, artist, album, and duration are sent to the lyrics service for lookup while lyrics are enabled and shown. Adjust timing in half-second increments in either expanded lyrics panel when a track's synchronization needs correction. During idle, the pill fades to the configured opacity. While it displays lyrics or is expanded, it remains fully opaque.

## Build

Install the stable x64 MSVC Rust toolchain and Windows SDK with Visual Studio Build Tools. Run `./build.ps1` in PowerShell to create the optimized portable `Island.exe` in this directory. Use `./build.ps1 -Test` to run the regression tests as well. The script also supports the local minimal MSVC library environment used to build this version.

## Windows integration details

Media controls use the Windows global media session API. Bluetooth charge levels are available for devices that report them to Windows. Download activity follows temporary download files in Windows' Downloads folder and displays bytes received when a total size is unavailable. Audio output switching uses the Windows audio policy service and provides a Sound Settings button.

The notification reader uses Windows' listener when available. If the portable app lacks listener access, it reads the local user's Windows notification history in read-only mode, subject to the notification access status. Windows notification privacy settings and individual app exposure determine which notifications are available. The app does not transmit notification data.

Live calls depend on the accessible control names provided by each app and its installed version. Some app updates, languages, or calling modes may expose fewer controls or only a notification. The Island uses the controls that can be discovered and keeps the source app accessible.
