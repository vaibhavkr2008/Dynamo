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
        c.set_ornate(t.ornate || t.pirate);
        let progress = self.expand_progress.clamp(0.0, 1.0);
        let target_radius = if self.lyrics_visible && self.settings.lyrics_layout == "Rectangle" {
            21.0
        } else {
            27.0
        };
        let compact_radius = (h / 2.0).min(22.0);
        let radius = compact_radius + (target_radius - compact_radius) * smoothstep(0.0, 0.45, progress);
        let r = Rect::new(0.8, 0.8, w - 1.6, h - 1.6);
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
        if t.pirate && progress > 0.5 {
            c.rounded_stroke(Rect::new(2.5, 2.5, w - 5.0, h - 5.0), radius - 2.0, 0, Some((0xff4a3220, 4.0)));
            c.rounded(Rect::new(5.0, 5.0, w - 10.0, h - 10.0), radius - 4.0, 0, Some(with_alpha(t.accent, 110)));
        }
        let mut hits = Vec::new();
        let clip_rect = Rect::new(1.5, 1.5, (w - 3.0).max(1.0), (h - 3.0).max(1.0));
        c.clip_rounded(clip_rect, (radius - 0.8).max(1.0), || {
            if progress < 0.44 {
                let compact_alpha = 1.0 - smoothstep(0.0, 0.40, progress);
                c.with_alpha(compact_alpha, || {
                    self.compact(c, t, w, h);
                });
            }
            if progress > 0.08 {
                let panel_alpha = smoothstep(0.10, 0.88, progress);
                let target_w = self.expanded_width();
                let dx = (w - target_w) / 2.0;
                c.with_alpha(panel_alpha, || {
                    c.translated(dx, 0.0, || {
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
                    });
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
        if t.pirate && self.data.calls.is_empty() {
            wheel(c, 18.0, 23.5, 6.5, t.accent);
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
            c.ring(gear.x + 13.5, gear.y + 13.5, 14.5, 14.5, 0.0, 1.0, with_alpha(t.accent, 150));
        }
        if t.pirate {
            compass(c, gear.x + 13.5, gear.y + 13.5, 14.0, t.accent);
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
        let indicator_x = 13.0 + self.tab_pos.clamp(0.0, 3.0) * tabw;
        let indicator = Rect::new(indicator_x, 51.0, tabw - 3.0, 31.0);
        if t.ornate {
            c.rounded(indicator, 9.0, t.accent, Some(t.text));
            let middle = indicator.y + indicator.h / 2.0;
            laurel(c, indicator.x + 13.0, middle, 1.0, t.card);
            laurel(c, indicator.x + indicator.w - 13.0, middle, -1.0, t.card);
        } else if t.pirate {
            let (l, r, top, bottom) = (indicator.x, indicator.x + indicator.w, indicator.y, indicator.y + indicator.h);
            let middle = top + indicator.h / 2.0;
            c.polygon(&[(l - 4.0, top + 2.0), (r + 2.0, top), (r - 5.0, middle), (r + 2.0, bottom), (l - 4.0, bottom - 2.0), (l + 3.0, middle)], t.accent);
            c.line(l + 4.0, top + 3.5, r - 6.0, top + 2.5, 0.8, t.background);
            c.line(l + 4.0, bottom - 3.5, r - 6.0, bottom - 2.5, 0.8, t.background);
            anchor(c, r - 11.0, middle, 8.0, t.background);
        } else if t.wave {
            c.rounded(indicator, 10.0, with_alpha(t.accent, 48), Some(t.accent));
            butterfly(c, indicator.x + indicator.w - 12.0, indicator.y + 13.0, 7.0, t.accent);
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
                } else if t.pirate {
                    (0xff9c2f2a, t.text)
                } else if t.wave {
                    (0xff6a5fd0, t.text)
                } else {
                    (with_alpha(t.text, 30), t.text)
                };
                c.rounded(badge, 8.5, fill, None);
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
        let card = Rect::new(10.0, y, w - 20.0, 152.0);
        Self::card(c, t, card);
        c.backdrop(card, 16.0, with_alpha(t.card, if t.ornate { 225 } else { 168 }));
        if t.ornate {
            corners(c, card, with_alpha(t.accent, 170));
        }
        if t.wave {
            corners(c, card, with_alpha(t.accent, 80));
        }
        if t.pirate {
            brackets(c, card, t.accent);
            if w >= 370.0 {
                sea(c, w - 118.0, y + 58.0, 92.0, with_alpha(t.accent, 70));
            }
            sea(c, 66.0, y + 139.0, 70.0, with_alpha(t.accent, 55));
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
        } else if t.wave {
            constellation(c, w - 130.0, y + 6.0, t.accent);
            butterfly(c, w - 42.0, y + 29.0, 17.0, t.accent);
            let (cx, cy) = (69.0, y + 57.0);
            c.cover(
                Rect::new(cx - 36.0, cy - 36.0, 72.0, 72.0),
                36.0,
                with_alpha(t.text, 24),
                t.muted,
            );
            c.ring(cx, cy, 39.0, 39.0, 0.0, 1.6, t.accent);
            c.ring(cx, cy, 45.0, 45.0, 0.0, 0.7, with_alpha(t.accent, 90));
            c.ring(cx, cy, 49.0, 24.0, -28.0, 1.0, with_alpha(t.accent, 180));
            c.ring(cx, cy, 47.0, 30.0, 34.0, 0.7, with_alpha(VIOLET, 170));
            butterfly(c, 27.0, y + 19.0, 9.0, t.accent);
            butterfly(c, 108.0, y + 93.0, 7.0, VIOLET);
            for (dx, dy, size) in [(34.0, -34.0, 4.5), (-38.0, 32.0, 3.5), (47.0, 2.0, 3.0)] {
                sparkle(c, cx + dx, cy + dy, size, t.text);
            }
        } else if t.pirate {
            let (cx, cy) = (69.0, y + 57.0);
            compass(c, cx, cy, 52.0, t.accent);
            c.cover(
                Rect::new(cx - 37.0, cy - 37.0, 74.0, 74.0),
                37.0,
                with_alpha(t.text, 24),
                t.muted,
            );
            c.ring(cx, cy, 39.0, 39.0, 0.0, 3.0, t.accent);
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
            if t.wave {
                let tile = Rect::new(x - 17.0, center - 15.0, 34.0, 30.0);
                c.rounded(tile, 8.0, with_alpha(t.text, 22), Some(with_alpha(t.text, 50)));
            }
            if t.pirate {
                let tile = Rect::new(x - 20.0, center - 14.0, 40.0, 28.0);
                c.rounded(tile, 14.0, t.accent, Some(t.text));
            }
            let ink = if t.pirate {
                t.background
            } else if t.ornate {
                t.accent
            } else {
                t.text
            };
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
        } else if t.pirate {
            wheel(c, 180.0, center, 17.0 + grow, t.accent);
            c.circle(180.0 - 13.0, center - 13.0, 26.0, t.accent);
            c.ring(180.0, center, 12.0, 12.0, 0.0, 1.0, t.background);
        } else if t.wave {
            for i in 0..4 {
                let d = 50.0 - i as f32 * 3.0;
                c.circle(180.0 - d / 2.0, center - d / 2.0, d, 0x146fe3f2);
            }
            c.circle(play.x - grow, play.y - grow, play.w + grow * 2.0, 0xff17324a);
            c.ring(180.0, center, 18.0, 18.0, 0.0, 1.8, t.accent);
            c.ring(180.0, center, 21.5, 21.5, 0.0, 0.7, with_alpha(t.accent, 110));
        } else {
            c.circle(
                play.x - grow,
                play.y - grow,
                play.w + grow * 2.0,
                t.text,
            );
        }
        // The resonant theme shows a butterfly while playing and a play arrow when paused.
        if t.wave && track.playing {
            butterfly(c, 180.0, center, 11.0, t.text);
        } else if track.playing {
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
                if t.wave { t.text } else { t.background },
            );
        }
        hits.push(Hit {
            rect: play,
            action: Action::Command(Command::PlayPause),
        });

        if self.settings.lyrics_enabled {
            let rect = Rect::new(w - 92.0, center - 13.5, 68.0, 27.0);
            let ink = if t.pirate { t.background } else { t.text };
            if t.pirate {
                c.rounded(rect, 13.5, t.accent, Some(t.text));
                if self.lyrics_visible {
                    c.rounded(Rect::new(rect.x + 3.0, rect.y + 3.0, rect.w - 6.0, rect.h - 6.0), 10.5, 0, Some(t.background));
                }
            } else if t.wave {
                c.rounded(
                    rect,
                    8.0,
                    with_alpha(t.accent, if self.lyrics_visible { 60 } else { 26 }),
                    Some(with_alpha(t.accent, 170)),
                );
                butterfly(c, rect.x + rect.w - 6.0, rect.y + 2.0, 6.0, t.accent);
            } else {
                self.pill(c, t, rect, self.lyrics_visible);
            }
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
        if t.wave {
            waveform(c, timeline, t.accent);
        }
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
        c.rounded(
            Rect::new(r.x, middle - bar / 2.0, r.w, bar),
            bar / 2.0,
            with_alpha(t.text, 46),
            None,
        );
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
        } else if knob && t.wave {
            let x = r.x + 6.0 + (r.w - 12.0) * ratio;
            let (rx, ry) = (6.0 + hover, 9.5 + hover);
            c.circle(x - 8.0, middle - 8.0, 16.0, 0x306fe3f2);
            c.polygon(&[(x, middle - ry), (x + rx, middle), (x, middle + ry), (x - rx, middle)], 0xffb9c8ff);
            c.polygon(&[(x, middle - ry), (x, middle + ry), (x - rx, middle)], 0xffc8f6ff);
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

    fn volume(&self, c: &Canvas, t: Theme, w: f32, y: f32, hits: &mut Vec<Hit>) {
        Self::card(c, t, Rect::new(10.0, y, w - 20.0, 80.0));
        let volume = self.data.audio.volume.unwrap_or(0);
        if t.ornate {
            lyre(c, 29.0, y + 22.5, t.accent);
        }
        if t.wave {
            wave_bars(c, 21.0, y + 22.5, t.accent);
        }
        c.text(
            &format!("Volume {volume}%"),
            Rect::new(if t.ornate || t.wave { 39.0 } else { 21.0 }, y + 9.0, 104.0, 27.0),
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
        } else if t.wave {
            4.0
        } else {
            0.0
        };
        let picker = Rect::new(126.0 + shift, y + 10.0, w - 150.0 - shift, 25.0);
        let ink = if t.ornate || t.pirate { t.background } else { t.text };
        if t.pirate {
            c.rounded(picker, 4.0, t.accent, Some(t.text));
            for x in [picker.x + 4.0, picker.x + picker.w - 7.0] {
                c.circle(x, picker.y + picker.h / 2.0 - 1.5, 3.0, t.background);
            }
        } else if t.ornate {
            c.rounded(picker, 6.0, t.accent, Some(t.text));
            c.rounded(
                Rect::new(picker.x + 3.0, picker.y + 3.0, picker.w - 6.0, picker.h - 6.0),
                4.0,
                0,
                Some(with_alpha(t.background, 70)),
            );
        } else {
            self.pill(c, t, picker, false);
            if t.wave {
                c.rounded(picker, 12.5, 0, Some(with_alpha(t.accent, 140)));
            }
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
        let extra = if t.wave || t.pirate { 46.0 } else { 0.0 };
        let slider = Rect::new(52.0, row - 15.0, w - 120.0 - extra, 30.0);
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
        let mute = Rect::new(w - 54.0 - extra, row - 15.0, 30.0 + extra, 30.0);
        if t.wave || t.pirate {
            let fill = if self.data.audio.muted { 56 } else { 22 };
            c.rounded(mute, 8.0, with_alpha(t.text, fill), Some(with_alpha(t.text, 60)));
            c.text(
                "Mute",
                Rect::new(mute.x + 28.0, mute.y, mute.w - 30.0, mute.h),
                12.5,
                t.text,
                true,
                true,
            );
        } else {
            self.pill(c, t, mute, self.data.audio.muted);
        }
        c.icon(
            '\u{e74f}',
            Rect::new(mute.x, mute.y, 30.0, mute.h),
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
            "Select a device to pin its charge in the island",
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

/// Two rows of curling waves.
fn sea(c: &Canvas, x: f32, y: f32, width: f32, color: u32) {
    for (row, shift) in [(0.0, 0.0), (7.0, 9.0)] {
        let mut at = x + shift;
        while at + 18.0 <= x + width {
            c.arc(at + 9.0, y + row, 9.0, 200.0, 140.0, 1.2, color);
            c.arc(at + 13.0, y + row - 3.0, 3.0, 180.0, 220.0, 1.0, color);
            at += 18.0;
        }
    }
}

const VIOLET: u32 = 0xff9d8cf5;

/// A butterfly seen from above, `size` being the span of one upper wing.
fn butterfly(c: &Canvas, x: f32, y: f32, size: f32, color: u32) {
    for side in [-1.0, 1.0] {
        let point = |px: f32, py: f32| (x + px * size * side, y + py * size);
        let upper = [point(0.08, -0.05), point(0.55, -0.72), point(1.0, -0.8), point(0.9, -0.28), point(0.55, 0.05)];
        let lower = [point(0.08, 0.05), point(0.62, 0.14), point(0.68, 0.52), point(0.36, 0.72)];
        for wing in [&upper[..], &lower[..]] {
            c.polygon(wing, with_alpha(color, 120));
            for (i, from) in wing.iter().enumerate() {
                let to = wing[(i + 1) % wing.len()];
                c.line(from.0, from.1, to.0, to.1, 0.8, color);
            }
        }
        let tip = point(0.3, -0.7);
        c.line(x, y - size * 0.3, tip.0, tip.1, 0.6, color);
    }
    c.line(x, y - size * 0.3, x, y + size * 0.42, 1.2, color);
}

/// Five little sound bars centred on `y`.
fn wave_bars(c: &Canvas, x: f32, y: f32, color: u32) {
    for (i, h) in [6.0, 12.0, 18.0, 10.0, 6.0].into_iter().enumerate() {
        c.rounded(Rect::new(x + i as f32 * 3.8, y - h / 2.0, 2.2, h), 1.1, color, None);
    }
}

/// Decorative sound trace behind the seek bar, fading from cyan to violet.
fn waveform(c: &Canvas, r: Rect, color: u32) {
    let middle = r.y + r.h / 2.0;
    let count = (r.w / 3.0) as usize;
    for i in 0..count {
        let n = i as f32;
        let h = 1.5 + 17.0 * ((n * 0.73).sin() * (n * 0.11 + 1.3).sin()).abs();
        let tone = if i * 2 < count { color } else { VIOLET };
        c.line(r.x + n * 3.0, middle - h / 2.0, r.x + n * 3.0, middle + h / 2.0, 0.8, with_alpha(tone, 110));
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
