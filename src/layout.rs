use crate::{
    calls::CallAction,
    config::{Settings, Theme},
    drawing::{Canvas, Rect},
    lyrics::Lyrics,
    performance::Metrics,
    system::{Command, DeviceBattery, Snapshot},
};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Now,
    Inbox,
    Tools,
    Apps,
    Calls,
    Outputs,
    Bluetooth,
    Downloads,
}

#[derive(Clone)]
pub enum Action {
    Page(Page),
    Step(i32),
    Settings,
    Command(Command),
    Volume(Rect),
    Seek(Rect),
    Launch(String),
    Notice(String),
    OpenCall(usize),
    TimerPreset(u32),
    TimerAdjust(i32),
    TimerToggle,
    TimerReset,
    StopwatchLap,
    StopwatchToggle,
    StopwatchReset,
    NotificationAccess,
    OpenDownloads,
    AddPin,
    PickBattery(String),
    ToggleLyrics,
    LyricStep(i32),
    LyricOffset(i32),
    GameToggle,
    ClearInbox,
}

pub struct Hit {
    pub rect: Rect,
    pub action: Action,
}

pub struct View<'a> {
    pub settings: &'a Settings,
    pub data: &'a Snapshot,
    pub page: Page,
    pub index: usize,
    pub clock: &'a str,
    pub timer: &'a str,
    pub timer_running: bool,
    pub timer_active: bool,
    /// Elapsed share of the running or paused countdown.
    pub timer_progress: f32,
    /// Length in minutes of the running countdown, or of the next one.
    pub timer_length: u32,
    pub lap: &'a str,
    /// Combined growth of in-progress downloads, in bytes per second.
    pub download_speed: u64,
    pub stopwatch: &'a str,
    pub stopwatch_running: bool,
    pub call_duration: &'a str,
    pub pointer: (f32, f32),
    pub lyrics: &'a Lyrics,
    pub lyrics_visible: bool,
    pub lyrics_sideways: bool,
    pub lyric_index: usize,
    pub lyric_scroll: f32,
    pub lyric_offset: i32,
    pub phase: f32,
    pub disc_angle: f32,
    pub gaming: bool,
    pub game: &'a Metrics,
    pub expand_progress: f32,
    pub dock_progress: f32,
    pub tab_pos: f32,
    pub page_fade: f32,
    pub page_slide: f32,
    pub hover_weights: &'a HashMap<u64, f32>,
    pub eq_bars: [f32; 4],
    pub seek_preview: Option<f32>,
}

pub fn hit_key(page: Page, rect: Rect) -> u64 {
    let p = page as u64;
    let x = (rect.x.round() as i64 & 0xffff) as u64;
    let y = (rect.y.round() as i64 & 0xffff) as u64;
    let w = (rect.w.round() as i64 & 0xffff) as u64;
    let h = (rect.h.round() as i64 & 0xffff) as u64;
    (p << 56) | (x << 40) | (y << 24) | (w << 12) | h
}

fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

impl View<'_> {
    const HEADER: f32 = 95.0;
    const LYRICS_WIDTH: f32 = 340.0;

    pub fn compact_width(&self) -> f32 {
        let extra = if self.headset().is_some() { 55.0 } else { 0.0 };
        if self.inline_lyrics() {
            let line_width = self
                .lyrics
                .lines()
                .get(self.lyric_index)
                .map(|line| line.text.chars().count() as f32 * 7.4 + 30.0)
                .unwrap_or(330.0)
                .clamp(300.0, 560.0);
            280.0 + extra + line_width
        } else if self.data.media.playing || !self.data.calls.is_empty() || self.timer_active {
            280.0 + extra
        } else {
            216.0 + extra
        }
    }

    pub fn inline_lyrics(&self) -> bool {
        self.settings.lyrics_layout == "Bar"
            && self.settings.lyrics_enabled
            && self.lyrics_visible
            && self.data.media.playing
            && !self.lyrics.lines().is_empty()
            && self.data.calls.is_empty()
            && !self.timer_active
    }

    pub fn lyrics_panel(&self) -> bool {
        self.lyrics_visible && self.settings.lyrics_layout != "Bar"
    }

    fn now_height(&self) -> f32 {
        Self::HEADER
            + if self.settings.media { 160.0 } else { 0.0 }
            + if self.settings.audio { 88.0 } else { 0.0 }
            + 2.0
    }

    pub fn expanded_width(&self) -> f32 {
        if self.gaming {
            580.0
        } else if self.page == Page::Now && self.lyrics_panel() && self.lyrics_sideways {
            self.settings.width as f32 + Self::LYRICS_WIDTH
        } else {
            self.settings.width as f32
        }
    }

    pub fn height(&self) -> f32 {
        if self.gaming {
            return 332.0;
        }
        let height = match self.page {
            Page::Now => {
                let base = self.now_height();
                if self.lyrics_panel() {
                    if self.lyrics_sideways {
                        base.max(335.0)
                    } else {
                        base + 258.0
                    }
                } else {
                    base
                }
            }
            Page::Inbox => {
                if self.data.notifications.is_empty() {
                    264.0
                } else {
                    Self::HEADER + self.rows(self.data.notifications.len(), 3) as f32 * 76.0 + 42.0
                }
            }
            Page::Tools => {
                Self::HEADER
                    + if self.settings.timer { 164.0 } else { 0.0 }
                    + if self.settings.bluetooth || self.settings.downloads {
                        74.0
                    } else {
                        0.0
                    }
                    + if self.settings.gaming_overlay {
                        43.0
                    } else {
                        0.0
                    }
                    + 3.0
            }
            Page::Apps => {
                Self::HEADER
                    + self
                        .rows(self.settings.pinned.len() + 1, 6)
                        .div_ceil(2)
                        .max(1) as f32
                        * 62.0
                    + if self.settings.pinned.len() >= 6 {
                        42.0
                    } else {
                        3.0
                    }
            }
            Page::Calls => 258.0,
            Page::Outputs => self.list_height(self.data.audio.devices.len()),
            Page::Bluetooth => self.list_height(self.data.bluetooth.len()) + 25.0,
            Page::Downloads => self.list_height(self.data.downloads.len()),
        };
        height
            + if self.data.message.is_empty() {
                0.0
            } else {
                24.0
            }
    }

    fn rows(&self, count: usize, per_page: usize) -> usize {
        let pages = count.div_ceil(per_page);
        count
            .saturating_sub(self.index.min(pages.saturating_sub(1)) * per_page)
            .min(per_page)
    }

    fn list_height(&self, count: usize) -> f32 {
        Self::HEADER
            + self.rows(count, 4).max(1) as f32 * 45.0
            + if count > 4 { 82.0 } else { 50.0 }
    }

    pub fn headset(&self) -> Option<&DeviceBattery> {
        if !self.settings.bluetooth {
            return None;
        }
        if let Some(device) = self.data.bluetooth.iter().find(|device| {
            device
                .name
                .eq_ignore_ascii_case(&self.settings.preferred_battery_device)
        }) {
            return Some(device);
        }
        let output = self.data.audio.output.name.to_lowercase();
        self.data
            .bluetooth
            .iter()
            .find(|device| output.contains(&device.name.to_lowercase()))
            .or_else(|| {
                self.data
                    .bluetooth
                    .iter()
                    .find(|device| device.audio_device)
            })
            .or_else(|| self.data.bluetooth.first())
    }

    pub fn draw(&self, c: &Canvas, w: f32, h: f32, interactive: bool) -> Vec<Hit> {
        let t = Theme::from_settings(self.settings);
        c.set_ornate(t.ornate || t.rose);
        let progress = self.expand_progress.clamp(0.0, 1.0);
        let dock_p = self.dock_progress.clamp(0.0, 1.0);
        c.set_moving(
            (0.001..0.995).contains(&progress)
                || (0.001..0.995).contains(&dock_p)
                || self.page_fade < 0.999,
        );
        let target_radius = if self.lyrics_visible && self.settings.lyrics_layout == "Rectangle" {
            21.0
        } else {
            27.0
        };
        let base_compact_radius = (h / 2.0).min(22.0);
        let tuck = 12.0 * dock_p;
        let pill_y = 0.8 * (1.0 - dock_p) - tuck;
        let pill_h = (h - 1.6 * (1.0 - dock_p) + tuck - 0.8 * dock_p).max(2.0);
        let compact_radius = base_compact_radius + ((pill_h / 2.0) - base_compact_radius) * dock_p;
        let target_radius = if t.pirate {
            15.0
        } else if t.rose {
            20.0
        } else {
            target_radius
        };
        let radius = compact_radius + (target_radius - compact_radius) * smoothstep(0.0, 0.45, progress);
        let r = Rect::new(0.8, pill_y, w - 1.6, pill_h);
        if let Some(gradient) = t.gradient {
            c.gradient(
                r,
                radius,
                gradient,
                if self.settings.live_gradient {
                    self.phase
                } else {
                    0.0
                },
                t.border,
            );
        } else {
            c.rounded(r, radius, t.background, Some(t.border));
        }
        if t.pirate && progress > 0.4 && dock_p < 0.5 {
            c.with_alpha(smoothstep(0.4, 0.9, progress) * (1.0 - dock_p), || {
            c.rounded_stroke(Rect::new(3.5, 3.5, w - 7.0, h - 7.0), radius - 2.0, 0, Some((0xff3a2616, 6.0)));
            c.rounded(Rect::new(1.0, 1.0, w - 2.0, h - 2.0), radius, 0, Some(0xff9a7a42));
            c.rounded(Rect::new(7.0, 7.0, w - 14.0, h - 14.0), radius - 5.0, 0, Some(0xff8a6a38));
            brackets(c, Rect::new(2.0, 2.0, w - 4.0, h - 4.0), t.accent);
            });
        }
        if t.rose && progress > 0.4 && dock_p < 0.5 {
            c.with_alpha(smoothstep(0.4, 0.9, progress) * (1.0 - dock_p), || {
                c.rounded(Rect::new(4.5, 4.5, w - 9.0, h - 9.0), radius - 4.0, 0, Some(with_alpha(SILVER, 110)));
                for (x, sx) in [(3.0, 1.0), (w - 3.0, -1.0)] {
                    for (y, sy) in [(3.0, 1.0), (h - 3.0, -1.0)] {
                        flourish(c, x, y, sx, sy);
                    }
                }
            });
        }
        let mut hits = Vec::new();
        let clip_rect = Rect::new(1.5, pill_y + 0.7, (w - 3.0).max(1.0), (pill_h - 1.4).max(1.0));
        c.clip_rounded(clip_rect, (radius - 0.8).max(1.0), || {
            if dock_p > 0.25 {
                let dock_alpha = smoothstep(0.25, 0.92, dock_p) * (1.0 - smoothstep(0.0, 0.35, progress));
                c.with_alpha(dock_alpha, || {
                    let has_call = !self.data.calls.is_empty();
                    let active = has_call || self.timer_active || self.data.media.playing;
                    let bar_w = if active { 42.0 } else { 36.0 };
                    let bar_h = 3.0;
                    let bar_y = ((h - 1.2) - bar_h).max(1.5) * 0.5;
                    let bar_x = if active { (w - bar_w - 9.0) * 0.5 } else { (w - bar_w) * 0.5 };
                    let bar_color = if has_call {
                        with_alpha(t.positive, 220)
                    } else if active {
                        let pulse = 185.0 + 55.0 * (self.phase * 4.5).sin();
                        with_alpha(t.accent, pulse.round() as u32)
                    } else {
                        with_alpha(t.text, 128)
                    };
                    c.rounded(Rect::new(bar_x, bar_y, bar_w, bar_h), bar_h * 0.5, bar_color, None);
                    if active {
                        let dot_color = if has_call { t.positive } else { t.accent };
                        c.circle(bar_x + bar_w + 5.0, bar_y - 0.5, 4.0, dot_color);
                    }
                });
            }
            if progress < 0.44 && dock_p < 0.65 {
                let compact_alpha =
                    (1.0 - smoothstep(0.0, 0.40, progress)) * (1.0 - smoothstep(0.0, 0.58, dock_p));
                let compact_scale =
                    (1.0 + 0.05 * smoothstep(0.0, 0.42, progress)) * (1.0 - 0.12 * dock_p);
                c.with_alpha(compact_alpha, || {
                    c.scaled(compact_scale, w / 2.0, 0.0, || {
                        self.compact(c, t, w, h);
                    });
                });
            }
            if progress > 0.06 && dock_p < 0.65 {
                let panel_alpha =
                    smoothstep(0.08, 0.86, progress) * (1.0 - smoothstep(0.0, 0.40, dock_p));
                let target_w = self.expanded_width();
                let dx = (w - target_w) / 2.0;
                c.with_alpha(panel_alpha, || {
                    let t_grow = self.expand_progress.clamp(0.0, 1.04);
                    let t_smooth = t_grow.min(1.0);
                    let ease_grow = t_smooth * t_smooth * (3.0 - 2.0 * t_smooth)
                        + (t_grow - t_smooth);
                    let grow = 0.93 + 0.07 * ease_grow;
                    c.scaled(grow, w / 2.0, 0.0, || c.translated(dx, 0.0, || {
                        if self.gaming {
                            self.game_panel(c, t, target_w, self.height(), &mut hits);
                            return;
                        }
                        let side =
                            self.page == Page::Now && self.lyrics_panel() && self.lyrics_sideways;
                        let body_w = target_w.min(self.settings.width as f32);
                        self.header(c, t, body_w, &mut hits);
                        c.with_alpha(self.page_fade, || {
                            c.translated(self.page_slide, 0.0, || match self.page {
                                Page::Now => {
                                    self.now(c, t, body_w, &mut hits);
                                    if self.lyrics_panel() {
                                        let target_h = self.height();
                                        let lyric_rect = if side {
                                            Rect::new(
                                                body_w + 3.0,
                                                12.0,
                                                target_w - body_w - 15.0,
                                                target_h - 24.0,
                                            )
                                        } else {
                                            Rect::new(
                                                12.0,
                                                self.now_height() - 3.0,
                                                target_w - 24.0,
                                                244.0,
                                            )
                                        };
                                        self.lyric_panel(c, t, lyric_rect, &mut hits);
                                    }
                                }
                                Page::Inbox => self.inbox(c, t, body_w, &mut hits),
                                Page::Tools => self.tools(c, t, body_w, &mut hits),
                                Page::Apps => self.apps(c, t, body_w, &mut hits),
                                Page::Calls => self.calls(c, t, body_w, &mut hits),
                                Page::Outputs => self.outputs(c, t, body_w, &mut hits),
                                Page::Bluetooth => self.bluetooth(c, t, body_w, &mut hits),
                                Page::Downloads => self.downloads(c, t, body_w, &mut hits),
                            });
                        });
                        if !self.data.message.is_empty() {
                            c.text(
                                &self.data.message,
                                Rect::new(14.0, self.height() - 25.0, body_w - 28.0, 21.0),
                                12.0,
                                t.danger,
                                true,
                                true,
                            );
                        }
                    }));
                });
                if !interactive {
                    hits.clear();
                } else if dx.abs() > 0.05 {
                    for hit in &mut hits {
                        hit.rect.x += dx;
                        match &mut hit.action {
                            Action::Volume(r) | Action::Seek(r) => r.x += dx,
                            _ => {}
                        }
                    }
                }
            }
        });
        hits
    }

    fn compact(&self, c: &Canvas, t: Theme, w: f32, h: f32) {
        let y = ((h - 44.0) / 2.0).clamp(0.0, 6.0);
        let right = if let Some(device) = self.headset() {
            device_icon(c, device, w - 56.0, y + 13.0, t.accent);
            c.text(
                &format!("{}%", device.percent),
                Rect::new(w - 37.0, y + 7.0, 32.0, 30.0),
                12.5,
                if device.percent < 25 {
                    t.danger
                } else {
                    t.text
                },
                true,
                true,
            );
            66.0
        } else {
            11.0
        };
        let right =
            if let Some(percent) = self.data.battery.percent.filter(|_| self.settings.battery) {
                c.battery(
                    w - right - 63.0,
                    y + 15.5,
                    percent,
                    self.data.battery.plugged,
                    t,
                );
                c.text(
                    &format!("{percent}%"),
                    Rect::new(w - right - 37.0, y + 7.0, 42.0, 30.0),
                    12.0,
                    t.muted,
                    false,
                    true,
                );
                right + 68.0
            } else {
                right
            };
        let (symbol, text, color) = if let Some(call) = self.data.calls.first() {
            (
                "☎",
                format!(
                    "{} · {}",
                    call.app,
                    if call.incoming {
                        "Incoming"
                    } else {
                        self.call_duration
                    }
                ),
                t.positive,
            )
        } else if self.timer_active {
            ("◷", self.timer.to_owned(), t.accent)
        } else if self.data.media.playing {
            ("", self.data.media.title.clone(), t.accent)
        } else if !self.data.downloads.is_empty() {
            (
                "↓",
                format!("{} downloading", self.data.downloads.len()),
                t.accent,
            )
        } else {
            ("", self.clock.to_owned(), t.accent)
        };
        let playing = self.data.media.playing && self.data.calls.is_empty() && !self.timer_active;
        if playing {
            c.disc(
                Rect::new(10.0, y + 6.0, 32.0, 32.0),
                t.accent,
                self.disc_angle,
            );
        } else if !symbol.is_empty() {
            c.text(
                symbol,
                Rect::new(10.0, y + 5.0, 31.0, 34.0),
                21.0,
                color,
                true,
                true,
            );
        } else {
            c.circle(13.0, y + 17.0, 10.0, t.accent);
        }
        let left = if playing || !symbol.is_empty() {
            47.0
        } else {
            31.0
        };
        let available = (w - right - left - 2.0).max(18.0);
        if self.inline_lyrics() && available >= 215.0 {
            let title_width = 120.0f32.min(available * 0.31);
            c.text(
                &text,
                Rect::new(left, y + 5.0, title_width, 34.0),
                13.5,
                t.text,
                true,
                false,
            );
            let separator = left + title_width + 5.0;
            c.line(
                separator,
                y + 12.0,
                separator,
                y + 32.0,
                1.0,
                with_alpha(t.muted, 100),
            );
            let lyric = Rect::new(
                separator + 10.0,
                y + 3.0,
                (w - right - separator - 15.0).max(1.0),
                38.0,
            );
            c.clip(lyric, || {
                let scroll = self.lyric_scroll;
                let first = scroll.floor().max(0.0) as usize;
                for (index, line) in self.lyrics.lines().iter().enumerate().skip(first).take(2) {
                    let distance = index as f32 - scroll;
                    let alpha = ((1.0 - distance.abs()).clamp(0.0, 1.0) * 255.0) as u32;
                    c.text(
                        if line.text.is_empty() {
                            "♫"
                        } else {
                            &line.text
                        },
                        Rect::new(lyric.x, lyric.y + distance * 35.0, lyric.w, lyric.h),
                        15.0,
                        with_alpha(t.accent, alpha),
                        true,
                        false,
                    );
                }
            });
            return;
        }
        let show_eq = playing && !self.inline_lyrics() && available >= 92.0;
        let text_w = if show_eq {
            (available - 24.0).max(18.0)
        } else {
            available
        };
        c.text(
            &text,
            Rect::new(left, y + 5.0, text_w, 34.0),
            if playing { 14.5 } else { 15.0 },
            t.text,
            true,
            false,
        );
        if show_eq {
            let eq_x = left + text_w + 4.0;
            for (i, &level) in self.eq_bars.iter().enumerate() {
                let bh = (3.5 + level.clamp(0.0, 1.0) * 11.5).round();
                let by = y + 22.0 - bh / 2.0;
                c.rounded(
                    Rect::new(eq_x + i as f32 * 4.5, by, 2.5, bh),
                    1.25,
                    t.accent,
                    None,
                );
            }
        }
    }

    fn header(&self, c: &Canvas, t: Theme, w: f32, hits: &mut Vec<Hit>) {
        let label = if self.data.calls.is_empty() {
            self.clock
        } else {
            "Call active"
        };
        let dot = if self.data.calls.is_empty() {
            t.text
        } else {
            t.positive
        };
        if t.wave {
            let lamp = if self.data.calls.is_empty() { t.accent } else { t.positive };
            c.circle(8.0, 13.5, 21.0, with_alpha(lamp, 30));
            c.circle(12.0, 17.5, 13.0, with_alpha(lamp, 70));
            c.circle(14.0, 19.5, 9.0, lamp);
        } else if t.rose {
            let lamp = if self.data.calls.is_empty() { t.accent } else { t.positive };
            c.circle(9.0, 14.5, 19.0, with_alpha(lamp, 45));
            c.circle(13.5, 19.0, 10.0, lamp);
        } else if t.pirate && self.data.calls.is_empty() {
            skull(c, 18.0, 23.0, 8.0, t.text, t.background);
        } else {
            c.circle(13.0, 18.5, 11.0, with_alpha(dot, 60));
            c.circle(16.0, 21.5, 5.0, dot);
        }
        c.text(
            label,
            Rect::new(29.0, 8.0, 116.0, 31.0),
            16.5,
            t.text,
            true,
            false,
        );
        if t.ornate && self.data.calls.is_empty() {
            let end = 29.0 + c.measure(label, 16.5, true);
            sparkle(c, end + 14.0, 23.5, 6.5, t.accent);
        }
        if t.wave && self.data.calls.is_empty() {
            let end = 29.0 + c.measure(label, 16.5, true);
            wave_bars(c, end + 9.0, 23.5, t.accent);
        }
        if !self.data.calls.is_empty() {
            hits.push(Hit {
                rect: Rect::new(8.0, 6.0, 132.0, 32.0),
                action: Action::Page(Page::Calls),
            });
        }
        let mut right = w - 49.0;
        if let Some(percent) = self.data.battery.percent.filter(|_| self.settings.battery) {
            let text = format!("{percent}%");
            let tw = c.measure(&text, 13.0, true);
            right -= tw + 2.0;
            c.text_left(&text, right, 9.0, 30.0, 13.0, t.text, true);
            right -= 30.0;
            c.battery(right, 18.5, percent, self.data.battery.plugged, t);
            right -= 14.0;
        }
        if let Some(device) = self.headset() {
            let text = format!("{}%", device.percent);
            let tw = c.measure(&text, 13.0, true);
            right -= tw;
            let color = if device.percent < 25 { t.danger } else { t.text };
            c.text_left(&text, right, 9.0, 30.0, 13.0, color, true);
            right -= 24.0;
            device_icon(c, device, right, 16.0, if t.ornate { t.accent } else { t.text });
            hits.push(Hit {
                rect: Rect::new(right - 4.0, 8.0, tw + 32.0, 32.0),
                action: Action::Page(Page::Bluetooth),
            });
        }
        let gear = Rect::new(w - 37.0, 10.0, 27.0, 27.0);
        if !t.pirate {
            self.pill(c, t, gear, false);
        }
        if t.wave {
            let (gx, gy) = (gear.x + 13.5, gear.y + 13.5);
            c.circle(gear.x - 3.0, gear.y - 3.0, 33.0, with_alpha(t.accent, 22));
            c.ring(gx, gy, 16.0, 16.0, 0.0, 0.8, with_alpha(t.accent, 90));
            c.ring(gx, gy, 13.0, 13.0, 0.0, 1.0, with_alpha(t.accent, 190));
            sparkle(c, gx + 12.0, gy - 11.0, 2.5, t.accent);
        }
        if t.pirate {
            compass(c, gear.x + 13.5, gear.y + 13.5, 16.0, t.accent);
        } else {
            c.icon(
                '\u{e713}',
                gear,
                if t.ornate { 17.0 } else { 14.0 },
                if t.ornate { t.accent } else { t.text },
            );
        }
        hits.push(Hit {
            rect: gear,
            action: Action::Settings,
        });

        let tabw = (w - 23.0) / 4.0;
        let tabs = [
            (Page::Now, "Now"),
            (Page::Inbox, "Inbox"),
            (Page::Tools, "Tools"),
            (Page::Apps, "Apps"),
        ];
        c.rounded(
            Rect::new(10.0, 48.0, w - 20.0, 37.0),
            18.5,
            with_alpha(t.text, 13),
            Some(with_alpha(t.text, 14)),
        );
        if t.pirate {
            c.rounded(Rect::new(10.0, 48.0, w - 20.0, 37.0), 9.0, 0xff1f3147, Some(0xff4d6178));
        }
        let indicator_x = 13.0 + self.tab_pos.clamp(0.0, 3.0) * tabw;
        let indicator = Rect::new(indicator_x, 51.0, tabw - 3.0, 31.0);
        if t.ornate {
            c.rounded(indicator, 9.0, t.accent, Some(t.text));
            let middle = indicator.y + indicator.h / 2.0;
            laurel(c, indicator.x + 13.0, middle, 1.0, t.card);
            laurel(c, indicator.x + indicator.w - 13.0, middle, -1.0, t.card);
        } else if t.rose {
            c.rounded(indicator, 15.5, 0xff5c1524, Some(SILVER));
            c.rounded(Rect::new(indicator.x + 2.0, indicator.y + 2.0, indicator.w - 4.0, indicator.h * 0.45), 8.0, 0x14ffffff, None);
            let (rx, ry) = (indicator.x + indicator.w - 7.0, indicator.y + indicator.h - 4.0);
            leaf(c, rx - 3.0, ry + 1.0, 2.7, 9.0, SILVER);
            leaf(c, rx + 2.0, ry - 3.0, -0.5, 8.0, SILVER);
            rose(c, rx, ry, 5.5, 0xffb9b0b4, 0xff5a5256);
        } else if t.pirate {
            banner(c, indicator, t.accent);
        } else if t.wave {
            glow(c, indicator, 10.0, t.accent);
            c.rounded(indicator, 10.0, 0xff174356, Some(t.accent));
            // Swirls on the left, a butterfly breaking out on the right.
            let (l, bottom) = (indicator.x, indicator.y + indicator.h);
            let trail = with_alpha(t.accent, 120);
            c.arc(l - 2.0, bottom - 15.0, 16.0, 25.0, 70.0, 0.9, trail);
            c.arc(l + 3.0, bottom - 11.0, 8.0, 0.0, 110.0, 0.8, trail);
            sparkle(c, l + 9.0, indicator.y + 8.0, 2.6, t.text);
            butterfly(c, l + indicator.w - 13.0, indicator.y + 13.0, 11.0, t.accent);
        } else {
            c.rounded(
                indicator,
                15.5,
                with_alpha(t.text, 30),
                Some(with_alpha(t.text, 34)),
            );
        }
        for (i, (page, label)) in tabs.into_iter().enumerate() {
            let active = self.page == page
                || (page == Page::Now && self.page == Page::Outputs)
                || (page == Page::Tools && [Page::Bluetooth, Page::Downloads].contains(&self.page));
            let rect = Rect::new(13.0 + i as f32 * tabw, 51.0, tabw - 3.0, 31.0);
            let hover = self.hover_weight(rect);
            if !active && hover > 0.02 {
                c.rounded(
                    rect,
                    15.5,
                    with_alpha(t.text, (16.0 * hover).round() as u32),
                    None,
                );
            }
            let color = if active && (t.ornate || t.pirate) {
                t.background
            } else if active {
                t.text
            } else {
                with_alpha(t.text, 215)
            };
            if page == Page::Inbox && !self.data.notifications.is_empty() {
                let count = self.data.notifications.len().min(99).to_string();
                let label_w = c.measure(label, 13.0, active);
                let badge_w = (c.measure(&count, 11.0, true) + 9.0).max(18.0);
                let x = rect.x + (rect.w - label_w - 6.0 - badge_w) / 2.0;
                c.text_left(label, x, rect.y, rect.h, 13.0, color, active);
                let badge = Rect::new(x + label_w + 6.0, rect.y + 7.0, badge_w, 17.0);
                let (fill, ink) = if t.ornate {
                    (0xfff0c470, t.background)
                } else if t.rose {
                    (0xff9d1f36, t.text)
                } else if t.pirate {
                    (0xff9c2f2a, t.text)
                } else if t.wave {
                    (0xff6a5fd0, t.text)
                } else {
                    (with_alpha(t.text, 30), t.text)
                };
                if t.pirate {
                    seal(c, badge.x + badge.w / 2.0, badge.y + badge.h / 2.0, 11.0, fill);
                } else {
                    c.rounded(badge, 8.5, fill, None);
                }
                c.text(&count, badge, 11.0, ink, true, true);
            } else {
                c.text(label, rect, 13.0, color, active, true);
            }
            hits.push(Hit {
                rect,
                action: Action::Page(page),
            });
        }
    }

    /// The translucent capsule behind every button.
    fn pill(&self, c: &Canvas, t: Theme, rect: Rect, active: bool) {
        let hover = self.hover_weight(rect);
        let (fill, stroke) = if active { (44.0, 60.0) } else { (18.0, 22.0) };
        c.rounded(
            rect,
            rect.h / 2.0,
            with_alpha(t.text, (fill + 18.0 * hover).round() as u32),
            Some(with_alpha(t.text, (stroke + 30.0 * hover).round() as u32)),
        );
    }

    fn hover_weight(&self, rect: Rect) -> f32 {
        let key = hit_key(self.page, rect);
        self.hover_weights.get(&key).copied().unwrap_or_else(|| {
            if rect.contains(self.pointer.0, self.pointer.1) {
                1.0
            } else {
                0.0
            }
        })
    }

    fn button(
        &self,
        c: &Canvas,
        t: Theme,
        hits: &mut Vec<Hit>,
        rect: Rect,
        label: &str,
        action: Action,
        active: bool,
        color: Option<u32>,
    ) {
        self.pill(c, t, rect, active);
        c.text(
            label,
            rect,
            13.0,
            color.unwrap_or(t.text),
            active,
            true,
        );
        hits.push(Hit { rect, action });
    }

    fn card(c: &Canvas, t: Theme, rect: Rect) {
        c.rounded(
            rect,
            16.0,
            with_alpha(t.card, 226),
            Some(with_alpha(t.border, 130)),
        );
    }

    fn hover_card(&self, c: &Canvas, t: Theme, rect: Rect) {
        Self::card(c, t, rect);
        let hover = self.hover_weight(rect);
        if hover > 0.02 {
            c.rounded(
                rect,
                16.0,
                with_alpha(t.accent, (22.0 * hover).round() as u32),
                Some(with_alpha(t.accent, (90.0 * hover).round() as u32)),
            );
        }
    }

    fn now(&self, c: &Canvas, t: Theme, w: f32, hits: &mut Vec<Hit>) {
        let mut y = Self::HEADER;
        if self.settings.media {
            self.player(c, t, w, y, hits);
            y += 160.0;
        }
        if self.settings.audio {
            self.volume(c, t, w, y, hits);
        }
    }

    fn player(&self, c: &Canvas, t: Theme, w: f32, y: f32, hits: &mut Vec<Hit>) {
        if t.rose {
            self.rose_player(c, t, w, y, hits);
            return;
        }
        if t.wave {
            self.wave_player(c, t, w, y, hits);
            return;
        }
        if t.pirate {
            self.pirate_player(c, t, w, y, hits);
            return;
        }
        let card = Rect::new(10.0, y, w - 20.0, 152.0);
        Self::card(c, t, card);
        c.backdrop(card, 16.0, with_alpha(t.card, if t.ornate { 225 } else { 168 }));
        if t.ornate {
            corners(c, card, with_alpha(t.accent, 170));
        }

        let track = &self.data.media;
        let available = !track.title.is_empty();
        if t.ornate {
            constellation(c, w - 100.0, y + 16.0, t.accent);
            let (cx, cy) = (69.0, y + 57.0);
            c.cover(
                Rect::new(cx - 37.0, cy - 37.0, 74.0, 74.0),
                37.0,
                with_alpha(t.text, 24),
                t.muted,
            );
            c.ring(cx, cy, 39.0, 39.0, 0.0, 2.0, t.accent);
            c.ring(cx, cy, 43.0, 43.0, 0.0, 0.8, with_alpha(t.accent, 150));
            c.ring(cx, cy, 47.0, 22.0, -38.0, 0.9, with_alpha(t.accent, 170));
            for (dx, dy, size) in [(-32.0, -30.0, 4.0), (39.0, -37.0, 4.5), (33.0, 31.0, 5.0), (-40.0, 33.0, 3.5)] {
                sparkle(c, cx + dx, cy + dy, size, t.text);
            }
        } else {
            c.cover(
                Rect::new(24.0, y + 13.0, 90.0, 90.0),
                9.0,
                with_alpha(t.text, 24),
                t.muted,
            );
        }
        c.text(
            if available {
                &track.title
            } else {
                "No media playing"
            },
            Rect::new(126.0, y + 13.0, w - 150.0, 27.0),
            17.5,
            if t.ornate { t.accent } else { t.text },
            true,
            false,
        );
        let artist = if available {
            track.artist.as_str()
        } else {
            "Open a music app"
        };
        let app = if available { track.app.as_str() } else { "" };
        let spotify = app == "Spotify";
        let app_w = if app.is_empty() {
            0.0
        } else {
            (c.measure(app, 12.0, false) + if spotify { 18.0 } else { 0.0 })
                .min((w - 144.0) * 0.5)
        };
        let max_artist = (w - 144.0 - app_w - 13.0).max(40.0);
        let artist_w = (c.measure(artist, 13.0, false) + 6.0).min(max_artist);
        c.text(
            artist,
            Rect::new(126.0, y + 40.0, artist_w, 21.0),
            13.0,
            t.muted,
            false,
            false,
        );
        if !app.is_empty() {
            let mut x = 126.0 + artist_w + 7.0;
            if spotify {
                c.spotify(x, y + 44.0, 13.0, t.muted, t.card);
                x += 18.0;
            }
            c.text(
                app,
                Rect::new(x - 2.0, y + 40.0, (w - 18.0 - x).max(0.0), 21.0),
                12.0,
                t.muted,
                false,
                false,
            );
        }

        let center = y + 84.0;
        for (x, forward, command) in [
            (140.0, false, Command::Previous),
            (220.0, true, Command::Next),
        ] {
            let rect = Rect::new(x - 15.0, center - 15.0, 30.0, 30.0);
            let hover = self.hover_weight(rect);
            if hover > 0.02 {
                c.circle(
                    rect.x,
                    rect.y,
                    rect.w,
                    with_alpha(t.text, (28.0 * hover).round() as u32),
                );
            }
            if t.ornate {
                c.ring(x, center, 15.0, 15.0, 0.0, 1.4, t.accent);
                c.ring(x, center, 12.0, 12.0, 0.0, 0.7, with_alpha(t.accent, 110));
            }
            let ink = if t.ornate { t.accent } else { t.text };
            c.skip(x, center, forward, ink);
            hits.push(Hit {
                rect,
                action: Action::Command(command),
            });
        }
        let play = Rect::new(162.0, center - 18.0, 36.0, 36.0);
        let grow = 1.5 * self.hover_weight(play);
        if t.ornate {
            for i in 0..6 {
                let d = 52.0 - i as f32 * 3.0;
                c.circle(180.0 - d / 2.0, center - d / 2.0, d, 0x12ffd98a);
            }
            sparkle(c, 180.0, center, 24.5, t.accent);
            c.circle(play.x + 2.0 - grow, play.y + 2.0 - grow, play.w - 4.0 + grow * 2.0, t.accent);
            c.ring(180.0, center, 19.0, 19.0, 0.0, 1.0, t.text);
            sparkle(c, 180.0, center, 16.0, 0x90fff6da);
        } else {
            c.circle(
                play.x - grow,
                play.y - grow,
                play.w + grow * 2.0,
                t.text,
            );
        }
        if track.playing {
            for x in [175.0, 181.5] {
                c.rounded(Rect::new(x, center - 7.0, 3.5, 14.0), 1.2, t.background, None);
            }
        } else {
            c.triangle(
                [
                    (176.0, center - 7.5),
                    (188.0, center),
                    (176.0, center + 7.5),
                ],
                t.background,
            );
        }
        hits.push(Hit {
            rect: play,
            action: Action::Command(Command::PlayPause),
        });

        if self.settings.lyrics_enabled {
            let rect = Rect::new(w - 92.0, center - 13.5, 68.0, 27.0);
            let ink = t.text;
            self.pill(c, t, rect, self.lyrics_visible);
            c.icon(
                '\u{e720}',
                Rect::new(rect.x + 9.0, rect.y, 16.0, rect.h),
                13.0,
                ink,
            );
            c.text(
                "Lyrics",
                Rect::new(rect.x + 24.0, rect.y, 40.0, rect.h),
                12.5,
                ink,
                true,
                true,
            );
            hits.push(Hit {
                rect,
                action: Action::ToggleLyrics,
            });
        }

        let timeline = Rect::new(24.0, y + 107.0, w - 48.0, 22.0);
        let duration = track.duration_ms;
        let position = if let Some(preview) = self.seek_preview {
            (preview * duration as f32).round() as u64
        } else {
            track.position()
        };
        let ratio = if let Some(preview) = self.seek_preview {
            preview.clamp(0.0, 1.0)
        } else if duration > 0 {
            (position as f32 / duration as f32).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let hover = if self.seek_preview.is_some() {
            1.0
        } else if duration > 0 {
            self.hover_weight(timeline)
        } else {
            0.0
        };
        Self::slider(c, t, timeline, ratio, hover, duration > 0);
        if duration > 0 {
            hits.push(Hit {
                rect: timeline,
                action: Action::Seek(timeline),
            });
        }
        c.text(
            &media_time(position),
            Rect::new(21.0, y + 124.0, 70.0, 18.0),
            10.5,
            t.muted,
            false,
            false,
        );
        let total = if duration > 0 {
            media_time(duration)
        } else {
            "–:––".into()
        };
        let total_w = c.measure(&total, 10.5, false);
        c.text_left(
            &total,
            w - 24.0 - total_w,
            y + 124.0,
            18.0,
            10.5,
            t.muted,
            false,
        );
    }

    fn slider(c: &Canvas, t: Theme, r: Rect, ratio: f32, hover: f32, knob: bool) {
        let middle = r.y + r.h / 2.0;
        let bar = 3.6 + 1.2 * hover;
        if t.pirate {
            let groove = Rect::new(r.x - 1.0, middle - 4.5, r.w + 2.0, 9.0);
            c.rounded(groove, 4.5, 0xff101a27, Some(0xff8a6a32));
        }
        if t.rose {
            c.rounded(Rect::new(r.x, middle - 3.0, r.w, 6.0), 3.0, 0xff0c0608, Some(with_alpha(SILVER, 150)));
            if ratio > 0.0 {
                c.rounded(Rect::new(r.x + 1.0, middle - 2.0, ((r.w - 2.0) * ratio).max(4.0), 4.0), 2.0, t.accent, None);
            }
            if knob {
                let x = r.x + 6.0 + (r.w - 12.0) * ratio;
                let radius = 6.0 + hover;
                c.circle(x - radius, middle - radius, radius * 2.0, 0xffc9c2c6);
                c.circle(x - radius + 1.8, middle - radius + 1.8, radius * 2.0 - 3.6, 0xffb3263e);
                c.circle(x - 2.6, middle - 3.2, 3.0, 0xb0ffd6dd);
            }
            return;
        }
        if t.wave {
            Self::crystal_slider(c, t, r, ratio, hover, knob);
            return;
        }
        if !t.pirate {
            c.rounded(
                Rect::new(r.x, middle - bar / 2.0, r.w, bar),
                bar / 2.0,
                with_alpha(t.text, 46),
                None,
            );
        }
        if ratio > 0.0 {
            c.rounded(
                Rect::new(r.x, middle - bar / 2.0, (r.w * ratio).max(bar), bar),
                bar / 2.0,
                if t.ornate || t.wave || t.pirate { t.accent } else { t.text },
                None,
            );
        }
        if knob && t.pirate {
            let x = r.x + 8.0 + (r.w - 16.0) * ratio;
            let radius = 8.0 + hover;
            c.circle(x - radius, middle - radius, radius * 2.0, t.accent);
            c.ring(x, middle, radius, radius, 0.0, 1.2, t.text);
            anchor(c, x, middle, 9.0, t.background);
        } else if knob && t.ornate {
            let x = r.x + 5.5 + (r.w - 11.0) * ratio;
            c.circle(x - 6.0, middle - 6.0, 12.0, 0x40a8d8ff);
            sparkle(c, x, middle, 9.0 + 2.0 * hover, 0xffbfe4ff);
            sparkle(c, x, middle, 5.0, 0xffffffff);
        } else if knob {
            let size = 11.0 + 2.0 * hover;
            let x = r.x + (r.w - size) * ratio;
            c.circle(x - 1.5, middle - size / 2.0 - 1.5, size + 3.0, with_alpha(t.text, 60));
            c.circle(x, middle - size / 2.0, size, t.text);
        }
    }

    fn pirate_player(&self, c: &Canvas, t: Theme, w: f32, y: f32, hits: &mut Vec<Hit>) {
        let card = Rect::new(10.0, y, w - 20.0, 152.0);
        c.rounded(card, 9.0, 0xff213650, Some(0xff4d6178));
        // Faint sea chart behind the controls.
        c.clip(card, || {
            let line = with_alpha(t.text, 16);
            compass(c, w - 52.0, y + 30.0, 20.0, line);
            for i in 0..6 {
                let x = 110.0 + i as f32 * 52.0;
                c.line(x, y, x - 46.0, y + 152.0, 0.6, line);
            }
            c.ring(w - 120.0, y + 20.0, 46.0, 17.0, -14.0, 0.8, line);
            c.ring(150.0, y + 140.0, 60.0, 20.0, 8.0, 0.8, line);
            swell(c, w - 108.0, y + 63.0, 94.0, 0xff5a7594);
            swell(c, 36.0, y + 143.0, 80.0, 0xff4a6482);
        });
        brackets(c, card, t.accent);

        let track = &self.data.media;
        let available = !track.title.is_empty();
        let (cx, cy) = (69.0, y + 57.0);
        compass(c, cx, cy, 52.0, 0xffb8914c);
        c.circle(cx - 43.0, cy - 43.0, 86.0, 0xff5a4322);
        c.ring(cx, cy, 43.0, 43.0, 0.0, 1.6, t.accent);
        c.cover(Rect::new(cx - 38.0, cy - 38.0, 76.0, 76.0), 38.0, 0xff2c4460, t.muted);
        c.ring(cx, cy, 39.0, 39.0, 0.0, 2.4, t.accent);

        c.set_ornate(true);
        c.text(
            if available { &track.title } else { "No media playing" },
            Rect::new(128.0, y + 12.0, w - 150.0, 30.0),
            19.5,
            t.text,
            true,
            false,
        );
        c.set_ornate(false);
        let mut x = 130.0;
        if track.app == "Spotify" {
            c.spotify(x, y + 45.0, 13.0, t.muted, 0xff213650);
            x += 18.0;
        }
        c.text(
            if available { &track.artist } else { "Open a music app" },
            Rect::new(x - 2.0, y + 41.0, w - 16.0 - x, 21.0),
            13.0,
            t.muted,
            false,
            false,
        );

        let center = y + 83.0;
        let wide = w >= 385.0;
        let (side_w, previous_x, play_x, next_x, lyrics_w) = if wide {
            (52.0, 128.0, 210.0, 240.0, 70.0)
        } else {
            (38.0, 122.0, 182.0, 204.0, 66.0)
        };
        for (left, forward, command) in [
            (previous_x, false, Command::Previous),
            (next_x, true, Command::Next),
        ] {
            let rect = Rect::new(left, center - 13.5, side_w, 27.0);
            self.brass(c, rect, 13.5);
            let middle = rect.x + rect.w / 2.0;
            // The emblem sits on the outer side of the arrows when there is room.
            let arrows = if !wide {
                middle
            } else if forward {
                middle - 8.0
            } else {
                middle + 8.0
            };
            let side = if forward { 1.0 } else { -1.0 };
            for offset in [-4.5, 3.5] {
                let at = arrows + offset;
                c.triangle(
                    [(at - 4.0 * side, center - 5.0), (at + 4.0 * side, center), (at - 4.0 * side, center + 5.0)],
                    BRASS_INK,
                );
            }
            if wide && forward {
                skull(c, middle + 13.0, center - 0.5, 6.0, BRASS_INK, t.accent);
            } else if wide {
                anchor(c, middle - 13.0, center, 13.0, BRASS_INK);
            }
            hits.push(Hit {
                rect,
                action: Action::Command(command),
            });
        }

        let play = Rect::new(play_x - 18.0, center - 18.0, 36.0, 36.0);
        let grow = 1.2 * self.hover_weight(play);
        wheel(c, play_x, center, 16.0 + grow, 0xffc9a255);
        c.circle(play_x - 14.0 - grow, center - 14.0 - grow, 28.0 + grow * 2.0, t.accent);
        c.ring(play_x, center, 11.0, 11.0, 0.0, 1.0, 0xff8a6a32);
        if track.playing {
            for x in [play_x - 5.0, play_x + 1.5] {
                c.rounded(Rect::new(x, center - 6.0, 3.5, 12.0), 1.2, BRASS_INK, None);
            }
        } else {
            c.triangle(
                [(play_x - 4.0, center - 6.5), (play_x + 7.0, center), (play_x - 4.0, center + 6.5)],
                BRASS_INK,
            );
        }
        hits.push(Hit {
            rect: play,
            action: Action::Command(Command::PlayPause),
        });

        if self.settings.lyrics_enabled {
            let rect = Rect::new(w - 21.0 - lyrics_w, center - 13.5, lyrics_w, 27.0);
            self.brass(c, rect, 13.5);
            if self.lyrics_visible {
                c.rounded(Rect::new(rect.x + 3.0, rect.y + 3.0, rect.w - 6.0, rect.h - 6.0), 10.5, 0, Some(BRASS_INK));
            }
            scroll_icon(c, rect.x + 15.0, center, BRASS_INK, t.accent);
            c.text(
                "Lyrics",
                Rect::new(rect.x + 22.0, rect.y, rect.w - 26.0, rect.h),
                12.5,
                BRASS_INK,
                true,
                true,
            );
            hits.push(Hit {
                rect,
                action: Action::ToggleLyrics,
            });
        }

        let timeline = Rect::new(24.0, y + 108.0, w - 48.0, 22.0);
        let duration = track.duration_ms;
        let position = match self.seek_preview {
            Some(preview) => (preview * duration as f32).round() as u64,
            None => track.position(),
        };
        let ratio = match self.seek_preview {
            Some(preview) => preview.clamp(0.0, 1.0),
            None if duration > 0 => (position as f32 / duration as f32).clamp(0.0, 1.0),
            None => 0.0,
        };
        let hover = if duration > 0 { self.hover_weight(timeline) } else { 0.0 };
        Self::slider(c, t, timeline, ratio, hover, duration > 0);
        if duration > 0 {
            hits.push(Hit {
                rect: timeline,
                action: Action::Seek(timeline),
            });
        }
        let row = y + 128.0;
        c.text(&media_time(position), Rect::new(21.0, row, 60.0, 18.0), 11.0, t.muted, false, false);
        c.text(&track.app, Rect::new(90.0, row, w - 180.0, 18.0), 12.0, t.muted, false, true);
        let total = if duration > 0 { media_time(duration) } else { "–:––".into() };
        let total_w = c.measure(&total, 11.0, false);
        c.text_left(&total, w - 24.0 - total_w, row, 18.0, 11.0, t.muted, false);
    }

    /// Brass plate with a bright upper half, used for the pirate buttons.
    fn brass(&self, c: &Canvas, rect: Rect, radius: f32) {
        let hover = self.hover_weight(rect);
        c.rounded(rect, radius, 0xffc9a255, Some(0xff6e5326));
        let inner = Rect::new(rect.x + 2.0, rect.y + 2.0, rect.w - 4.0, rect.h - 4.0);
        c.rounded(inner, radius - 2.0, 0xffdcbb70, Some(0xfff6e2a6));
        c.rounded(inner, radius - 2.0, with_alpha(0xffffffff, (40.0 * hover) as u32), None);
    }

    fn pirate_volume(&self, c: &Canvas, t: Theme, w: f32, y: f32, hits: &mut Vec<Hit>) {
        c.rounded(Rect::new(10.0, y, w - 20.0, 80.0), 9.0, 0xff213650, Some(0xff4d6178));
        let volume = self.data.audio.volume.unwrap_or(0);
        c.text(
            &format!("Volume {volume}%"),
            Rect::new(21.0, y + 9.0, 104.0, 27.0),
            14.0,
            t.text,
            true,
            false,
        );
        let output = if self.data.audio.output.name.is_empty() {
            "Output device"
        } else {
            &self.data.audio.output.name
        };
        let picker = Rect::new(136.0, y + 10.0, w - 154.0, 25.0);
        plaque(c, picker);
        let name_w = picker.w - 30.0;
        let size = (12.0 * name_w / (c.measure(output, 12.0, false) + 6.0)).clamp(10.0, 12.0);
        c.text(
            output,
            Rect::new(picker.x + 9.0, picker.y, name_w, picker.h),
            size,
            BRASS_INK,
            false,
            true,
        );
        c.icon('\u{e70d}', Rect::new(picker.x + picker.w - 21.0, picker.y, 13.0, picker.h), 8.5, BRASS_INK);
        hits.push(Hit {
            rect: picker,
            action: Action::Page(Page::Outputs),
        });

        let row = y + 55.0;
        c.icon('\u{e767}', Rect::new(22.0, row - 11.0, 22.0, 22.0), 16.0, t.accent);
        let slider = Rect::new(52.0, row - 15.0, w - 162.0, 30.0);
        Self::slider(c, t, slider, volume as f32 / 100.0, self.hover_weight(slider), true);
        hits.push(Hit {
            rect: slider,
            action: Action::Volume(slider),
        });
        let mute = Rect::new(w - 96.0, row - 15.0, 72.0, 30.0);
        let fill = if self.data.audio.muted { 0xff7a2e2a } else { 0xff2c4460 };
        c.rounded(mute, 15.0, fill, Some(0xff5d7490));
        skull(c, mute.x + 18.0, row - 0.5, 7.0, t.text, fill);
        c.line(mute.x + 11.0, row - 8.0, mute.x + 25.0, row + 8.0, 1.6, t.text);
        c.text("Mute", Rect::new(mute.x + 29.0, mute.y, mute.w - 32.0, mute.h), 12.5, t.text, false, true);
        hits.push(Hit {
            rect: mute,
            action: Action::Command(Command::ToggleMute),
        });
    }

    fn crystal_slider(c: &Canvas, t: Theme, r: Rect, ratio: f32, hover: f32, knob: bool) {
        let middle = r.y + r.h / 2.0;
        let bar = 6.0 + hover;
        c.rounded(
            Rect::new(r.x, middle - bar / 2.0, r.w, bar),
            bar / 2.0,
            with_alpha(t.text, 34),
            Some(with_alpha(t.text, 44)),
        );
        let filled = r.w * ratio;
        if filled > 1.0 {
            // Cyan at the start, violet by the knob.
            let steps = (filled / 4.0).ceil() as usize;
            for i in 0..steps {
                let from = r.x + filled * i as f32 / steps as f32;
                let to = r.x + filled * (i + 1) as f32 / steps as f32;
                let tone = blend(t.accent, VIOLET, (i as f32 / steps as f32).powi(2));
                c.line(from, middle, to, middle, bar - 0.5, tone);
            }
        }
        if knob {
            let x = r.x + 6.0 + (r.w - 12.0) * ratio;
            let (rx, ry) = (6.5 + hover, 10.5 + hover);
            c.circle(x - 11.0, middle - 11.0, 22.0, with_alpha(t.accent, 34));
            c.circle(x - 8.0, middle - 8.0, 16.0, with_alpha(VIOLET, 60));
            let (top, bottom) = ((x, middle - ry), (x, middle + ry));
            let (ul, ll) = ((x - rx, middle - ry * 0.35), (x - rx, middle + ry * 0.35));
            let (ur, lr) = ((x + rx, middle - ry * 0.35), (x + rx, middle + ry * 0.35));
            c.polygon(&[top, ur, lr, bottom, ll, ul], 0xffa9b8ff);
            c.polygon(&[top, (x, middle), ul], 0xffe4fbff);
            c.polygon(&[ul, (x, middle), ll], 0xffa8ecfa);
            c.polygon(&[ll, (x, middle), bottom], 0xff7fcdf0);
            c.polygon(&[top, ur, (x, middle)], 0xffc9d2ff);
        }
    }

    /// Glassy tile with a soft rim, used for the resonant theme's buttons.
    fn glass(&self, c: &Canvas, t: Theme, rect: Rect, radius: f32, tint: u32) {
        let hover = self.hover_weight(rect);
        c.rounded(rect, radius, with_alpha(tint, (30.0 + 30.0 * hover) as u32), Some(with_alpha(tint, (80.0 + 70.0 * hover) as u32)));
        c.line(rect.x + radius, rect.y + 2.0, rect.x + rect.w - radius, rect.y + 2.0, 0.8, with_alpha(t.text, 45));
    }

    fn wave_player(&self, c: &Canvas, t: Theme, w: f32, y: f32, hits: &mut Vec<Hit>) {
        let card = Rect::new(10.0, y, w - 20.0, 152.0);
        glow(c, card, 12.0, t.accent);
        c.rounded(card, 12.0, 0xff14243c, Some(with_alpha(t.accent, 120)));
        c.clip_rounded(card, 12.0, || {
            // Soft night-sky light behind the constellation.
            for i in 0..9 {
                let d = 190.0 - i as f32 * 18.0;
                c.circle(w - 110.0 - d / 2.0, y + 20.0 - d / 2.0, d, 0x075a7ce0);
            }
            constellation(c, w - 168.0, y + 4.0, t.accent);
            constellation(c, w - 104.0, y + 22.0, VIOLET);
            for i in 0..34 {
                let x = 22.0 + ((i * 89) % 367) as f32 * (w - 44.0) / 367.0;
                let sy = y + 8.0 + ((i * 53) % 71) as f32;
                c.circle(x, sy, if i % 5 == 0 { 1.8 } else { 1.0 }, with_alpha(t.text, 70));
            }
        });
        filigree(c, card, with_alpha(t.accent, 130));

        let track = &self.data.media;
        let available = !track.title.is_empty();
        let (cx, cy) = (69.0, y + 56.0);
        for i in 0..6 {
            let d = 108.0 - i as f32 * 5.0;
            c.circle(cx - d / 2.0, cy - d / 2.0, d, 0x0a5fd0f0);
        }
        c.cover(Rect::new(cx - 36.0, cy - 36.0, 72.0, 72.0), 36.0, 0xff23395a, t.muted);
        c.ring(cx, cy, 38.0, 38.0, 0.0, 1.8, t.accent);
        c.ring(cx, cy, 43.0, 43.0, 0.0, 0.7, with_alpha(t.accent, 100));
        c.ring(cx, cy, 51.0, 22.0, -30.0, 1.2, with_alpha(t.accent, 200));
        c.ring(cx, cy, 50.0, 27.0, 32.0, 0.7, with_alpha(VIOLET, 170));
        butterfly(c, 28.0, y + 21.0, 10.0, t.accent);
        butterfly(c, 111.0, y + 92.0, 8.0, VIOLET);
        for (dx, dy, size) in [(33.0, -36.0, 5.0), (-40.0, 30.0, 3.5), (48.0, 4.0, 3.0), (-26.0, 44.0, 2.5)] {
            sparkle(c, cx + dx, cy + dy, size, t.text);
        }
        butterfly(c, w - 43.0, y + 33.0, 20.0, t.accent);
        sparkle(c, w - 20.0, y + 54.0, 3.0, t.text);

        c.text(
            if available { &track.title } else { "No media playing" },
            Rect::new(128.0, y + 12.0, w - 196.0, 30.0),
            19.0,
            t.text,
            true,
            false,
        );
        let mut x = 130.0;
        if track.app == "Spotify" {
            c.spotify(x, y + 45.0, 13.0, t.accent, 0xff14243c);
            x += 18.0;
        }
        c.text(
            if available { &track.artist } else { "Open a music app" },
            Rect::new(x - 2.0, y + 41.0, w - 68.0 - x, 21.0),
            13.0,
            t.muted,
            false,
            false,
        );

        let center = y + 84.0;
        let wide = w >= 385.0;
        let (side_w, previous_x, play_x, next_x, lyrics_w) = if wide {
            (52.0, 128.0, 215.0, 250.0, 58.0)
        } else {
            (36.0, 124.0, 186.0, 212.0, 56.0)
        };
        for (left, forward, command) in [
            (previous_x, false, Command::Previous),
            (next_x, true, Command::Next),
        ] {
            let rect = Rect::new(left, center - 14.5, side_w, 29.0);
            self.glass(c, t, rect, 7.0, t.muted);
            c.skip(rect.x + rect.w / 2.0, center, forward, t.text);
            hits.push(Hit {
                rect,
                action: Action::Command(command),
            });
        }

        let play = Rect::new(play_x - 19.0, center - 19.0, 38.0, 38.0);
        let grow = 1.2 * self.hover_weight(play);
        for i in 0..5 {
            let d = 60.0 - i as f32 * 4.0;
            c.circle(play_x - d / 2.0, center - d / 2.0, d, 0x126fe3f2);
        }
        c.ring(play_x, center, 23.0, 23.0, 0.0, 0.8, with_alpha(t.accent, 120));
        c.circle(play_x - 18.0 - grow, center - 18.0 - grow, 36.0 + grow * 2.0, 0xff174356);
        c.ring(play_x, center, 18.0 + grow, 18.0 + grow, 0.0, 2.0, t.accent);
        for side in [-1.0, 1.0] {
            let tip = play_x + side * 29.0;
            c.polygon(&[(tip, center), (tip - side * 6.0, center - 3.5), (tip - side * 6.0, center + 3.5)], t.accent);
        }
        // A butterfly while playing, a play arrow when paused.
        if track.playing {
            butterfly(c, play_x, center, 12.0, t.text);
        } else {
            c.triangle(
                [(play_x - 4.5, center - 7.5), (play_x + 8.0, center), (play_x - 4.5, center + 7.5)],
                t.text,
            );
        }
        hits.push(Hit {
            rect: play,
            action: Action::Command(Command::PlayPause),
        });

        if self.settings.lyrics_enabled {
            let rect = Rect::new(w - 22.0 - lyrics_w, center - 14.5, lyrics_w, 29.0);
            if self.lyrics_visible {
                glow(c, rect, 7.0, t.accent);
            }
            self.glass(c, t, rect, 7.0, t.accent);
            c.text("Lyrics", rect, 12.5, t.text, true, true);
            butterfly(c, rect.x + rect.w - 7.0, rect.y + 3.0, 6.5, t.accent);
            for i in 0..9 {
                let x = rect.x + rect.w - 30.0 + i as f32 * 2.6;
                let h = 1.0 + ((i * 5) % 4) as f32;
                c.line(x, rect.y + 24.5 - h / 2.0, x, rect.y + 24.5 + h / 2.0, 0.7, with_alpha(t.accent, 150));
            }
            hits.push(Hit {
                rect,
                action: Action::ToggleLyrics,
            });
        }

        let timeline = Rect::new(24.0, y + 107.0, w - 48.0, 22.0);
        let duration = track.duration_ms;
        let position = match self.seek_preview {
            Some(preview) => (preview * duration as f32).round() as u64,
            None => track.position(),
        };
        let ratio = match self.seek_preview {
            Some(preview) => preview.clamp(0.0, 1.0),
            None if duration > 0 => (position as f32 / duration as f32).clamp(0.0, 1.0),
            None => 0.0,
        };
        waveform(c, timeline, t.accent);
        let hover = if duration > 0 { self.hover_weight(timeline) } else { 0.0 };
        // A slimmer track than the volume bar, so the trace shows around it.
        let y_mid = timeline.y + timeline.h / 2.0;
        c.rounded(Rect::new(timeline.x, y_mid - 1.5, timeline.w, 3.0), 1.5, with_alpha(t.text, 40), None);
        if duration > 0 {
            Self::crystal_slider(c, t, Rect::new(timeline.x, timeline.y, timeline.w, timeline.h), ratio, hover, true);
            hits.push(Hit {
                rect: timeline,
                action: Action::Seek(timeline),
            });
        }
        let row = y + 125.0;
        c.text(&media_time(position), Rect::new(21.0, row, 60.0, 18.0), 11.0, t.muted, false, false);
        let total = if duration > 0 { media_time(duration) } else { "–:––".into() };
        let total_w = c.measure(&total, 11.0, false);
        c.text_left(&total, w - 24.0 - total_w, row, 18.0, 11.0, t.muted, false);
    }

    fn wave_volume(&self, c: &Canvas, t: Theme, w: f32, y: f32, hits: &mut Vec<Hit>) {
        c.rounded(Rect::new(10.0, y, w - 20.0, 80.0), 12.0, 0xff142038, Some(with_alpha(t.border, 200)));
        let volume = self.data.audio.volume.unwrap_or(0);
        wave_bars(c, 23.0, y + 22.5, t.accent);
        c.text(
            &format!("Volume {volume}%"),
            Rect::new(42.0, y + 9.0, 100.0, 27.0),
            13.5,
            t.text,
            true,
            false,
        );
        let output = if self.data.audio.output.name.is_empty() {
            "Output device"
        } else {
            &self.data.audio.output.name
        };
        let picker = Rect::new(142.0, y + 10.0, w - 160.0, 25.0);
        self.glass(c, t, picker, 12.5, t.accent);
        for (from, to) in [(14.0, 44.0), (picker.w - 50.0, picker.w - 16.0)] {
            c.line(picker.x + from, picker.y - 2.0, picker.x + to, picker.y - 2.0, 0.8, with_alpha(t.accent, 150));
        }
        for x in [picker.x + 5.0, picker.x + picker.w - 5.0] {
            sparkle(c, x, picker.y + picker.h / 2.0, 3.0, t.accent);
        }
        let name_w = picker.w - 34.0;
        let size = (12.0 * name_w / (c.measure(output, 12.0, false) + 6.0)).clamp(10.0, 12.0);
        c.text(output, Rect::new(picker.x + 11.0, picker.y, name_w, picker.h), size, t.text, false, true);
        c.icon('\u{e70d}', Rect::new(picker.x + picker.w - 22.0, picker.y, 13.0, picker.h), 8.5, t.text);
        hits.push(Hit {
            rect: picker,
            action: Action::Page(Page::Outputs),
        });

        let row = y + 56.0;
        c.icon('\u{e767}', Rect::new(21.0, row - 11.0, 22.0, 22.0), 15.0, t.text);
        let slider = Rect::new(52.0, row - 15.0, w - 162.0, 30.0);
        Self::crystal_slider(c, t, slider, volume as f32 / 100.0, self.hover_weight(slider), true);
        hits.push(Hit {
            rect: slider,
            action: Action::Volume(slider),
        });
        let mute = Rect::new(w - 96.0, row - 15.0, 72.0, 30.0);
        let tint = if self.data.audio.muted { t.danger } else { t.muted };
        self.glass(c, t, mute, 7.0, tint);
        c.icon('\u{e74f}', Rect::new(mute.x + 5.0, mute.y, 24.0, mute.h), 14.0, t.text);
        c.text("Mute", Rect::new(mute.x + 29.0, mute.y, mute.w - 32.0, mute.h), 12.5, t.text, false, true);
        hits.push(Hit {
            rect: mute,
            action: Action::Command(Command::ToggleMute),
        });
    }

    /// Dark capsule with a silver rim, used for the rose theme's buttons.
    fn silver(&self, c: &Canvas, rect: Rect, radius: f32, fill: u32) {
        let hover = self.hover_weight(rect);
        c.rounded(rect, radius, fill, Some(SILVER));
        c.rounded(
            Rect::new(rect.x + 2.0, rect.y + 2.0, rect.w - 4.0, rect.h - 4.0),
            radius - 2.0,
            with_alpha(0xffffffff, 8 + (30.0 * hover) as u32),
            Some(with_alpha(SILVER, 55)),
        );
    }

    fn rose_player(&self, c: &Canvas, t: Theme, w: f32, y: f32, hits: &mut Vec<Hit>) {
        let card = Rect::new(10.0, y, w - 20.0, 152.0);
        c.rounded(card, 16.0, 0xff1c1014, Some(with_alpha(t.border, 130)));

        let track = &self.data.media;
        let available = !track.title.is_empty();
        let (cx, cy) = (69.0, y + 57.0);
        c.cover(Rect::new(cx - 37.0, cy - 37.0, 74.0, 74.0), 37.0, 0xff2a191f, t.muted);
        c.ring(cx, cy, 38.0, 38.0, 0.0, 1.4, SILVER);
        wreath(c, cx, cy, 44.0);
        rose(c, cx + 30.0, cy - 33.0, 8.5, 0xffa81f37, 0xffe0677a);
        rose(c, cx - 31.0, cy + 32.0, 8.5, 0xffa81f37, 0xffe0677a);

        c.text(
            if available { &track.title } else { "No media playing" },
            Rect::new(128.0, y + 12.0, w - 150.0, 30.0),
            19.0,
            t.text,
            true,
            false,
        );
        let mut x = 130.0;
        if track.app == "Spotify" {
            c.spotify(x, y + 45.0, 13.0, t.muted, 0xff1c1014);
            x += 18.0;
        }
        c.text(
            if available { &track.artist } else { "Open a music app" },
            Rect::new(x - 2.0, y + 41.0, w - 16.0 - x, 21.0),
            13.0,
            t.muted,
            false,
            false,
        );

        let center = y + 84.0;
        let wide = w >= 385.0;
        let (side_w, previous_x, play_x, next_x, lyrics_w) = if wide {
            (42.0, 129.0, 206.0, 241.0, 70.0)
        } else {
            (36.0, 121.0, 185.0, 213.0, 66.0)
        };
        for (left, forward, command) in [
            (previous_x, false, Command::Previous),
            (next_x, true, Command::Next),
        ] {
            let rect = Rect::new(left, center - 13.0, side_w, 26.0);
            self.silver(c, rect, 13.0, 0xff201418);
            let middle = rect.x + rect.w / 2.0;
            let side = if forward { 1.0 } else { -1.0 };
            for offset in [-5.0, 2.0] {
                let at = middle + offset * side;
                c.triangle(
                    [(at - 3.5 * side, center - 5.0), (at + 3.5 * side, center), (at - 3.5 * side, center + 5.0)],
                    t.text,
                );
            }
            c.rounded(Rect::new(middle + 7.0 * side - 1.0, center - 5.0, 2.0, 10.0), 0.8, t.text, None);
            hits.push(Hit {
                rect,
                action: Action::Command(command),
            });
        }

        let play = Rect::new(play_x - 18.0, center - 18.0, 36.0, 36.0);
        let grow = 1.2 * self.hover_weight(play);
        for i in 0..16 {
            let (sin, cos) = (i as f32 * std::f32::consts::PI / 8.0).sin_cos();
            let reach = if i % 4 == 0 { 23.0 } else { 20.5 };
            c.circle(play_x + cos * reach - 1.5, center + sin * reach - 1.5, 3.0, with_alpha(SILVER, 190));
        }
        c.ring(play_x, center, 20.0, 20.0, 0.0, 1.0, SILVER);
        c.circle(play_x - 18.0 - grow, center - 18.0 - grow, 36.0 + grow * 2.0, 0xff8e1b31);
        c.ring(play_x, center, 16.5 + grow, 16.5 + grow, 0.0, 1.0, with_alpha(SILVER, 160));
        if track.playing {
            for x in [play_x - 5.0, play_x + 1.5] {
                c.rounded(Rect::new(x, center - 7.0, 3.5, 14.0), 1.2, t.text, None);
            }
        } else {
            c.triangle(
                [(play_x - 4.0, center - 7.0), (play_x + 8.0, center), (play_x - 4.0, center + 7.0)],
                t.text,
            );
        }
        hits.push(Hit {
            rect: play,
            action: Action::Command(Command::PlayPause),
        });

        if self.settings.lyrics_enabled {
            let rect = Rect::new(w - 22.0 - lyrics_w, center - 13.0, lyrics_w, 26.0);
            let fill = if self.lyrics_visible { 0xff4a1622 } else { 0xff201418 };
            self.silver(c, rect, 13.0, fill);
            leaf(c, rect.x + 14.0, center + 2.0, -0.9, 8.0, SILVER);
            c.line(rect.x + 14.0, center + 1.0, rect.x + 10.0, center + 7.0, 1.0, SILVER);
            rose(c, rect.x + 17.0, center - 3.0, 4.0, 0xffcfc7ca, 0xff6a6064);
            c.text(
                "Lyrics",
                Rect::new(rect.x + 22.0, rect.y, rect.w - 25.0, rect.h),
                12.5,
                t.text,
                true,
                true,
            );
            hits.push(Hit {
                rect,
                action: Action::ToggleLyrics,
            });
        }

        let timeline = Rect::new(24.0, y + 106.0, w - 48.0, 22.0);
        let duration = track.duration_ms;
        let position = match self.seek_preview {
            Some(preview) => (preview * duration as f32).round() as u64,
            None => track.position(),
        };
        let ratio = match self.seek_preview {
            Some(preview) => preview.clamp(0.0, 1.0),
            None if duration > 0 => (position as f32 / duration as f32).clamp(0.0, 1.0),
            None => 0.0,
        };
        let hover = if duration > 0 { self.hover_weight(timeline) } else { 0.0 };
        Self::slider(c, t, timeline, ratio, hover, duration > 0);
        if duration > 0 {
            hits.push(Hit {
                rect: timeline,
                action: Action::Seek(timeline),
            });
        }
        let row = y + 126.0;
        c.text(&media_time(position), Rect::new(21.0, row, 60.0, 18.0), 11.0, t.muted, false, false);
        c.text(&track.app, Rect::new(90.0, row, w - 180.0, 18.0), 12.0, t.muted, false, true);
        let total = if duration > 0 { media_time(duration) } else { "–:––".into() };
        let total_w = c.measure(&total, 11.0, false);
        c.text_left(&total, w - 24.0 - total_w, row, 18.0, 11.0, t.muted, false);
    }

    fn rose_volume(&self, c: &Canvas, t: Theme, w: f32, y: f32, hits: &mut Vec<Hit>) {
        c.rounded(Rect::new(10.0, y, w - 20.0, 80.0), 16.0, 0xff1c1014, Some(with_alpha(t.border, 130)));
        let volume = self.data.audio.volume.unwrap_or(0);
        rose(c, 26.0, y + 22.5, 5.5, 0xffc4bcc0, 0xff5a5256);
        for radius in [8.0, 11.0] {
            c.arc(27.0, y + 22.5, radius, -45.0, 90.0, 1.1, SILVER);
        }
        c.text(
            &format!("Volume {volume}%"),
            Rect::new(42.0, y + 9.0, 100.0, 27.0),
            13.5,
            t.text,
            true,
            false,
        );
        let output = if self.data.audio.output.name.is_empty() {
            "Output device"
        } else {
            &self.data.audio.output.name
        };
        let picker = Rect::new(144.0, y + 10.0, w - 162.0, 25.0);
        self.silver(c, picker, 5.0, 0xff201418);
        for (x, sx) in [(picker.x, 1.0), (picker.x + picker.w, -1.0)] {
            for (py, sy) in [(picker.y, 1.0), (picker.y + picker.h, -1.0)] {
                c.ring(x + sx * 2.5, py + sy * 2.5, 1.8, 1.8, 0.0, 0.8, SILVER);
            }
        }
        let name_w = picker.w - 26.0;
        let size = (12.0 * name_w / (c.measure(output, 12.0, false) + 6.0)).clamp(9.5, 12.0);
        c.text(output, Rect::new(picker.x + 6.0, picker.y, name_w, picker.h), size, t.text, false, true);
        c.icon('\u{e70d}', Rect::new(picker.x + picker.w - 21.0, picker.y, 13.0, picker.h), 8.5, t.text);
        hits.push(Hit {
            rect: picker,
            action: Action::Page(Page::Outputs),
        });

        let row = y + 56.0;
        c.icon('\u{e767}', Rect::new(21.0, row - 11.0, 22.0, 22.0), 15.0, t.text);
        let slider = Rect::new(52.0, row - 15.0, w - 162.0, 30.0);
        let level = volume as f32 / 100.0;
        let hover = self.hover_weight(slider);
        Self::slider(c, t, slider, level, hover, false);
        // A silver bead rather than the gem on the seek bar.
        let radius = 5.5 + hover;
        let at = slider.x + 6.0 + (slider.w - 12.0) * level;
        c.circle(at - radius, row - radius, radius * 2.0, 0xffd4ced1);
        c.circle(at - radius * 0.5, row - radius * 0.6, radius * 0.8, 0xffffffff);
        hits.push(Hit {
            rect: slider,
            action: Action::Volume(slider),
        });
        let mute = Rect::new(w - 96.0, row - 14.0, 72.0, 28.0);
        let fill = if self.data.audio.muted { 0xff6a1a2a } else { 0xff201418 };
        self.silver(c, mute, 14.0, fill);
        c.icon('\u{e74f}', Rect::new(mute.x + 6.0, mute.y, 24.0, mute.h), 14.0, t.text);
        c.text("Mute", Rect::new(mute.x + 29.0, mute.y, mute.w - 33.0, mute.h), 12.5, t.text, false, true);
        hits.push(Hit {
            rect: mute,
            action: Action::Command(Command::ToggleMute),
        });
    }

    fn volume(&self, c: &Canvas, t: Theme, w: f32, y: f32, hits: &mut Vec<Hit>) {
        if t.rose {
            self.rose_volume(c, t, w, y, hits);
            return;
        }
        if t.wave {
            self.wave_volume(c, t, w, y, hits);
            return;
        }
        if t.pirate {
            self.pirate_volume(c, t, w, y, hits);
            return;
        }
        Self::card(c, t, Rect::new(10.0, y, w - 20.0, 80.0));
        let volume = self.data.audio.volume.unwrap_or(0);
        if t.ornate {
            lyre(c, 29.0, y + 22.5, t.accent);
        }
        c.text(
            &format!("Volume {volume}%"),
            Rect::new(if t.ornate { 39.0 } else { 21.0 }, y + 9.0, 104.0, 27.0),
            13.5,
            t.text,
            true,
            false,
        );
        let output = if self.data.audio.output.name.is_empty() {
            "Output device"
        } else {
            &self.data.audio.output.name
        };
        let shift = if t.ornate {
            16.0
        } else {
            0.0
        };
        let picker = Rect::new(126.0 + shift, y + 10.0, w - 150.0 - shift, 25.0);
        let ink = if t.ornate { t.background } else { t.text };
        if t.ornate {
            c.rounded(picker, 6.0, t.accent, Some(t.text));
            c.rounded(
                Rect::new(picker.x + 3.0, picker.y + 3.0, picker.w - 6.0, picker.h - 6.0),
                4.0,
                0,
                Some(with_alpha(t.background, 70)),
            );
        } else {
            self.pill(c, t, picker, false);
        }
        c.headphones(picker.x + 10.0, picker.y + 5.0, ink);
        // Shrink long device names a little before falling back to an ellipsis.
        let name_w = picker.w - 51.0;
        let size = (11.5 * name_w / (c.measure(output, 11.5, false) + 5.0)).clamp(10.0, 11.5);
        c.text(
            output,
            Rect::new(picker.x + 30.0, picker.y, name_w, picker.h),
            size,
            ink,
            false,
            false,
        );
        c.icon(
            '\u{e70d}',
            Rect::new(picker.x + picker.w - 22.0, picker.y, 14.0, picker.h),
            9.0,
            ink,
        );
        hits.push(Hit {
            rect: picker,
            action: Action::Page(Page::Outputs),
        });

        let row = y + 55.0;
        c.icon(
            '\u{e767}',
            Rect::new(23.0, row - 11.0, 22.0, 22.0),
            15.0,
            if t.ornate { t.accent } else { t.text },
        );
        let slider = Rect::new(52.0, row - 15.0, w - 120.0, 30.0);
        Self::slider(
            c,
            t,
            slider,
            volume as f32 / 100.0,
            self.hover_weight(slider),
            true,
        );
        hits.push(Hit {
            rect: slider,
            action: Action::Volume(slider),
        });
        let mute = Rect::new(w - 54.0, row - 15.0, 30.0, 30.0);
        self.pill(c, t, mute, self.data.audio.muted);
        c.icon(
            '\u{e74f}',
            mute,
            13.0,
            if self.data.audio.muted {
                t.danger
            } else if t.ornate {
                t.accent
            } else {
                t.text
            },
        );
        hits.push(Hit {
            rect: mute,
            action: Action::Command(Command::ToggleMute),
        });
    }

    fn lyric_panel(&self, c: &Canvas, t: Theme, r: Rect, hits: &mut Vec<Hit>) {
        if r.w < 130.0 || r.h < 160.0 {
            return;
        }
        Self::card(c, t, r);
        c.text(
            "Lyrics",
            Rect::new(r.x + 13.0, r.y + 5.0, r.w - 52.0, 29.0),
            17.0,
            t.text,
            true,
            false,
        );
        self.button(
            c,
            t,
            hits,
            Rect::new(r.x + r.w - 35.0, r.y + 6.0, 27.0, 27.0),
            "×",
            Action::ToggleLyrics,
            false,
            None,
        );
        let lines = self.lyrics.lines();
        let display = Rect::new(r.x + 10.0, r.y + 41.0, r.w - 20.0, r.h - 83.0);
        if lines.is_empty() {
            c.wrapped(self.lyrics.status(), display, 15.0, t.muted, false, true);
        } else {
            c.clip(display, || {
                let center = display.y + display.h / 2.0;
                let offset = self.lyric_scroll;
                let start = (offset.floor() as isize - 3).max(0) as usize;
                for (i, line) in lines.iter().enumerate().skip(start).take(8) {
                    let distance = i as f32 - offset;
                    let line_y = center + distance * 48.0 - 23.0;
                    let focus = (1.0 - distance.abs()).clamp(0.0, 1.0);
                    let is_active = i == self.lyric_index;
                    let color = if is_active {
                        t.accent
                    } else {
                        with_alpha(
                            t.text,
                            (170.0 - 30.0 * distance.abs()).clamp(55.0, 170.0) as u32,
                        )
                    };
                    if is_active {
                        c.rounded(
                            Rect::new(display.x + 1.0, line_y + 1.0, display.w - 2.0, 45.0),
                            10.0,
                            with_alpha(t.accent, 20),
                            None,
                        );
                    }
                    c.wrapped(
                        if line.text.is_empty() {
                            "♫"
                        } else {
                            &line.text
                        },
                        Rect::new(display.x + 6.0, line_y, display.w - 12.0, 46.0),
                        15.0 + 4.0 * focus,
                        color,
                        is_active,
                        false,
                    );
                }
            });
        }
        let foot = r.y + r.h - 37.0;
        match self.lyrics {
            Lyrics::Synced(_) => {
                self.button(
                    c,
                    t,
                    hits,
                    Rect::new(r.x + 10.0, foot, 58.0, 28.0),
                    "−0.5s",
                    Action::LyricOffset(-500),
                    false,
                    None,
                );
                self.button(
                    c,
                    t,
                    hits,
                    Rect::new(r.x + r.w - 68.0, foot, 58.0, 28.0),
                    "+0.5s",
                    Action::LyricOffset(500),
                    false,
                    None,
                );
                c.text(
                    &format!("Synced {:+.1}s", self.lyric_offset as f32 / 1000.0),
                    Rect::new(r.x + 70.0, foot, r.w - 140.0, 28.0),
                    12.0,
                    t.muted,
                    false,
                    true,
                );
            }
            Lyrics::Plain(_) => {
                self.button(
                    c,
                    t,
                    hits,
                    Rect::new(r.x + 10.0, foot, 55.0, 28.0),
                    "Previous",
                    Action::LyricStep(-1),
                    false,
                    None,
                );
                self.button(
                    c,
                    t,
                    hits,
                    Rect::new(r.x + r.w - 65.0, foot, 55.0, 28.0),
                    "Next",
                    Action::LyricStep(1),
                    false,
                    None,
                );
                c.text(
                    "Unsynced",
                    Rect::new(r.x + 70.0, foot, r.w - 140.0, 28.0),
                    12.0,
                    t.muted,
                    false,
                    true,
                );
            }
            _ => {
                c.text(
                    "LRCLIB",
                    Rect::new(r.x + 12.0, foot, r.w - 24.0, 28.0),
                    11.5,
                    t.muted,
                    false,
                    true,
                );
            }
        }
    }

    fn inbox(&self, c: &Canvas, t: Theme, w: f32, hits: &mut Vec<Hit>) {
        let notices = &self.data.notifications;
        let pages = notices.len().div_ceil(3);
        let page = self.index.min(pages.saturating_sub(1));
        if notices.is_empty() {
            inbox_art(c, w / 2.0, 134.0);
            c.text(
                "You're all caught up",
                Rect::new(20.0, 167.0, w - 40.0, 28.0),
                17.5,
                t.text,
                true,
                true,
            );
            c.text(
                if self.data.notification_source == "Windows notifications" {
                    "No new Windows notifications at the moment."
                } else {
                    self.data.notification_source
                },
                Rect::new(20.0, 193.0, w - 40.0, 21.0),
                12.5,
                t.muted,
                false,
                true,
            );
            let rect = Rect::new((w - 156.0) / 2.0, 223.0, 156.0, 29.0);
            self.surface_button(c, t, rect, 9.0);
            c.icon(
                '\u{ea8f}',
                Rect::new(rect.x + 9.0, rect.y, 22.0, rect.h),
                13.0,
                t.text,
            );
            c.text(
                "Notification Access",
                Rect::new(rect.x + 29.0, rect.y, rect.w - 34.0, rect.h),
                12.5,
                t.text,
                true,
                true,
            );
            hits.push(Hit {
                rect,
                action: Action::NotificationAccess,
            });
            return;
        }
        for (row, n) in notices.iter().skip(page * 3).take(3).enumerate() {
            let y = Self::HEADER + row as f32 * 76.0;
            let rect = Rect::new(10.0, y, w - 20.0, 69.0);
            self.hover_card(c, t, rect);
            c.app_icon(
                &format!("notification:{}", n.app_id),
                &n.app_id,
                &n.icon_uri,
                &n.app,
                Rect::new(23.0, y + 14.0, 41.0, 41.0),
                t,
            );
            c.text(
                &n.app,
                Rect::new(76.0, y + 4.0, w - 104.0, 19.0),
                12.0,
                t.accent,
                true,
                false,
            );
            c.text(
                &n.title,
                Rect::new(76.0, y + 24.0, w - 104.0, 22.0),
                14.0,
                t.text,
                true,
                false,
            );
            c.text(
                &n.body,
                Rect::new(76.0, y + 46.0, w - 104.0, 19.0),
                12.2,
                t.muted,
                false,
                false,
            );
            hits.push(Hit {
                rect,
                action: Action::Notice(n.app_id.clone()),
            });
        }
        let y = Self::HEADER + self.rows(notices.len(), 3) as f32 * 76.0;
        if pages > 1 {
            if page > 0 {
                self.button(
                    c,
                    t,
                    hits,
                    Rect::new(15.0, y, 44.0, 29.0),
                    "‹",
                    Action::Step(-1),
                    false,
                    None,
                );
            }
            c.text(
                &format!("{} / {}", page + 1, pages),
                Rect::new(59.0, y, 64.0, 29.0),
                12.0,
                t.muted,
                false,
                true,
            );
            if page + 1 < pages {
                self.button(
                    c,
                    t,
                    hits,
                    Rect::new(123.0, y, 44.0, 29.0),
                    "›",
                    Action::Step(1),
                    false,
                    None,
                );
            }
        }
        self.button(
            c,
            t,
            hits,
            Rect::new(w - 115.0, y, 100.0, 29.0),
            "Clear all",
            Action::ClearInbox,
            false,
            None,
        );
    }

    fn tools(&self, c: &Canvas, t: Theme, w: f32, hits: &mut Vec<Hit>) {
        let mut y = Self::HEADER;
        if self.settings.timer {
            self.countdown(c, t, w, y, hits);
            y += 82.0;
            self.stopwatch_card(c, t, w, y, hits);
            y += 82.0;
        }
        let count = self.settings.bluetooth as usize + self.settings.downloads as usize;
        if count > 0 {
            let bw = (w - 20.0 - if count == 2 { 7.0 } else { 0.0 }) / count as f32;
            let mut x = 10.0;
            if self.settings.bluetooth {
                let rect = Rect::new(x, y, bw, 65.0);
                self.hover_card(c, t, rect);
                c.headphones(x + 10.0, y + 9.0, t.text);
                let title = "Headset & Devices ›";
                let title_size = (12.5 * (bw - 42.0) / c.measure(title, 12.5, true)).clamp(10.5, 12.5);
                c.text(
                    title,
                    Rect::new(x + 32.0, y + 6.0, bw - 34.0, 22.0),
                    title_size,
                    t.text,
                    true,
                    false,
                );
                if let Some(device) = self.headset() {
                    let chip = Rect::new(x + bw - 52.0, y + 35.0, 44.0, 19.0);
                    let name_w = chip.x - x - 11.0;
                    let size = (12.0 * name_w / (c.measure(&device.name, 12.0, false) + 5.0))
                        .clamp(9.5, 12.0);
                    c.text(
                        &device.name,
                        Rect::new(x + 8.0, y + 33.0, name_w, 23.0),
                        size,
                        t.text,
                        false,
                        false,
                    );
                    self.pill(c, t, chip, false);
                    c.text(
                        &format!("{}%", device.percent),
                        chip,
                        11.0,
                        if device.percent < 25 { t.danger } else { t.text },
                        true,
                        true,
                    );
                } else {
                    c.text(
                        "No battery readings",
                        Rect::new(x + 8.0, y + 32.0, bw - 16.0, 25.0),
                        12.0,
                        t.muted,
                        false,
                        false,
                    );
                }
                hits.push(Hit {
                    rect,
                    action: Action::Page(Page::Bluetooth),
                });
                x += bw + 7.0;
            }
            if self.settings.downloads {
                let rect = Rect::new(x, y, bw, 65.0);
                self.hover_card(c, t, rect);
                c.icon('\u{e896}', Rect::new(x + 9.0, y + 8.0, 20.0, 19.0), 14.0, t.text);
                c.text(
                    "Downloads ›",
                    Rect::new(x + 32.0, y + 6.0, bw - 38.0, 22.0),
                    12.5,
                    t.text,
                    true,
                    false,
                );
                let files = &self.data.downloads;
                let label = if files.is_empty() {
                    "No active files".into()
                } else {
                    format!("{} in progress", files.len())
                };
                c.text(
                    &label,
                    Rect::new(x + 8.0, y + 31.0, bw - 16.0, 21.0),
                    12.0,
                    t.text,
                    false,
                    false,
                );
                if !files.is_empty() {
                    let detail = if self.download_speed > 0 {
                        format!("{}/s", format_bytes(self.download_speed))
                    } else {
                        format_bytes(files.iter().map(|file| file.bytes).sum())
                    };
                    let dw = c.measure(&detail, 10.5, false);
                    c.text_left(&detail, x + bw - 10.0 - dw, y + 31.0, 21.0, 10.5, t.muted, false);
                    // Partial files carry no total size, so the bar only shows activity.
                    let track = Rect::new(x + 10.0, y + 55.0, bw - 20.0, 3.5);
                    c.rounded(track, 1.75, with_alpha(t.text, 46), None);
                    let span = track.w * 0.35;
                    let offset = (track.w - span) * (0.5 - 0.5 * (self.phase * 4.0).cos());
                    c.rounded(Rect::new(track.x + offset, track.y, span, track.h), 1.75, t.text, None);
                }
                hits.push(Hit {
                    rect,
                    action: Action::Page(Page::Downloads),
                });
            }
            y += 74.0;
        }
        if self.settings.gaming_overlay {
            let rect = Rect::new(10.0, y, w - 20.0, 36.0);
            self.hover_card(c, t, rect);
            c.icon('\u{ec4a}', Rect::new(19.0, y + 8.0, 20.0, 20.0), 14.0, t.text);
            c.text(
                "Performance overlay",
                Rect::new(40.0, y, 130.0, 36.0),
                12.5,
                t.text,
                false,
                false,
            );
            let mut x = 174.0;
            for (key, key_w) in [("Ctrl", 30.0), ("*", 18.0)] {
                if key == "*" {
                    c.text("+", Rect::new(x, y, 14.0, 36.0), 12.0, t.muted, false, true);
                    x += 14.0;
                }
                let cap = Rect::new(x, y + 9.0, key_w, 18.0);
                c.rounded(cap, 4.0, with_alpha(t.text, 14), Some(with_alpha(t.text, 50)));
                c.text(key, cap, 11.0, t.text, false, true);
                x += key_w;
            }
            // Always off here: the overlay replaces this panel while it is open.
            let toggle = Rect::new(w - 51.0, y + 9.0, 32.0, 18.0);
            c.rounded(toggle, 9.0, with_alpha(t.text, 22), Some(with_alpha(t.text, 70)));
            c.circle(toggle.x + 3.0, toggle.y + 3.0, 12.0, t.text);
            hits.push(Hit {
                rect,
                action: Action::GameToggle,
            });
        }
    }

    fn countdown(&self, c: &Canvas, t: Theme, w: f32, y: f32, hits: &mut Vec<Hit>) {
        Self::card(c, t, Rect::new(10.0, y, w - 20.0, 76.0));
        hourglass(c, 27.0, y + 17.0, t.text);
        c.text(
            "Countdown",
            Rect::new(38.0, y + 6.0, 110.0, 22.0),
            13.0,
            t.text,
            true,
            false,
        );
        let mut x = w - 145.0;
        for (label, minutes, chip_w) in [("5m", 5, 28.0), ("15m", 15, 32.0), ("25m", 25, 34.0)] {
            let rect = Rect::new(x, y + 8.0, chip_w, 18.0);
            let selected = self.timer_length == minutes;
            self.pill(c, t, rect, selected);
            if selected {
                c.rounded(rect, 9.0, 0, Some(t.text));
            }
            c.text(label, rect, 11.0, t.text, true, true);
            hits.push(Hit {
                rect,
                action: Action::TimerPreset(minutes),
            });
            x += chip_w + 5.0;
        }
        let add = Rect::new(w - 36.0, y + 8.0, 18.0, 18.0);
        self.pill(c, t, add, false);
        c.icon('\u{e710}', add, 9.0, t.text);
        hits.push(Hit {
            rect: add,
            action: Action::TimerAdjust(5),
        });

        c.text(
            self.timer,
            Rect::new(20.0, y + 27.0, w - 190.0, 37.0),
            28.0,
            t.text,
            true,
            false,
        );

        let play = Rect::new(w - 162.0, y + 31.0, 29.0, 29.0);
        let grow = 1.2 * self.hover_weight(play);
        c.circle(play.x - grow, play.y - grow, play.w + grow * 2.0, t.text);
        let (cx, cy) = (play.x + 14.5, play.y + 14.5);
        if self.timer_running {
            for x in [cx - 4.5, cx + 1.5] {
                c.rounded(Rect::new(x, cy - 5.5, 3.0, 11.0), 1.0, t.background, None);
            }
        } else {
            c.triangle(
                [(cx - 3.5, cy - 6.0), (cx + 6.0, cy), (cx - 3.5, cy + 6.0)],
                t.background,
            );
        }
        hits.push(Hit {
            rect: play,
            action: Action::TimerToggle,
        });

        let reset = Rect::new(w - 127.0, y + 31.0, 29.0, 29.0);
        self.pill(c, t, reset, false);
        reset_icon(c, reset.x + 14.5, reset.y + 14.5, t.text);
        hits.push(Hit {
            rect: reset,
            action: Action::TimerReset,
        });

        // Edit capsule: pencil opens Settings, the stepper adds or removes a minute.
        let capsule = Rect::new(w - 92.0, y + 31.0, 68.0, 29.0);
        self.pill(c, t, capsule, false);
        c.line(
            capsule.x + 34.0,
            capsule.y + 7.0,
            capsule.x + 34.0,
            capsule.y + 22.0,
            1.0,
            with_alpha(t.text, 60),
        );
        let pencil = Rect::new(capsule.x, capsule.y, 34.0, 29.0);
        c.icon('\u{e70f}', pencil, 13.0, t.text);
        hits.push(Hit {
            rect: pencil,
            action: Action::Settings,
        });
        let sx = capsule.x + 50.0;
        let sy = capsule.y;
        c.line(sx - 4.0, sy + 9.0, sx + 4.0, sy + 9.0, 1.3, t.text);
        c.line(sx, sy + 5.0, sx, sy + 13.0, 1.3, t.text);
        c.line(sx - 6.0, sy + 15.5, sx + 6.0, sy + 15.5, 1.0, with_alpha(t.text, 120));
        c.line(sx - 4.0, sy + 21.0, sx + 4.0, sy + 21.0, 1.3, t.text);
        for (top, minutes) in [(0.0, 1), (15.0, -1)] {
            hits.push(Hit {
                rect: Rect::new(capsule.x + 34.0, sy + top, 34.0, 15.0 - top / 15.0),
                action: Action::TimerAdjust(minutes),
            });
        }

        let track = Rect::new(26.0, y + 65.5, w - 52.0, 3.5);
        c.rounded(track, 1.75, with_alpha(t.text, 46), None);
        if self.timer_progress > 0.0 {
            c.rounded(
                Rect::new(track.x, track.y, (track.w * self.timer_progress).max(3.5), track.h),
                1.75,
                t.text,
                None,
            );
        }
    }

    fn stopwatch_card(&self, c: &Canvas, t: Theme, w: f32, y: f32, hits: &mut Vec<Hit>) {
        Self::card(c, t, Rect::new(10.0, y, w - 20.0, 76.0));
        c.icon('\u{e916}', Rect::new(18.0, y + 7.0, 19.0, 20.0), 14.0, t.text);
        c.text(
            "Stopwatch",
            Rect::new(38.0, y + 6.0, 90.0, 22.0),
            13.0,
            t.text,
            true,
            false,
        );
        if !self.lap.is_empty() {
            let lw = c.measure(self.lap, 11.0, false);
            c.text_left(self.lap, w - 60.0 - lw, y + 8.0, 18.0, 11.0, t.muted, false);
        }
        let lap = Rect::new(w - 50.0, y + 8.0, 31.0, 18.0);
        self.pill(c, t, lap, false);
        c.text(
            "Lap",
            lap,
            11.0,
            if self.stopwatch_running { t.text } else { t.muted },
            true,
            true,
        );
        hits.push(Hit {
            rect: lap,
            action: Action::StopwatchLap,
        });

        // The tenths digit is dimmed.
        let (whole, tenth) = self
            .stopwatch
            .split_at(self.stopwatch.find('.').unwrap_or(self.stopwatch.len()));
        c.text_left(whole, 27.0, y + 27.0, 37.0, 28.0, t.text, true);
        let ww = c.measure(whole, 28.0, true);
        c.text_left(tenth, 27.0 + ww, y + 27.0, 37.0, 28.0, t.muted, true);

        let start = Rect::new(w - 171.0, y + 31.0, 71.0, 29.0);
        let hover = self.hover_weight(start);
        c.rounded(start, 14.5, with_alpha(t.text, 235 + (20.0 * hover) as u32), None);
        if self.stopwatch_running {
            for x in [start.x + 13.0, start.x + 18.0] {
                c.rounded(Rect::new(x, start.y + 9.0, 3.0, 11.0), 1.0, t.background, None);
            }
        } else {
            c.triangle(
                [
                    (start.x + 13.0, start.y + 9.0),
                    (start.x + 22.0, start.y + 14.5),
                    (start.x + 13.0, start.y + 20.0),
                ],
                t.background,
            );
        }
        c.text(
            if self.stopwatch_running { "Pause" } else { "Start" },
            Rect::new(start.x + 24.0, start.y, 44.0, start.h),
            12.5,
            t.background,
            true,
            true,
        );
        hits.push(Hit {
            rect: start,
            action: Action::StopwatchToggle,
        });
        let reset = Rect::new(w - 94.0, y + 31.0, 70.0, 29.0);
        self.pill(c, t, reset, false);
        reset_icon(c, reset.x + 17.0, reset.y + 14.5, t.text);
        c.text(
            "Reset",
            Rect::new(reset.x + 25.0, reset.y, 42.0, reset.h),
            12.5,
            t.text,
            true,
            true,
        );
        hits.push(Hit {
            rect: reset,
            action: Action::StopwatchReset,
        });
    }

    fn surface_button(&self, c: &Canvas, t: Theme, rect: Rect, radius: f32) {
        let hover = self.hover_weight(rect);
        c.rounded(
            rect,
            radius,
            with_alpha(t.text, (22.0 + 18.0 * hover) as u32),
            Some(with_alpha(t.text, (38.0 + 30.0 * hover) as u32)),
        );
    }

    fn apps(&self, c: &Canvas, t: Theme, w: f32, hits: &mut Vec<Hit>) {
        let count = self.settings.pinned.len() + 1;
        let pages = count.div_ceil(6);
        let page = self.index.min(pages.saturating_sub(1));
        let bw = (w - 26.0) / 2.0;
        for (row, index) in (page * 6..(page * 6 + 6).min(count)).enumerate() {
            let x = 10.0 + (row % 2) as f32 * (bw + 6.0);
            let y = Self::HEADER + (row / 2) as f32 * 62.0;
            let rect = Rect::new(x, y, bw, 55.0);
            if let Some(pin) = self.settings.pinned.get(index) {
                self.hover_card(c, t, rect);
                c.app_icon(
                    &format!("pin:{}", pin.target),
                    &pin.target,
                    "",
                    &pin.name,
                    Rect::new(x + 9.0, y + 9.0, 37.0, 37.0),
                    t,
                );
                c.text(
                    &pin.name,
                    Rect::new(x + 53.0, y + 9.0, bw - 58.0, 21.0),
                    14.0,
                    t.text,
                    true,
                    false,
                );
                c.text(
                    shortcut_kind(&pin.target),
                    Rect::new(x + 53.0, y + 29.0, bw - 58.0, 18.0),
                    11.5,
                    t.muted,
                    false,
                    false,
                );
                hits.push(Hit {
                    rect,
                    action: Action::Launch(pin.target.clone()),
                });
            } else {
                let hover = self.hover_weight(rect);
                c.rounded(rect, 16.0, with_alpha(t.text, (6.0 + 14.0 * hover) as u32), None);
                c.dashed(rect, 16.0, with_alpha(t.text, 70));
                c.rounded(
                    Rect::new(x + 9.0, y + 9.0, 37.0, 37.0),
                    10.0,
                    with_alpha(t.text, 16),
                    Some(with_alpha(t.text, 40)),
                );
                c.text(
                    "+",
                    Rect::new(x + 9.0, y + 9.0, 37.0, 37.0),
                    23.0,
                    t.text,
                    false,
                    true,
                );
                c.text(
                    "Add shortcut",
                    Rect::new(x + 53.0, y + 7.0, bw - 58.0, 41.0),
                    13.5,
                    t.text,
                    true,
                    false,
                );
                hits.push(Hit {
                    rect,
                    action: Action::AddPin,
                });
            }
        }
        self.pager(
            c,
            t,
            hits,
            w,
            Self::HEADER + self.rows(count, 6).div_ceil(2) as f32 * 62.0,
            page,
            pages,
        );
    }

    fn calls(&self, c: &Canvas, t: Theme, w: f32, hits: &mut Vec<Hit>) {
        if self.data.calls.is_empty() {
            c.text(
                "No active call",
                Rect::new(10.0, 112.0, w - 20.0, 50.0),
                17.0,
                t.muted,
                true,
                true,
            );
            return;
        }
        let index = self.index.min(self.data.calls.len() - 1);
        let call = &self.data.calls[index];
        Self::card(c, t, Rect::new(10.0, Self::HEADER, w - 20.0, 115.0));
        c.caller(Rect::new(23.0, 105.0, 54.0, 54.0), t.border, t.positive);
        c.text(
            &call.app,
            Rect::new(87.0, 103.0, w - 109.0, 22.0),
            13.0,
            t.positive,
            true,
            false,
        );
        c.text(
            &call.caller,
            Rect::new(87.0, 127.0, w - 109.0, 29.0),
            19.0,
            t.text,
            true,
            false,
        );
        let mut actions = Vec::new();
        for (action, label, color) in [
            (CallAction::Answer, "Answer", t.positive),
            (CallAction::Decline, "Decline", t.danger),
            (
                CallAction::Mute,
                if call.muted { "Unmute" } else { "Mute" },
                t.text,
            ),
            (CallAction::End, "End", t.danger),
        ] {
            if call.actions.contains(&action) {
                actions.push((
                    label,
                    Action::Command(Command::Call(call.hwnd, action)),
                    color,
                ));
            }
        }
        actions.push((
            "Open app",
            if call.hwnd != 0 {
                Action::OpenCall(call.hwnd)
            } else {
                Action::Notice(call.app_id.clone())
            },
            t.accent,
        ));
        let bw = (w - 38.0) / actions.len() as f32;
        for (i, (label, action, color)) in actions.into_iter().enumerate() {
            self.button(
                c,
                t,
                hits,
                Rect::new(19.0 + i as f32 * bw, 167.0, bw - 4.0, 34.0),
                label,
                action,
                false,
                Some(color),
            );
        }
        if self.data.calls.len() > 1 {
            self.pager(c, t, hits, w, 217.0, index, self.data.calls.len());
        } else {
            c.text(
                if call.incoming {
                    "Incoming call"
                } else {
                    self.call_duration
                },
                Rect::new(18.0, 216.0, w - 36.0, 28.0),
                13.0,
                t.muted,
                false,
                true,
            );
        }
    }

    fn outputs(&self, c: &Canvas, t: Theme, w: f32, hits: &mut Vec<Hit>) {
        let devices = &self.data.audio.devices;
        let pages = devices.len().div_ceil(4);
        let page = self.index.min(pages.saturating_sub(1));
        for (row, device) in devices.iter().skip(page * 4).take(4).enumerate() {
            self.button(
                c,
                t,
                hits,
                Rect::new(10.0, Self::HEADER + row as f32 * 45.0, w - 20.0, 39.0),
                &device.name,
                Action::Command(Command::Output(device.id.clone())),
                device.id == self.data.audio.output.id,
                None,
            );
        }
        if devices.is_empty() {
            c.text(
                "No output devices",
                Rect::new(10.0, Self::HEADER, w - 20.0, 45.0),
                14.0,
                t.muted,
                false,
                true,
            );
        }
        let y = Self::HEADER + self.rows(devices.len(), 4).max(1) as f32 * 45.0;
        self.button(
            c,
            t,
            hits,
            Rect::new(10.0, y, w - 20.0, 33.0),
            "Open Sound Settings",
            Action::Launch("ms-settings:sound".into()),
            false,
            None,
        );
        self.pager(c, t, hits, w, y + 38.0, page, pages);
    }

    fn bluetooth(&self, c: &Canvas, t: Theme, w: f32, hits: &mut Vec<Hit>) {
        let devices = &self.data.bluetooth;
        let pages = devices.len().div_ceil(4);
        let page = self.index.min(pages.saturating_sub(1));
        c.text(
            "Select a device to pin its charge in Dynamo",
            Rect::new(15.0, Self::HEADER, w - 30.0, 23.0),
            12.0,
            t.muted,
            false,
            false,
        );
        for (row, device) in devices.iter().skip(page * 4).take(4).enumerate() {
            let y = Self::HEADER + 25.0 + row as f32 * 45.0;
            let rect = Rect::new(10.0, y, w - 20.0, 39.0);
            let selected = device
                .name
                .eq_ignore_ascii_case(&self.settings.preferred_battery_device);
            if selected {
                c.rounded(rect, 14.0, with_alpha(t.accent, 40), Some(t.accent));
            } else {
                Self::card(c, t, rect);
            }
            device_icon(c, device, 22.0, y + 12.0, t.accent);
            c.text(
                &format!("{}{}", if selected { "✓ " } else { "" }, device.name),
                Rect::new(48.0, y + 2.0, w - 135.0, 35.0),
                14.0,
                t.text,
                true,
                false,
            );
            hits.push(Hit {
                rect,
                action: Action::PickBattery(device.name.clone()),
            });
            c.battery(w - 82.0, y + 14.0, device.percent, false, t);
            c.text(
                &format!("{}%", device.percent),
                Rect::new(w - 49.0, y + 3.0, 35.0, 32.0),
                13.0,
                t.text,
                true,
                true,
            );
        }
        if devices.is_empty() {
            c.text(
                "No Bluetooth devices reporting charge",
                Rect::new(15.0, Self::HEADER + 25.0, w - 30.0, 45.0),
                13.0,
                t.muted,
                false,
                true,
            );
        }
        let y = Self::HEADER + 25.0 + self.rows(devices.len(), 4).max(1) as f32 * 45.0;
        self.button(
            c,
            t,
            hits,
            Rect::new(10.0, y, w - 20.0, 33.0),
            "Bluetooth devices",
            Action::Launch("ms-settings:bluetooth".into()),
            false,
            None,
        );
        self.pager(c, t, hits, w, y + 38.0, page, pages);
    }

    fn downloads(&self, c: &Canvas, t: Theme, w: f32, hits: &mut Vec<Hit>) {
        let files = &self.data.downloads;
        let pages = files.len().div_ceil(4);
        let page = self.index.min(pages.saturating_sub(1));
        for (row, file) in files.iter().skip(page * 4).take(4).enumerate() {
            let y = Self::HEADER + row as f32 * 45.0;
            Self::card(c, t, Rect::new(10.0, y, w - 20.0, 39.0));
            c.text(
                &file.name,
                Rect::new(21.0, y + 3.0, w - 111.0, 33.0),
                13.0,
                t.text,
                false,
                false,
            );
            c.text(
                &format_bytes(file.bytes),
                Rect::new(w - 89.0, y + 3.0, 72.0, 33.0),
                13.0,
                t.accent,
                true,
                true,
            );
        }
        if files.is_empty() {
            c.text(
                "No active downloads",
                Rect::new(10.0, Self::HEADER, w - 20.0, 45.0),
                15.0,
                t.muted,
                false,
                true,
            );
        }
        let y = Self::HEADER + self.rows(files.len(), 4).max(1) as f32 * 45.0;
        self.button(
            c,
            t,
            hits,
            Rect::new(10.0, y, w - 20.0, 33.0),
            "Open Downloads folder",
            Action::OpenDownloads,
            false,
            None,
        );
        self.pager(c, t, hits, w, y + 38.0, page, pages);
    }

    fn game_panel(&self, c: &Canvas, t: Theme, w: f32, h: f32, hits: &mut Vec<Hit>) {
        let m = self.game;
        c.circle(17.0, 19.0, 9.0, t.positive);
        c.text(
            "Performance",
            Rect::new(31.0, 7.0, 150.0, 34.0),
            18.0,
            t.text,
            true,
            false,
        );
        c.text(
            &m.app,
            Rect::new(183.0, 9.0, w - 238.0, 30.0),
            14.0,
            t.muted,
            false,
            false,
        );
        self.button(
            c,
            t,
            hits,
            Rect::new(w - 43.0, 8.0, 31.0, 30.0),
            "×",
            Action::GameToggle,
            false,
            None,
        );
        let bw = (w - 38.0) / 3.0;
        let cells = [
            ("FPS", number(m.fps, "", 0)),
            ("1% low", number(m.one_percent, " FPS", 0)),
            ("Frame time", number(m.frame_ms, " ms", 1)),
            ("GPU load", number(m.gpu.load, "%", 0)),
            ("GPU power", number(m.gpu.power, " W", 1)),
            ("GPU temp", number(m.gpu.temp, "°C", 0)),
            ("CPU", number(m.cpu, "%", 0)),
            ("Memory", number(m.memory_gb, " GB", 1)),
            (
                "GPU clock",
                m.gpu
                    .clock
                    .map(|v| format!("{v} MHz"))
                    .unwrap_or("—".into()),
            ),
        ];
        for (i, (label, value)) in cells.into_iter().enumerate() {
            let x = 12.0 + (i % 3) as f32 * (bw + 7.0);
            let y = 49.0 + (i / 3) as f32 * 78.0;
            let rect = Rect::new(x, y, bw, 70.0);
            Self::card(c, t, rect);
            c.text(
                label,
                Rect::new(x + 10.0, y + 4.0, bw - 20.0, 23.0),
                12.5,
                t.muted,
                true,
                false,
            );
            c.text(
                &value,
                Rect::new(x + 10.0, y + 28.0, bw - 20.0, 34.0),
                if i == 0 { 29.0 } else { 23.0 },
                if i == 0 { t.accent } else { t.text },
                true,
                false,
            );
            if i == 0 && m.frames.len() > 2 {
                let graph = Rect::new(x + bw * 0.66, y + 22.0, bw * 0.29, 37.0);
                sparkline(c, graph, &m.frames, t.accent);
            }
        }
        c.text(
            &m.gpu.name,
            Rect::new(15.0, h - 42.0, w - 30.0, 21.0),
            12.0,
            t.muted,
            false,
            false,
        );
        c.text(
            &m.capture_status,
            Rect::new(15.0, h - 23.0, w - 30.0, 20.0),
            11.5,
            t.muted,
            false,
            false,
        );
    }

    fn pager(
        &self,
        c: &Canvas,
        t: Theme,
        hits: &mut Vec<Hit>,
        w: f32,
        y: f32,
        page: usize,
        pages: usize,
    ) {
        if pages <= 1 {
            return;
        }
        if page > 0 {
            self.button(
                c,
                t,
                hits,
                Rect::new(15.0, y, 56.0, 29.0),
                "‹",
                Action::Step(-1),
                false,
                None,
            );
        }
        if page + 1 < pages {
            self.button(
                c,
                t,
                hits,
                Rect::new(w - 71.0, y, 56.0, 29.0),
                "›",
                Action::Step(1),
                false,
                None,
            );
        }
        c.text(
            &format!("{} / {}", page + 1, pages),
            Rect::new(76.0, y, w - 152.0, 29.0),
            12.0,
            t.muted,
            false,
            true,
        );
    }
}

fn with_alpha(color: u32, alpha: u32) -> u32 {
    (color & 0x00ffffff) | (alpha.min(255) << 24)
}
fn device_icon(c: &Canvas, device: &DeviceBattery, x: f32, y: f32, color: u32) {
    if device.audio_device {
        c.headphones(x, y, color);
    } else {
        c.text(
            "BT",
            Rect::new(x, y - 3.0, 21.0, 20.0),
            11.0,
            color,
            true,
            true,
        );
    }
}
fn shortcut_kind(target: &str) -> &'static str {
    let target = target.to_ascii_lowercase();
    if target.ends_with("explorer.exe") {
        "File manager"
    } else if target.starts_with("ms-settings:") {
        "System"
    } else if target.ends_with("calc.exe") {
        "Utility"
    } else if target.starts_with("http") {
        "Website"
    } else {
        "App"
    }
}

fn hourglass(c: &Canvas, x: f32, y: f32, color: u32) {
    for dy in [-6.0, 6.0] {
        c.line(x - 4.0, y + dy, x + 4.0, y + dy, 1.3, color);
        c.line(x - 3.0, y + dy, x + 3.0, y - dy, 1.1, color);
    }
}

/// Anticlockwise "start over" arrow.
fn reset_icon(c: &Canvas, x: f32, y: f32, color: u32) {
    c.arc(x, y, 5.5, 230.0, 300.0, 1.5, color);
    c.triangle([(x - 6.5, y - 6.5), (x - 1.5, y - 4.5), (x - 5.5, y - 1.0)], color);
}

/// Tray, bell and tick drawn over a soft two-tone glow.
fn inbox_art(c: &Canvas, x: f32, y: f32) {
    for i in 0..10 {
        let d = 82.0 - i as f32 * 5.0;
        c.circle(x - d / 2.0 - 8.0, y - d / 2.0 - 4.0, d, 0x0548b4f0);
        c.circle(x - d / 2.0 + 14.0, y - d / 2.0 + 10.0, d * 0.7, 0x04f0a050);
    }
    let edge = 0xffc4dcea;
    c.rounded(Rect::new(x - 19.0, y - 6.0, 38.0, 22.0), 6.0, 0x3090b8d0, Some(edge));
    c.rounded(Rect::new(x - 24.0, y + 4.0, 48.0, 19.0), 5.0, 0xd0405464, Some(edge));
    c.rounded(Rect::new(x - 8.0, y + 2.0, 16.0, 8.0), 4.0, 0xff263440, Some(edge));
    c.arc(x, y - 17.0, 8.0, 180.0, 180.0, 1.8, edge);
    c.line(x - 8.0, y - 17.0, x - 9.0, y - 9.0, 1.8, edge);
    c.line(x + 8.0, y - 17.0, x + 9.0, y - 9.0, 1.8, edge);
    c.line(x - 12.0, y - 8.0, x + 12.0, y - 8.0, 1.8, edge);
    c.circle(x - 2.5, y - 7.0, 5.0, edge);
    c.circle(x - 2.0, y - 28.0, 4.0, edge);
    c.circle(x + 7.0, y - 30.0, 18.0, 0xff9bd8f8);
    c.line(x + 12.0, y - 21.0, x + 15.0, y - 18.0, 1.8, 0xff14222c);
    c.line(x + 15.0, y - 18.0, x + 20.0, y - 24.0, 1.8, 0xff14222c);
}

/// Ship's wheel: a rim with eight handled spokes.
fn wheel(c: &Canvas, x: f32, y: f32, r: f32, color: u32) {
    for i in 0..8 {
        let (sin, cos) = (i as f32 * std::f32::consts::FRAC_PI_4).sin_cos();
        let (tx, ty) = (x + cos * r * 1.3, y + sin * r * 1.3);
        c.line(x, y, tx, ty, (r * 0.16).max(1.0), color);
        c.circle(tx - r * 0.13, ty - r * 0.13, r * 0.26, color);
    }
    c.ring(x, y, r, r, 0.0, (r * 0.18).max(1.2), color);
    c.circle(x - r * 0.22, y - r * 0.22, r * 0.44, color);
}

/// Eight-pointed compass rose of radius `r`.
fn compass(c: &Canvas, x: f32, y: f32, r: f32, color: u32) {
    for i in 0..8 {
        let angle = i as f32 * std::f32::consts::FRAC_PI_4;
        let length = if i % 2 == 0 { r } else { r * 0.78 };
        let at = |a: f32, d: f32| (x + a.cos() * d, y + a.sin() * d);
        c.polygon(&[at(angle, length), at(angle + 0.3, r * 0.45), at(angle - 0.3, r * 0.45)], color);
    }
    c.ring(x, y, r * 0.62, r * 0.62, 0.0, 1.4, color);
    c.circle(x - r * 0.12, y - r * 0.12, r * 0.24, color);
}

fn anchor(c: &Canvas, x: f32, y: f32, size: f32, color: u32) {
    let h = size / 2.0;
    let width = (size * 0.13).max(1.0);
    c.ring(x, y - h * 0.8, h * 0.25, h * 0.25, 0.0, width, color);
    c.line(x, y - h * 0.55, x, y + h, width, color);
    c.line(x - h * 0.5, y - h * 0.25, x + h * 0.5, y - h * 0.25, width, color);
    c.arc(x, y + h * 0.2, h * 0.8, 15.0, 150.0, width, color);
}

/// Brass plates on the four corners of a card.
fn brackets(c: &Canvas, r: Rect, color: u32) {
    for (x, sx) in [(r.x, 1.0), (r.x + r.w, -1.0)] {
        for (y, sy) in [(r.y, 1.0), (r.y + r.h, -1.0)] {
            let at = |dx: f32, dy: f32| (x + sx * dx, y + sy * dy);
            c.polygon(&[at(1.0, 5.0), at(5.0, 1.0), at(21.0, 1.0), at(17.0, 6.0), at(9.0, 7.0), at(6.0, 17.0), at(1.0, 21.0)], color);
            let (px, py) = at(6.0, 6.0);
            c.circle(px - 1.5, py - 1.5, 3.0, 0xff4a3220);
        }
    }
}

const BRASS_INK: u32 = 0xff33250f;

/// Plain skull over crossed bones, `r` being the radius of the cranium.
fn skull(c: &Canvas, x: f32, y: f32, r: f32, color: u32, hole: u32) {
    for side in [-1.0, 1.0] {
        c.line(x - r * 1.25 * side, y - r * 0.55, x + r * 1.25 * side, y + r * 1.15, r * 0.3, color);
    }
    c.circle(x - r * 0.8, y - r * 0.95, r * 1.6, color);
    c.rounded(Rect::new(x - r * 0.45, y + r * 0.25, r * 0.9, r * 0.75), r * 0.2, color, None);
    for side in [-1.0, 1.0] {
        c.circle(x + r * 0.36 * side - r * 0.24, y - r * 0.4, r * 0.48, hole);
    }
    c.line(x, y + r * 0.45, x, y + r * 0.95, r * 0.14, hole);
}

/// Unfurled gold ribbon with curled ends, a rope slung below and an anchor.
fn banner(c: &Canvas, r: Rect, color: u32) {
    let (left, right) = (r.x - 7.0, r.x + r.w + 1.0);
    let (top, bottom) = (r.y - 2.0, r.y + r.h + 1.0);
    for i in 0..14 {
        let (a, b) = (i as f32 / 14.0, (i + 1) as f32 / 14.0);
        let at = |v: f32| (left + 8.0 + (right - left - 12.0) * v, bottom + 2.0 + 6.0 * (v * std::f32::consts::PI).sin());
        let (from, to) = (at(a), at(b));
        c.line(from.0, from.1, to.0, to.1, 2.4, if i % 2 == 0 { 0xffc9a86a } else { 0xff8a6a3a });
    }
    c.polygon(
        &[(left, top + 7.0), (r.x + 6.0, top + 2.0), (right - 6.0, top), (right, top + 6.0), (right - 4.0, bottom - 3.0), (r.x + 8.0, bottom), (left - 2.0, bottom + 4.0), (left + 6.0, bottom - 8.0)],
        color,
    );
    c.circle(left - 2.0, top + 4.0, 9.0, 0xffa9853f);
    c.ring(left + 2.5, top + 8.5, 2.2, 2.2, 0.0, 1.0, color);
    c.circle(right - 7.0, top - 2.0, 9.0, 0xffa9853f);
    c.ring(right - 2.5, top + 2.5, 2.2, 2.2, 0.0, 1.0, color);
    anchor(c, right - 8.0, r.y + r.h / 2.0 + 5.0, 17.0, 0xff8a6a32);
}

/// Scalloped wax seal.
fn seal(c: &Canvas, x: f32, y: f32, r: f32, color: u32) {
    for i in 0..10 {
        let (sin, cos) = (i as f32 * std::f32::consts::PI / 5.0).sin_cos();
        c.circle(x + cos * r * 0.78 - r * 0.3, y + sin * r * 0.78 - r * 0.3, r * 0.6, color);
    }
    c.circle(x - r * 0.85, y - r * 0.85, r * 1.7, color);
    c.ring(x, y, r * 0.68, r * 0.68, 0.0, 0.8, 0x70000000);
}

/// Brass name plate with notched corners.
fn plaque(c: &Canvas, r: Rect) {
    let shape = |i: f32| {
        let (l, t, rr, b) = (r.x + i, r.y + i, r.x + r.w - i, r.y + r.h - i);
        [(l + 6.0, t), (rr - 6.0, t), (rr - 5.0, t + 4.0), (rr, t + 5.0), (rr, b - 5.0), (rr - 5.0, b - 4.0), (rr - 6.0, b), (l + 6.0, b), (l + 5.0, b - 4.0), (l, b - 5.0), (l, t + 5.0), (l + 5.0, t + 4.0)]
    };
    c.polygon(&shape(0.0), 0xff6e5326);
    c.polygon(&shape(1.5), 0xfff0d99a);
    c.polygon(&shape(3.0), 0xffd2af64);
    for x in [r.x + 6.0, r.x + r.w - 8.5] {
        c.circle(x, r.y + r.h / 2.0 - 1.25, 2.5, BRASS_INK);
    }
}

/// Rolled sheet used on the lyrics button.
fn scroll_icon(c: &Canvas, x: f32, y: f32, color: u32, paper: u32) {
    c.rounded(Rect::new(x - 4.5, y - 7.0, 10.0, 14.0), 2.0, paper, Some(color));
    for dy in [-3.0, 0.0, 3.0] {
        c.line(x - 2.0, y + dy, x + 3.0, y + dy, 0.9, color);
    }
    c.circle(x - 6.5, y + 4.0, 4.5, color);
    c.circle(x + 3.0, y - 8.5, 4.5, color);
}

/// A cresting sea wave with smaller swells under it.
fn swell(c: &Canvas, x: f32, y: f32, width: f32, color: u32) {
    let s = width / 90.0;
    let at = |px: f32, py: f32| (x + px * s, y + py * s);
    c.polygon(
        &[at(0.0, 10.0), at(20.0, 4.0), at(36.0, -10.0), at(50.0, -14.0), at(60.0, -8.0), at(52.0, -7.0), at(48.0, -1.0), at(58.0, 4.0), at(74.0, 2.0), at(90.0, 10.0)],
        with_alpha(color, 120),
    );
    for (cx, cy, r) in [(50.0, -5.0, 8.0), (16.0, 12.0, 10.0), (38.0, 14.0, 10.0), (62.0, 13.0, 10.0), (80.0, 15.0, 8.0)] {
        let p = at(cx, cy);
        c.arc(p.0, p.1, r * s, 195.0, 170.0, 1.4, color);
    }
}

const SILVER: u32 = 0xff9b8f94;

/// A rose seen from above: a bloom with curling petal edges.
fn rose(c: &Canvas, x: f32, y: f32, r: f32, petal: u32, edge: u32) {
    for i in 0..5 {
        let (sin, cos) = (i as f32 * std::f32::consts::TAU / 5.0).sin_cos();
        c.circle(x + cos * r * 0.45 - r * 0.6, y + sin * r * 0.45 - r * 0.6, r * 1.2, petal);
    }
    for (radius, start) in [(0.92, 20.0), (0.66, 160.0), (0.44, 290.0), (0.22, 60.0)] {
        c.arc(x, y, r * radius, start, 210.0, (r * 0.11).max(0.7), edge);
    }
}

/// Pointed leaf growing from (`x`, `y`) toward `angle` radians.
fn leaf(c: &Canvas, x: f32, y: f32, angle: f32, length: f32, color: u32) {
    let (sin, cos) = angle.sin_cos();
    let at = |along: f32, across: f32| (x + cos * along - sin * across, y + sin * along + cos * across);
    let wide = length * 0.28;
    c.blob(
        &[at(0.0, 0.0), at(length * 0.45, wide), at(length, 0.0), at(length * 0.45, -wide)],
        color,
        0,
        0.0,
    );
}

/// Thorny silver vine twisted into a circle.
fn wreath(c: &Canvas, x: f32, y: f32, r: f32) {
    for (phase, alpha) in [(0.0, 220), (std::f32::consts::PI, 150)] {
        let at = |i: usize| {
            let angle = i as f32 / 72.0 * std::f32::consts::TAU;
            let radius = r + (angle * 7.0 + phase).sin() * 2.2;
            (x + angle.cos() * radius, y + angle.sin() * radius)
        };
        for i in 0..72 {
            let (from, to) = (at(i), at(i + 1));
            c.line(from.0, from.1, to.0, to.1, 1.1, with_alpha(SILVER, alpha));
        }
    }
    for i in 0..16 {
        let angle = i as f32 / 16.0 * std::f32::consts::TAU;
        let turn = if i % 2 == 0 { 0.9 } else { 2.2 };
        leaf(c, x + angle.cos() * r, y + angle.sin() * r, angle + turn, 7.0, with_alpha(SILVER, 210));
    }
}

/// Curled silver scrollwork for one corner of the panel.
fn flourish(c: &Canvas, x: f32, y: f32, sx: f32, sy: f32) {
    // Kept small enough to stay in the margin around the cards.
    let at = |dx: f32, dy: f32| (x + sx * dx * 0.62, y + sy * dy * 0.62);
    for (dx, dy, r) in [(9.0, 9.0, 4.5), (19.0, 5.0, 2.8), (5.0, 19.0, 2.8)] {
        let (px, py) = at(dx, dy);
        c.ring(px, py, r, r, 0.0, 1.1, SILVER);
        c.circle(px - 1.2, py - 1.2, 2.4, SILVER);
    }
    for (from, to) in [((22.0, 3.0), (34.0, 4.5)), ((3.0, 22.0), (4.5, 34.0))] {
        let (a, b) = (at(from.0, from.1), at(to.0, to.1));
        c.line(a.0, a.1, b.0, b.1, 1.1, SILVER);
    }
}

const VIOLET: u32 = 0xff9d8cf5;

/// A glowing butterfly, `size` being the span of one upper wing.
fn butterfly(c: &Canvas, x: f32, y: f32, size: f32, color: u32) {
    c.circle(x - size * 1.1, y - size * 1.1, size * 2.2, with_alpha(color, 16));
    c.circle(x - size * 0.7, y - size * 0.7, size * 1.4, with_alpha(color, 24));
    let line = (size * 0.06).clamp(0.6, 1.2);
    for side in [-1.0, 1.0] {
        let point = |px: f32, py: f32| (x + px * size * side, y + py * size);
        let upper = [point(0.06, -0.08), point(0.42, -0.66), point(0.95, -0.9), point(1.04, -0.6), point(0.78, -0.18), point(0.42, 0.0), point(0.08, 0.02)];
        let lower = [point(0.07, 0.07), point(0.5, 0.08), point(0.76, 0.34), point(0.6, 0.62), point(0.36, 0.78), point(0.16, 0.5)];
        c.blob(&upper, with_alpha(color, 150), color, line);
        c.blob(&lower, with_alpha(color, 110), color, line);
        let inner = [point(0.14, -0.1), point(0.46, -0.5), point(0.8, -0.66), point(0.62, -0.28), point(0.3, -0.08)];
        c.blob(&inner, 0x90e8fdff, 0, 0.0);
        for (tx, ty) in [(0.86, -0.66), (0.62, -0.24), (0.56, 0.44)] {
            let (from, to) = (point(0.08, 0.0), point(tx, ty));
            c.line(from.0, from.1, to.0, to.1, line * 0.6, with_alpha(0xffffffff, 120));
        }
        let tip = point(0.28, -0.72);
        c.line(x, y - size * 0.3, tip.0, tip.1, line * 0.7, color);
        c.circle(tip.0 - line, tip.1 - line, line * 2.0, color);
    }
    c.line(x, y - size * 0.3, x, y + size * 0.42, size * 0.13, 0xffe8fdff);
}

/// Soft halo around a rounded shape.
fn glow(c: &Canvas, r: Rect, radius: f32, color: u32) {
    for (spread, alpha) in [(3.5, 14), (2.0, 26), (1.0, 46)] {
        let halo = Rect::new(r.x - spread, r.y - spread, r.w + spread * 2.0, r.h + spread * 2.0);
        c.rounded_stroke(halo, radius + spread, 0, Some((with_alpha(color, alpha), 2.0)));
    }
}

/// Thin double-ruled corners with stars.
fn filigree(c: &Canvas, r: Rect, color: u32) {
    for (x, sx) in [(r.x + 5.0, 1.0), (r.x + r.w - 5.0, -1.0)] {
        for (y, sy) in [(r.y + 5.0, 1.0), (r.y + r.h - 5.0, -1.0)] {
            let at = |dx: f32, dy: f32| (x + sx * dx, y + sy * dy);
            for path in [
                [at(0.0, 26.0), at(0.0, 9.0), at(9.0, 0.0), at(34.0, 0.0)],
                [at(3.0, 20.0), at(3.0, 11.0), at(11.0, 3.0), at(22.0, 3.0)],
            ] {
                for pair in path.windows(2) {
                    c.line(pair[0].0, pair[0].1, pair[1].0, pair[1].1, 0.8, color);
                }
            }
            sparkle(c, x + sx * 2.0, y + sy * 2.0, 4.0, color);
            let (dx, dy) = at(38.0, 0.0);
            c.circle(dx - 1.3, dy - 1.3, 2.6, color);
        }
    }
}

fn blend(a: u32, b: u32, t: f32) -> u32 {
    let channel = |shift: u32| {
        let (x, y) = ((a >> shift & 255) as f32, (b >> shift & 255) as f32);
        (x + (y - x) * t.clamp(0.0, 1.0)) as u32
    };
    0xff000000 | channel(16) << 16 | channel(8) << 8 | channel(0)
}

/// Five little sound bars centred on `y`.
fn wave_bars(c: &Canvas, x: f32, y: f32, color: u32) {
    for (i, h) in [6.0, 12.0, 18.0, 10.0, 6.0].into_iter().enumerate() {
        c.rounded(Rect::new(x + i as f32 * 3.8, y - h / 2.0, 2.2, h), 1.1, color, None);
    }
}

/// Decorative sound trace behind the seek bar, swelling in bursts and fading to violet.
fn waveform(c: &Canvas, r: Rect, color: u32) {
    let middle = r.y + r.h / 2.0;
    let count = (r.w / 2.4) as usize;
    for i in 0..count {
        let at = i as f32 / count as f32;
        let burst = |centre: f32, spread: f32| (-((at - centre) / spread).powi(2)).exp();
        let swell = 0.12 + burst(0.22, 0.05) * 0.8 + burst(0.31, 0.07) + burst(0.68, 0.12) * 0.45;
        let ripple = (i as f32 * 1.9).sin().abs() * 0.75 + 0.25;
        let h = 1.0 + 19.0 * swell.min(1.0) * ripple;
        let x = r.x + i as f32 * 2.4;
        c.line(x, middle - h / 2.0, x, middle + h / 2.0, 0.8, with_alpha(blend(color, VIOLET, at), 140));
    }
}

/// Four-pointed star.
fn sparkle(c: &Canvas, x: f32, y: f32, r: f32, color: u32) {
    let n = r * 0.2;
    c.polygon(
        &[
            (x, y - r),
            (x + n, y - n),
            (x + r, y),
            (x + n, y + n),
            (x, y + r),
            (x - n, y + n),
            (x - r, y),
            (x - n, y - n),
        ],
        color,
    );
}

/// Filigree brackets and stars in the four corners of a card.
fn corners(c: &Canvas, r: Rect, color: u32) {
    for (x, sx) in [(r.x + 6.0, 1.0), (r.x + r.w - 6.0, -1.0)] {
        for (y, sy) in [(r.y + 6.0, 1.0), (r.y + r.h - 6.0, -1.0)] {
            sparkle(c, x, y, 4.0, color);
            c.line(x + sx * 6.0, y, x + sx * 30.0, y, 0.8, color);
            c.line(x, y + sy * 6.0, x, y + sy * 18.0, 0.8, color);
            c.line(x + sx * 3.5, y + sy * 3.5, x + sx * 8.0, y + sy * 3.5, 0.8, color);
            c.line(x + sx * 3.5, y + sy * 3.5, x + sx * 3.5, y + sy * 8.0, 0.8, color);
            sparkle(c, x + sx * 34.0, y, 2.2, color);
        }
    }
}

fn constellation(c: &Canvas, x: f32, y: f32, color: u32) {
    let stars = [(6.0, 33.0), (22.0, 18.0), (41.0, 24.0), (61.0, 14.0), (55.0, 39.0), (18.0, 47.0)];
    for (a, b) in [(0, 1), (1, 2), (2, 4), (4, 3), (0, 5)] {
        let (from, to) = (stars[a], stars[b]);
        c.line(x + from.0, y + from.1, x + to.0, y + to.1, 0.7, with_alpha(color, 90));
    }
    for (sx, sy) in stars {
        sparkle(c, x + sx, y + sy, 3.5, with_alpha(color, 210));
    }
}

/// A small sprig curving up from the bottom; `side` mirrors it.
fn laurel(c: &Canvas, x: f32, y: f32, side: f32, color: u32) {
    let color = with_alpha(color, 120);
    c.line(x - 3.0 * side, y - 8.0, x - 4.0 * side, y + 1.0, 0.8, color);
    c.line(x - 4.0 * side, y + 1.0, x + 3.0 * side, y + 9.0, 0.8, color);
    for (lx, ly) in [(-3.0, -8.0), (-4.0, -3.0), (-3.0, 2.0), (0.0, 6.0)] {
        c.line(x + lx * side, y + ly, x + (lx - 3.0) * side, y + ly - 3.0, 2.0, color);
        c.line(x + lx * side, y + ly, x + (lx + 3.5) * side, y + ly - 2.5, 2.0, color);
    }
}

fn lyre(c: &Canvas, x: f32, y: f32, color: u32) {
    c.line(x - 6.0, y - 8.0, x - 5.0, y + 2.0, 1.6, color);
    c.line(x + 6.0, y - 8.0, x + 5.0, y + 2.0, 1.6, color);
    c.arc(x, y + 1.0, 5.2, 0.0, 180.0, 1.6, color);
    c.line(x - 5.0, y - 4.0, x + 5.0, y - 4.0, 1.0, color);
    for dx in [-2.0, 0.0, 2.0] {
        c.line(x + dx, y - 4.0, x + dx, y + 5.0, 0.7, color);
    }
    c.line(x - 4.0, y + 9.0, x + 4.0, y + 9.0, 1.6, color);
    c.line(x, y + 6.0, x, y + 9.0, 1.6, color);
}

fn media_time(ms: u64) -> String {
    let seconds = ms / 1000;
    format!("{}:{:02}", seconds / 60, seconds % 60)
}
fn number(value: Option<f32>, suffix: &str, decimals: usize) -> String {
    value
        .map(|v| format!("{v:.decimals$}{suffix}"))
        .unwrap_or("—".into())
}
fn format_bytes(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1_048_576 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else if bytes < 1_073_741_824 {
        format!("{:.1} MB", bytes as f64 / 1_048_576.0)
    } else {
        format!("{:.1} GB", bytes as f64 / 1_073_741_824.0)
    }
}
fn sparkline(c: &Canvas, r: Rect, values: &[f32], color: u32) {
    let max = values.iter().copied().fold(0.0f32, f32::max).max(1.0);
    for (i, pair) in values.windows(2).enumerate() {
        let x = r.x + i as f32 * r.w / (values.len() - 1) as f32;
        let next = r.x + (i + 1) as f32 * r.w / (values.len() - 1) as f32;
        c.line(
            x,
            r.y + r.h - pair[0] / max * r.h,
            next,
            r.y + r.h - pair[1] / max * r.h,
            1.2,
            with_alpha(color, 130),
        );
    }
}
