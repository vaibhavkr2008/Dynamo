#![windows_subsystem = "windows"]

mod calls;
mod config;
mod drawing;
mod install;
mod layout;
mod lyrics;
mod notifications;
mod performance;
mod settings_window;
mod startup;
mod system;
mod update;

use config::Settings;
use drawing::Renderer;
use layout::{hit_key, Action, Hit, Page, View};
use settings_window::wide;
use std::{
    collections::HashMap,
    mem, ptr,
    sync::mpsc::{Receiver, Sender},
    time::{Duration, Instant},
};
use system::{Command, Snapshot};
use windows::{
    Foundation::{AsyncStatus, IAsyncOperation},
    Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_SINGLETHREADED},
    UI::Notifications::Management::{
        UserNotificationListener, UserNotificationListenerAccessStatus,
    },
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::{Dwm::*, Gdi::*},
    System::{
        LibraryLoader::GetModuleHandleW, SystemInformation::GetLocalTime, Threading::CreateMutexW,
    },
    UI::{
        HiDpi::*,
        Input::KeyboardAndMouse::{
            GetAsyncKeyState, GetCapture, RegisterHotKey, ReleaseCapture, SetCapture,
            UnregisterHotKey, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, VK_LBUTTON, VK_MULTIPLY,
            VK_RBUTTON,
        },
        Shell::*,
        WindowsAndMessaging::*,
    },
};

const WINDOW_CLASS: &str = "IslandNativeOverlay";
const TRAY_MESSAGE: u32 = WM_APP + 8;
const OPEN_SETTINGS: u32 = WM_APP + 9;
const TICK: usize = 1;
const GAME_HOTKEY: i32 = 20;
const GAME_HOTKEY_ROW: i32 = 21;
const EXPAND_TIME: Duration = Duration::from_secs(6);
const AUTO_HIDE_DELAY: Duration = Duration::from_millis(1500);
/// Animation frames are paced to the monitor refresh rate, never above this.
const MAX_FPS: u32 = 300;
/// Interval of the backstop WM_TIMER while frames are driven by the high-resolution timer.
const FAST_BACKSTOP_MS: u32 = 50;
/// Spotify reports its playback position behind the audio it is playing.
const SPOTIFY_LYRIC_LEAD_MS: i32 = 500;

fn main() {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        // The portable menu's "Install Dynamo" runs this from a second process.
        if std::env::args().any(|arg| arg == "--install") {
            let _ = install::install();
            return;
        }
        if install::on_launch() {
            return;
        }
        let mutex = CreateMutexW(ptr::null(), 0, wide("Local\\IslandNativeOverlay").as_ptr());
        let open_settings = std::env::args().any(|arg| arg == "--settings");
        if !mutex.is_null() && GetLastError() == ERROR_ALREADY_EXISTS {
            if open_settings {
                let existing = FindWindowW(wide(WINDOW_CLASS).as_ptr(), ptr::null());
                if !existing.is_null() {
                    PostMessageW(existing, OPEN_SETTINGS, 0, 0);
                }
            }
            CloseHandle(mutex);
            return;
        }
        let initialized = RoInitialize(RO_INIT_SINGLETHREADED).is_ok();
        let instance = GetModuleHandleW(ptr::null());
        let class = wide(WINDOW_CLASS);
        let wc = WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            lpszClassName: class.as_ptr(),
            hIcon: load_app_icon(false),
            hCursor: LoadCursorW(ptr::null_mut(), IDC_ARROW),
            ..mem::zeroed()
        };
        if RegisterClassW(&wc) == 0 {
            return;
        }
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            class.as_ptr(),
            wide("Dynamo").as_ptr(),
            WS_POPUP,
            0,
            0,
            218,
            44,
            ptr::null_mut(),
            ptr::null_mut(),
            instance,
            ptr::null_mut(),
        );
        if hwnd.is_null() {
            return;
        }
        let Some(renderer) = Renderer::new() else {
            DestroyWindow(hwnd);
            return;
        };
        let mut app = Box::new(App::new(hwnd, renderer));
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, (&mut *app as *mut App) as isize);
        app.register_hotkeys();
        app.tray(true);
        app.tick();
        SetTimer(hwnd, TICK, app.interval, None);
        if open_settings {
            app.open_settings();
        }
        let state: *mut App = &mut *app;
        run_message_loop(state);
        app.tray(false);
        let _ = app.commands.send(Command::Stop);
        let restart = app.restart;
        drop(app);
        if initialized {
            RoUninitialize();
        }
        if !mutex.is_null() {
            CloseHandle(mutex);
        }
        if restart {
            let _ = update::relaunch();
        }
    }
}

/// Pumps messages and, while the island animates, drives frames from a high-resolution
/// waitable timer so animation can run at the monitor refresh rate (up to MAX_FPS) instead of
/// the ~64 Hz granularity of WM_TIMER.
unsafe fn run_message_loop(app: *mut App) {
    use windows_sys::Win32::System::Threading::{
        CreateWaitableTimerExW, SetWaitableTimer, CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, INFINITE,
        TIMER_ALL_ACCESS,
    };
    let mut timer = CreateWaitableTimerExW(
        ptr::null(),
        ptr::null(),
        CREATE_WAITABLE_TIMER_HIGH_RESOLUTION,
        TIMER_ALL_ACCESS,
    );
    if timer.is_null() {
        timer = CreateWaitableTimerExW(ptr::null(), ptr::null(), 0, TIMER_ALL_ACCESS);
    }
    let mut msg: MSG = mem::zeroed();
    let mut next_frame = Instant::now();
    'pump: loop {
        while PeekMessageW(&mut msg, ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
            if msg.message == WM_QUIT {
                break 'pump;
            }
            if !settings_window::handle_dialog_message(&msg) {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        let fast = !timer.is_null() && (*app).fast && !(*app).picker_open;
        if fast {
            let now = Instant::now();
            if now >= next_frame {
                (*app).tick();
                let period = (*app).frame_period;
                next_frame = if now.duration_since(next_frame) > period {
                    now + period
                } else {
                    next_frame + period
                };
            }
        }
        if fast && (*app).fast {
            // Wait for the compositor so each frame lands on its own refresh; a timer drifts
            // against vsync and shows up as judder. It returns at once when it cannot wait,
            // in which case the timer below paces the frames.
            let waiting = Instant::now();
            if DwmFlush() >= 0
                && (waiting.elapsed() >= Duration::from_millis(1)
                    || (*app).last_frame.elapsed() >= (*app).frame_period / 2)
            {
                next_frame = Instant::now();
                continue;
            }
            let due = next_frame.saturating_duration_since(Instant::now());
            // Negative due time is relative, in 100 ns units.
            let due_100ns = -((due.as_nanos() / 100).max(1) as i64);
            SetWaitableTimer(timer, &due_100ns, 0, None, ptr::null(), 0);
            MsgWaitForMultipleObjectsEx(1, &timer, INFINITE, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
        } else {
            next_frame = Instant::now();
            MsgWaitForMultipleObjectsEx(0, ptr::null(), INFINITE, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
        }
    }
    if !timer.is_null() {
        CloseHandle(timer);
    }
}

/// Frame period for the monitor the window is on: its refresh rate, clamped to 60..=MAX_FPS.
fn refresh_period(hwnd: HWND) -> Duration {
    let hz = unsafe {
        let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let mut info: MONITORINFOEXW = mem::zeroed();
        info.monitorInfo.cbSize = mem::size_of::<MONITORINFOEXW>() as u32;
        let mut mode: DEVMODEW = mem::zeroed();
        mode.dmSize = mem::size_of::<DEVMODEW>() as u16;
        if GetMonitorInfoW(
            monitor,
            &mut info as *mut MONITORINFOEXW as *mut MONITORINFO,
        ) != 0
            && EnumDisplaySettingsW(info.szDevice.as_ptr(), ENUM_CURRENT_SETTINGS, &mut mode) != 0
        {
            mode.dmDisplayFrequency
        } else {
            60
        }
    };
    let hz = if hz <= 1 { 60 } else { hz.clamp(60, MAX_FPS) };
    Duration::from_secs_f64(1.0 / hz as f64)
}

struct App {
    hwnd: HWND,
    renderer: Renderer,
    settings: Settings,
    commands: Sender<Command>,
    updates: Receiver<Snapshot>,
    data: Snapshot,
    has_snapshot: bool,
    page: Page,
    page_index: usize,
    hits: Vec<Hit>,
    width: f32,
    height: f32,
    scale: f32,
    rect: RECT,
    visible: bool,
    dirty: bool,
    interval: u32,
    fast: bool,
    frame_period: Duration,
    width_spring: Spring,
    height_spring: Spring,
    expand_spring: Spring,
    dock_spring: Spring,
    tab_spring: Spring,
    page_spring: Spring,
    lyric_spring: Spring,
    opacity_spring: Spring,
    page_dir: f32,
    hover_weights: HashMap<u64, f32>,
    eq_bars: [f32; 4],
    last_hover: Instant,
    /// Last time something kept an auto-hiding island on screen.
    last_active: Instant,
    event_until: Instant,
    pointer: (f32, f32),
    pointer_inside: bool,
    clock: String,
    timer: Countdown,
    call_start: Option<(usize, Instant)>,
    timer_text: String,
    call_time: String,
    monitor: HMONITOR,
    notification_request: Option<IAsyncOperation<UserNotificationListenerAccessStatus>>,
    drag_slider: Option<drawing::Rect>,
    drag_seek: Option<drawing::Rect>,
    seek_preview: Option<f32>,
    created: Instant,
    last_frame: Instant,
    phase: f32,
    disc_angle: f32,
    lyrics_visible: bool,
    lyrics_sideways: bool,
    lyrics_service: Option<lyrics::Service>,
    lyrics_track: Option<lyrics::Track>,
    lyrics: lyrics::Lyrics,
    lyric_index: usize,
    lyric_scroll: f32,
    lyric_offset: i32,
    stopwatch: Stopwatch,
    stopwatch_text: String,
    lap_text: String,
    laps: u32,
    download_sample: (Instant, u64),
    download_speed: u64,
    game_session: Option<performance::Session>,
    game_metrics: performance::Metrics,
    game_pid: Option<u32>,
    game_hidden_pid: Option<u32>,
    game_opened: Instant,
    picker_open: bool,
    opacity: f32,
    /// Running from the install folder: starts at sign-in, updates itself, has no Exit.
    installed: bool,
    updater: Option<Receiver<std::path::PathBuf>>,
    staged_update: Option<std::path::PathBuf>,
    restart: bool,
    /// Notifications without an arrival time that were cleared this session.
    cleared_unknown: Vec<(String, u64)>,
}

impl App {
    fn new(hwnd: HWND, renderer: Renderer) -> Self {
        let settings = Settings::load();
        let lyrics_visible = settings.lyrics_enabled && settings.lyrics_show;
        let installed = install::is_installed();
        if installed {
            install::refresh();
        } else if settings.startup_enabled {
            let _ = startup::set_enabled(true);
        }
        let (commands, updates) = system::start(settings.clone());
        let now = Instant::now();
        let timer_text = format!("{:02}:00", settings.timer_minutes);
        Self {
            hwnd,
            renderer,
            settings,
            commands,
            updates,
            data: Snapshot::default(),
            has_snapshot: false,
            page: Page::Now,
            page_index: 0,
            hits: vec![],
            width: 218.0,
            height: 44.0,
            scale: 1.0,
            rect: unsafe { mem::zeroed() },
            visible: false,
            dirty: true,
            interval: 200,
            fast: false,
            frame_period: refresh_period(hwnd),
            width_spring: Spring::new(218.0),
            height_spring: Spring::new(44.0),
            expand_spring: Spring::new(0.0),
            dock_spring: Spring::new(0.0),
            tab_spring: Spring::new(0.0),
            page_spring: Spring::new(1.0),
            lyric_spring: Spring::new(0.0),
            opacity_spring: Spring::new(255.0),
            page_dir: 1.0,
            hover_weights: HashMap::new(),
            eq_bars: [0.25, 0.55, 0.35, 0.45],
            last_hover: now - Duration::from_secs(10),
            last_active: now,
            event_until: now,
            pointer: (-1.0, -1.0),
            pointer_inside: false,
            clock: clock(),
            timer: Countdown::default(),
            call_start: None,
            timer_text,
            call_time: "00:00".into(),
            monitor: ptr::null_mut(),
            notification_request: None,
            drag_slider: None,
            drag_seek: None,
            seek_preview: None,
            created: now,
            last_frame: now,
            phase: 0.0,
            disc_angle: 0.0,
            lyrics_visible,
            lyrics_sideways: true,
            lyrics_service: None,
            lyrics_track: None,
            lyrics: lyrics::Lyrics::Idle,
            lyric_index: 0,
            lyric_scroll: 0.0,
            lyric_offset: 0,
            stopwatch: Stopwatch::default(),
            stopwatch_text: "00:00.0".into(),
            lap_text: String::new(),
            laps: 0,
            download_sample: (now, 0),
            download_speed: 0,
            game_session: None,
            game_metrics: performance::Metrics::default(),
            game_pid: None,
            game_hidden_pid: None,
            game_opened: now,
            picker_open: false,
            installed,
            updater: installed.then(update::start),
            staged_update: None,
            restart: false,
            opacity: 255.0,
            cleared_unknown: Vec::new(),
        }
    }

    fn view(&self) -> View<'_> {
        let page_t = self.page_spring.value.clamp(0.0, 1.0);
        View {
            settings: &self.settings,
            data: &self.data,
            page: self.page,
            index: self.page_index,
            clock: &self.clock,
            timer: &self.timer_text,
            timer_running: self.timer.deadline.is_some(),
            timer_active: self.timer.active(),
            timer_progress: self.timer.progress(),
            timer_length: if self.timer.active() {
                (self.timer.total.as_secs() / 60) as u32
            } else {
                self.settings.timer_minutes
            },
            lap: &self.lap_text,
            download_speed: self.download_speed,
            stopwatch: &self.stopwatch_text,
            stopwatch_running: self.stopwatch.started.is_some(),
            call_duration: &self.call_time,
            pointer: self.pointer,
            lyrics: &self.lyrics,
            lyrics_visible: self.lyrics_visible,
            lyrics_sideways: self.lyrics_sideways,
            lyric_index: self.lyric_index,
            lyric_scroll: self.lyric_scroll,
            lyric_offset: self.lyric_offset,
            phase: self.phase,
            disc_angle: self.disc_angle,
            gaming: self.game_session.is_some(),
            game: &self.game_metrics,
            expand_progress: self.expand_spring.value,
            dock_progress: self.dock_spring.value,
            tab_pos: self.tab_spring.value,
            // Starting part-way in avoids a blank blink between tabs.
            page_fade: 0.25 + 0.75 * page_t,
            page_slide: self.page_dir * (1.0 - self.page_spring.value) * 16.0,
            hover_weights: &self.hover_weights,
            eq_bars: self.eq_bars,
            seek_preview: self.seek_preview,
        }
    }

    fn set_page(&mut self, page: Page) {
        if self.page != page {
            let old_tab = tab_index(self.page);
            let new_tab = tab_index(page);
            self.page_dir = if new_tab >= old_tab { 1.0 } else { -1.0 };
            self.page = page;
            self.page_index = 0;
            self.page_spring.value = 0.0;
            self.page_spring.velocity = 0.0;
            self.page_spring.target = 1.0;
            self.hover_weights.clear();
            self.dirty = true;
        }
    }

    fn event(&mut self, page: Page) {
        if self.game_session.is_some() {
            return;
        }
        if self.settings.expand_on_event && (!self.pointer_inside || page == Page::Calls) {
            self.set_page(page);
            self.event_until = Instant::now() + EXPAND_TIME;
        }
    }

    fn update_snapshot(&mut self, mut next: Snapshot) {
        self.filter_cleared(&mut next.notifications);
        if self.has_snapshot {
            let new_call = next.calls.iter().any(|call| {
                !self.data.calls.iter().any(|old| {
                    old.app == call.app && old.hwnd == call.hwnd && old.incoming == call.incoming
                })
            });
            let new_notice = next.notifications.first().is_some_and(|n| {
                n.is_recent()
                    && !self
                        .data
                        .notifications
                        .iter()
                        .any(|old| n.id == old.id && n.app_id == old.app_id)
            });
            let new_track = !next.media.title.is_empty()
                && (next.media.title != self.data.media.title
                    || next.media.playing != self.data.media.playing);
            let new_download = next.downloads.iter().any(|download| {
                !self
                    .data
                    .downloads
                    .iter()
                    .any(|old| old.name == download.name)
            });
            if new_call {
                self.event(Page::Calls);
            } else if new_notice {
                self.event(Page::Inbox);
            } else if new_track {
                if self.settings.lyrics_layout == "Bar" && self.lyrics_visible && next.media.playing
                {
                    if !self.pointer_inside {
                        self.set_page(Page::Now);
                        self.event_until = Instant::now();
                    }
                } else {
                    self.event(Page::Now);
                }
            } else if new_download {
                self.event(Page::Downloads);
            } else if next.audio.volume != self.data.audio.volume
                || next.audio.muted != self.data.audio.muted
                || next.battery.plugged != self.data.battery.plugged
            {
                self.event(Page::Now);
            }
        } else if !next.calls.is_empty() {
            self.event(Page::Calls);
        }
        if let Some(call) = next.calls.iter().find(|call| !call.incoming) {
            if self.call_start.is_none_or(|(hwnd, _)| hwnd != call.hwnd) {
                self.call_start = Some((call.hwnd, Instant::now()));
            }
        } else {
            self.call_start = None;
        }
        if next.calls.is_empty() && self.page == Page::Calls {
            self.set_page(Page::Now);
        }
        if next != self.data {
            self.renderer.artwork(&next.media.artwork);
            self.data = next;
            self.dirty = true;
        }
        self.has_snapshot = true;
    }

    /// Swaps in a downloaded update once restarting would not interrupt anything.
    fn install_update(&mut self) {
        if let Some(path) = self.updater.as_ref().and_then(|updates| updates.try_recv().ok()) {
            self.staged_update = Some(path);
        }
        let settings_open =
            unsafe { !FindWindowW(wide("IslandSettingsWindow").as_ptr(), ptr::null()).is_null() };
        let busy = !self.data.calls.is_empty()
            || self.timer.active()
            || self.stopwatch.started.is_some()
            || self.stopwatch_text != "00:00.0"
            || self.game_session.is_some()
            || self.pointer_inside
            || settings_open;
        if busy || self.restart {
            return;
        }
        if let Some(path) = self.staged_update.take() {
            if update::apply(&path).is_ok() {
                self.restart = true;
                unsafe {
                    PostMessageW(self.hwnd, WM_CLOSE, 0, 0);
                }
            }
        }
    }

    fn tick(&mut self) {
        self.install_update();
        let now = Instant::now();
        let dt = now.duration_since(self.last_frame).as_secs_f32().min(0.25);
        self.last_frame = now;
        // Coming out of idle the gap since the last tick can be long; starting a spring with
        // it would make the island jump on its first frame.
        let motion_dt = if self.fast {
            dt
        } else {
            dt.min(self.frame_period.as_secs_f32())
        };
        self.phase = self.created.elapsed().as_secs_f32() * 0.48;
        if self.data.media.playing {
            self.disc_angle = (self.disc_angle + dt * 46.0) % 360.0;
            let eq_step = 1.0 - (-14.0 * dt).exp();
            for (i, bar) in self.eq_bars.iter_mut().enumerate() {
                let target = 0.26 + 0.74 * ((self.phase * 6.4 + i as f32 * 1.55).sin() * 0.5 + 0.5);
                *bar += (target - *bar) * eq_step;
            }
        } else {
            let eq_step = 1.0 - (-10.0 * dt).exp();
            for bar in &mut self.eq_bars {
                *bar += (0.20 - *bar) * eq_step;
            }
        }
        while let Ok(snapshot) = self.updates.try_recv() {
            self.update_snapshot(snapshot);
        }
        self.update_lyrics(motion_dt);
        if let Some(session) = &self.game_session {
            while let Ok(metrics) = session.updates.try_recv() {
                self.game_metrics = metrics;
                self.dirty = true;
            }
        }
        if self.timer.finish_if_due() {
            self.event(Page::Tools);
            unsafe {
                windows_sys::Win32::System::Diagnostics::Debug::MessageBeep(MB_ICONINFORMATION);
            }
        }
        let time = clock();
        if self.clock != time {
            self.clock = time;
            self.dirty = true;
        }
        let timer_text = if self.timer.finished {
            "Done!".into()
        } else if self.timer.active() {
            duration_text(self.timer.remaining())
        } else {
            format!("{:02}:00", self.settings.timer_minutes)
        };
        if timer_text != self.timer_text {
            self.timer_text = timer_text;
            self.dirty = true;
        }
        let stopwatch_text = self.stopwatch.text();
        if self.stopwatch_text != stopwatch_text {
            self.stopwatch_text = stopwatch_text;
            if self.page == Page::Tools {
                self.dirty = true;
            }
        }
        let elapsed = now.duration_since(self.download_sample.0).as_secs_f32();
        let total: u64 = self.data.downloads.iter().map(|d| d.bytes).sum();
        // Sizes refresh less often than this runs, so wait for a change before measuring;
        // a long stretch without one means the download has stalled.
        if elapsed >= 1.0 && (total != self.download_sample.1 || elapsed >= 5.0) {
            let speed = (total.saturating_sub(self.download_sample.1) as f32 / elapsed) as u64;
            // The first sample of a new download has nothing to compare against.
            let speed = if self.download_sample.1 == 0 { 0 } else { speed };
            self.download_sample = (now, total);
            if speed != self.download_speed {
                self.download_speed = speed;
                self.dirty = true;
            }
        }
        let call_time = self
            .call_start
            .map(|(_, started)| duration_text(started.elapsed()))
            .unwrap_or_else(|| "00:00".into());
        if self.call_time != call_time {
            self.call_time = call_time;
            self.dirty = true;
        }
        if self
            .notification_request
            .as_ref()
            .is_some_and(|request| request.Status().ok() != Some(AsyncStatus::Started))
        {
            self.notification_request = None;
            let _ = self
                .commands
                .send(Command::Configure(self.settings.clone()));
        }

        let mut cursor: POINT = unsafe { mem::zeroed() };
        unsafe {
            GetCursorPos(&mut cursor);
        }
        if (self.drag_slider.is_some() || self.drag_seek.is_some())
            && unsafe { GetCapture() } != self.hwnd
        {
            self.drag_slider = None;
            self.drag_seek = None;
            self.seek_preview = None;
        }
        let inside = self.visible
            && cursor.x >= self.rect.left
            && cursor.x < self.rect.right
            && cursor.y >= self.rect.top
            && cursor.y < self.rect.bottom;
        let outside_click = self.visible
            && !inside
            && self.drag_slider.is_none()
            && self.drag_seek.is_none()
            && unsafe {
                ((GetAsyncKeyState(VK_LBUTTON as i32) as u16)
                    | (GetAsyncKeyState(VK_RBUTTON as i32) as u16))
                    & 0x8000
                    != 0
            };
        if self.game_session.is_some()
            && self.visible
            && !inside
            && now.duration_since(self.game_opened) > Duration::from_millis(200)
            && unsafe {
                ((GetAsyncKeyState(VK_LBUTTON as i32) as u16)
                    | (GetAsyncKeyState(VK_RBUTTON as i32) as u16))
                    & 0x8001
                    != 0
            }
        {
            self.close_game();
        }
        if outside_click {
            self.event_until = now;
            self.last_hover = now - Duration::from_secs(1);
            self.dirty = true;
        } else if self.pointer_inside && !inside {
            // Moving the cursor off the island clears any click-to-expand hold so it collapses back to normal.
            self.event_until = now;
        }
        if inside && self.dock_spring.value < 0.45 {
            self.last_hover = now;
        }
        let pointer = if inside {
            (
                (cursor.x - self.rect.left) as f32 / self.scale,
                (cursor.y - self.rect.top) as f32 / self.scale,
            )
        } else {
            (-1.0, -1.0)
        };
        let old_hit = self
            .hits
            .iter()
            .position(|hit| hit.rect.contains(self.pointer.0, self.pointer.1));
        let new_hit = self
            .hits
            .iter()
            .position(|hit| hit.rect.contains(pointer.0, pointer.1));
        if old_hit != new_hit {
            self.dirty = true;
        }
        self.pointer = pointer;
        self.pointer_inside = inside;

        let hovered_key = new_hit.map(|idx| hit_key(self.page, self.hits[idx].rect));
        if let Some(key) = hovered_key {
            self.hover_weights.entry(key).or_insert(0.0);
        }
        let mut hovering = false;
        let hover_step = 1.0 - (-18.0 * motion_dt).exp();
        self.hover_weights.retain(|&key, weight| {
            let target = if Some(key) == hovered_key { 1.0 } else { 0.0 };
            let prev = *weight;
            *weight += (target - *weight) * hover_step;
            if (*weight - target).abs() < 0.01 {
                *weight = target;
            } else {
                hovering = true;
            }
            if (*weight - prev).abs() > 0.002 {
                self.dirty = true;
            }
            *weight > 0.005 || Some(key) == hovered_key
        });

        let gaming = self.game_session.is_some();
        let (monitor, info, dpi_scale, fullscreen) = monitor_info(
            self.hwnd,
            self.settings.follow_monitor || gaming,
            self.monitor,
        );
        let work_width = (info.rcWork.right - info.rcWork.left - 16).max(240) as f32;
        let work_height = (info.rcWork.bottom - info.rcWork.top - 16).max(140) as f32;
        let base_scale = dpi_scale * self.settings.ui_scale as f32 / 100.0;
        self.lyrics_sideways = self.settings.lyrics_layout == "Panel"
            && work_width / base_scale >= self.settings.width as f32 + 340.0;
        let desired_width = self.view().expanded_width();
        let desired_height = self.view().height();
        let scale = base_scale
            .min(work_width / desired_width)
            .min(work_height / desired_height)
            .max(0.6);
        if self.monitor != monitor || (scale - self.scale).abs() > 0.01 {
            self.monitor = monitor;
            self.scale = scale;
            self.dirty = true;
        }
        let foreground = unsafe { GetForegroundWindow() };
        let mut foreground_pid = 0;
        if !foreground.is_null() {
            unsafe {
                GetWindowThreadProcessId(foreground, &mut foreground_pid);
            }
        }
        if self
            .game_hidden_pid
            .is_some_and(|pid| pid != foreground_pid && foreground != self.hwnd)
        {
            self.game_hidden_pid = None;
        }
        let suppressed = self
            .game_hidden_pid
            .is_some_and(|pid| pid == foreground_pid);
        if settings_window::is_open()
            || (!gaming && ((self.settings.hide_fullscreen && fullscreen) || suppressed))
        {
            if self.visible {
                unsafe {
                    ShowWindow(self.hwnd, SW_HIDE);
                }
                self.visible = false;
                self.renderer.release_surface();
            }
            // An auto-hiding island restores quietly as the top dock once this reason passes.
            if self.settings.auto_hide {
                self.dock_spring.value = 1.0;
                self.dock_spring.velocity = 0.0;
                self.dock_spring.target = 1.0;
            }
            self.fast = false;
            self.set_interval(250);
            return;
        }
        let incoming = self.settings.expand_on_event
            && self.page == Page::Calls
            && self.data.calls.iter().any(|call| call.incoming);
        let dock_w = if !self.data.calls.is_empty() || self.timer.active() || self.data.media.playing {
            144.0
        } else {
            124.0
        };
        let dock_h = 11.0;
        let expanded = gaming
            || (!self.settings.auto_hide
                && self.view().lyrics_panel()
                && self.page == Page::Now
                && self.data.media.playing)
            || self.drag_slider.is_some()
            || self.drag_seek.is_some()
            || (inside && self.dock_spring.value < 0.65)
            || now.duration_since(self.last_hover) < Duration::from_millis(150)
            || now < self.event_until
            || incoming;
        // Hovering the top dock (or the strip down to the active island) wakes it and keeps it visible.
        let at_top_edge = self.settings.auto_hide && {
            let half = (self.width.max(dock_w) * scale / 2.0) as i32 + 14;
            let middle = (info.rcWork.left + info.rcWork.right) / 2;
            let bottom = (self.rect.bottom + 4).max(info.rcWork.top + (16.0 * scale) as i32);
            (cursor.x - middle).abs() <= half
                && cursor.y >= info.rcMonitor.top
                && cursor.y < bottom
        };
        if expanded || at_top_edge || self.data.calls.iter().any(|call| call.incoming) {
            self.last_active = now;
        }
        let docked =
            self.settings.auto_hide && now.duration_since(self.last_active) > AUTO_HIDE_DELAY;
        let opacity_target = if docked {
            if !self.data.calls.is_empty() || self.timer.active() || self.data.media.playing {
                235.0
            } else {
                (self.settings.idle_opacity as f32 * 2.55).max(195.0)
            }
        } else if expanded || self.view().inline_lyrics() {
            255.0
        } else {
            self.settings.idle_opacity as f32 * 2.55
        };
        let previous_opacity = self.opacity;
        self.opacity_spring.target = opacity_target;
        let fading = self.opacity_spring.step(
            motion_dt,
            if self.settings.animation_ms == 0 { 0 } else { 220 },
            "Smooth",
            0.4,
        );
        self.opacity = self.opacity_spring.value.clamp(0.0, 255.0);
        if (self.opacity - previous_opacity).abs() > 0.1 {
            self.dirty = true;
        }
        let max_width = ((info.rcWork.right - info.rcWork.left - 16) as f32 / scale).max(240.0);
        let max_height = ((info.rcWork.bottom - info.rcWork.top - 16) as f32 / scale).max(140.0);
        let target_width = if docked {
            dock_w
        } else {
            (if expanded {
                self.view().expanded_width()
            } else {
                self.view().compact_width()
            })
            .min(max_width)
        };
        let target_height = if docked {
            dock_h
        } else {
            (if expanded { self.view().height() } else { 44.0 }).min(max_height)
        };

        self.width_spring.target = target_width;
        self.height_spring.target = target_height;
        self.expand_spring.target = if expanded && !docked { 1.0 } else { 0.0 };
        self.dock_spring.target = if docked { 1.0 } else { 0.0 };
        self.tab_spring.target = tab_index(self.page);

        let ms = self.settings.animation_ms;
        let style = self.settings.animation_style.as_str();
        // Apple Dynamic Island physics: width leads slightly when opening, height tucks slightly
        // faster when closing, and inner content settles cleanly without jitter.
        let (w_ms, h_ms, e_ms, size_style, expand_damping) = if ms == 0 {
            (0, 0, 0, style, 1.0)
        } else if expanded && !docked {
            (
                (ms * 90 / 100).max(40),
                (ms * 104 / 100).max(40),
                (ms * 96 / 100).max(40),
                style,
                if style == "Spring" { 0.88 } else if style == "Crisp" { 0.96 } else { 1.0 },
            )
        } else {
            let collapse_style = if style == "Spring" { "Smooth" } else { style };
            (
                (ms * 94 / 100).max(40),
                (ms * 86 / 100).max(40),
                (ms * 84 / 100).max(40),
                collapse_style,
                if style == "Crisp" { 0.96 } else { 0.95 },
            )
        };
        let old_width = self.width;
        let old_height = self.height;
        let w_moving = self.width_spring.step(motion_dt, w_ms, size_style, 0.05);
        let h_moving = self.height_spring.step(motion_dt, h_ms, size_style, 0.05);
        let e_moving = self.expand_spring.step_damped(motion_dt, e_ms, expand_damping, 0.002);
        let dock_moving = self.dock_spring.step(
            motion_dt,
            if ms == 0 {
                0
            } else if docked {
                (ms * 112 / 100).max(40)
            } else {
                (ms * 90 / 100).max(40)
            },
            if docked && style == "Spring" { "Smooth" } else { style },
            0.002,
        );
        let tab_moving = self.tab_spring.step(
            motion_dt,
            if ms == 0 { 0 } else { (ms * 78 / 100).max(110).min(ms) },
            style,
            0.002,
        );
        let page_fading = self.page_spring.step(
            motion_dt,
            if ms == 0 { 0 } else { (ms * 72 / 100).max(100).min(ms) },
            "Smooth",
            0.003,
        );
        self.width = self.width_spring.value.clamp(100.0, max_width);
        self.height = self.height_spring.value.clamp(9.0, max_height);
        if (old_width - self.width).abs() >= 0.05
            || (old_height - self.height).abs() >= 0.05
            || e_moving
            || dock_moving
            || tab_moving
            || page_fading
        {
            self.dirty = true;
        }
        let moving = w_moving || h_moving || e_moving || dock_moving || tab_moving || page_fading;
        let interactive = self.expand_spring.value >= 0.72
            && self.dock_spring.value < 0.25
            && self.height >= 95.0
            && self.width >= if gaming { 425.0 } else { 320.0 };
        // Match the parity of the work area so the window's centre never steps by a pixel.
        let mut pixel_w = (self.width * scale).ceil() as i32;
        pixel_w += (info.rcWork.right - info.rcWork.left - pixel_w) & 1;
        let pixel_h = (self.height * scale).ceil() as i32;
        let dock_p = self.dock_spring.value.clamp(0.0, 1.0);
        let offset_px = (self.settings.offset as f32 * (1.0 - dock_p) * scale).round() as i32;
        let Some((x, y)) = placement(
            info.rcWork,
            pixel_w,
            pixel_h,
            offset_px,
            &self.data.calls,
        ) else {
            if self.visible {
                unsafe {
                    ShowWindow(self.hwnd, SW_HIDE);
                }
                self.visible = false;
                self.renderer.release_surface();
            }
            self.fast = false;
            self.set_interval(250);
            return;
        };
        if self.rect.left != x
            || self.rect.top != y
            || self.rect.right - self.rect.left != pixel_w
            || self.rect.bottom - self.rect.top != pixel_h
        {
            self.dirty = true;
        }
        let lyric_scrolling =
            self.lyrics_visible && (self.lyric_scroll - self.lyric_index as f32).abs() > 0.005;
        if lyric_scrolling {
            self.dirty = true;
        }
        let downloading =
            interactive && self.page == Page::Tools && !self.data.downloads.is_empty();
        let animated = downloading
            || self.settings.live_gradient
            && config::Theme::from_settings(&self.settings)
                .gradient
                .is_some()
            || self.data.media.playing
                && (interactive && self.page == Page::Now
                    || !expanded
                    || self.view().inline_lyrics())
            || (self.lyrics_visible && interactive && (self.data.media.playing || lyric_scrolling));
        if self.dirty || !self.visible || animated {
            let call_image = self
                .data
                .calls
                .get(self.page_index.min(self.data.calls.len().saturating_sub(1)))
                .map(|call| call.avatar_path.as_str())
                .unwrap_or("");
            self.renderer.call_avatar(call_image);
            let mut hits = Vec::new();
            let view = self.view();
            let drawn = self.renderer.frame(
                self.hwnd,
                x,
                y,
                (pixel_w, pixel_h),
                scale,
                self.opacity.round() as u8,
                |canvas| {
                    let inset = (pixel_w as f32 / scale - self.width) / 2.0;
                    canvas.translated(inset, 0.0, || {
                        hits = view.draw(canvas, self.width, self.height, interactive);
                    });
                },
            );
            if drawn {
                self.hits = hits;
                self.rect = RECT {
                    left: x,
                    top: y,
                    right: x + pixel_w,
                    bottom: y + pixel_h,
                };
                self.dirty = false;
                if !self.visible {
                    unsafe {
                        ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
                        SetWindowPos(
                            self.hwnd,
                            HWND_TOPMOST,
                            0,
                            0,
                            0,
                            0,
                            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                        );
                    }
                    self.visible = true;
                }
            }
        }
        let fast = moving || fading || hovering || lyric_scrolling;
        if fast && !self.fast {
            self.frame_period = refresh_period(self.hwnd);
        }
        self.fast = fast;
        self.set_interval(if fast {
            FAST_BACKSTOP_MS
        } else if gaming {
            30
        } else if animated && expanded {
            33
        } else if animated {
            33
        } else if expanded {
            70
        } else {
            180
        });
    }

    fn update_lyrics(&mut self, motion_dt: f32) {
        if !self.settings.lyrics_enabled || !self.lyrics_visible {
            return;
        }
        if let Some(service) = &self.lyrics_service {
            while let Ok((track, lyrics)) = service.receiver.try_recv() {
                if self.lyrics_track.as_ref() == Some(&track) {
                    self.lyrics = lyrics;
                    self.lyric_index = 0;
                    self.lyric_scroll = 0.0;
                    self.lyric_spring = Spring::new(0.0);
                    self.dirty = true;
                }
            }
        }
        let track = lyrics::Track::from_media(&self.data.media);
        if track != self.lyrics_track {
            self.lyrics_track = track.clone();
            self.lyric_index = 0;
            self.lyric_scroll = 0.0;
            self.lyric_spring = Spring::new(0.0);
            if let Some(track) = track {
                self.lyrics = lyrics::Lyrics::Loading;
                self.lyrics_service
                    .get_or_insert_with(lyrics::Service::start)
                    .request(track);
            } else {
                self.lyrics = lyrics::Lyrics::Idle;
            }
            self.dirty = true;
        }
        if self.lyrics_track.is_none()
            && !self.data.media.title.is_empty()
            && matches!(self.lyrics, lyrics::Lyrics::Idle)
        {
            self.lyrics = lyrics::Lyrics::Unavailable;
            self.dirty = true;
        }
        if matches!(self.lyrics, lyrics::Lyrics::Synced(_)) {
            let lead = if self.data.media.app == "Spotify" {
                SPOTIFY_LYRIC_LEAD_MS
            } else {
                0
            };
            let index = self
                .lyrics
                .active_line(self.data.media.position(), self.lyric_offset + lead);
            if index != self.lyric_index {
                self.set_lyric_index(index);
            }
        }
        let lyric_ms = if self.settings.animation_ms == 0 { 0 } else { 360 };
        self.lyric_spring.step(motion_dt, lyric_ms, "Smooth", 0.003);
        self.lyric_scroll = self.lyric_spring.value;
    }

    fn filter_cleared(&self, notices: &mut Vec<notifications::Notice>) {
        let cleared_at = self.settings.inbox_cleared_at;
        notices.retain(|n| {
            if n.arrival == 0 {
                !self
                    .cleared_unknown
                    .iter()
                    .any(|(app_id, id)| *app_id == n.app_id && *id == n.id)
            } else {
                n.arrival > cleared_at
            }
        });
    }

    /// Hides every notification currently in the inbox. Windows' own notification
    /// history is left untouched; newer notifications still appear.
    fn clear_inbox(&mut self) {
        let newest = self
            .data
            .notifications
            .iter()
            .map(|n| n.arrival)
            .max()
            .unwrap_or(0);
        self.settings.inbox_cleared_at = self.settings.inbox_cleared_at.max(newest);
        for n in self.data.notifications.iter().filter(|n| n.arrival == 0) {
            self.cleared_unknown.push((n.app_id.clone(), n.id));
        }
        self.data.notifications.clear();
        self.page_index = 0;
        if let Err(error) = self.settings.save() {
            self.data.message = format!("Unable to save inbox state · {error}");
        }
        self.dirty = true;
    }

    fn set_lyric_index(&mut self, index: usize) {
        let current = self.lyric_spring.value;
        if (index as f32 - current).abs() > 4.0 {
            self.lyric_spring.value = index as f32 - (index as f32 - current).signum() * 1.5;
        }
        self.lyric_index = index;
        self.lyric_spring.target = index as f32;
        self.dirty = true;
    }

    fn register_hotkeys(&self) {
        unsafe {
            UnregisterHotKey(self.hwnd, GAME_HOTKEY);
            UnregisterHotKey(self.hwnd, GAME_HOTKEY_ROW);
            if self.settings.gaming_overlay {
                RegisterHotKey(
                    self.hwnd,
                    GAME_HOTKEY,
                    MOD_CONTROL | MOD_NOREPEAT,
                    VK_MULTIPLY as u32,
                );
                RegisterHotKey(
                    self.hwnd,
                    GAME_HOTKEY_ROW,
                    MOD_CONTROL | MOD_SHIFT | MOD_NOREPEAT,
                    b'8' as u32,
                );
            }
        }
    }

    fn toggle_game(&mut self) {
        if self.game_session.is_some() {
            self.close_game();
            return;
        }
        if !self.settings.gaming_overlay {
            return;
        }
        let foreground = unsafe { GetForegroundWindow() };
        let (pid, name) = performance::foreground_process(foreground);
        self.game_metrics = performance::Metrics {
            app: name.clone(),
            capture_status: "Starting frame capture…".into(),
            ..performance::Metrics::default()
        };
        self.game_pid = Some(pid);
        self.game_opened = Instant::now();
        unsafe {
            GetAsyncKeyState(VK_LBUTTON as i32);
            GetAsyncKeyState(VK_RBUTTON as i32);
        }
        self.game_hidden_pid = None;
        self.game_session = Some(performance::Session::start(pid, name));
        self.event_until = Instant::now();
        self.dirty = true;
        self.tick();
    }

    fn close_game(&mut self) {
        self.game_hidden_pid = self.game_pid.take();
        if self.visible {
            unsafe {
                ShowWindow(self.hwnd, SW_HIDE);
            }
            self.visible = false;
        }
        self.game_session = None;
        self.renderer.release_surface();
        self.game_metrics = performance::Metrics::default();
        self.event_until = Instant::now();
        self.dirty = true;
    }

    fn set_interval(&mut self, interval: u32) {
        if self.interval != interval {
            self.interval = interval;
            unsafe {
                SetTimer(self.hwnd, TICK, interval, None);
            }
        }
    }

    fn click(&mut self, lp: LPARAM) {
        let (x, y) = point_from_lparam(lp);
        let (x, y) = (x as f32 / self.scale, y as f32 / self.scale);
        if let Some(slider) = self.drag_slider.take() {
            self.action(Action::Volume(slider), x);
            unsafe {
                ReleaseCapture();
            }
        } else if let Some(seek) = self.drag_seek.take() {
            self.seek_preview = None;
            self.action(Action::Seek(seek), x);
            unsafe {
                ReleaseCapture();
            }
        } else if let Some(action) = self
            .hits
            .iter()
            .find(|hit| hit.rect.contains(x, y))
            .map(|hit| hit.action.clone())
        {
            self.action(action, x);
        } else if self.height <= 46.0 || self.dock_spring.value > 0.35 {
            if !self.data.calls.is_empty() {
                self.set_page(Page::Calls);
            }
            self.last_active = Instant::now();
            self.event_until = Instant::now() + EXPAND_TIME;
        }
        self.dirty = true;
    }

    fn begin_drag(&mut self, lp: LPARAM) {
        let (x, y) = point_from_lparam(lp);
        let (x, y) = (x as f32 / self.scale, y as f32 / self.scale);
        for hit in &self.hits {
            if !hit.rect.contains(x, y) {
                continue;
            }
            match &hit.action {
                Action::Volume(slider) => {
                    let slider = *slider;
                    self.drag_slider = Some(slider);
                    unsafe {
                        SetCapture(self.hwnd);
                    }
                    self.action(Action::Volume(slider), x);
                    break;
                }
                Action::Seek(seek) => {
                    let seek = *seek;
                    self.drag_seek = Some(seek);
                    self.seek_preview = Some(((x - seek.x) / seek.w).clamp(0.0, 1.0));
                    unsafe {
                        SetCapture(self.hwnd);
                    }
                    self.dirty = true;
                    break;
                }
                _ => {}
            }
        }
    }

    fn drag(&mut self, lp: LPARAM) {
        let (x, _) = point_from_lparam(lp);
        let x = x as f32 / self.scale;
        if let Some(slider) = self.drag_slider {
            self.action(Action::Volume(slider), x);
        } else if let Some(seek) = self.drag_seek {
            self.seek_preview = Some(((x - seek.x) / seek.w).clamp(0.0, 1.0));
            self.dirty = true;
        }
    }

    fn action(&mut self, action: Action, x: f32) {
        match action {
            Action::Page(page) => {
                self.set_page(page);
                self.event_until = self
                    .event_until
                    .max(Instant::now() + Duration::from_secs(4));
            }
            Action::Step(step) => {
                self.page_index = self
                    .page_index
                    .saturating_add_signed(step as isize)
                    .min(100)
            }
            Action::Settings => self.open_settings(),
            Action::Command(command) => {
                let _ = self.commands.send(command);
            }
            Action::Volume(slider) => {
                let volume = (((x - slider.x) / slider.w).clamp(0.0, 1.0) * 100.0).round() as u8;
                if self.data.audio.volume != Some(volume) {
                    self.data.audio.volume = Some(volume);
                    let _ = self.commands.send(Command::Volume(volume));
                }
            }
            Action::Seek(slider) => {
                let position = (((x - slider.x) / slider.w).clamp(0.0, 1.0)
                    * self.data.media.duration_ms as f32)
                    .round() as u64;
                let _ = self.commands.send(Command::Seek(position));
            }
            Action::Launch(target) => launch(&target),
            Action::Notice(app_id) => {
                if !app_id.is_empty() {
                    launch(&format!("shell:AppsFolder\\{app_id}"));
                }
            }
            Action::OpenCall(hwnd) => calls::open_call(hwnd),
            Action::TimerPreset(minutes) => {
                self.timer = Countdown::default();
                self.set_timer_minutes(minutes);
            }
            Action::TimerAdjust(minutes) => {
                if self.timer.active() {
                    self.timer.adjust(minutes);
                } else {
                    self.timer.finished = false;
                    let next = self.settings.timer_minutes as i32 + minutes;
                    self.set_timer_minutes(next.clamp(1, 180) as u32);
                }
            }
            Action::TimerToggle => {
                if self.timer.active() {
                    self.timer.pause_resume();
                } else {
                    let minutes = self.settings.timer_minutes as u64;
                    self.timer.start(Duration::from_secs(minutes * 60));
                }
            }
            Action::StopwatchLap => {
                if self.stopwatch.started.is_some() {
                    self.laps += 1;
                    self.lap_text = format!("Lap {} · {}", self.laps, self.stopwatch.text());
                }
            }
            Action::TimerReset => self.timer = Countdown::default(),
            Action::StopwatchToggle => self.stopwatch.toggle(),
            Action::StopwatchReset => {
                self.stopwatch = Stopwatch::default();
                self.laps = 0;
                self.lap_text.clear();
            }
            Action::ToggleLyrics => {
                if self.settings.lyrics_enabled {
                    self.lyrics_visible = !self.lyrics_visible;
                    self.settings.lyrics_show = self.lyrics_visible;
                    if let Err(error) = self.settings.save() {
                        self.data.message = format!("Unable to save lyrics preference · {error}");
                    }
                    if self.lyrics_visible && matches!(self.lyrics, lyrics::Lyrics::Offline) {
                        self.lyrics_track = None;
                    }
                    self.set_page(Page::Now);
                    self.event_until = if self.settings.lyrics_layout == "Bar" {
                        Instant::now()
                    } else {
                        Instant::now() + EXPAND_TIME
                    };
                }
            }
            Action::LyricStep(step) => {
                let index = self
                    .lyric_index
                    .saturating_add_signed(step as isize)
                    .min(self.lyrics.lines().len().saturating_sub(1));
                self.set_lyric_index(index);
            }
            Action::LyricOffset(step) => {
                self.lyric_offset = (self.lyric_offset + step).clamp(-10000, 10000)
            }
            Action::AddPin => self.add_pin(),
            Action::PickBattery(name) => {
                self.settings.preferred_battery_device = name;
                if let Err(error) = self.settings.save() {
                    self.data.message = format!("Unable to save battery preference · {error}");
                }
                self.event_until = Instant::now() + EXPAND_TIME;
            }
            Action::GameToggle => self.toggle_game(),
            Action::ClearInbox => self.clear_inbox(),
            Action::NotificationAccess => {
                self.notification_request = UserNotificationListener::Current()
                    .and_then(|listener| listener.RequestAccessAsync())
                    .ok();
                if self.notification_request.is_none() {
                    launch("ms-settings:privacy-notifications");
                }
            }
            Action::OpenDownloads => launch(&system::downloads_path().to_string_lossy()),
        }
        self.dirty = true;
    }

    fn set_timer_minutes(&mut self, minutes: u32) {
        self.settings.timer_minutes = minutes;
        if let Err(error) = self.settings.save() {
            self.data.message = format!("Unable to save timer length · {error}");
        }
    }

    fn add_pin(&mut self) {
        if self.settings.pinned.len() >= 24 {
            self.data.message = "Shortcut limit reached · remove a pin in Settings".into();
            return;
        }
        unsafe {
            KillTimer(self.hwnd, TICK);
            ShowWindow(self.hwnd, SW_HIDE);
        }
        self.visible = false;
        self.picker_open = true;
        let pin = settings_window::choose_shortcut(ptr::null_mut());
        self.picker_open = false;
        unsafe {
            SetTimer(self.hwnd, TICK, self.interval, None);
        }
        if let Some(pin) = pin {
            if !self
                .settings
                .pinned
                .iter()
                .any(|old| old.target.eq_ignore_ascii_case(&pin.target))
            {
                self.settings.pinned.push(pin);
                if let Err(error) = self.settings.save() {
                    self.data.message = format!("Unable to save shortcut · {error}");
                }
                self.page_index = self.settings.pinned.len().saturating_sub(1) / 6;
            }
        }
        self.event_until = Instant::now() + EXPAND_TIME;
        self.dirty = true;
    }

    fn tray(&self, add: bool) {
        unsafe {
            let mut icon: NOTIFYICONDATAW = mem::zeroed();
            icon.cbSize = mem::size_of::<NOTIFYICONDATAW>() as u32;
            icon.hWnd = self.hwnd;
            icon.uID = 1;
            icon.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
            icon.uCallbackMessage = TRAY_MESSAGE;
            icon.hIcon = load_app_icon(true);
            for (dest, value) in icon
                .szTip
                .iter_mut()
                .zip("Dynamo · Right-click for settings".encode_utf16())
            {
                *dest = value;
            }
            Shell_NotifyIconW(if add { NIM_ADD } else { NIM_DELETE }, &icon);
        }
    }

    fn open_settings(&mut self) {
        if self.game_session.is_some() {
            self.close_game();
        }
        if self.visible {
            unsafe {
                ShowWindow(self.hwnd, SW_HIDE);
            }
            self.visible = false;
        }
        settings_window::open(self.hwnd, &self.settings);
    }

    fn menu(&mut self) {
        unsafe {
            KillTimer(self.hwnd, TICK);
            let menu = CreatePopupMenu();
            AppendMenuW(menu, MF_STRING, 1, wide("Expand Dynamo").as_ptr());
            AppendMenuW(menu, MF_STRING, 2, wide("Settings").as_ptr());
            if self.settings.lyrics_enabled {
                AppendMenuW(
                    menu,
                    MF_STRING | if self.lyrics_visible { MF_CHECKED } else { 0 },
                    4,
                    wide("Show lyrics").as_ptr(),
                );
            }
            // The installed app stays until it is uninstalled; only the portable one can exit.
            if !self.installed {
                AppendMenuW(menu, MF_SEPARATOR, 0, ptr::null());
                AppendMenuW(menu, MF_STRING, 5, wide("Install Dynamo").as_ptr());
                AppendMenuW(menu, MF_STRING, 3, wide("Exit Dynamo").as_ptr());
            }
            let mut cursor: POINT = mem::zeroed();
            GetCursorPos(&mut cursor);
            SetForegroundWindow(self.hwnd);
            let selected = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
                cursor.x,
                cursor.y,
                0,
                self.hwnd,
                ptr::null(),
            );
            DestroyMenu(menu);
            match selected {
                1 => {
                    self.last_active = Instant::now();
                    self.event_until = Instant::now() + EXPAND_TIME;
                    self.dirty = true;
                }
                2 => self.open_settings(),
                4 => self.action(Action::ToggleLyrics, 0.0),
                3 => {
                    PostMessageW(self.hwnd, WM_CLOSE, 0, 0);
                }
                5 => {
                    if let Ok(exe) = std::env::current_exe() {
                        let _ = std::process::Command::new(exe).arg("--install").spawn();
                    }
                }
                _ => {}
            }
            PostMessageW(self.hwnd, WM_NULL, 0, 0);
            SetTimer(self.hwnd, TICK, self.interval, None);
        }
    }
}

fn tab_index(page: Page) -> f32 {
    match page {
        Page::Now | Page::Outputs => 0.0,
        Page::Inbox => 1.0,
        Page::Tools | Page::Bluetooth | Page::Downloads => 2.0,
        Page::Apps | Page::Calls => 3.0,
    }
}

pub fn load_app_icon(small: bool) -> HICON {
    unsafe {
        let instance = GetModuleHandleW(ptr::null());
        let cx = GetSystemMetrics(if small { SM_CXSMICON } else { SM_CXICON });
        let cy = GetSystemMetrics(if small { SM_CYSMICON } else { SM_CYICON });
        let icon = LoadImageW(
            instance,
            1usize as *const u16,
            IMAGE_ICON,
            cx,
            cy,
            LR_DEFAULTCOLOR | LR_SHARED,
        ) as HICON;
        if !icon.is_null() {
            icon
        } else {
            LoadIconW(ptr::null_mut(), IDI_APPLICATION)
        }
    }
}

struct Spring {
    value: f32,
    velocity: f32,
    target: f32,
}

impl Spring {
    fn new(initial: f32) -> Self {
        Self {
            value: initial,
            velocity: 0.0,
            target: initial,
        }
    }

    fn step(&mut self, dt: f32, duration_ms: u64, style: &str, tolerance: f32) -> bool {
        let (eff_ms, zeta) = match style {
            "Smooth" => (duration_ms, 1.0),
            "Crisp" => (if duration_ms == 0 { 0 } else { (duration_ms * 78 / 100).max(40) }, 0.96),
            _ => (duration_ms, 0.80),
        };
        self.step_damped(dt, eff_ms, zeta, tolerance)
    }

    /// Exact analytical damped harmonic oscillator solver for Apple-like velocity-continuous
    /// motion across arbitrary refresh rates without numerical integration drift.
    fn step_damped(&mut self, dt: f32, duration_ms: u64, zeta: f32, tolerance: f32) -> bool {
        if duration_ms == 0 {
            let changed = (self.value - self.target).abs() > f32::EPSILON;
            self.value = self.target;
            self.velocity = 0.0;
            return changed;
        }
        let duration_s = (duration_ms as f64 / 1000.0).max(0.05);
        let omega = std::f64::consts::TAU / duration_s;
        let zeta = (zeta as f64).clamp(0.25, 2.5);
        let t = (dt as f64).clamp(0.0, 0.05);
        let target = self.target as f64;
        let dx0 = self.value as f64 - target;
        let v0 = self.velocity as f64;

        let (dx, v) = if t <= 0.0 {
            (dx0, v0)
        } else if (zeta - 1.0).abs() < 1e-4 {
            let exp = (-omega * t).exp();
            let c2 = v0 + omega * dx0;
            (exp * (dx0 + c2 * t), exp * (v0 - omega * c2 * t))
        } else if zeta < 1.0 {
            let wd = omega * (1.0 - zeta * zeta).sqrt();
            let exp = (-zeta * omega * t).exp();
            let b = (v0 + zeta * omega * dx0) / wd;
            let (sin, cos) = (wd * t).sin_cos();
            let dx = exp * (dx0 * cos + b * sin);
            let v = exp * (v0 * cos - (zeta * omega * v0 + omega * omega * dx0) / wd * sin);
            (dx, v)
        } else {
            let gamma = omega * (zeta * zeta - 1.0).sqrt();
            let r1 = -zeta * omega + gamma;
            let r2 = -zeta * omega - gamma;
            let c1 = (v0 - r2 * dx0) / (2.0 * gamma);
            let c2 = dx0 - c1;
            let e1 = (r1 * t).exp();
            let e2 = (r2 * t).exp();
            (c1 * e1 + c2 * e2, c1 * r1 * e1 + c2 * r2 * e2)
        };

        self.value = (target + dx) as f32;
        self.velocity = v as f32;
        if (self.target - self.value).abs() < tolerance && self.velocity.abs() < tolerance * 8.0 {
            self.value = self.target;
            self.velocity = 0.0;
            return false;
        }
        true
    }
}

fn placement(
    work: RECT,
    width: i32,
    height: i32,
    offset: i32,
    calls: &[calls::CallState],
) -> Option<(i32, i32)> {
    let x = work.left + (work.right - work.left - width) / 2;
    let y = (work.top + offset).min(work.bottom - height).max(work.top);
    let floating: Vec<_> = calls
        .iter()
        .map(|call| call.bounds)
        .filter(|[l, t, r, b]| {
            r - l < (work.right - work.left) * 3 / 4
                && b - t < (work.bottom - work.top) * 3 / 4
                && *r > work.left
                && *l < work.right
                && *b > work.top
                && *t < work.bottom
        })
        .collect();
    let mut candidates = vec![(x, y)];
    for [left, top, right, bottom] in &floating {
        candidates.extend([
            (x, bottom + 8),
            (x, top - height - 8),
            (left - width - 8, y),
            (right + 8, y),
        ]);
    }
    candidates.push((x, work.bottom - height - 8));
    candidates.into_iter().find(|(x, y)| {
        *x >= work.left
            && *y >= work.top
            && x + width <= work.right
            && y + height <= work.bottom
            && floating.iter().all(|[left, top, right, bottom]| {
                x + width <= *left || *x >= *right || y + height <= *top || *y >= *bottom
            })
    })
}

fn monitor_info(
    hwnd: HWND,
    follow: bool,
    previous: HMONITOR,
) -> (HMONITOR, MONITORINFO, f32, bool) {
    unsafe {
        let foreground = GetForegroundWindow();
        let monitor = if !follow {
            MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY)
        } else if foreground.is_null() || foreground == hwnd {
            if previous.is_null() {
                MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST)
            } else {
                previous
            }
        } else {
            MonitorFromWindow(foreground, MONITOR_DEFAULTTONEAREST)
        };
        let mut info: MONITORINFO = mem::zeroed();
        info.cbSize = mem::size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(monitor, &mut info);
        let mut dpi = 96;
        let mut y = 96;
        GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut y);
        let scale = (dpi as f32 / 96.0).clamp(0.75, 3.0);
        let mut fullscreen = false;
        if !foreground.is_null()
            && foreground != hwnd
            && foreground != GetDesktopWindow()
            && foreground != GetShellWindow()
            && MonitorFromWindow(foreground, MONITOR_DEFAULTTONEAREST) == monitor
        {
            let mut bounds: RECT = mem::zeroed();
            if DwmGetWindowAttribute(
                foreground,
                DWMWA_EXTENDED_FRAME_BOUNDS as u32,
                (&mut bounds as *mut RECT).cast(),
                mem::size_of::<RECT>() as u32,
            ) < 0
            {
                GetWindowRect(foreground, &mut bounds);
            }
            let mut class = [0u16; 64];
            let len =
                GetClassNameW(foreground, class.as_mut_ptr(), class.len() as i32).max(0) as usize;
            let class = String::from_utf16_lossy(&class[..len]);
            let m = info.rcMonitor;
            fullscreen = class != "Progman"
                && class != "WorkerW"
                && bounds.left <= m.left + 2
                && bounds.top <= m.top + 2
                && bounds.right >= m.right - 2
                && bounds.bottom >= m.bottom - 2;
        }
        (monitor, info, scale, fullscreen)
    }
}

#[derive(Default)]
struct Countdown {
    deadline: Option<Instant>,
    paused: Option<Duration>,
    finished: bool,
    total: Duration,
}

#[derive(Default)]
struct Stopwatch {
    started: Option<Instant>,
    elapsed: Duration,
}
impl Stopwatch {
    fn toggle(&mut self) {
        if let Some(started) = self.started.take() {
            self.elapsed += started.elapsed();
        } else {
            self.started = Some(Instant::now());
        }
    }
    fn text(&self) -> String {
        let elapsed = self.elapsed
            + self
                .started
                .map(|start| start.elapsed())
                .unwrap_or_default();
        let seconds = elapsed.as_secs();
        format!(
            "{:02}:{:02}.{}",
            seconds / 60,
            seconds % 60,
            elapsed.subsec_millis() / 100
        )
    }
}

impl Countdown {
    fn active(&self) -> bool {
        self.deadline.is_some() || self.paused.is_some()
    }
    fn start(&mut self, duration: Duration) {
        self.deadline = Some(Instant::now() + duration);
        self.total = duration;
        self.paused = None;
        self.finished = false;
    }
    fn remaining(&self) -> Duration {
        self.deadline
            .map(|deadline| deadline.saturating_duration_since(Instant::now()))
            .or(self.paused)
            .unwrap_or_default()
    }
    fn progress(&self) -> f32 {
        if !self.active() || self.total.is_zero() {
            return 0.0;
        }
        (1.0 - self.remaining().as_secs_f32() / self.total.as_secs_f32()).clamp(0.0, 1.0)
    }
    /// Lengthens or shortens a running or paused countdown, keeping at least one minute.
    fn adjust(&mut self, minutes: i32) {
        let step = Duration::from_secs(minutes.unsigned_abs() as u64 * 60);
        let remaining = self.remaining();
        let next = if minutes >= 0 {
            (remaining + step).min(Duration::from_secs(180 * 60))
        } else if remaining > step {
            remaining - step
        } else {
            return;
        };
        self.total = (self.total + next).saturating_sub(remaining);
        if self.deadline.is_some() {
            self.deadline = Some(Instant::now() + next);
        } else {
            self.paused = Some(next);
        }
    }
    fn pause_resume(&mut self) {
        if let Some(deadline) = self.deadline.take() {
            self.paused = Some(deadline.saturating_duration_since(Instant::now()));
        } else if let Some(remaining) = self.paused.take() {
            self.deadline = Some(Instant::now() + remaining);
        }
    }
    fn finish_if_due(&mut self) -> bool {
        if self
            .deadline
            .is_some_and(|deadline| deadline <= Instant::now())
        {
            self.deadline = None;
            self.finished = true;
            return true;
        }
        false
    }
}

fn duration_text(duration: Duration) -> String {
    let seconds = duration.as_secs();
    if seconds >= 3600 {
        format!(
            "{}:{:02}:{:02}",
            seconds / 3600,
            (seconds / 60) % 60,
            seconds % 60
        )
    } else {
        format!("{:02}:{:02}", seconds / 60, seconds % 60)
    }
}

fn clock() -> String {
    unsafe {
        let mut local: SYSTEMTIME = mem::zeroed();
        GetLocalTime(&mut local);
        let hour = local.wHour % 12;
        format!(
            "{}:{:02} {}",
            if hour == 0 { 12 } else { hour },
            local.wMinute,
            if local.wHour < 12 { "AM" } else { "PM" }
        )
    }
}

fn launch(target: &str) {
    unsafe {
        ShellExecuteW(
            ptr::null_mut(),
            wide("open").as_ptr(),
            wide(target).as_ptr(),
            ptr::null(),
            ptr::null(),
            SW_SHOWNORMAL,
        );
    }
}

fn point_from_lparam(lp: LPARAM) -> (i32, i32) {
    (lp as i16 as i32, (lp >> 16) as i16 as i32)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call_at(bounds: [i32; 4]) -> calls::CallState {
        calls::CallState {
            hwnd: 1,
            app: "WhatsApp".into(),
            caller: "Call".into(),
            incoming: true,
            muted: false,
            actions: Vec::new(),
            bounds,
            app_id: String::new(),
            avatar_path: String::new(),
        }
    }

    #[test]
    fn countdown_adjusts_while_paused() {
        let mut timer = Countdown::default();
        timer.start(Duration::from_secs(300));
        timer.pause_resume();
        timer.adjust(5);
        assert!(timer.remaining() > Duration::from_secs(598));
        assert_eq!(timer.total.as_secs(), 600);
        timer.adjust(-20);
        assert_eq!(timer.total.as_secs(), 600);
        assert!(timer.progress() < 0.01);
    }

    #[test]
    fn floating_call_keeps_the_island_clear() {
        let work = RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1040,
        };
        assert_eq!(placement(work, 390, 310, 10, &[]), Some((765, 10)));
        let call = call_at([710, 0, 1210, 210]);
        let position = placement(work, 390, 310, 10, &[call]).unwrap();
        assert!(position.1 >= 210);
        assert!(position.1 + 310 <= work.bottom);
    }

    #[test]
    fn spring_animation_is_continuous_and_converges() {
        let mut spring = Spring::new(218.0);
        spring.target = 390.0;
        assert!(spring.step(0.016, 240, "Smooth", 0.05));
        assert!(spring.value > 218.0 && spring.value < 390.0);
        let prev_vel = spring.velocity;
        spring.target = 320.0;
        spring.step(0.004, 240, "Smooth", 0.05);
        // Velocity remains continuous instead of resetting to 0 when target changes mid-flight.
        assert!(spring.velocity > 0.0 && spring.velocity < prev_vel);
        for _ in 0..120 {
            spring.step(0.016, 240, "Smooth", 0.05);
        }
        assert_eq!(spring.value, 320.0);
        spring.target = 250.0;
        spring.step(0.016, 0, "Spring", 0.05);
        assert_eq!(spring.value, 250.0);
    }
}

unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => return MA_NOACTIVATE as LRESULT,
        WM_ERASEBKGND => return 1,
        WM_CLOSE => {
            DestroyWindow(hwnd);
            return 0;
        }
        WM_DESTROY => {
            KillTimer(hwnd, TICK);
            UnregisterHotKey(hwnd, GAME_HOTKEY);
            UnregisterHotKey(hwnd, GAME_HOTKEY_ROW);
            PostQuitMessage(0);
            return 0;
        }
        WM_TIMER
        | WM_LBUTTONUP
        | WM_LBUTTONDOWN
        | WM_MOUSEMOVE
        | WM_RBUTTONUP
        | WM_MOUSEWHEEL
        | WM_HOTKEY
        | TRAY_MESSAGE
        | OPEN_SETTINGS
        | settings_window::SETTINGS_CHANGED
        | WM_DISPLAYCHANGE => {
            let state = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut App;
            if state.is_null() {
                return 0;
            }
            if (*state).picker_open
                && matches!(msg, WM_TIMER | WM_HOTKEY | OPEN_SETTINGS | TRAY_MESSAGE)
            {
                return 0;
            }
            let app = &mut *state;
            match msg {
                // While animating the run loop paces frames; the timer only steps in if it
                // stalls, such as inside a modal loop.
                WM_TIMER => {
                    if !app.fast || app.last_frame.elapsed() >= Duration::from_millis(40) {
                        app.tick();
                    }
                }
                WM_LBUTTONUP => {
                    app.click(lp);
                    if !app.fast && !app.picker_open {
                        app.tick();
                    }
                }
                WM_LBUTTONDOWN => app.begin_drag(lp),
                WM_MOUSEMOVE => {
                    app.drag(lp);
                    if !app.fast && !app.picker_open {
                        app.tick();
                    }
                }
                WM_RBUTTONUP => app.menu(),
                WM_HOTKEY => {
                    if wp as i32 == GAME_HOTKEY || wp as i32 == GAME_HOTKEY_ROW {
                        app.toggle_game();
                    }
                }
                OPEN_SETTINGS => app.open_settings(),
                WM_MOUSEWHEEL => {
                    if app.lyrics_visible && matches!(app.lyrics, lyrics::Lyrics::Plain(_)) {
                        let step = if (wp >> 16) as i16 > 0 { -1 } else { 1 };
                        app.action(Action::LyricStep(step), 0.0);
                    } else if app.game_session.is_none()
                        && app.page == Page::Now
                        && app.settings.audio
                    {
                        let delta = (wp >> 16) as i16;
                        let volume = (app.data.audio.volume.unwrap_or(50) as i32
                            + if delta > 0 { 5 } else { -5 })
                        .clamp(0, 100) as u8;
                        app.data.audio.volume = Some(volume);
                        let _ = app.commands.send(Command::Volume(volume));
                        app.dirty = true;
                    }
                }
                TRAY_MESSAGE => match lp as u32 {
                    WM_RBUTTONUP => app.menu(),
                    WM_LBUTTONUP => {
                        app.last_active = Instant::now();
                        app.event_until = Instant::now() + EXPAND_TIME;
                        app.dirty = true;
                    }
                    WM_LBUTTONDBLCLK => app.open_settings(),
                    _ => {}
                },
                settings_window::SETTINGS_CHANGED => {
                    let cleared_at = app.settings.inbox_cleared_at;
                    app.settings = *Box::from_raw(lp as *mut Settings);
                    app.settings.inbox_cleared_at = app.settings.inbox_cleared_at.max(cleared_at);
                    if !app.settings.timer {
                        app.timer = Countdown::default();
                        app.stopwatch = Stopwatch::default();
                        app.laps = 0;
                        app.lap_text.clear();
                    }
                    app.lyrics_visible = app.settings.lyrics_enabled && app.settings.lyrics_show;
                    if !app.settings.gaming_overlay && app.game_session.is_some() {
                        app.close_game();
                    }
                    app.register_hotkeys();
                    let _ = app.commands.send(Command::Configure(app.settings.clone()));
                    app.dirty = true;
                    app.event_until = Instant::now() + EXPAND_TIME;
                }
                WM_DISPLAYCHANGE => {
                    app.frame_period = refresh_period(app.hwnd);
                    app.dirty = true;
                }
                _ => {}
            }
            return 0;
        }
        _ => {}
    }
    DefWindowProcW(hwnd, msg, wp, lp)
}
