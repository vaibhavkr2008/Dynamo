use std::os::windows::ffi::OsStrExt;
use windows_sys::Win32::{
    Foundation::ERROR_FILE_NOT_FOUND,
    System::Registry::{RegDeleteKeyValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ},
};

pub fn set_enabled(enabled: bool) -> Result<(), String> {
    let key = crate::settings_window::wide("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
    let name = crate::settings_window::wide("Dynamo");
    let status = unsafe {
        if enabled {
            let exe = std::env::current_exe().map_err(|error| error.to_string())?;
            let value: Vec<u16> = std::iter::once(b'"' as u16)
                .chain(exe.as_os_str().encode_wide())
                .chain([b'"' as u16, 0])
                .collect();
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                name.as_ptr(),
                REG_SZ,
                value.as_ptr().cast(),
                (value.len() * 2) as u32,
            )
        } else {
            RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr())
        }
    };
    if status == 0 || (!enabled && status == ERROR_FILE_NOT_FOUND) {
        Ok(())
    } else {
        Err(std::io::Error::from_raw_os_error(status as i32).to_string())
    }
}
