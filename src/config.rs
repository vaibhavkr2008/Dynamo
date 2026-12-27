use serde::{Deserialize, Serialize};
use std::{fs, path::PathBuf};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub theme: String,
    pub custom_accent: String,
    pub custom_background: String,
    pub width: i32,
    pub offset: i32,
    pub animation_ms: u64,
    pub animation_style: String,
    pub ui_scale: u32,
    pub live_gradient: bool,
    pub lyrics_enabled: bool,
    pub lyrics_layout: String,
    pub lyrics_show: bool,
    pub idle_opacity: u8,
    pub startup_enabled: bool,
    pub gaming_overlay: bool,
    pub follow_monitor: bool,
    pub hide_fullscreen: bool,
    /// Fade the island away when idle; touching the top screen edge brings it back.
    pub auto_hide: bool,
    pub expand_on_event: bool,
    pub notifications: bool,
    pub notification_blocklist: String,
    pub media: bool,
    pub audio: bool,
    pub battery: bool,
    pub calls: bool,
    pub bluetooth: bool,
    pub preferred_battery_device: String,
    pub downloads: bool,
    pub timer: bool,
    pub pinned: Vec<Shortcut>,
    pub timer_minutes: u32,
    /// Arrival time (Windows FILETIME) of the newest notification cleared from the inbox.
    pub inbox_cleared_at: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shortcut {
    pub name: String,
    pub target: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: "OLED".into(),
            custom_accent: "#A9DCF9".into(),
            custom_background: "#070B11".into(),
            width: 390,
            offset: 10,
            animation_ms: 310,
            animation_style: "Spring".into(),
            ui_scale: 112,
            live_gradient: true,
            lyrics_enabled: true,
            lyrics_layout: "Bar".into(),
            lyrics_show: true,
            idle_opacity: 82,
            startup_enabled: false,
            gaming_overlay: true,
            follow_monitor: true,
            hide_fullscreen: true,
            auto_hide: false,
            expand_on_event: true,
            notifications: true,
            notification_blocklist: String::new(),
            media: true,
            audio: true,
            battery: true,
            calls: true,
            bluetooth: true,
            preferred_battery_device: String::new(),
            downloads: true,
            timer: true,
            pinned: vec![
                Shortcut {
                    name: "Explorer".into(),
                    target: "explorer.exe".into(),
                },
                Shortcut {
                    name: "Settings".into(),
                    target: "ms-settings:".into(),
                },
                Shortcut {
                    name: "Calculator".into(),
                    target: "calc.exe".into(),
                },
            ],
            timer_minutes: 25,
            inbox_cleared_at: 0,
        }
    }
}

impl Settings {
    pub fn load() -> Self {
        let mut settings = fs::read_to_string(Self::path())
            // Settings saved before the app was renamed from Island.
            .or_else(|_| fs::read_to_string(Self::path().with_file_name("..").join("Island/settings.json")))
            .ok()
            .and_then(|data| serde_json::from_str::<Self>(&data).ok())
            .unwrap_or_default();
        settings.sanitize();
        settings
    }

    pub fn path() -> PathBuf {
        std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| std::env::temp_dir())
            .join("Dynamo")
            .join("settings.json")
    }

    pub fn save(&self) -> Result<(), String> {
        let path = Self::path();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let data = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        let temp = path.with_extension("tmp");
        fs::write(&temp, data).map_err(|e| e.to_string())?;
        fs::rename(&temp, &path).map_err(|e| e.to_string())
    }

    pub fn sanitize(&mut self) {
        // The WuWa theme took over the Shorekeeper name.
        if self.theme == "WuWa" {
            self.theme = "Shorekeeper".into();
        }
        self.width = self.width.clamp(340, 560);
        self.offset = self.offset.clamp(0, 100);
        self.animation_ms = self.animation_ms.clamp(0, 1000);
        if !["Spring", "Smooth", "Crisp"].contains(&self.animation_style.as_str()) {
            self.animation_style = "Spring".into();
        }
        self.ui_scale = self.ui_scale.clamp(85, 135);
        self.idle_opacity = self.idle_opacity.clamp(40, 100);
        if !["Bar", "Panel", "Rectangle"].contains(&self.lyrics_layout.as_str()) {
            self.lyrics_layout = "Bar".into();
        }
        self.timer_minutes = self.timer_minutes.clamp(1, 180);
        self.pinned
            .retain(|pin| !pin.name.trim().is_empty() && !pin.target.trim().is_empty());
        self.pinned.truncate(24);
    }

    pub fn allows_notification(&self, app: &str) -> bool {
        let app = app.to_lowercase();
        self.notification_blocklist
            .split([',', '\n'])
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .all(|name| !app.contains(&name.to_lowercase()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn old_sideways_preference_migrates_to_inline_bar() {
        let mut settings = Settings {
            lyrics_layout: "Sideways".into(),
            idle_opacity: 10,
            ..Settings::default()
        };
        settings.sanitize();
        assert_eq!(settings.lyrics_layout, "Bar");
        assert_eq!(settings.idle_opacity, 40);
        settings.lyrics_layout = "Panel".into();
        settings.sanitize();
        assert_eq!(settings.lyrics_layout, "Panel");
        settings.animation_style = "Unknown".into();
        settings.sanitize();
        assert_eq!(settings.animation_style, "Spring");
    }
}

#[derive(Clone, Copy)]
pub struct Theme {
    pub background: u32,
    pub card: u32,
    pub border: u32,
    pub text: u32,
    pub muted: u32,
    pub accent: u32,
    pub positive: u32,
    pub danger: u32,
    pub gradient: Option<[u32; 3]>,
    /// Gilded frames, star accents and serif type.
    pub ornate: bool,
    /// Butterflies, waveforms and crystal slider knobs.
    pub wave: bool,
    /// Brass, rope and ship's-wheel trimmings.
    pub pirate: bool,
    /// Silver filigree, thorn wreath and roses.
    pub rose: bool,
}

impl Theme {
    pub fn from_settings(settings: &Settings) -> Self {
        let (background, card, border, text, muted, accent) = match settings.theme.as_str() {
            "Red Rose" => (
                0xff150c0f, 0xff1c1115, 0xff6d5c62, 0xffeee8e8, 0xffab9da1, 0xffc62f49,
            ),
            "Genshin" => (
                0xff1b2334, 0xff2b364b, 0xff867a5c, 0xffefe6cf, 0xffc0b69d, 0xffd9c08c,
            ),
            "Shorekeeper" => (
                0xff0a111c, 0xff14223a, 0xff3f6678, 0xffeef4ff, 0xffa5b4cc, 0xff6fe3f2,
            ),
            "One Piece" => (
                0xff15202e, 0xff22344a, 0xffb08d4f, 0xfff3e6c4, 0xffbcb199, 0xffe3bf6e,
            ),
            "Custom" => {
                let background = parse_color(&settings.custom_background).unwrap_or(0xff070b11);
                let accent = parse_color(&settings.custom_accent).unwrap_or(0xffa9dcf9);
                let light = (background >> 16 & 255) * 299
                    + (background >> 8 & 255) * 587
                    + (background & 255) * 114
                    > 140_000;
                let text = if light { 0xff121212 } else { 0xfff3f7ff };
                (
                    background,
                    mix(background, text, 12),
                    mix(background, text, 24),
                    text,
                    mix(background, text, 65),
                    accent,
                )
            }
            _ => (
                0xff000000, 0xff151515, 0xff292929, 0xfff5f5f5, 0xff9e9e9e, 0xffeeeeee,
            ),
        };
        let gradient = match settings.theme.as_str() {
            "Red Rose" => Some([0xff160b0f, 0xff1f1014, 0xff10090c]),
            "Genshin" => Some([0xff151c2d, 0xff2c3852, 0xff192031]),
            "Shorekeeper" => Some([0xff091019, 0xff0e1b2b, 0xff0c101f]),
            "One Piece" => Some([0xff121b28, 0xff1f2f42, 0xff141d29]),
            "Custom" => Some([background, mix(background, accent, 22), background]),
            _ => None,
        };
        Self {
            background,
            card,
            border,
            text,
            muted,
            accent,
            positive: 0xff69d5a1,
            danger: 0xffef697c,
            gradient,
            ornate: settings.theme == "Genshin",
            wave: settings.theme == "Shorekeeper",
            pirate: settings.theme == "One Piece",
            rose: settings.theme == "Red Rose",
        }
    }
}

pub fn parse_color(value: &str) -> Option<u32> {
    let value = value.trim().trim_start_matches('#');
    if value.len() != 6 {
        return None;
    }
    u32::from_str_radix(value, 16)
        .ok()
        .map(|rgb| 0xff000000 | rgb)
}

fn mix(first: u32, second: u32, weight: u32) -> u32 {
    let channel = |shift: u32| -> u32 {
        (((first >> shift) & 255u32) * (100 - weight) + ((second >> shift) & 255u32) * weight)
            / 100u32
    };
    0xff000000u32 | (channel(16) << 16) | (channel(8) << 8) | channel(0)
}
