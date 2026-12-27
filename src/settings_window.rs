use crate::{
    config::{parse_color, Settings, Shortcut, Theme},
    drawing::{Canvas, Rect, Renderer},
};
use std::{
    collections::HashMap,
    mem, ptr,
    sync::atomic::{AtomicUsize, Ordering},
    time::Instant,
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::{Dwm::DwmSetWindowAttribute, Gdi::*},
    System::LibraryLoader::GetModuleHandleW,
    UI::{
        Controls::Dialogs::*,
        HiDpi::*,
        Input::KeyboardAndMouse::{ReleaseCapture, SetCapture, SetFocus},
        WindowsAndMessaging::*,
    },
};

pub const SETTINGS_CHANGED: u32 = WM_APP + 4;
const CLASS: &str = "IslandSettingsWindow";
const WIN_W: f32 = 780.0;
const WIN_H: f32 = 590.0;
const SIDEBAR_W: f32 = 192.0;
const FOOTER_H: f32 = 58.0;
const TIMER_ID: usize = 1;
const DWMWA_USE_IMMERSIVE_DARK_MODE: u32 = 20;

const ID_ACCENT: i32 = 101;
const ID_BG: i32 = 102;
const ID_FILTER: i32 = 103;
const ID_PIN_NAME: i32 = 104;
const ID_PIN_TARGET: i32 = 105;

const BG_WINDOW: u32 = 0xff0d1119;
const BG_SIDEBAR: u32 = 0xff090c12;
const BG_CARD: u32 = 0xff141a25;
const BG_INPUT: u32 = 0xff0f141e;
const BORDER_CARD: u32 = 0xff242e42;
const TEXT_MAIN: u32 = 0xffeef4fa;
const TEXT_MUTED: u32 = 0xff8e9db5;
const COLOR_POSITIVE: u32 = 0xff69d5a1;
const COLOR_DANGER: u32 = 0xffef697c;
const EDIT_BG_COLORREF: u32 = 0x001e140f;
const EDIT_TEXT_COLORREF: u32 = 0x00faf4ee;

const THEMES: [&str; 6] = ["OLED", "Shorekeeper", "Red Rose", "Genshin", "One Piece", "Custom"];
const MOTION_STYLES: [(&str, &str); 3] = [
    ("Spring", "Lively bounce"),
    ("Smooth", "Silky ease"),
    ("Crisp", "Fast settle"),
];
const LYRICS_LAYOUTS: [(&str, &str, &str); 3] = [
    ("Bar", "Inline Bar", "Compact pill"),
    ("Panel", "Side Panel", "Split view"),
    ("Rectangle", "Stacked Card", "Below player"),
];
const TABS: [(&str, &str); 5] = [
    ("Appearance", "Themes, colors & scale"),
    ("Behavior", "Motion, size & monitor"),
    ("Modules", "Features, lyrics & timer"),
    ("Notifications", "Filter & Windows access"),
    ("Shortcuts", "Pinned apps & quick launch"),
];

static SETTINGS_WINDOW: AtomicUsize = AtomicUsize::new(0);

#[derive(Clone, Copy, PartialEq, Eq)]
enum ToggleId {
    LiveGradient,
    FollowMonitor,
    HideFullscreen,
    AutoHide,
    ExpandOnEvent,
    Startup,
    Media,
    Audio,
    Battery,
    Bluetooth,
    Calls,
    Downloads,
    Timer,
    GamingOverlay,
    LyricsEnabled,
    Notifications,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SliderId {
    UiScale,
    IdleOpacity,
    AnimationMs,
    Width,
    Offset,
    TimerMinutes,
}

#[derive(Clone)]
enum HitAction {
    Tab(usize),
    Theme(String),
    PickColor(bool),
    Toggle(ToggleId),
    MotionStyle(String),
    LyricsLayout(String),
    Slider(SliderId, Rect),
    TogglePreviewMode,
    OpenNotificationSettings,
    ClearFilter,
    BrowsePin,
    AddPin,
    QuickPin(&'static str, &'static str),
    MovePin(usize, isize),
    RemovePin(usize),
    ResetDefaults,
    Cancel,
    Apply,
    Save,
}

struct Hit {
    key: u32,
    rect: Rect,
    action: HitAction,
}

struct Dialog {
    owner: HWND,
    renderer: Option<Renderer>,
    settings: Settings,
    saved: Settings,
    scale: f32,
    font: HFONT,
    edit_brush: HBRUSH,
    tab: usize,
    tab_anim: f32,
    preview_expanded: bool,
    phase: f32,
    last_frame: Instant,
    pointer: (f32, f32),
    hits: Vec<Hit>,
    active_slider: Option<(SliderId, Rect)>,
    scroll_y: f32,
    scroll_target: f32,
    toggle_anim: HashMap<u32, f32>,
    hover_anim: HashMap<u32, f32>,
    updating_edits: bool,
    status: Option<(String, bool)>,
    timer_ms: u32,
}

pub fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(Some(0)).collect()
}

pub fn open(owner: HWND, settings: &Settings) {
    unsafe {
        let class = wide(CLASS);
        let existing = SETTINGS_WINDOW.load(Ordering::Relaxed) as HWND;
        if !existing.is_null() {
            ShowWindow(existing, SW_RESTORE);
            SetForegroundWindow(existing);
            return;
        }
        let instance = GetModuleHandleW(ptr::null());
        let wc = WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: instance,
            lpszClassName: class.as_ptr(),
            hIcon: crate::load_app_icon(false),
            hCursor: LoadCursorW(ptr::null_mut(), IDC_ARROW),
            hbrBackground: ptr::null_mut(),
            ..mem::zeroed()
        };
        RegisterClassW(&wc);
        let monitor = MonitorFromWindow(owner, MONITOR_DEFAULTTONEAREST);
        let mut info: MONITORINFO = mem::zeroed();
        info.cbSize = mem::size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(monitor, &mut info);
        let mut dpi = 96;
        let mut dpiy = 96;
        GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut dpiy);
        let scale = (dpi as f32 / 96.0)
            .min((info.rcWork.bottom - info.rcWork.top - 56) as f32 / WIN_H)
            .min((info.rcWork.right - info.rcWork.left - 32) as f32 / WIN_W)
            .max(0.68);
        let styles = WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN;
        let mut bounds = RECT {
            left: 0,
            top: 0,
            right: (WIN_W * scale).round() as i32,
            bottom: (WIN_H * scale).round() as i32,
        };
        AdjustWindowRectExForDpi(&mut bounds, styles, 0, 0, dpi);
        let width = bounds.right - bounds.left;
        let height = bounds.bottom - bounds.top;
        let x = info.rcWork.left + (info.rcWork.right - info.rcWork.left - width) / 2;
        let y = (info.rcWork.top + (info.rcWork.bottom - info.rcWork.top - height) / 2)
            .max(info.rcWork.top);
        let now = Instant::now();
        let dialog = Box::new(Dialog {
            owner,
            renderer: Renderer::new(),
            settings: settings.clone(),
            saved: settings.clone(),
            scale,
            font: ptr::null_mut(),
            edit_brush: CreateSolidBrush(EDIT_BG_COLORREF),
            tab: 0,
            tab_anim: 0.0,
            preview_expanded: false,
            phase: 0.0,
            last_frame: now,
            pointer: (-1.0, -1.0),
            hits: Vec::new(),
            active_slider: None,
            scroll_y: 0.0,
            scroll_target: 0.0,
            toggle_anim: HashMap::new(),
            hover_anim: HashMap::new(),
            updating_edits: false,
            status: None,
            timer_ms: 33,
        });
        let dialog = Box::into_raw(dialog);
        let hwnd = CreateWindowExW(
            0,
            class.as_ptr(),
            wide("Dynamo · Settings").as_ptr(),
            styles,
            x,
            y,
            width,
            height,
            ptr::null_mut(),
            ptr::null_mut(),
            instance,
            dialog.cast(),
        );
        if hwnd.is_null() {
            let _ = Box::from_raw(dialog);
            return;
        }
        let dark: i32 = 1;
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            (&dark as *const i32).cast(),
            mem::size_of::<i32>() as u32,
        );
        SendMessageW(
            hwnd,
            WM_SETICON,
            ICON_SMALL as WPARAM,
            crate::load_app_icon(true) as LPARAM,
        );
        SendMessageW(
            hwnd,
            WM_SETICON,
            ICON_BIG as WPARAM,
            crate::load_app_icon(false) as LPARAM,
        );
        ShowWindow(hwnd, SW_SHOW);
        SetForegroundWindow(hwnd);
    }
}

pub fn handle_dialog_message(msg: &MSG) -> bool {
    unsafe {
        let hwnd = SETTINGS_WINDOW.load(Ordering::Relaxed) as HWND;
        !hwnd.is_null() && IsDialogMessageW(hwnd, msg) != 0
    }
}

pub fn is_open() -> bool {
    let hwnd = SETTINGS_WINDOW.load(Ordering::Relaxed) as HWND;
    unsafe { !hwnd.is_null() && IsWindowVisible(hwnd) != 0 && IsIconic(hwnd) == 0 }
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_NCCREATE => {
            let create = &*(lp as *const CREATESTRUCTW);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, create.lpCreateParams as isize);
            SETTINGS_WINDOW.store(hwnd as usize, Ordering::Relaxed);
            return 1;
        }
        WM_CREATE => {
            let dialog = &mut *(GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Dialog);
            dialog.build(hwnd);
            SetTimer(hwnd, TIMER_ID, dialog.timer_ms, None);
            return 0;
        }
        WM_ERASEBKGND => return 1,
        WM_PAINT => {
            let dialog = &mut *(GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Dialog);
            dialog.paint(hwnd);
            return 0;
        }
        WM_TIMER => {
            if wp == TIMER_ID {
                let dialog = &mut *(GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Dialog);
                dialog.tick(hwnd);
                return 0;
            }
        }
        WM_CTLCOLOREDIT => {
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Dialog;
            if ptr.is_null() {
                return 0;
            }
            let dialog = &*ptr;
            let hdc = wp as HDC;
            SetTextColor(hdc, EDIT_TEXT_COLORREF);
            SetBkColor(hdc, EDIT_BG_COLORREF);
            return dialog.edit_brush as LRESULT;
        }
        WM_MOUSEMOVE => {
            let dialog = &mut *(GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Dialog);
            dialog.on_mouse_move(hwnd, lp);
            return 0;
        }
        WM_LBUTTONDOWN => {
            let dialog = &mut *(GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Dialog);
            dialog.on_mouse_down(hwnd, lp);
            return 0;
        }
        WM_LBUTTONUP => {
            let dialog = &mut *(GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Dialog);
            dialog.on_mouse_up(hwnd, lp);
            return 0;
        }
        WM_MOUSEWHEEL => {
            let dialog = &mut *(GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Dialog);
            dialog.on_wheel(hwnd, wp);
            return 0;
        }
        WM_COMMAND => {
            let dialog = &mut *(GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Dialog);
            let id = (wp & 0xffff) as i32;
            let code = ((wp >> 16) & 0xffff) as u16;
            if id == 2 {
                DestroyWindow(hwnd);
                return 0;
            }
            if code == 0x0300 {
                dialog.on_edit_change(hwnd, id);
                return 0;
            }
        }
        WM_CLOSE => {
            DestroyWindow(hwnd);
            return 0;
        }
        WM_NCDESTROY => {
            KillTimer(hwnd, TIMER_ID);
            SETTINGS_WINDOW.store(0, Ordering::Relaxed);
            let dialog = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Dialog;
            if !dialog.is_null() {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                let mut dialog = Box::from_raw(dialog);
                dialog.renderer = None;
                if !dialog.font.is_null() {
                    DeleteObject(dialog.font);
                }
                if !dialog.edit_brush.is_null() {
                    DeleteObject(dialog.edit_brush);
                }
            }
        }
        _ => {}
    }
    DefWindowProcW(hwnd, msg, wp, lp)
}

impl Dialog {
    unsafe fn build(&mut self, hwnd: HWND) {
        let name = wide("Segoe UI");
        self.font = CreateFontW(
            -(14.0 * self.scale) as i32,
            0,
            0,
            0,
            FW_NORMAL as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET as u32,
            0,
            0,
            CLEARTYPE_QUALITY as u32,
            0,
            name.as_ptr(),
        );
        // Creating an edit with text raises EN_CHANGE, which must not count as the user
        // typing a colour (that would switch the theme to Custom on every open).
        self.updating_edits = true;
        self.create_edit(hwnd, ID_ACCENT, &self.settings.custom_accent, false);
        self.create_edit(hwnd, ID_BG, &self.settings.custom_background, false);
        self.create_edit(hwnd, ID_FILTER, &self.settings.notification_blocklist, true);
        self.create_edit(hwnd, ID_PIN_NAME, "", false);
        self.create_edit(hwnd, ID_PIN_TARGET, "", false);
        self.updating_edits = false;
        self.layout_edits(hwnd);
    }

    unsafe fn create_edit(&self, parent: HWND, id: i32, text: &str, multiline: bool) -> HWND {
        let style = WS_CHILD
            | WS_TABSTOP
            | if multiline {
                WS_VSCROLL | ES_MULTILINE as u32 | ES_AUTOVSCROLL as u32 | ES_WANTRETURN as u32
            } else {
                ES_AUTOHSCROLL as u32
            };
        let hwnd = CreateWindowExW(
            0,
            wide("EDIT").as_ptr(),
            wide(text).as_ptr(),
            style,
            0,
            0,
            100,
            22,
            parent,
            id as usize as HMENU,
            GetModuleHandleW(ptr::null()),
            ptr::null_mut(),
        );
        SendMessageW(hwnd, WM_SETFONT, self.font as WPARAM, 1);
        hwnd
    }

    unsafe fn layout_edits(&self, hwnd: HWND) {
        let s = self.scale;
        let place = |id: i32, visible: bool, x: f32, y: f32, w: f32, h: f32| {
            let child = GetDlgItem(hwnd, id);
            if child.is_null() {
                return;
            }
            if visible {
                MoveWindow(
                    child,
                    (x * s).round() as i32,
                    (y * s).round() as i32,
                    (w * s).round() as i32,
                    (h * s).round() as i32,
                    1,
                );
                ShowWindow(child, SW_SHOW);
            } else {
                ShowWindow(child, SW_HIDE);
            }
        };
        place(ID_ACCENT, self.tab == 0, 274.0, 302.0, 132.0, 20.0);
        place(ID_BG, self.tab == 0, 542.0, 302.0, 132.0, 20.0);
        place(ID_FILTER, self.tab == 3, 228.0, 308.0, 516.0, 86.0);
        place(ID_PIN_NAME, self.tab == 4, 228.0, 102.0, 146.0, 20.0);
        place(ID_PIN_TARGET, self.tab == 4, 394.0, 102.0, 196.0, 20.0);
    }

    unsafe fn set_edit_text(&mut self, hwnd: HWND, id: i32, text: &str) {
        let child = GetDlgItem(hwnd, id);
        if !child.is_null() {
            self.updating_edits = true;
            SetWindowTextW(child, wide(text).as_ptr());
            self.updating_edits = false;
        }
    }

    unsafe fn on_edit_change(&mut self, hwnd: HWND, id: i32) {
        if self.updating_edits {
            return;
        }
        let child = GetDlgItem(hwnd, id);
        if child.is_null() {
            return;
        }
        let value = read_text(child);
        match id {
            ID_ACCENT => {
                self.settings.custom_accent = value;
                if parse_color(&self.settings.custom_accent).is_some() {
                    self.settings.theme = "Custom".into();
                }
                self.status = None;
                InvalidateRect(hwnd, ptr::null(), 0);
            }
            ID_BG => {
                self.settings.custom_background = value;
                if parse_color(&self.settings.custom_background).is_some() {
                    self.settings.theme = "Custom".into();
                }
                self.status = None;
                InvalidateRect(hwnd, ptr::null(), 0);
            }
            ID_FILTER => {
                self.settings.notification_blocklist = value;
                self.status = None;
                InvalidateRect(hwnd, ptr::null(), 0);
            }
            _ => {}
        }
    }

    unsafe fn tick(&mut self, hwnd: HWND) {
        let now = Instant::now();
        let dt = now.duration_since(self.last_frame).as_secs_f32().min(0.1);
        self.last_frame = now;
        let mut redraw = false;

        if self.active_slider.is_none() && self.pointer.0 >= 0.0 {
            let mut cursor: POINT = mem::zeroed();
            let mut client: RECT = mem::zeroed();
            if GetCursorPos(&mut cursor) != 0
                && ScreenToClient(hwnd, &mut cursor) != 0
                && GetClientRect(hwnd, &mut client) != 0
            {
                if cursor.x < client.left
                    || cursor.x >= client.right
                    || cursor.y < client.top
                    || cursor.y >= client.bottom
                {
                    self.pointer = (-1.0, -1.0);
                    redraw = true;
                }
            }
        }

        let theme = Theme::from_settings(&self.settings);
        if self.tab == 0 && self.settings.live_gradient && theme.gradient.is_some() {
            self.phase += dt * 0.65;
            redraw = true;
        }

        let target_tab = self.tab as f32;
        if (self.tab_anim - target_tab).abs() > 0.002 {
            self.tab_anim += (target_tab - self.tab_anim) * (dt * 15.0).clamp(0.0, 1.0);
            if (self.tab_anim - target_tab).abs() < 0.01 {
                self.tab_anim = target_tab;
            }
            redraw = true;
        }

        let max_scroll = self.max_scroll();
        self.scroll_target = self.scroll_target.clamp(0.0, max_scroll);
        if (self.scroll_y - self.scroll_target).abs() > 0.2 {
            self.scroll_y += (self.scroll_target - self.scroll_y) * (dt * 16.0).clamp(0.0, 1.0);
            if (self.scroll_y - self.scroll_target).abs() < 0.4 {
                self.scroll_y = self.scroll_target;
            }
            redraw = true;
        }

        let mut animating = redraw;
        let step = (dt * 16.0).clamp(0.0, 1.0);
        let settings_ref = &self.settings;
        for (key, value) in &mut self.toggle_anim {
            let target = if Self::toggle_state(settings_ref, *key) {
                1.0
            } else {
                0.0
            };
            if (*value - target).abs() > 0.005 {
                *value += (target - *value) * step;
                if (*value - target).abs() < 0.01 {
                    *value = target;
                }
                animating = true;
                redraw = true;
            }
        }

        let hovered_key = self
            .hits
            .iter()
            .rev()
            .find(|hit| hit.rect.contains(self.pointer.0, self.pointer.1))
            .map(|hit| hit.key);
        if let Some(key) = hovered_key {
            self.hover_anim.entry(key).or_insert(0.0);
        }
        self.hover_anim.retain(|&key, weight| {
            let target = if Some(key) == hovered_key { 1.0 } else { 0.0 };
            if (*weight - target).abs() > 0.005 {
                *weight += (target - *weight) * step;
                if (*weight - target).abs() < 0.01 {
                    *weight = target;
                }
                animating = true;
                redraw = true;
            }
            *weight > 0.005 || Some(key) == hovered_key
        });

        let desired_ms = if animating || self.active_slider.is_some() {
            16
        } else {
            48
        };
        if self.timer_ms != desired_ms {
            self.timer_ms = desired_ms;
            SetTimer(hwnd, TIMER_ID, desired_ms, None);
        }
        if redraw {
            InvalidateRect(hwnd, ptr::null(), 0);
        }
    }

    unsafe fn on_mouse_move(&mut self, hwnd: HWND, lp: LPARAM) {
        let (px, py) = point_from_lparam(lp);
        let p = (px as f32 / self.scale, py as f32 / self.scale);
        let prev = self.pointer;
        self.pointer = p;
        if let Some((slider, rect)) = self.active_slider {
            self.apply_slider(slider, rect, p.0);
            InvalidateRect(hwnd, ptr::null(), 0);
            return;
        }
        if (prev.0 - p.0).abs() > 0.5 || (prev.1 - p.1).abs() > 0.5 {
            InvalidateRect(hwnd, ptr::null(), 0);
        }
    }

    unsafe fn on_mouse_down(&mut self, hwnd: HWND, lp: LPARAM) {
        SetFocus(hwnd);
        let (px, py) = point_from_lparam(lp);
        let p = (px as f32 / self.scale, py as f32 / self.scale);
        self.pointer = p;
        if let Some(hit) = self.hits.iter().rev().find(|hit| hit.rect.contains(p.0, p.1)) {
            if let HitAction::Slider(slider, rect) = &hit.action {
                let (slider, rect) = (*slider, *rect);
                self.active_slider = Some((slider, rect));
                SetCapture(hwnd);
                self.apply_slider(slider, rect, p.0);
                InvalidateRect(hwnd, ptr::null(), 0);
            }
        }
    }

    unsafe fn on_mouse_up(&mut self, hwnd: HWND, lp: LPARAM) {
        let (px, py) = point_from_lparam(lp);
        let p = (px as f32 / self.scale, py as f32 / self.scale);
        self.pointer = p;
        if let Some((slider, rect)) = self.active_slider.take() {
            self.apply_slider(slider, rect, p.0);
            ReleaseCapture();
            InvalidateRect(hwnd, ptr::null(), 0);
            return;
        }
        if let Some(action) = self
            .hits
            .iter()
            .rev()
            .find(|hit| hit.rect.contains(p.0, p.1))
            .map(|hit| hit.action.clone())
        {
            self.handle_action(hwnd, action);
            InvalidateRect(hwnd, ptr::null(), 0);
        }
    }

    unsafe fn on_wheel(&mut self, hwnd: HWND, wp: WPARAM) {
        if self.tab != 4 {
            return;
        }
        let delta = (wp >> 16) as i16 as f32;
        self.scroll_target = (self.scroll_target - delta * 0.38).clamp(0.0, self.max_scroll());
        InvalidateRect(hwnd, ptr::null(), 0);
    }

    fn max_scroll(&self) -> f32 {
        if self.tab != 4 {
            return 0.0;
        }
        let total = self.settings.pinned.len() as f32 * 54.0;
        (total - 280.0).max(0.0)
    }

    unsafe fn handle_action(&mut self, hwnd: HWND, action: HitAction) {
        match action {
            HitAction::Tab(idx) => {
                if self.tab != idx {
                    self.tab = idx;
                    self.scroll_y = 0.0;
                    self.scroll_target = 0.0;
                    self.layout_edits(hwnd);
                }
            }
            HitAction::Theme(name) => {
                self.settings.theme = name;
                self.status = None;
            }
            HitAction::PickColor(is_accent) => {
                let current = if is_accent {
                    &self.settings.custom_accent
                } else {
                    &self.settings.custom_background
                };
                if let Some(hex) = pick_color(hwnd, current) {
                    if is_accent {
                        self.settings.custom_accent = hex.clone();
                        self.set_edit_text(hwnd, ID_ACCENT, &hex);
                    } else {
                        self.settings.custom_background = hex.clone();
                        self.set_edit_text(hwnd, ID_BG, &hex);
                    }
                    self.settings.theme = "Custom".into();
                    self.status = None;
                }
            }
            HitAction::Toggle(id) => {
                let val = self.toggle_value_mut(id);
                *val = !*val;
                if matches!(id, ToggleId::LyricsEnabled) && *val {
                    self.settings.lyrics_show = true;
                }
                self.status = None;
            }
            HitAction::MotionStyle(style) => {
                self.settings.animation_style = style;
                self.status = None;
            }
            HitAction::LyricsLayout(layout) => {
                self.settings.lyrics_layout = layout;
                self.status = None;
            }
            HitAction::Slider(slider, rect) => {
                self.apply_slider(slider, rect, self.pointer.0);
            }
            HitAction::TogglePreviewMode => {
                self.preview_expanded = !self.preview_expanded;
            }
            HitAction::OpenNotificationSettings => {
                windows_sys::Win32::UI::Shell::ShellExecuteW(
                    ptr::null_mut(),
                    wide("open").as_ptr(),
                    wide("ms-settings:privacy-notifications").as_ptr(),
                    ptr::null(),
                    ptr::null(),
                    SW_SHOWNORMAL,
                );
            }
            HitAction::ClearFilter => {
                self.settings.notification_blocklist.clear();
                self.set_edit_text(hwnd, ID_FILTER, "");
                self.status = None;
            }
            HitAction::BrowsePin => {
                if let Some(pin) = choose_shortcut(hwnd) {
                    self.set_edit_text(hwnd, ID_PIN_NAME, &pin.name);
                    self.set_edit_text(hwnd, ID_PIN_TARGET, &pin.target);
                    self.add_pin_item(hwnd, pin);
                }
            }
            HitAction::AddPin => {
                let name = read_text(GetDlgItem(hwnd, ID_PIN_NAME)).trim().to_owned();
                let target = read_text(GetDlgItem(hwnd, ID_PIN_TARGET)).trim().to_owned();
                if name.is_empty() || target.is_empty() {
                    self.status = Some(("Enter both a name and a path or URI".into(), true));
                } else {
                    self.add_pin_item(hwnd, Shortcut { name, target });
                    self.set_edit_text(hwnd, ID_PIN_NAME, "");
                    self.set_edit_text(hwnd, ID_PIN_TARGET, "");
                }
            }
            HitAction::QuickPin(name, target) => {
                self.add_pin_item(
                    hwnd,
                    Shortcut {
                        name: name.to_owned(),
                        target: target.to_owned(),
                    },
                );
            }
            HitAction::MovePin(idx, delta) => {
                let next = idx as isize + delta;
                if next >= 0 && (next as usize) < self.settings.pinned.len() {
                    self.settings.pinned.swap(idx, next as usize);
                    self.status = None;
                }
            }
            HitAction::RemovePin(idx) => {
                if idx < self.settings.pinned.len() {
                    self.settings.pinned.remove(idx);
                    self.status = None;
                }
            }
            HitAction::ResetDefaults => {
                self.settings = Settings::default();
                let accent = self.settings.custom_accent.clone();
                let bg = self.settings.custom_background.clone();
                let filter = self.settings.notification_blocklist.clone();
                self.set_edit_text(hwnd, ID_ACCENT, &accent);
                self.set_edit_text(hwnd, ID_BG, &bg);
                self.set_edit_text(hwnd, ID_FILTER, &filter);
                self.status = Some(("Restored defaults (click Apply or Save)".into(), false));
            }
            HitAction::Cancel => {
                DestroyWindow(hwnd);
            }
            HitAction::Apply => {
                self.save_and_apply(hwnd, false);
            }
            HitAction::Save => {
                self.save_and_apply(hwnd, true);
            }
        }
    }

    unsafe fn add_pin_item(&mut self, _hwnd: HWND, pin: Shortcut) {
        if self.settings.pinned.len() >= 24 {
            self.status = Some(("Maximum of 24 pinned shortcuts reached".into(), true));
            return;
        }
        if self
            .settings
            .pinned
            .iter()
            .any(|p| p.target.eq_ignore_ascii_case(&pin.target))
        {
            self.status = Some((format!("{} is already pinned", pin.name), true));
            return;
        }
        self.settings.pinned.push(pin);
        self.scroll_target = self.max_scroll();
        self.status = None;
    }

    unsafe fn save_and_apply(&mut self, hwnd: HWND, close_after: bool) {
        if self.settings.theme == "Custom"
            && (parse_color(&self.settings.custom_accent).is_none()
                || parse_color(&self.settings.custom_background).is_none())
        {
            self.tab = 0;
            self.layout_edits(hwnd);
            self.status = Some((
                "Enter both custom colors as #RRGGBB (e.g. #A9DCF9)".into(),
                true,
            ));
            return;
        }
        let mut candidate = self.settings.clone();
        candidate.sanitize();
        if let Err(error) = candidate.save() {
            self.status = Some((format!("Could not save: {error}"), true));
            return;
        }
        // The installed app always starts at sign-in.
        let startup = if crate::install::is_installed() {
            Ok(())
        } else {
            crate::startup::set_enabled(candidate.startup_enabled)
        };
        if let Err(error) = startup {
            let _ = self.saved.save();
            self.status = Some((format!("Startup update failed: {error}"), true));
            return;
        }
        self.saved = candidate.clone();
        self.settings = candidate.clone();
        let payload = Box::into_raw(Box::new(candidate));
        SendMessageW(self.owner, SETTINGS_CHANGED, 0, payload as isize);
        if close_after {
            DestroyWindow(hwnd);
        } else {
            self.status = Some(("Saved & applied".into(), false));
        }
    }

    fn apply_slider(&mut self, slider: SliderId, rect: Rect, pointer_x: f32) {
        let ratio = ((pointer_x - rect.x) / rect.w.max(1.0)).clamp(0.0, 1.0);
        match slider {
            SliderId::UiScale => {
                self.settings.ui_scale = (85.0 + ratio * 50.0).round() as u32;
            }
            SliderId::IdleOpacity => {
                self.settings.idle_opacity = (40.0 + ratio * 60.0).round() as u8;
            }
            SliderId::AnimationMs => {
                let raw = (ratio * 1000.0).round() as u64;
                self.settings.animation_ms = ((raw + 5) / 10) * 10;
            }
            SliderId::Width => {
                let raw = (340.0 + ratio * 220.0).round() as i32;
                self.settings.width = ((raw + 2) / 5) * 5;
            }
            SliderId::Offset => {
                self.settings.offset = (ratio * 100.0).round() as i32;
            }
            SliderId::TimerMinutes => {
                self.settings.timer_minutes = (1.0 + ratio * 179.0).round() as u32;
            }
        }
        self.status = None;
    }

    fn toggle_value(&self, key: u32) -> bool {
        Self::toggle_state(&self.settings, key)
    }

    fn toggle_state(settings: &Settings, key: u32) -> bool {
        match key {
            1 => settings.live_gradient,
            2 => settings.follow_monitor,
            3 => settings.hide_fullscreen,
            4 => settings.expand_on_event,
            5 => settings.startup_enabled,
            6 => settings.media,
            7 => settings.audio,
            8 => settings.battery,
            9 => settings.bluetooth,
            10 => settings.calls,
            11 => settings.downloads,
            12 => settings.timer,
            13 => settings.gaming_overlay,
            14 => settings.lyrics_enabled,
            15 => settings.notifications,
            16 => settings.auto_hide,
            _ => false,
        }
    }

    fn toggle_value_mut(&mut self, id: ToggleId) -> &mut bool {
        match id {
            ToggleId::LiveGradient => &mut self.settings.live_gradient,
            ToggleId::FollowMonitor => &mut self.settings.follow_monitor,
            ToggleId::HideFullscreen => &mut self.settings.hide_fullscreen,
            ToggleId::AutoHide => &mut self.settings.auto_hide,
            ToggleId::ExpandOnEvent => &mut self.settings.expand_on_event,
            ToggleId::Startup => &mut self.settings.startup_enabled,
            ToggleId::Media => &mut self.settings.media,
            ToggleId::Audio => &mut self.settings.audio,
            ToggleId::Battery => &mut self.settings.battery,
            ToggleId::Bluetooth => &mut self.settings.bluetooth,
            ToggleId::Calls => &mut self.settings.calls,
            ToggleId::Downloads => &mut self.settings.downloads,
            ToggleId::Timer => &mut self.settings.timer,
            ToggleId::GamingOverlay => &mut self.settings.gaming_overlay,
            ToggleId::LyricsEnabled => &mut self.settings.lyrics_enabled,
            ToggleId::Notifications => &mut self.settings.notifications,
        }
    }

    fn toggle_key(id: ToggleId) -> u32 {
        match id {
            ToggleId::LiveGradient => 1,
            ToggleId::FollowMonitor => 2,
            ToggleId::HideFullscreen => 3,
            ToggleId::ExpandOnEvent => 4,
            ToggleId::Startup => 5,
            ToggleId::Media => 6,
            ToggleId::Audio => 7,
            ToggleId::Battery => 8,
            ToggleId::Bluetooth => 9,
            ToggleId::Calls => 10,
            ToggleId::Downloads => 11,
            ToggleId::Timer => 12,
            ToggleId::GamingOverlay => 13,
            ToggleId::LyricsEnabled => 14,
            ToggleId::Notifications => 15,
            ToggleId::AutoHide => 16,
        }
    }

    unsafe fn paint(&mut self, hwnd: HWND) {
        let Some(renderer) = self.renderer.take() else {
            return;
        };
        let mut hits = Vec::new();
        let scale = self.scale;
        renderer.paint_window(hwnd, WIN_W, WIN_H, scale, |c| {
            self.draw(c, &mut hits);
        });
        self.hits = hits;
        self.renderer = Some(renderer);
    }

    fn accent(&self) -> u32 {
        let t = Theme::from_settings(&self.settings);
        if self.settings.theme == "OLED" {
            0xffa9dcf9
        } else {
            t.accent
        }
    }

    fn hover(&self, key: u32, rect: Rect) -> f32 {
        self.hover_anim.get(&key).copied().unwrap_or_else(|| {
            if rect.contains(self.pointer.0, self.pointer.1) {
                1.0
            } else {
                0.0
            }
        })
    }

    fn draw(&mut self, c: &Canvas, hits: &mut Vec<Hit>) {
        let accent = self.accent();

        // Main window background & sidebar
        c.rounded(Rect::new(0.0, 0.0, WIN_W, WIN_H), 0.0, BG_WINDOW, None);
        c.rounded(Rect::new(0.0, 0.0, SIDEBAR_W, WIN_H), 0.0, BG_SIDEBAR, None);
        c.line(SIDEBAR_W, 0.0, SIDEBAR_W, WIN_H, 1.0, BORDER_CARD);

        // Brand header in sidebar
        c.circle(20.0, 26.0, 10.0, accent);
        c.text(
            "Dynamo",
            Rect::new(36.0, 17.0, 136.0, 26.0),
            19.0,
            TEXT_MAIN,
            true,
            false,
        );
        c.text(
            "Dynamo Settings",
            Rect::new(20.0, 44.0, 152.0, 18.0),
            11.5,
            TEXT_MUTED,
            false,
            false,
        );
        c.line(18.0, 72.0, SIDEBAR_W - 18.0, 72.0, 1.0, BORDER_CARD);

        // Sliding active sidebar pill
        let nav_y = 86.0 + self.tab_anim * 46.0;
        c.rounded_stroke(
            Rect::new(12.0, nav_y, SIDEBAR_W - 24.0, 38.0),
            10.0,
            with_alpha(accent, 34),
            Some((with_alpha(accent, 145), 1.2)),
        );

        for (i, (title, _)) in TABS.iter().enumerate() {
            let rect = Rect::new(12.0, 86.0 + i as f32 * 46.0, SIDEBAR_W - 24.0, 38.0);
            let key = 1000 + i as u32;
            let active = self.tab == i;
            let hover = self.hover(key, rect);
            if !active && hover > 0.02 {
                c.rounded(
                    rect,
                    10.0,
                    with_alpha(accent, (22.0 * hover).round() as u32),
                    None,
                );
            }
            c.text(
                title,
                Rect::new(rect.x + 14.0, rect.y, rect.w - 22.0, rect.h),
                13.5,
                if active { accent } else { TEXT_MAIN },
                active,
                false,
            );
            hits.push(Hit {
                key,
                rect,
                action: HitAction::Tab(i),
            });
        }

        c.text(
            "Esc to close",
            Rect::new(20.0, WIN_H - FOOTER_H + 18.0, SIDEBAR_W - 40.0, 22.0),
            11.5,
            TEXT_MUTED,
            false,
            false,
        );

        // Tab title header
        let (tab_title, tab_sub) = TABS[self.tab];
        c.text(
            tab_title,
            Rect::new(212.0, 14.0, 320.0, 28.0),
            20.0,
            TEXT_MAIN,
            true,
            false,
        );
        c.text(
            tab_sub,
            Rect::new(212.0, 41.0, 420.0, 18.0),
            12.0,
            TEXT_MUTED,
            false,
            false,
        );

        match self.tab {
            0 => self.draw_appearance(c, accent, hits),
            1 => self.draw_behavior(c, accent, hits),
            2 => self.draw_modules(c, accent, hits),
            3 => self.draw_notifications(c, accent, hits),
            _ => self.draw_shortcuts(c, accent, hits),
        }

        // Bottom footer action bar
        let fy = WIN_H - FOOTER_H;
        c.rounded(
            Rect::new(SIDEBAR_W + 1.0, fy, WIN_W - SIDEBAR_W - 1.0, FOOTER_H),
            0.0,
            BG_SIDEBAR,
            None,
        );
        c.line(SIDEBAR_W, fy, WIN_W, fy, 1.0, BORDER_CARD);

        self.draw_button(
            c,
            hits,
            900,
            Rect::new(212.0, fy + 13.0, 118.0, 32.0),
            "Reset defaults",
            HitAction::ResetDefaults,
            false,
            accent,
            Some(TEXT_MUTED),
        );

        if let Some((msg, is_err)) = &self.status {
            c.text(
                msg,
                Rect::new(338.0, fy + 13.0, 165.0, 32.0),
                11.5,
                if *is_err { COLOR_DANGER } else { COLOR_POSITIVE },
                true,
                false,
            );
        } else if self.settings != self.saved {
            c.text(
                "Unsaved changes",
                Rect::new(338.0, fy + 13.0, 165.0, 32.0),
                11.5,
                accent,
                false,
                false,
            );
        }

        self.draw_button(
            c,
            hits,
            901,
            Rect::new(506.0, fy + 13.0, 74.0, 32.0),
            "Cancel",
            HitAction::Cancel,
            false,
            accent,
            None,
        );
        self.draw_button(
            c,
            hits,
            902,
            Rect::new(588.0, fy + 13.0, 74.0, 32.0),
            "Apply",
            HitAction::Apply,
            false,
            accent,
            Some(accent),
        );
        self.draw_button(
            c,
            hits,
            903,
            Rect::new(670.0, fy + 13.0, 90.0, 32.0),
            "Save",
            HitAction::Save,
            true,
            accent,
            None,
        );
    }

    fn draw_appearance(&mut self, c: &Canvas, accent: u32, hits: &mut Vec<Hit>) {
        let preview_theme = Theme::from_settings(&self.settings);

        // Live preview banner
        let preview_card = Rect::new(212.0, 68.0, 548.0, 92.0);
        c.rounded_stroke(
            preview_card,
            14.0,
            0xff0a0e17,
            Some((BORDER_CARD, 1.0)),
        );
        c.text(
            "LIVE PREVIEW",
            Rect::new(226.0, 76.0, 110.0, 16.0),
            10.5,
            TEXT_MUTED,
            true,
            false,
        );
        self.draw_button(
            c,
            hits,
            2001,
            Rect::new(642.0, 74.0, 108.0, 24.0),
            if self.preview_expanded {
                "Show compact"
            } else {
                "Show expanded"
            },
            HitAction::TogglePreviewMode,
            false,
            accent,
            Some(TEXT_MUTED),
        );

        let pill_w = if self.preview_expanded {
            (self.settings.width as f32 * 0.56).clamp(210.0, 320.0)
        } else {
            258.0
        };
        let pill_h = if self.preview_expanded { 68.0 } else { 38.0 };
        let pill_r = Rect::new(
            preview_card.x + (preview_card.w - pill_w) / 2.0,
            preview_card.y + 18.0 + (preview_card.h - 22.0 - pill_h) / 2.0,
            pill_w,
            pill_h,
        );
        let corner = if self.preview_expanded { 18.0 } else { pill_h / 2.0 };
        if let Some(grad) = preview_theme.gradient {
            c.gradient(
                pill_r,
                corner,
                grad,
                if self.settings.live_gradient {
                    self.phase
                } else {
                    0.0
                },
                preview_theme.border,
            );
        } else {
            c.rounded(pill_r, corner, preview_theme.background, Some(preview_theme.border));
        }
        if self.preview_expanded {
            c.disc(
                Rect::new(pill_r.x + 12.0, pill_r.y + 13.0, 42.0, 42.0),
                preview_theme.accent,
                self.phase * 40.0,
            );
            c.text(
                "Midnight Skyline",
                Rect::new(pill_r.x + 64.0, pill_r.y + 14.0, pill_r.w - 115.0, 20.0),
                13.0,
                preview_theme.text,
                true,
                false,
            );
            c.text(
                &format!("{} · {}%", self.settings.theme, self.settings.ui_scale),
                Rect::new(pill_r.x + 64.0, pill_r.y + 34.0, pill_r.w - 115.0, 16.0),
                11.0,
                preview_theme.muted,
                false,
                false,
            );
            c.battery(pill_r.x + pill_r.w - 42.0, pill_r.y + 28.0, 86, false, preview_theme);
        } else {
            c.circle(pill_r.x + 13.0, pill_r.y + 14.0, 10.0, preview_theme.accent);
            c.text(
                "Now Playing · Dynamo",
                Rect::new(pill_r.x + 30.0, pill_r.y + 4.0, 155.0, 30.0),
                12.5,
                preview_theme.text,
                true,
                false,
            );
            c.battery(pill_r.x + pill_r.w - 42.0, pill_r.y + 13.5, 86, true, preview_theme);
        }

        // Theme cards
        c.text(
            "Theme",
            Rect::new(212.0, 170.0, 200.0, 18.0),
            12.5,
            TEXT_MUTED,
            true,
            false,
        );
        let cw = (548.0 - 6.0 * (THEMES.len() - 1) as f32) / THEMES.len() as f32;
        for (i, theme_name) in THEMES.iter().enumerate() {
            let rect = Rect::new(212.0 + i as f32 * (cw + 6.0), 192.0, cw, 64.0);
            let active = self.settings.theme == *theme_name;
            let key = 2010 + i as u32;
            let hover = self.hover(key, rect);
            let mut tmp = self.settings.clone();
            tmp.theme = (*theme_name).into();
            let t = Theme::from_settings(&tmp);
            let border = if active {
                (accent, 1.8)
            } else if hover > 0.02 {
                (with_alpha(accent, (100.0 * hover).round() as u32), 1.2)
            } else {
                (BORDER_CARD, 1.0)
            };
            c.rounded_stroke(
                rect,
                12.0,
                if active {
                    with_alpha(accent, 22)
                } else {
                    BG_CARD
                },
                Some(border),
            );
            c.circle(rect.x + 14.0, rect.y + 14.0, 14.0, t.background);
            c.circle(rect.x + 24.0, rect.y + 14.0, 14.0, t.accent);
            c.text(
                theme_name,
                Rect::new(rect.x + 3.0, rect.y + 34.0, rect.w - 4.0, 22.0),
                10.5,
                if active { accent } else { TEXT_MAIN },
                active,
                false,
            );
            hits.push(Hit {
                key,
                rect,
                action: HitAction::Theme((*theme_name).into()),
            });
        }

        // Custom color swatches + hex boxes
        c.rounded_stroke(
            Rect::new(212.0, 266.0, 548.0, 72.0),
            12.0,
            BG_CARD,
            Some((BORDER_CARD, 1.0)),
        );
        c.text(
            "Custom accent color",
            Rect::new(224.0, 272.0, 180.0, 18.0),
            12.0,
            TEXT_MUTED,
            false,
            false,
        );
        c.text(
            "Custom background",
            Rect::new(492.0, 272.0, 180.0, 18.0),
            12.0,
            TEXT_MUTED,
            false,
            false,
        );

        let accent_swatch = Rect::new(224.0, 295.0, 34.0, 34.0);
        let accent_val = parse_color(&self.settings.custom_accent).unwrap_or(0xffa9dcf9);
        c.rounded_stroke(accent_swatch, 9.0, accent_val, Some((BORDER_CARD, 1.5)));
        hits.push(Hit {
            key: 2020,
            rect: accent_swatch,
            action: HitAction::PickColor(true),
        });
        let accent_valid = parse_color(&self.settings.custom_accent).is_some();
        c.rounded_stroke(
            Rect::new(266.0, 295.0, 148.0, 34.0),
            9.0,
            BG_INPUT,
            Some((
                if accent_valid {
                    BORDER_CARD
                } else {
                    COLOR_DANGER
                },
                1.2,
            )),
        );

        let bg_swatch = Rect::new(492.0, 295.0, 34.0, 34.0);
        let bg_val = parse_color(&self.settings.custom_background).unwrap_or(0xff070b11);
        c.rounded_stroke(bg_swatch, 9.0, bg_val, Some((BORDER_CARD, 1.5)));
        hits.push(Hit {
            key: 2021,
            rect: bg_swatch,
            action: HitAction::PickColor(false),
        });
        let bg_valid = parse_color(&self.settings.custom_background).is_some();
        c.rounded_stroke(
            Rect::new(534.0, 295.0, 148.0, 34.0),
            9.0,
            BG_INPUT,
            Some((
                if bg_valid { BORDER_CARD } else { COLOR_DANGER },
                1.2,
            )),
        );

        // Live gradient toggle
        self.draw_toggle_card(
            c,
            hits,
            Rect::new(212.0, 348.0, 548.0, 48.0),
            "Live animated gradients",
            Some("Subtle shifting colors on every theme except OLED"),
            ToggleId::LiveGradient,
            accent,
        );

        // Scale & opacity sliders
        self.draw_slider_card(
            c,
            hits,
            2030,
            Rect::new(212.0, 406.0, 548.0, 50.0),
            "UI & text scale",
            &format!("{}%", self.settings.ui_scale),
            (self.settings.ui_scale as f32 - 85.0) / 50.0,
            SliderId::UiScale,
            accent,
        );
        let opacity_label = if self.settings.idle_opacity >= 100 {
            "100% (Always opaque)".to_owned()
        } else {
            format!("{}%", self.settings.idle_opacity)
        };
        self.draw_slider_card(
            c,
            hits,
            2031,
            Rect::new(212.0, 464.0, 548.0, 50.0),
            "Idle opacity",
            &opacity_label,
            (self.settings.idle_opacity as f32 - 40.0) / 60.0,
            SliderId::IdleOpacity,
            accent,
        );
    }

    fn draw_behavior(&mut self, c: &Canvas, accent: u32, hits: &mut Vec<Hit>) {
        // Motion card
        c.rounded_stroke(
            Rect::new(212.0, 68.0, 548.0, 142.0),
            14.0,
            BG_CARD,
            Some((BORDER_CARD, 1.0)),
        );
        c.text(
            "Motion & spring physics",
            Rect::new(226.0, 76.0, 260.0, 20.0),
            13.5,
            TEXT_MAIN,
            true,
            false,
        );
        let sw = (520.0 - 16.0) / 3.0;
        for (i, (style, desc)) in MOTION_STYLES.iter().enumerate() {
            let rect = Rect::new(226.0 + i as f32 * (sw + 8.0), 102.0, sw, 44.0);
            let active = self.settings.animation_style == *style;
            let key = 3000 + i as u32;
            let hover = self.hover(key, rect);
            c.rounded_stroke(
                rect,
                10.0,
                if active {
                    with_alpha(accent, 32)
                } else if hover > 0.02 {
                    with_alpha(accent, (18.0 * hover).round() as u32)
                } else {
                    BG_INPUT
                },
                Some((
                    if active { accent } else { BORDER_CARD },
                    if active { 1.4 } else { 1.0 },
                )),
            );
            c.text(
                style,
                Rect::new(rect.x + 10.0, rect.y + 4.0, rect.w - 20.0, 18.0),
                12.5,
                if active { accent } else { TEXT_MAIN },
                true,
                true,
            );
            c.text(
                desc,
                Rect::new(rect.x + 10.0, rect.y + 22.0, rect.w - 20.0, 16.0),
                10.5,
                TEXT_MUTED,
                false,
                true,
            );
            hits.push(Hit {
                key,
                rect,
                action: HitAction::MotionStyle((*style).into()),
            });
        }

        let speed_label = if self.settings.animation_ms == 0 {
            "Instant".to_owned()
        } else {
            format!("{} ms", self.settings.animation_ms)
        };
        let track = Rect::new(226.0, 178.0, 412.0, 22.0);
        c.text(
            "Animation duration",
            Rect::new(226.0, 155.0, 240.0, 18.0),
            12.0,
            TEXT_MUTED,
            false,
            false,
        );
        c.text(
            &speed_label,
            Rect::new(644.0, 174.0, 102.0, 24.0),
            12.5,
            accent,
            true,
            true,
        );
        self.draw_slider_track(
            c,
            hits,
            3010,
            track,
            self.settings.animation_ms as f32 / 1000.0,
            SliderId::AnimationMs,
            accent,
        );

        // Size & offset
        self.draw_slider_card(
            c,
            hits,
            3011,
            Rect::new(212.0, 220.0, 548.0, 52.0),
            "Expanded width",
            &format!("{} px", self.settings.width),
            (self.settings.width - 340) as f32 / 220.0,
            SliderId::Width,
            accent,
        );
        self.draw_slider_card(
            c,
            hits,
            3012,
            Rect::new(212.0, 280.0, 548.0, 52.0),
            "Top screen offset",
            &format!("{} px", self.settings.offset),
            self.settings.offset as f32 / 100.0,
            SliderId::Offset,
            accent,
        );

        // 2x2 behavior toggles
        let toggles = [
            (
                "Follow active monitor",
                "Keep Dynamo on your focused screen",
                ToggleId::FollowMonitor,
            ),
            (
                "Hide in fullscreen",
                "Auto-hide over fullscreen apps & games",
                ToggleId::HideFullscreen,
            ),
            (
                "Expand on events",
                "Pop open on calls, tracks & alerts",
                ToggleId::ExpandOnEvent,
            ),
            (
                "Start with Windows",
                "Launch Dynamo automatically on sign-in",
                ToggleId::Startup,
            ),
            (
                "Auto hide",
                "Tuck into a top dock; hover to show",
                ToggleId::AutoHide,
            ),
        ];
        let installed = crate::install::is_installed();
        let shown = toggles
            .into_iter()
            .filter(|(_, _, id)| !(installed && *id == ToggleId::Startup));
        for (i, (label, sub, id)) in shown.enumerate() {
            let x = 212.0 + (i % 2) as f32 * 279.0;
            let y = 342.0 + (i / 2) as f32 * 62.0;
            self.draw_toggle_card(
                c,
                hits,
                Rect::new(x, y, 269.0, 56.0),
                label,
                Some(sub),
                id,
                accent,
            );
        }
    }

    fn draw_modules(&mut self, c: &Canvas, accent: u32, hits: &mut Vec<Hit>) {
        let modules = [
            ("Music & album art", ToggleId::Media),
            ("Sound controls", ToggleId::Audio),
            ("Battery status", ToggleId::Battery),
            ("Bluetooth battery", ToggleId::Bluetooth),
            ("Call controls", ToggleId::Calls),
            ("Download activity", ToggleId::Downloads),
            ("Timer & stopwatch", ToggleId::Timer),
            ("Gaming overlay (Ctrl + *)", ToggleId::GamingOverlay),
        ];
        for (i, (label, id)) in modules.into_iter().enumerate() {
            let x = 212.0 + (i % 2) as f32 * 279.0;
            let y = 68.0 + (i / 2) as f32 * 56.0;
            self.draw_toggle_card(
                c,
                hits,
                Rect::new(x, y, 269.0, 48.0),
                label,
                None,
                id,
                accent,
            );
        }

        // Lyrics card
        c.rounded_stroke(
            Rect::new(212.0, 300.0, 548.0, 146.0),
            14.0,
            BG_CARD,
            Some((BORDER_CARD, 1.0)),
        );
        self.draw_toggle_row_bare(
            c,
            hits,
            Rect::new(226.0, 308.0, 520.0, 44.0),
            "Synced lyrics (online)",
            Some("Fetch synced lines from LRCLIB while music plays"),
            ToggleId::LyricsEnabled,
            accent,
        );
        c.text(
            "Lyrics layout",
            Rect::new(226.0, 358.0, 160.0, 18.0),
            12.0,
            TEXT_MUTED,
            false,
            false,
        );
        let lw = (520.0 - 16.0) / 3.0;
        for (i, (value, title, sub)) in LYRICS_LAYOUTS.iter().enumerate() {
            let rect = Rect::new(226.0 + i as f32 * (lw + 8.0), 380.0, lw, 52.0);
            let active = self.settings.lyrics_layout == *value;
            let key = 4000 + i as u32;
            let hover = self.hover(key, rect);
            c.rounded_stroke(
                rect,
                10.0,
                if active {
                    with_alpha(accent, 32)
                } else if hover > 0.02 {
                    with_alpha(accent, (18.0 * hover).round() as u32)
                } else {
                    BG_INPUT
                },
                Some((
                    if active { accent } else { BORDER_CARD },
                    if active { 1.4 } else { 1.0 },
                )),
            );
            c.text(
                title,
                Rect::new(rect.x + 10.0, rect.y + 6.0, rect.w - 20.0, 20.0),
                12.5,
                if active { accent } else { TEXT_MAIN },
                true,
                true,
            );
            c.text(
                sub,
                Rect::new(rect.x + 10.0, rect.y + 27.0, rect.w - 20.0, 17.0),
                10.5,
                TEXT_MUTED,
                false,
                true,
            );
            hits.push(Hit {
                key,
                rect,
                action: HitAction::LyricsLayout((*value).into()),
            });
        }

        // Default timer slider
        self.draw_slider_card(
            c,
            hits,
            4010,
            Rect::new(212.0, 456.0, 548.0, 54.0),
            "Default countdown timer",
            &format!("{} min", self.settings.timer_minutes),
            (self.settings.timer_minutes.saturating_sub(1)) as f32 / 179.0,
            SliderId::TimerMinutes,
            accent,
        );
    }

    fn draw_notifications(&mut self, c: &Canvas, accent: u32, hits: &mut Vec<Hit>) {
        self.draw_toggle_card(
            c,
            hits,
            Rect::new(212.0, 68.0, 548.0, 68.0),
            "Show Windows notifications",
            Some("Pop open for incoming toasts and browse recent Inbox alerts"),
            ToggleId::Notifications,
            accent,
        );

        c.rounded_stroke(
            Rect::new(212.0, 148.0, 548.0, 78.0),
            14.0,
            BG_CARD,
            Some((BORDER_CARD, 1.0)),
        );
        c.text(
            "Windows notification listener",
            Rect::new(228.0, 158.0, 310.0, 20.0),
            13.5,
            TEXT_MAIN,
            true,
            false,
        );
        c.wrapped(
            "Allow notification access in Windows Privacy settings for real-time toasts.",
            Rect::new(228.0, 180.0, 330.0, 36.0),
            11.5,
            TEXT_MUTED,
            false,
            false,
        );
        self.draw_button(
            c,
            hits,
            5001,
            Rect::new(572.0, 169.0, 172.0, 34.0),
            "Windows Settings ›",
            HitAction::OpenNotificationSettings,
            false,
            accent,
            Some(accent),
        );

        c.rounded_stroke(
            Rect::new(212.0, 238.0, 548.0, 174.0),
            14.0,
            BG_CARD,
            Some((BORDER_CARD, 1.0)),
        );
        c.text(
            "Blocked applications",
            Rect::new(228.0, 248.0, 300.0, 20.0),
            13.5,
            TEXT_MAIN,
            true,
            false,
        );
        c.text(
            "Comma or line separated app names to hide from Dynamo",
            Rect::new(228.0, 270.0, 420.0, 18.0),
            11.5,
            TEXT_MUTED,
            false,
            false,
        );
        self.draw_button(
            c,
            hits,
            5002,
            Rect::new(664.0, 250.0, 80.0, 28.0),
            "Clear",
            HitAction::ClearFilter,
            false,
            accent,
            Some(TEXT_MUTED),
        );
        c.rounded_stroke(
            Rect::new(222.0, 300.0, 528.0, 100.0),
            10.0,
            BG_INPUT,
            Some((BORDER_CARD, 1.2)),
        );
    }

    fn draw_shortcuts(&mut self, c: &Canvas, accent: u32, hits: &mut Vec<Hit>) {
        // Add new shortcut bar
        c.rounded_stroke(
            Rect::new(212.0, 68.0, 548.0, 106.0),
            14.0,
            BG_CARD,
            Some((BORDER_CARD, 1.0)),
        );
        c.text(
            "Name",
            Rect::new(224.0, 74.0, 140.0, 16.0),
            11.5,
            TEXT_MUTED,
            false,
            false,
        );
        c.text(
            "Executable path, .lnk or URI",
            Rect::new(390.0, 74.0, 210.0, 16.0),
            11.5,
            TEXT_MUTED,
            false,
            false,
        );
        c.rounded_stroke(
            Rect::new(222.0, 95.0, 158.0, 32.0),
            8.0,
            BG_INPUT,
            Some((BORDER_CARD, 1.2)),
        );
        c.rounded_stroke(
            Rect::new(388.0, 95.0, 208.0, 32.0),
            8.0,
            BG_INPUT,
            Some((BORDER_CARD, 1.2)),
        );
        self.draw_button(
            c,
            hits,
            6001,
            Rect::new(604.0, 95.0, 78.0, 32.0),
            "Browse…",
            HitAction::BrowsePin,
            false,
            accent,
            None,
        );
        self.draw_button(
            c,
            hits,
            6002,
            Rect::new(688.0, 95.0, 60.0, 32.0),
            "Add",
            HitAction::AddPin,
            true,
            accent,
            None,
        );

        c.text(
            "Quick add:",
            Rect::new(222.0, 138.0, 68.0, 24.0),
            11.5,
            TEXT_MUTED,
            false,
            false,
        );
        let presets = [
            ("Terminal", "wt.exe"),
            ("Task Mgr", "taskmgr.exe"),
            ("Explorer", "explorer.exe"),
            ("Settings", "ms-settings:"),
            ("Calc", "calc.exe"),
        ];
        for (i, (label, target)) in presets.iter().enumerate() {
            let rect = Rect::new(294.0 + i as f32 * 91.0, 137.0, 85.0, 26.0);
            self.draw_button(
                c,
                hits,
                6010 + i as u32,
                rect,
                &format!("+ {label}"),
                HitAction::QuickPin(label, target),
                false,
                accent,
                Some(accent),
            );
        }

        // Pinned list
        c.text(
            &format!("Pinned shortcuts ({} / 24)", self.settings.pinned.len()),
            Rect::new(212.0, 184.0, 320.0, 20.0),
            12.5,
            TEXT_MUTED,
            true,
            false,
        );
        if self.settings.pinned.len() > 5 {
            c.text(
                "Scroll to see more",
                Rect::new(610.0, 184.0, 150.0, 20.0),
                11.5,
                TEXT_MUTED,
                false,
                true,
            );
        }

        let list_rect = Rect::new(212.0, 208.0, 548.0, 304.0);
        if self.settings.pinned.is_empty() {
            c.rounded_stroke(list_rect, 14.0, BG_CARD, Some((BORDER_CARD, 1.0)));
            c.text(
                "No shortcuts pinned yet — browse or use Quick add above",
                list_rect,
                13.0,
                TEXT_MUTED,
                false,
                true,
            );
            return;
        }

        let preview_theme = Theme::from_settings(&self.settings);
        let pins = self.settings.pinned.clone();
        c.clip(list_rect, || {
            for (i, pin) in pins.iter().enumerate() {
                let y = list_rect.y + i as f32 * 54.0 - self.scroll_y;
                if y + 48.0 < list_rect.y || y > list_rect.y + list_rect.h {
                    continue;
                }
                let row_rect = Rect::new(list_rect.x, y, list_rect.w, 48.0);
                c.rounded_stroke(row_rect, 12.0, BG_CARD, Some((BORDER_CARD, 1.0)));
                c.app_icon(
                    &format!("pin:{}", pin.target),
                    &pin.target,
                    "",
                    &pin.name,
                    Rect::new(row_rect.x + 10.0, y + 8.0, 32.0, 32.0),
                    preview_theme,
                );
                c.text(
                    &pin.name,
                    Rect::new(row_rect.x + 52.0, y + 5.0, 360.0, 20.0),
                    13.0,
                    TEXT_MAIN,
                    true,
                    false,
                );
                c.text(
                    &pin.target,
                    Rect::new(row_rect.x + 52.0, y + 24.0, 360.0, 18.0),
                    11.0,
                    TEXT_MUTED,
                    false,
                    false,
                );
                let base_key = 6100 + i as u32 * 4;
                if i > 0 {
                    let r = Rect::new(row_rect.x + row_rect.w - 110.0, y + 10.0, 28.0, 28.0);
                    if r.y >= list_rect.y - 10.0 && r.y + r.h <= list_rect.y + list_rect.h + 10.0 {
                        self.draw_button(
                            c,
                            hits,
                            base_key,
                            r,
                            "↑",
                            HitAction::MovePin(i, -1),
                            false,
                            accent,
                            None,
                        );
                    }
                }
                if i + 1 < pins.len() {
                    let r = Rect::new(row_rect.x + row_rect.w - 76.0, y + 10.0, 28.0, 28.0);
                    if r.y >= list_rect.y - 10.0 && r.y + r.h <= list_rect.y + list_rect.h + 10.0 {
                        self.draw_button(
                            c,
                            hits,
                            base_key + 1,
                            r,
                            "↓",
                            HitAction::MovePin(i, 1),
                            false,
                            accent,
                            None,
                        );
                    }
                }
                let rem = Rect::new(row_rect.x + row_rect.w - 40.0, y + 10.0, 28.0, 28.0);
                if rem.y >= list_rect.y - 10.0 && rem.y + rem.h <= list_rect.y + list_rect.h + 10.0 {
                    self.draw_button(
                        c,
                        hits,
                        base_key + 2,
                        rem,
                        "×",
                        HitAction::RemovePin(i),
                        false,
                        accent,
                        Some(COLOR_DANGER),
                    );
                }
            }
        });
    }

    fn draw_toggle_card(
        &mut self,
        c: &Canvas,
        hits: &mut Vec<Hit>,
        rect: Rect,
        label: &str,
        sub: Option<&str>,
        id: ToggleId,
        accent: u32,
    ) {
        let key = Self::toggle_key(id);
        let hover = self.hover(key, rect);
        c.rounded_stroke(
            rect,
            12.0,
            BG_CARD,
            Some((
                if hover > 0.02 {
                    with_alpha(accent, (90.0 * hover).round() as u32)
                } else {
                    BORDER_CARD
                },
                1.0,
            )),
        );
        self.draw_toggle_row_bare(c, hits, rect, label, sub, id, accent);
    }

    fn draw_toggle_row_bare(
        &mut self,
        c: &Canvas,
        hits: &mut Vec<Hit>,
        rect: Rect,
        label: &str,
        sub: Option<&str>,
        id: ToggleId,
        accent: u32,
    ) {
        let key = Self::toggle_key(id);
        let on = self.toggle_value(key);
        let anim = *self
            .toggle_anim
            .entry(key)
            .or_insert(if on { 1.0 } else { 0.0 });

        let text_w = rect.w - 72.0;
        if let Some(sub) = sub {
            c.text(
                label,
                Rect::new(rect.x + 14.0, rect.y + 8.0, text_w, 20.0),
                13.0,
                TEXT_MAIN,
                true,
                false,
            );
            c.text(
                sub,
                Rect::new(rect.x + 14.0, rect.y + 27.0, text_w, 16.0),
                11.0,
                TEXT_MUTED,
                false,
                false,
            );
        } else {
            c.text(
                label,
                Rect::new(rect.x + 14.0, rect.y, text_w, rect.h),
                13.0,
                TEXT_MAIN,
                true,
                false,
            );
        }

        let pill = Rect::new(rect.x + rect.w - 54.0, rect.y + (rect.h - 22.0) / 2.0, 40.0, 22.0);
        let track_color = mix_argb(0xff232c3d, accent, anim);
        c.rounded_stroke(
            pill,
            11.0,
            track_color,
            Some((
                if on {
                    with_alpha(accent, 180)
                } else {
                    BORDER_CARD
                },
                1.0,
            )),
        );
        let knob_x = pill.x + 3.0 + anim * 18.0;
        c.circle(knob_x, pill.y + 3.0, 16.0, 0xfff8fbff);

        hits.push(Hit {
            key,
            rect,
            action: HitAction::Toggle(id),
        });
    }

    fn draw_slider_card(
        &self,
        c: &Canvas,
        hits: &mut Vec<Hit>,
        key: u32,
        rect: Rect,
        label: &str,
        value_text: &str,
        ratio: f32,
        slider: SliderId,
        accent: u32,
    ) {
        c.rounded_stroke(rect, 12.0, BG_CARD, Some((BORDER_CARD, 1.0)));
        c.text(
            label,
            Rect::new(rect.x + 14.0, rect.y + 5.0, 240.0, 18.0),
            12.0,
            TEXT_MUTED,
            false,
            false,
        );
        c.text(
            value_text,
            Rect::new(rect.x + rect.w - 150.0, rect.y + 5.0, 136.0, 18.0),
            12.0,
            accent,
            true,
            true,
        );
        let track = Rect::new(rect.x + 14.0, rect.y + 24.0, rect.w - 28.0, 22.0);
        self.draw_slider_track(c, hits, key, track, ratio, slider, accent);
    }

    fn draw_slider_track(
        &self,
        c: &Canvas,
        hits: &mut Vec<Hit>,
        key: u32,
        track: Rect,
        ratio: f32,
        slider: SliderId,
        accent: u32,
    ) {
        let ratio = ratio.clamp(0.0, 1.0);
        let hover = self.hover(key, track);
        let active = self.active_slider.is_some_and(|(s, _)| s == slider);
        let bar_y = track.y + (track.h - 6.0) / 2.0;
        c.rounded(
            Rect::new(track.x, bar_y, track.w, 6.0),
            3.0,
            0xff232c3d,
            None,
        );
        if ratio > 0.0 {
            c.rounded(
                Rect::new(track.x, bar_y, (track.w * ratio).max(4.0), 6.0),
                3.0,
                accent,
                None,
            );
        }
        let knob = 14.0 + if active { 2.5 } else { 1.5 * hover };
        let kx = track.x + (track.w - knob) * ratio;
        c.circle(kx, track.y + (track.h - knob) / 2.0, knob, 0xfff8fbff);
        hits.push(Hit {
            key,
            rect: track,
            action: HitAction::Slider(slider, track),
        });
    }

    fn draw_button(
        &self,
        c: &Canvas,
        hits: &mut Vec<Hit>,
        key: u32,
        rect: Rect,
        label: &str,
        action: HitAction,
        primary: bool,
        accent: u32,
        text_color: Option<u32>,
    ) {
        let hover = self.hover(key, rect);
        if primary {
            let fill = mix_argb(accent, 0xffffffff, hover * 0.16);
            c.rounded(rect, 9.0, fill, None);
            c.text(label, rect, 12.5, 0xff090d14, true, true);
        } else {
            let fill = mix_argb(BG_CARD, accent, hover * 0.16);
            let border = if hover > 0.02 {
                with_alpha(accent, (80.0 + 90.0 * hover).round() as u32)
            } else {
                BORDER_CARD
            };
            c.rounded_stroke(rect, 9.0, fill, Some((border, 1.0)));
            c.text(
                label,
                rect,
                12.5,
                text_color.unwrap_or(TEXT_MAIN),
                true,
                true,
            );
        }
        hits.push(Hit { key, rect, action });
    }
}

pub fn choose_shortcut(hwnd: HWND) -> Option<Shortcut> {
    unsafe {
        let mut path = [0u16; 2048];
        let filters = wide("Apps and shortcuts\0*.exe;*.lnk;*.url\0All files\0*.*\0");
        let title = wide("Add a shortcut to Dynamo");
        let mut options: OPENFILENAMEW = mem::zeroed();
        options.lStructSize = mem::size_of::<OPENFILENAMEW>() as u32;
        options.hwndOwner = hwnd;
        options.lpstrFilter = filters.as_ptr();
        options.lpstrTitle = title.as_ptr();
        options.lpstrFile = path.as_mut_ptr();
        options.nMaxFile = path.len() as u32;
        options.Flags = OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR | OFN_EXPLORER;
        if GetOpenFileNameW(&mut options) == 0 {
            return None;
        }
        let value = String::from_utf16_lossy(
            &path[..path.iter().position(|&v| v == 0).unwrap_or(path.len())],
        );
        let name = std::path::Path::new(&value)
            .file_stem()
            .and_then(|v| v.to_str())
            .unwrap_or("App")
            .to_owned();
        Some(Shortcut {
            name,
            target: value,
        })
    }
}

unsafe fn pick_color(hwnd: HWND, initial_hex: &str) -> Option<String> {
    let initial = parse_color(initial_hex).unwrap_or(0xffa9dcf9);
    let mut custom = [0x0019110du32; 16];
    let mut cc: CHOOSECOLORW = mem::zeroed();
    cc.lStructSize = mem::size_of::<CHOOSECOLORW>() as u32;
    cc.hwndOwner = hwnd;
    cc.rgbResult = argb_to_colorref(initial);
    cc.lpCustColors = custom.as_mut_ptr();
    cc.Flags = CC_RGBINIT | CC_FULLOPEN;
    if ChooseColorW(&mut cc) != 0 {
        Some(colorref_to_hex(cc.rgbResult))
    } else {
        None
    }
}

unsafe fn read_text(hwnd: HWND) -> String {
    if hwnd.is_null() {
        return String::new();
    }
    let count = GetWindowTextLengthW(hwnd).max(0);
    let mut buffer = vec![0u16; count as usize + 1];
    let count = GetWindowTextW(hwnd, buffer.as_mut_ptr(), buffer.len() as i32).max(0) as usize;
    String::from_utf16_lossy(&buffer[..count])
}

fn point_from_lparam(lp: LPARAM) -> (i32, i32) {
    (lp as i16 as i32, (lp >> 16) as i16 as i32)
}

fn with_alpha(color: u32, alpha: u32) -> u32 {
    (color & 0x00ff_ffff) | (alpha.min(255) << 24)
}

fn mix_argb(a: u32, b: u32, t: f32) -> u32 {
    let t = t.clamp(0.0, 1.0);
    let ch = |shift: u32| -> u32 {
        let ca = ((a >> shift) & 0xff) as f32;
        let cb = ((b >> shift) & 0xff) as f32;
        (ca + (cb - ca) * t).round().clamp(0.0, 255.0) as u32
    };
    (ch(24) << 24) | (ch(16) << 16) | (ch(8) << 8) | ch(0)
}

fn argb_to_colorref(argb: u32) -> u32 {
    let r = (argb >> 16) & 0xff;
    let g = (argb >> 8) & 0xff;
    let b = argb & 0xff;
    (b << 16) | (g << 8) | r
}

fn colorref_to_hex(cr: u32) -> String {
    let r = cr & 0xff;
    let g = (cr >> 8) & 0xff;
    let b = (cr >> 16) & 0xff;
    format!("#{r:02X}{g:02X}{b:02X}")
}
