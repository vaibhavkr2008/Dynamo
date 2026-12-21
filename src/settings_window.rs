use crate::config::{Settings, Shortcut};
use std::{
    mem, ptr,
    sync::atomic::{AtomicUsize, Ordering},
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::LibraryLoader::GetModuleHandleW,
    UI::{Controls::Dialogs::*, HiDpi::*, WindowsAndMessaging::*},
};

pub const SETTINGS_CHANGED: u32 = WM_APP + 4;
const CLASS: &str = "IslandSettingsWindow";
const THEME: i32 = 100;
const ACCENT: i32 = 101;
const BACKGROUND: i32 = 102;
const WIDTH: i32 = 103;
const OFFSET: i32 = 104;
const ANIMATION: i32 = 105;
const FILTER: i32 = 106;
const PINS: i32 = 107;
const TIMER: i32 = 108;
const UI_SCALE: i32 = 109;
const LYRIC_LAYOUT: i32 = 110;
const IDLE_OPACITY: i32 = 111;
const APPLY: i32 = 201;
const CANCEL: i32 = 202;
const BROWSE: i32 = 203;
const CHECK_START: i32 = 300;
const THEMES: [&str; 4] = ["OLED", "Shorekeeper", "Red Rose", "Custom"];
static SETTINGS_WINDOW: AtomicUsize = AtomicUsize::new(0);

struct Dialog {
    owner: HWND,
    settings: Settings,
    font: HFONT,
    heading: HFONT,
    scale: f32,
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
            hCursor: LoadCursorW(ptr::null_mut(), IDC_ARROW),
            hbrBackground: (COLOR_WINDOW + 1) as HBRUSH,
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
            .min((info.rcWork.bottom - info.rcWork.top - 65) as f32 / 665.0)
            .max(0.68);
        let styles = WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
        let mut bounds = RECT {
            left: 0,
            top: 0,
            right: (620.0 * scale) as i32,
            bottom: (650.0 * scale) as i32,
        };
        AdjustWindowRectExForDpi(&mut bounds, styles, 0, 0, dpi);
        let width = bounds.right - bounds.left;
        let height = bounds.bottom - bounds.top;
        let x = info.rcWork.left + (info.rcWork.right - info.rcWork.left - width) / 2;
        let y = (info.rcWork.top + (info.rcWork.bottom - info.rcWork.top - height) / 2)
            .max(info.rcWork.top);
        let dialog = Box::new(Dialog {
            owner,
            settings: settings.clone(),
            font: ptr::null_mut(),
            heading: ptr::null_mut(),
            scale,
        });
        let dialog = Box::into_raw(dialog);
        let hwnd = CreateWindowExW(
            0,
            class.as_ptr(),
            wide("Island · Settings").as_ptr(),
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
            return;
        }
        SetWindowTextW(hwnd, wide("Island · Settings").as_ptr());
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
            return 0;
        }
        WM_COMMAND => {
            let dialog = &mut *(GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Dialog);
            match (wp & 0xffff) as i32 {
                APPLY => {
                    let settings = dialog.collect(hwnd);
                    if settings.theme == "Custom"
                        && (crate::config::parse_color(&settings.custom_accent).is_none()
                            || crate::config::parse_color(&settings.custom_background).is_none())
                    {
                        MessageBoxW(
                            hwnd,
                            wide("Enter both custom colors as #RRGGBB, for example #A9DCF9.")
                                .as_ptr(),
                            wide("Island · Settings").as_ptr(),
                            MB_OK | MB_ICONINFORMATION,
                        );
                        return 0;
                    }
                    if let Err(error) = settings.save() {
                        MessageBoxW(
                            hwnd,
                            wide(&format!("Could not save preferences. {error}")).as_ptr(),
                            wide("Island").as_ptr(),
                            MB_OK | MB_ICONERROR,
                        );
                        return 0;
                    }
                    if let Err(error) = crate::startup::set_enabled(settings.startup_enabled) {
                        let _ = dialog.settings.save();
                        MessageBoxW(
                            hwnd,
                            wide(&format!("Could not update Windows startup. {error}")).as_ptr(),
                            wide("Island").as_ptr(),
                            MB_OK | MB_ICONERROR,
                        );
                        return 0;
                    }
                    let payload = Box::into_raw(Box::new(settings));
                    SendMessageW(dialog.owner, SETTINGS_CHANGED, 0, payload as isize);
                    DestroyWindow(hwnd);
                    return 0;
                }
                CANCEL => {
                    DestroyWindow(hwnd);
                    return 0;
                }
                BROWSE => {
                    dialog.browse(hwnd);
                    return 0;
                }
                _ => {}
            }
        }
        WM_CLOSE => {
            DestroyWindow(hwnd);
            return 0;
        }
        WM_NCDESTROY => {
            SETTINGS_WINDOW.store(0, Ordering::Relaxed);
            let dialog = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Dialog;
            if !dialog.is_null() {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                let dialog = Box::from_raw(dialog);
                if !dialog.font.is_null() {
                    DeleteObject(dialog.font);
                }
                if !dialog.heading.is_null() {
                    DeleteObject(dialog.heading);
                }
            }
        }
        _ => {}
    }
    DefWindowProcW(hwnd, msg, wp, lp)
}

impl Dialog {
    unsafe fn control(
        &self,
        parent: HWND,
        class: &str,
        text: &str,
        id: i32,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        style: u32,
        ex: u32,
    ) -> HWND {
        let s = self.scale;
        let hwnd = CreateWindowExW(
            ex,
            wide(class).as_ptr(),
            wide(text).as_ptr(),
            WS_CHILD | WS_VISIBLE | style,
            (x as f32 * s) as i32,
            (y as f32 * s) as i32,
            (w as f32 * s) as i32,
            (h as f32 * s) as i32,
            parent,
            id as usize as HMENU,
            GetModuleHandleW(ptr::null()),
            ptr::null_mut(),
        );
        SendMessageW(hwnd, WM_SETFONT, self.font as WPARAM, 1);
        hwnd
    }

    unsafe fn label(&self, hwnd: HWND, text: &str, x: i32, y: i32, w: i32) {
        self.control(hwnd, "STATIC", text, 0, x, y, w, 24, 0, 0);
    }

    unsafe fn edit(
        &self,
        hwnd: HWND,
        text: &str,
        id: i32,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        style: u32,
    ) -> HWND {
        self.control(
            hwnd,
            "EDIT",
            text,
            id,
            x,
            y,
            w,
            h,
            WS_TABSTOP | style | ES_AUTOHSCROLL as u32,
            WS_EX_CLIENTEDGE,
        )
    }

    unsafe fn check(
        &self,
        hwnd: HWND,
        index: i32,
        label: &str,
        value: bool,
        x: i32,
        y: i32,
        w: i32,
    ) {
        let button = self.control(
            hwnd,
            "BUTTON",
            label,
            CHECK_START + index,
            x,
            y,
            w,
            25,
            WS_TABSTOP | BS_AUTOCHECKBOX as u32,
            0,
        );
        SendMessageW(button, BM_SETCHECK, value as WPARAM, 0);
    }

    unsafe fn build(&mut self, hwnd: HWND) {
        let name = wide("Segoe UI");
        self.font = CreateFontW(
            -(15.0 * self.scale) as i32,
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
        self.heading = CreateFontW(
            -(23.0 * self.scale) as i32,
            0,
            0,
            0,
            FW_SEMIBOLD as i32,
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
        let title = self.control(
            hwnd,
            "STATIC",
            "Personalize your island",
            0,
            19,
            10,
            580,
            35,
            0,
            0,
        );
        SendMessageW(title, WM_SETFONT, self.heading as WPARAM, 1);
        self.label(hwnd, "Theme", 20, 55, 124);
        let combo = self.control(
            hwnd,
            "COMBOBOX",
            "",
            THEME,
            20,
            78,
            175,
            160,
            CBS_DROPDOWNLIST as u32 | WS_TABSTOP | WS_VSCROLL,
            0,
        );
        for theme in THEMES {
            SendMessageW(combo, CB_ADDSTRING, 0, wide(theme).as_ptr() as isize);
        }
        SendMessageW(
            combo,
            CB_SETCURSEL,
            THEMES
                .iter()
                .position(|&value| value == self.settings.theme)
                .unwrap_or(0),
            0,
        );
        self.label(hwnd, "Custom accent (#RRGGBB)", 211, 55, 195);
        self.edit(
            hwnd,
            &self.settings.custom_accent,
            ACCENT,
            211,
            78,
            182,
            26,
            0,
        );
        self.label(hwnd, "Custom background", 409, 55, 188);
        self.edit(
            hwnd,
            &self.settings.custom_background,
            BACKGROUND,
            409,
            78,
            182,
            26,
            0,
        );

        self.label(hwnd, "Expanded width (px)", 20, 114, 175);
        self.edit(
            hwnd,
            &self.settings.width.to_string(),
            WIDTH,
            20,
            137,
            175,
            26,
            ES_NUMBER as u32,
        );
        self.label(hwnd, "Top offset (px)", 211, 114, 175);
        self.edit(
            hwnd,
            &self.settings.offset.to_string(),
            OFFSET,
            211,
            137,
            182,
            26,
            ES_NUMBER as u32,
        );
        self.label(hwnd, "Animation (ms)", 409, 114, 175);
        self.edit(
            hwnd,
            &self.settings.animation_ms.to_string(),
            ANIMATION,
            409,
            137,
            182,
            26,
            ES_NUMBER as u32,
        );

        self.check(
            hwnd,
            0,
            "Follow active monitor",
            self.settings.follow_monitor,
            20,
            178,
            190,
        );
        self.check(
            hwnd,
            1,
            "Hide in fullscreen",
            self.settings.hide_fullscreen,
            211,
            178,
            190,
        );
        self.check(
            hwnd,
            2,
            "Expand on events",
            self.settings.expand_on_event,
            409,
            178,
            190,
        );
        self.label(hwnd, "Enabled features", 20, 216, 190);
        let features = [
            ("Notifications", self.settings.notifications),
            ("Music && album art", self.settings.media),
            ("Sound controls", self.settings.audio),
            ("Battery status", self.settings.battery),
            ("Call controls", self.settings.calls),
            ("Bluetooth battery", self.settings.bluetooth),
            ("Download activity", self.settings.downloads),
            ("Timer && stopwatch", self.settings.timer),
            ("Gaming overlay", self.settings.gaming_overlay),
            ("Live gradients", self.settings.live_gradient),
            ("Synced lyrics (online)", self.settings.lyrics_enabled),
            ("Start with Windows", self.settings.startup_enabled),
        ];
        for (index, (label, enabled)) in features.into_iter().enumerate() {
            self.check(
                hwnd,
                3 + index as i32,
                label,
                enabled,
                20 + (index % 3) as i32 * 195,
                241 + (index / 3) as i32 * 26,
                190,
            );
        }
        self.label(hwnd, "UI && text scale (%)", 20, 350, 175);
        self.edit(
            hwnd,
            &self.settings.ui_scale.to_string(),
            UI_SCALE,
            20,
            374,
            175,
            26,
            ES_NUMBER as u32,
        );
        self.label(hwnd, "Lyrics shape", 211, 350, 182);
        let shape = self.control(
            hwnd,
            "COMBOBOX",
            "",
            LYRIC_LAYOUT,
            211,
            374,
            182,
            105,
            CBS_DROPDOWNLIST as u32 | WS_TABSTOP | WS_VSCROLL,
            0,
        );
        for label in ["Inline lyrics bar", "Side panel", "Stacked rectangle"] {
            SendMessageW(shape, CB_ADDSTRING, 0, wide(label).as_ptr() as isize);
        }
        SendMessageW(
            shape,
            CB_SETCURSEL,
            match self.settings.lyrics_layout.as_str() {
                "Panel" => 1,
                "Rectangle" => 2,
                _ => 0,
            },
            0,
        );
        self.label(hwnd, "Timer (minutes)", 409, 350, 182);
        self.edit(
            hwnd,
            &self.settings.timer_minutes.to_string(),
            TIMER,
            409,
            374,
            182,
            26,
            ES_NUMBER as u32,
        );
        self.label(
            hwnd,
            "Block notification apps (comma separated)",
            20,
            411,
            373,
        );
        self.edit(
            hwnd,
            &self.settings.notification_blocklist,
            FILTER,
            20,
            435,
            373,
            26,
            0,
        );
        self.label(hwnd, "Idle opacity (%)", 409, 411, 182);
        self.edit(
            hwnd,
            &self.settings.idle_opacity.to_string(),
            IDLE_OPACITY,
            409,
            435,
            182,
            26,
            ES_NUMBER as u32,
        );
        self.label(
            hwnd,
            "Pinned apps (one per line, Name | path or URI)",
            20,
            474,
            490,
        );
        self.control(
            hwnd,
            "BUTTON",
            "Browse…",
            BROWSE,
            500,
            471,
            91,
            28,
            WS_TABSTOP | BS_PUSHBUTTON as u32,
            0,
        );
        let pins = self
            .settings
            .pinned
            .iter()
            .map(|pin| format!("{} | {}", pin.name, pin.target))
            .collect::<Vec<_>>()
            .join("\r\n");
        self.control(
            hwnd,
            "EDIT",
            &pins,
            PINS,
            20,
            503,
            571,
            91,
            WS_TABSTOP
                | WS_VSCROLL
                | ES_MULTILINE as u32
                | ES_AUTOVSCROLL as u32
                | ES_WANTRETURN as u32,
            WS_EX_CLIENTEDGE,
        );
        self.control(
            hwnd,
            "BUTTON",
            "Cancel",
            CANCEL,
            399,
            610,
            90,
            32,
            WS_TABSTOP | BS_PUSHBUTTON as u32,
            0,
        );
        self.control(
            hwnd,
            "BUTTON",
            "Save settings",
            APPLY,
            497,
            610,
            94,
            32,
            WS_TABSTOP | BS_DEFPUSHBUTTON as u32,
            0,
        );
    }

    unsafe fn collect(&self, hwnd: HWND) -> Settings {
        let mut settings = self.settings.clone();
        let text = |id| read_text(GetDlgItem(hwnd, id));
        let checked =
            |index| SendMessageW(GetDlgItem(hwnd, CHECK_START + index), BM_GETCHECK, 0, 0) == 1;
        let index = SendMessageW(GetDlgItem(hwnd, THEME), CB_GETCURSEL, 0, 0);
        settings.theme = THEMES
            .get(index.max(0) as usize)
            .unwrap_or(&"OLED")
            .to_string();
        settings.custom_accent = text(ACCENT);
        settings.custom_background = text(BACKGROUND);
        settings.width = text(WIDTH).parse().unwrap_or(settings.width);
        settings.offset = text(OFFSET).parse().unwrap_or(settings.offset);
        settings.animation_ms = text(ANIMATION).parse().unwrap_or(settings.animation_ms);
        settings.follow_monitor = checked(0);
        settings.hide_fullscreen = checked(1);
        settings.expand_on_event = checked(2);
        settings.notifications = checked(3);
        settings.media = checked(4);
        settings.audio = checked(5);
        settings.battery = checked(6);
        settings.calls = checked(7);
        settings.bluetooth = checked(8);
        settings.downloads = checked(9);
        settings.timer = checked(10);
        settings.gaming_overlay = checked(11);
        settings.live_gradient = checked(12);
        settings.lyrics_enabled = checked(13);
        if settings.lyrics_enabled && !self.settings.lyrics_enabled {
            settings.lyrics_show = true;
        }
        settings.startup_enabled = checked(14);
        settings.idle_opacity = text(IDLE_OPACITY).parse().unwrap_or(settings.idle_opacity);
        settings.ui_scale = text(UI_SCALE).parse().unwrap_or(settings.ui_scale);
        settings.lyrics_layout =
            match SendMessageW(GetDlgItem(hwnd, LYRIC_LAYOUT), CB_GETCURSEL, 0, 0) {
                1 => "Panel",
                2 => "Rectangle",
                _ => "Bar",
            }
            .into();
        settings.notification_blocklist = text(FILTER);
        settings.timer_minutes = text(TIMER).parse().unwrap_or(settings.timer_minutes);
        settings.pinned = text(PINS)
            .lines()
            .filter_map(|line| {
                let (name, target) = line.split_once('|')?;
                Some(Shortcut {
                    name: name.trim().to_owned(),
                    target: target.trim().to_owned(),
                })
            })
            .collect();
        settings.sanitize();
        settings
    }

    unsafe fn browse(&self, hwnd: HWND) {
        if let Some(pin) = choose_shortcut(hwnd) {
            let edit = GetDlgItem(hwnd, PINS);
            let current = read_text(edit);
            let line = format!(
                "{}{}{} | {}",
                current,
                if current.is_empty() { "" } else { "\r\n" },
                pin.name,
                pin.target
            );
            SetWindowTextW(edit, wide(&line).as_ptr());
        }
    }
}

pub fn choose_shortcut(hwnd: HWND) -> Option<Shortcut> {
    unsafe {
        let mut path = [0u16; 2048];
        let filters = wide("Apps and shortcuts\0*.exe;*.lnk;*.url\0All files\0*.*\0");
        let title = wide("Add a shortcut to Island");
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

unsafe fn read_text(hwnd: HWND) -> String {
    let count = GetWindowTextLengthW(hwnd).max(0);
    let mut buffer = vec![0u16; count as usize + 1];
    let count = GetWindowTextW(hwnd, buffer.as_mut_ptr(), buffer.len() as i32).max(0) as usize;
    String::from_utf16_lossy(&buffer[..count])
}
