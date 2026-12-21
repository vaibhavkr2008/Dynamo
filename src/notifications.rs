use std::{
    ffi::{c_char, c_int, c_void, CStr, CString},
    path::PathBuf,
    ptr, slice,
};
use windows::{
    core::HSTRING,
    UI::Notifications::{
        Management::{UserNotificationListener, UserNotificationListenerAccessStatus},
        NotificationKinds,
    },
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
    pub id: u64,
    pub app: String,
    pub app_id: String,
    pub title: String,
    pub body: String,
    pub avatar_path: String,
    pub icon_uri: String,
    pub arrival: u64,
}

pub fn read() -> (Vec<Notice>, &'static str) {
    if let Ok(listener) = UserNotificationListener::Current() {
        match listener.GetAccessStatus() {
            Ok(UserNotificationListenerAccessStatus::Denied) => {
                return (vec![], "Notification access denied")
            }
            Ok(UserNotificationListenerAccessStatus::Allowed) => {
                if let Ok(notices) = from_listener(&listener) {
                    return (notices, "Windows notifications");
                }
            }
            _ => {}
        }
    }
    match from_local_history() {
        Some(notices) => (notices, "Local Windows notification history"),
        None => (vec![], "Notification access unavailable"),
    }
}

fn from_listener(listener: &UserNotificationListener) -> windows::core::Result<Vec<Notice>> {
    let list = listener
        .GetNotificationsAsync(NotificationKinds::Toast)?
        .get()?;
    let mut result = Vec::new();
    for item in list {
        let Ok(app) = item.AppInfo() else { continue };
        let Ok(binding) = item
            .Notification()
            .and_then(|n| n.Visual())
            .and_then(|v| v.GetBinding(&HSTRING::from("ToastGeneric")))
        else {
            continue;
        };
        let Ok(elements) = binding.GetTextElements() else {
            continue;
        };
        let mut lines = elements
            .into_iter()
            .filter_map(|e| e.Text().ok())
            .map(|s| s.to_string())
            .filter(|s| !s.is_empty());
        let title = lines.next().unwrap_or_default();
        let body = lines.collect::<Vec<_>>().join(" · ");
        result.push(Notice {
            id: item.Id().unwrap_or_default() as u64,
            app: app
                .DisplayInfo()
                .and_then(|i| i.DisplayName())
                .map(|s| s.to_string())
                .unwrap_or_else(|_| "Windows".into()),
            app_id: app
                .AppUserModelId()
                .map(|s| s.to_string())
                .unwrap_or_default(),
            title,
            body,
            avatar_path: String::new(),
            icon_uri: String::new(),
            arrival: item
                .CreationTime()
                .map(|time| time.UniversalTime as u64)
                .unwrap_or(0),
        });
    }
    result.sort_by_key(|n| std::cmp::Reverse(n.id));
    result.truncate(40);
    Ok(result)
}

// winsqlite3 is part of Windows. The portable executable may lack package identity,
// so use the current user's notification history in read-only mode if needed.
#[link(name = "winsqlite3", kind = "raw-dylib")]
extern "system" {
    fn sqlite3_open_v2(
        filename: *const c_char,
        db: *mut *mut c_void,
        flags: c_int,
        vfs: *const c_char,
    ) -> c_int;
    fn sqlite3_close(db: *mut c_void) -> c_int;
    fn sqlite3_busy_timeout(db: *mut c_void, ms: c_int) -> c_int;
    fn sqlite3_prepare_v2(
        db: *mut c_void,
        sql: *const c_char,
        len: c_int,
        stmt: *mut *mut c_void,
        tail: *mut *const c_char,
    ) -> c_int;
    fn sqlite3_step(stmt: *mut c_void) -> c_int;
    fn sqlite3_finalize(stmt: *mut c_void) -> c_int;
    fn sqlite3_column_int64(stmt: *mut c_void, column: c_int) -> i64;
    fn sqlite3_column_text(stmt: *mut c_void, column: c_int) -> *const c_char;
    fn sqlite3_column_blob(stmt: *mut c_void, column: c_int) -> *const c_void;
    fn sqlite3_column_bytes(stmt: *mut c_void, column: c_int) -> c_int;
}

struct Database(*mut c_void);
impl Drop for Database {
    fn drop(&mut self) {
        unsafe {
            sqlite3_close(self.0);
        }
    }
}
struct Statement(*mut c_void);
impl Drop for Statement {
    fn drop(&mut self) {
        unsafe {
            sqlite3_finalize(self.0);
        }
    }
}

fn from_local_history() -> Option<Vec<Notice>> {
    let path = PathBuf::from(std::env::var_os("LOCALAPPDATA")?)
        .join("Microsoft/Windows/Notifications/wpndatabase.db");
    if !path.is_file() {
        return None;
    }
    let path = CString::new(path.to_string_lossy().as_bytes()).ok()?;
    let query = c"SELECT n.Id, h.PrimaryId, COALESCE(a.AssetValue,''), n.Payload, n.ArrivalTime, COALESCE(i.AssetValue,'') FROM Notification n JOIN NotificationHandler h ON h.RecordId=n.HandlerId LEFT JOIN HandlerAssets a ON a.HandlerId=h.RecordId AND a.AssetKey='DisplayName' LEFT JOIN HandlerAssets i ON i.HandlerId=h.RecordId AND i.AssetKey='IconUri' WHERE n.Type='toast' AND n.PayloadType='Xml' ORDER BY n.ArrivalTime DESC LIMIT 40";
    unsafe {
        let mut db = ptr::null_mut();
        let status = sqlite3_open_v2(path.as_ptr(), &mut db, 1, ptr::null());
        if db.is_null() {
            return None;
        }
        let db = Database(db);
        if status != 0 {
            return None;
        }
        sqlite3_busy_timeout(db.0, 100);
        let mut statement = ptr::null_mut();
        if sqlite3_prepare_v2(db.0, query.as_ptr(), -1, &mut statement, ptr::null_mut()) != 0 {
            return None;
        }
        let statement = Statement(statement);
        let mut result = Vec::new();
        loop {
            match sqlite3_step(statement.0) {
                101 => break,
                100 => {}
                _ => return None,
            }
            let id = sqlite3_column_int64(statement.0, 0) as u64;
            let app_id = column_string(statement.0, 1);
            let name = column_string(statement.0, 2);
            let blob = sqlite3_column_blob(statement.0, 3);
            let size = sqlite3_column_bytes(statement.0, 3);
            if blob.is_null() || !(1..=262_144).contains(&size) {
                continue;
            }
            let bytes = slice::from_raw_parts(blob.cast::<u8>(), size as usize);
            let payload = decode_payload(bytes);
            let Ok(xml) = roxmltree::Document::parse(&payload) else {
                continue;
            };
            let mut texts = xml
                .descendants()
                .filter(|n| n.has_tag_name("text"))
                .filter_map(|n| n.text())
                .map(str::trim)
                .filter(|s| !s.is_empty());
            let Some(title) = texts.next() else { continue };
            let body = texts.collect::<Vec<_>>().join(" · ");
            let app =
                if name.is_empty() || name.starts_with('@') || name.starts_with("ms-resource:") {
                    friendly_app(&app_id)
                } else {
                    name
                };
            let avatar_path = xml
                .descendants()
                .find(|node| {
                    node.has_tag_name("image")
                        && (node.attribute("placement") == Some("appLogoOverride")
                            || node.attribute("hint-crop") == Some("circle"))
                })
                .and_then(|node| node.attribute("src"))
                .unwrap_or("")
                .to_owned();
            let arrival = sqlite3_column_int64(statement.0, 4) as u64;
            result.push(Notice {
                id,
                app,
                app_id,
                title: title.chars().take(160).collect(),
                body: body.chars().take(350).collect(),
                avatar_path,
                icon_uri: column_string(statement.0, 5),
                arrival,
            });
        }
        Some(result)
    }
}

unsafe fn column_string(stmt: *mut c_void, column: c_int) -> String {
    let value = sqlite3_column_text(stmt, column);
    if value.is_null() {
        String::new()
    } else {
        CStr::from_ptr(value).to_string_lossy().into_owned()
    }
}

fn decode_payload(bytes: &[u8]) -> String {
    if bytes.starts_with(&[0xff, 0xfe]) || bytes.get(1) == Some(&0) {
        let start = if bytes.starts_with(&[0xff, 0xfe]) {
            2
        } else {
            0
        };
        String::from_utf16_lossy(
            &bytes[start..]
                .chunks_exact(2)
                .map(|b| u16::from_le_bytes([b[0], b[1]]))
                .collect::<Vec<_>>(),
        )
        .trim_matches('\0')
        .to_owned()
    } else {
        String::from_utf8_lossy(bytes)
            .trim_matches(['\0', '\u{feff}'])
            .to_owned()
    }
}

pub fn friendly_app(id: &str) -> String {
    let lower = id.to_lowercase();
    for (key, name) in [
        ("whatsapp", "WhatsApp"),
        ("discord", "Discord"),
        ("teams", "Teams"),
        ("telegram", "Telegram"),
        ("spotify", "Spotify"),
        ("operagx", "Opera GX"),
        ("opera", "Opera"),
        ("chrome", "Chrome"),
        ("edge", "Edge"),
        ("firefox", "Firefox"),
        ("outlook", "Outlook"),
        ("slack", "Slack"),
    ] {
        if lower.contains(key) {
            return name.into();
        }
    }
    id.split(['!', '\\', '/'])
        .next_back()
        .unwrap_or(id)
        .trim_end_matches(".exe")
        .chars()
        .take(40)
        .collect()
}

impl Notice {
    pub fn is_recent(&self) -> bool {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let arrival = self.arrival / 10_000_000;
        let current = now + 11_644_473_600;
        arrival == 0 || (arrival <= current + 10 && current.saturating_sub(arrival) <= 45)
    }
}
