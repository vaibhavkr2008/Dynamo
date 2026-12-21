use std::mem;
use windows::{
    core::VARIANT,
    Win32::{
        Foundation::HWND as UiaHwnd,
        System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER},
        UI::Accessibility::*,
    },
};
use windows_sys::Win32::{Foundation::*, System::Threading::*, UI::WindowsAndMessaging::*};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CallAction {
    Answer,
    Decline,
    Mute,
    End,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CallState {
    pub hwnd: usize,
    pub app: String,
    pub caller: String,
    pub incoming: bool,
    pub muted: bool,
    pub actions: Vec<CallAction>,
    pub bounds: [i32; 4],
    pub app_id: String,
    pub avatar_path: String,
}

struct Candidate {
    hwnd: usize,
    app: String,
    title: String,
}

pub struct CallScanner {
    automation: Option<IUIAutomation>,
}

impl CallScanner {
    pub fn new() -> Self {
        Self { automation: None }
    }

    pub fn scan(&mut self) -> Vec<CallState> {
        let windows = candidates();
        if windows.is_empty() {
            self.automation = None;
            return vec![];
        }
        let Some(automation) = self.automation() else {
            return vec![];
        };
        let mut calls = Vec::new();
        for candidate in windows {
            if let Some((mut state, _)) = inspect(automation, &candidate) {
                // A call may be surfaced by both the floating dialog and main app.
                if let Some(existing) = calls
                    .iter_mut()
                    .find(|c: &&mut CallState| c.app == state.app)
                {
                    let smaller_bounds = if window_area(state.bounds) < window_area(existing.bounds)
                    {
                        state.bounds
                    } else {
                        existing.bounds
                    };
                    if state.actions.len() > existing.actions.len() {
                        state.bounds = smaller_bounds;
                        *existing = state;
                    } else {
                        existing.bounds = smaller_bounds;
                    }
                } else {
                    calls.push(state);
                }
            }
        }
        calls.sort_by_key(|call| !call.incoming);
        calls
    }

    pub fn invoke(&mut self, hwnd: usize, action: CallAction) -> bool {
        let Some(candidate) = candidates().into_iter().find(|c| c.hwnd == hwnd) else {
            return false;
        };
        let Some(automation) = self.automation() else {
            return false;
        };
        let Some((_, controls)) = inspect(automation, &candidate) else {
            return false;
        };
        let Some((_, _, element)) = controls.into_iter().find(|(kind, _, _)| *kind == action)
        else {
            return false;
        };
        unsafe {
            if let Ok(pattern) =
                element.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)
            {
                return pattern.Invoke().is_ok();
            }
            if let Ok(pattern) =
                element.GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId)
            {
                return pattern.Toggle().is_ok();
            }
            if let Ok(pattern) = element
                .GetCurrentPatternAs::<IUIAutomationLegacyIAccessiblePattern>(
                    UIA_LegacyIAccessiblePatternId,
                )
            {
                return pattern.DoDefaultAction().is_ok();
            }
        }
        false
    }

    fn automation(&mut self) -> Option<&IUIAutomation> {
        if self.automation.is_none() {
            self.automation =
                unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok() };
        }
        self.automation.as_ref()
    }
}

fn window_area([left, top, right, bottom]: [i32; 4]) -> i64 {
    let area = i64::from((right - left).max(0)) * i64::from((bottom - top).max(0));
    if area == 0 {
        i64::MAX
    } else {
        area
    }
}

type Controls = Vec<(CallAction, bool, IUIAutomationElement)>;

fn inspect(automation: &IUIAutomation, candidate: &Candidate) -> Option<(CallState, Controls)> {
    unsafe {
        let root = automation
            .ElementFromHandle(UiaHwnd(candidate.hwnd as *mut _))
            .ok()?;
        let condition = automation
            .CreatePropertyCondition(
                UIA_ControlTypePropertyId,
                &VARIANT::from(UIA_ButtonControlTypeId.0),
            )
            .ok()?;
        let buttons = root.FindAll(TreeScope_Descendants, &condition).ok()?;
        let mut controls = Vec::new();
        for index in 0..buttons.Length().ok()?.min(250) {
            let Ok(element) = buttons.GetElement(index) else {
                continue;
            };
            if !element
                .CurrentIsEnabled()
                .is_ok_and(|value| value.as_bool())
                || element
                    .CurrentIsOffscreen()
                    .is_ok_and(|value| value.as_bool())
            {
                continue;
            }
            let name = element
                .CurrentName()
                .map(|s| s.to_string())
                .unwrap_or_default();
            let id = element
                .CurrentAutomationId()
                .map(|s| s.to_string())
                .unwrap_or_default();
            if let Some((action, muted)) = classify(&name).or_else(|| classify(&id)) {
                if !controls.iter().any(|(existing, _, _)| *existing == action) {
                    controls.push((action, muted, element));
                }
            }
        }
        let incoming = controls.iter().any(|(a, _, _)| *a == CallAction::Answer)
            && (controls.iter().any(|(a, _, _)| *a == CallAction::Decline)
                || candidate.title.to_ascii_lowercase().contains("call"));
        let active = controls.iter().any(|(a, _, _)| *a == CallAction::End);
        if !incoming && !active {
            return None;
        }
        let mut bounds: RECT = mem::zeroed();
        GetWindowRect(candidate.hwnd as HWND, &mut bounds);
        let title = candidate.title.trim();
        let caller = if title.is_empty()
            || title.eq_ignore_ascii_case(&candidate.app)
            || title.to_lowercase().contains("general |")
        {
            if incoming {
                "Incoming call".to_string()
            } else {
                "Call in progress".to_string()
            }
        } else {
            title.chars().take(70).collect()
        };
        let state = CallState {
            hwnd: candidate.hwnd,
            app: candidate.app.clone(),
            caller,
            incoming,
            muted: controls
                .iter()
                .any(|(a, m, _)| *a == CallAction::Mute && *m),
            actions: controls.iter().map(|(a, _, _)| *a).collect(),
            bounds: [bounds.left, bounds.top, bounds.right, bounds.bottom],
            app_id: String::new(),
            avatar_path: String::new(),
        };
        Some((state, controls))
    }
}

fn classify(value: &str) -> Option<(CallAction, bool)> {
    let value = value.to_ascii_lowercase().replace(['_', '-'], " ");
    let value = value.split(" (ctrl").next().unwrap_or(&value).trim();
    // Only call-specific labels are recognized, avoiding generic app and media buttons.
    if matches!(
        value,
        "answer"
            | "accept"
            | "answer call"
            | "accept call"
            | "accept audio call"
            | "accept voice call"
            | "accept video call"
            | "answer audio call"
            | "answer video call"
            | "acceptcall"
            | "answercall"
            | "accept call button"
            | "answer incoming call"
            | "accept incoming call"
    ) {
        Some((CallAction::Answer, false))
    } else if matches!(
        value,
        "decline"
            | "reject call"
            | "decline call"
            | "decline incoming call"
            | "decline video call"
            | "decline voice call"
            | "rejectcall"
            | "declinecall"
            | "decline call button"
    ) {
        Some((CallAction::Decline, false))
    } else if matches!(
        value,
        "hang up"
            | "hangup"
            | "hang up call"
            | "end call"
            | "leave call"
            | "disconnect"
            | "disconnect voice"
            | "leave meeting"
            | "end meeting"
            | "endcall"
            | "hang up button"
            | "call hangup"
            | "call hang up"
            | "call end"
            | "call end button"
    ) {
        Some((CallAction::End, false))
    } else if matches!(
        value,
        "mute"
            | "mute microphone"
            | "mute mic"
            | "microphone mute"
            | "mute audio"
            | "turn microphone off"
            | "toggle mute"
            | "mute mic button"
            | "mute microphone (ctrl+shift+m)"
    ) {
        Some((CallAction::Mute, false))
    } else if matches!(
        value,
        "unmute"
            | "unmute microphone"
            | "unmute mic"
            | "microphone unmute"
            | "unmute audio"
            | "turn microphone on"
            | "unmute microphone (ctrl+shift+m)"
    ) {
        Some((CallAction::Mute, true))
    } else {
        None
    }
}

fn candidates() -> Vec<Candidate> {
    let mut result = Vec::new();
    unsafe {
        EnumWindows(
            Some(enum_window),
            &mut result as *mut Vec<Candidate> as LPARAM,
        );
    }
    result
}

pub fn window_for_app(app: &str) -> usize {
    candidates()
        .into_iter()
        .find(|candidate| candidate.app == app)
        .map(|candidate| candidate.hwnd)
        .unwrap_or(0)
}

unsafe extern "system" fn enum_window(hwnd: HWND, data: LPARAM) -> BOOL {
    if IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0 {
        return 1;
    }
    let mut title = [0u16; 256];
    let length = GetWindowTextW(hwnd, title.as_mut_ptr(), title.len() as i32);
    let title = String::from_utf16_lossy(&title[..length.max(0) as usize]);
    let mut pid = 0;
    GetWindowThreadProcessId(hwnd, &mut pid);
    let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
    if process.is_null() {
        return 1;
    }
    let mut path = [0u16; 512];
    let mut length = path.len() as u32;
    let success = QueryFullProcessImageNameW(process, 0, path.as_mut_ptr(), &mut length);
    CloseHandle(process);
    if success == 0 {
        return 1;
    }
    let path = String::from_utf16_lossy(&path[..length as usize]).to_ascii_lowercase();
    let exe = path.rsplit('\\').next().unwrap_or("");
    let title_lower = title.to_ascii_lowercase();
    let identity = if exe == "applicationframehost.exe" {
        title_lower.as_str()
    } else {
        path.as_str()
    };
    let app = if identity.contains("whatsapp") {
        "WhatsApp"
    } else if identity.contains("discord") {
        "Discord"
    } else if identity.contains("ms-teams") || identity.contains("msteams") || exe == "teams.exe" {
        "Teams"
    } else if identity.contains("telegram") {
        "Telegram"
    } else {
        return 1;
    };
    let result = &mut *(data as *mut Vec<Candidate>);
    if result.len() < 16 {
        result.push(Candidate {
            hwnd: hwnd as usize,
            app: app.to_owned(),
            title,
        });
    }
    1
}

pub fn open_call(hwnd: usize) {
    unsafe {
        let hwnd = hwnd as HWND;
        if !hwnd.is_null() && IsWindow(hwnd) != 0 {
            ShowWindow(hwnd, SW_RESTORE);
            SetForegroundWindow(hwnd);
        }
    }
}
