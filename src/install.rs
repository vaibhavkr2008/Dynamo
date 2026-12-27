use crate::{settings_window::wide, startup};
use std::{
    env, fs,
    os::windows::{ffi::OsStrExt, process::CommandExt},
    path::{Path, PathBuf},
    process::Command,
    ptr, thread,
    time::Duration,
};
use windows::{
    core::{Interface, PCWSTR},
    Win32::{
        Foundation::BOOL,
        System::Com::{
            CoCreateInstance, CoInitializeEx, CoUninitialize, IPersistFile, CLSCTX_INPROC_SERVER,
            COINIT_APARTMENTTHREADED,
        },
        UI::Shell::{IShellLinkW, ShellLink},
    },
};
use windows_sys::Win32::{
    Foundation::CloseHandle,
    System::{
        Registry::{
            RegDeleteKeyValueW, RegDeleteKeyW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_DWORD,
            REG_SZ,
        },
        Threading::{GetCurrentProcessId, OpenProcess, WaitForSingleObject},
    },
    UI::WindowsAndMessaging::{
        FindWindowW, GetWindowThreadProcessId, MessageBoxW, PostMessageW, IDYES,
        MB_ICONERROR, MB_ICONQUESTION, MB_SETFOREGROUND, MB_YESNO, WM_CLOSE,
    },
};

const UNINSTALL_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Dynamo";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const SYNCHRONIZE: u32 = 0x0010_0000;

pub fn install_dir() -> PathBuf {
    PathBuf::from(env::var_os("LOCALAPPDATA").unwrap_or_default()).join("Programs\\Dynamo")
}

pub fn installed_exe() -> PathBuf {
    install_dir().join("Dynamo.exe")
}

pub fn is_installed() -> bool {
    let lower = |path: PathBuf| path.to_string_lossy().to_lowercase();
    env::current_exe().is_ok_and(|exe| lower(exe) == lower(installed_exe()))
}

/// Runs before the single-instance mutex. `true` means `main` must return.
/// Only the setup download installs; `Dynamo.exe` just runs as the portable version.
pub fn on_launch() -> bool {
    if env::args().any(|arg| arg == "--uninstall") {
        uninstall();
        return true;
    }
    if !env::current_exe().is_ok_and(|exe| is_setup(&exe)) {
        return false;
    }
    let answer = message(
        "Install Dynamo on this PC?\n\nIt will start with Windows and keep itself up to date.",
        MB_YESNO | MB_ICONQUESTION,
    );
    if answer == IDYES {
        if let Err(error) = install() {
            show_error(&error);
        }
    }
    true
}

/// Browsers rename repeat downloads ("dynamo_setup (1).exe"), so only the start is matched.
fn is_setup(exe: &Path) -> bool {
    exe.file_name()
        .is_some_and(|name| name.to_string_lossy().to_lowercase().starts_with("dynamo_setup"))
}

/// When called from the running portable app, this also closes that app's window.
pub fn install() -> Result<(), String> {
    let own_window = close_running()?;
    let target = installed_exe();
    if !is_installed() {
        fs::create_dir_all(install_dir()).map_err(|error| error.to_string())?;
        copy_retry(
            &env::current_exe().map_err(|error| error.to_string())?,
            &target,
        )?;
    }
    create_shortcut(&target).map_err(|error| format!("Start Menu shortcut: {error}"))?;
    register(&target)?;
    startup::set_path(&target)?;
    match own_window {
        // This process still holds the single-instance mutex, so start the copy after it exits.
        Some(window) => {
            run_later(&format!("start \"\" \"{}\"", target.display()), 3)?;
            unsafe { PostMessageW(window as _, WM_CLOSE, 0, 0) };
        }
        None => {
            Command::new(&target)
                .spawn()
                .map_err(|error| error.to_string())?;
        }
    }
    Ok(())
}

/// Called at startup of the installed copy.
pub fn refresh() {
    let exe = installed_exe();
    let _ = startup::set_path(&exe);
    let _ = register(&exe);
    for name in ["Dynamo.exe.old", "Dynamo.exe.new"] {
        let _ = fs::remove_file(install_dir().join(name));
    }
}

fn uninstall() {
    if message(
        "Uninstall Dynamo? Your settings are kept.",
        MB_YESNO | MB_ICONQUESTION,
    ) != IDYES
    {
        return;
    }
    if let Err(error) = remove() {
        show_error(&error);
    }
}

fn remove() -> Result<(), String> {
    close_running()?;
    // Entries that are already gone are not errors.
    unsafe {
        let run = wide("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
        RegDeleteKeyValueW(HKEY_CURRENT_USER, run.as_ptr(), wide("Dynamo").as_ptr());
        RegDeleteKeyW(HKEY_CURRENT_USER, wide(UNINSTALL_KEY).as_ptr());
    }
    let _ = fs::remove_file(shortcut_path());
    let exe = installed_exe();
    let exe = exe.display();
    // The exe is locked until this process exits. Only named files and an empty folder are removed.
    run_later(
        &format!(
            "del /f /q \"{exe}\" \"{exe}.old\" \"{exe}.new\" & rmdir \"{}\"",
            install_dir().display()
        ),
        4,
    )
}

fn run_later(command: &str, pings: u32) -> Result<(), String> {
    Command::new("cmd")
        .raw_arg(format!("/d /c ping -n {pings} 127.0.0.1 >nul & {command}"))
        .creation_flags(CREATE_NO_WINDOW)
        .current_dir(env::temp_dir())
        .spawn()
        .map(drop)
        .map_err(|error| error.to_string())
}

/// Closes another running instance and waits for it to exit. Returns this process's own window,
/// which cannot be waited on from here.
fn close_running() -> Result<Option<isize>, String> {
    unsafe {
        let window = FindWindowW(wide("IslandNativeOverlay").as_ptr(), ptr::null());
        if window.is_null() {
            return Ok(None);
        }
        let mut id = 0;
        GetWindowThreadProcessId(window, &mut id);
        if id == GetCurrentProcessId() {
            return Ok(Some(window as isize));
        }
        let process = OpenProcess(SYNCHRONIZE, 0, id);
        PostMessageW(window, WM_CLOSE, 0, 0);
        if process.is_null() {
            thread::sleep(Duration::from_secs(2));
            return Ok(None);
        }
        let status = WaitForSingleObject(process, 5000);
        CloseHandle(process);
        if status == 0 {
            Ok(None)
        } else {
            Err("Dynamo is still running. Close it and try again.".into())
        }
    }
}

fn copy_retry(from: &Path, to: &Path) -> Result<(), String> {
    let mut attempts = 0;
    loop {
        match fs::copy(from, to) {
            Ok(_) => return Ok(()),
            Err(error) if attempts == 25 => return Err(format!("Could not copy Dynamo: {error}")),
            Err(_) => thread::sleep(Duration::from_millis(200)),
        }
        attempts += 1;
    }
}

fn shortcut_path() -> PathBuf {
    PathBuf::from(env::var_os("APPDATA").unwrap_or_default())
        .join("Microsoft\\Windows\\Start Menu\\Programs\\Dynamo.lnk")
}

fn create_shortcut(target: &Path) -> windows::core::Result<()> {
    let wide_path = |path: &Path| {
        path.as_os_str()
            .encode_wide()
            .chain([0])
            .collect::<Vec<u16>>()
    };
    let target = wide_path(target);
    let link_path = wide_path(&shortcut_path());
    unsafe {
        // Fails if the thread already uses another COM mode; COM is usable then anyway.
        let initialized = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        let result = (|| {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            link.SetPath(PCWSTR(target.as_ptr()))?;
            link.cast::<IPersistFile>()?
                .Save(PCWSTR(link_path.as_ptr()), BOOL(1))
        })();
        if initialized {
            CoUninitialize();
        }
        result
    }
}

fn register(exe: &Path) -> Result<(), String> {
    let path = exe.display().to_string();
    for (name, value) in [
        ("DisplayName", "Dynamo".to_string()),
        ("DisplayVersion", env!("CARGO_PKG_VERSION").to_string()),
        ("Publisher", "Dynamo".to_string()),
        ("InstallLocation", install_dir().display().to_string()),
        ("DisplayIcon", path.clone()),
        ("UninstallString", format!("\"{path}\" --uninstall")),
    ] {
        let data = wide(&value);
        set_value(name, REG_SZ, data.as_ptr().cast(), data.len() * 2)?;
    }
    let one = 1u32;
    for name in ["NoModify", "NoRepair"] {
        set_value(name, REG_DWORD, (&one as *const u32).cast(), 4)?;
    }
    Ok(())
}

fn set_value(
    name: &str,
    kind: u32,
    data: *const core::ffi::c_void,
    size: usize,
) -> Result<(), String> {
    let status = unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            wide(UNINSTALL_KEY).as_ptr(),
            wide(name).as_ptr(),
            kind,
            data,
            size as u32,
        )
    };
    if status == 0 {
        Ok(())
    } else {
        Err(std::io::Error::from_raw_os_error(status as i32).to_string())
    }
}

fn message(text: &str, style: u32) -> i32 {
    unsafe {
        MessageBoxW(
            ptr::null_mut(),
            wide(text).as_ptr(),
            wide("Dynamo").as_ptr(),
            style | MB_SETFOREGROUND,
        )
    }
}

fn show_error(text: &str) {
    message(text, MB_ICONERROR);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_setup_download_installs() {
        assert!(is_setup(Path::new("C:\\Downloads\\dynamo_setup.exe")));
        assert!(is_setup(Path::new("C:\\Downloads\\Dynamo_Setup (1).exe")));
        assert!(!is_setup(Path::new("C:\\Downloads\\Dynamo.exe")));
    }
}
