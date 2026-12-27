//! Auto-update of the installed app: it follows the `Dynamo.exe` pushed to the main branch.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, SystemTime};
use std::{fs, ptr, thread};
use windows_sys::Win32::Networking::WinHttp::*;
use windows_sys::Win32::Security::Cryptography::{BCryptHash, BCRYPT_SHA1_ALG_HANDLE};

const METADATA: &str = "https://api.github.com/repos/vaibhavkr2008/Dynamo/contents/";
const DOWNLOADS: &str = "https://raw.githubusercontent.com/vaibhavkr2008/Dynamo/";
const ASSET: &str = "Dynamo.exe";
const MAX_BYTES: usize = 40 * 1024 * 1024;
const FIRST: Duration = Duration::from_secs(20);
const EVERY: Duration = Duration::from_secs(60);
/// The list of branches git itself reads. Unlike the API it has no hourly request limit.
const REFS: &str = "https://github.com/vaibhavkr2008/Dynamo.git/info/refs?service=git-upload-pack";

/// What GitHub says about a file on the main branch.
#[derive(serde::Deserialize)]
struct File {
    /// Git blob hash of the contents.
    sha: String,
    size: u64,
    download_url: String,
}

/// Checks in the background and sends the path of each newly staged update.
pub fn start() -> Receiver<PathBuf> {
    let (sender, receiver) = channel();
    thread::spawn(move || {
        let running = std::env::current_exe().and_then(fs::read).ok();
        let mut current = running.and_then(|bytes| blob_hash(&bytes)).unwrap_or_default();
        let mut seen = String::new();
        thread::sleep(FIRST);
        loop {
            // A failed check (offline, for example) is simply tried again next time.
            if let Ok(Some(path)) = check(&mut seen, &mut current) {
                if sender.send(path).is_err() {
                    return;
                }
            }
            thread::sleep(EVERY);
        }
    });
    receiver
}

/// Downloads and stages the pushed build if it differs from `current`.
fn check(seen: &mut String, current: &mut String) -> Result<Option<PathBuf>, ()> {
    let commit = head()?;
    if commit == *seen {
        return Ok(None);
    }
    let file = metadata(ASSET, &commit)?;
    // Without a hash of the running copy there is nothing to compare against.
    if current.is_empty() || file.sha == *current {
        *seen = commit;
        return Ok(None);
    }
    let bytes = download(&file)?;
    let path = crate::install::install_dir().join("Dynamo.exe.new");
    fs::write(&path, bytes).map_err(drop)?;
    *current = file.sha;
    *seen = commit;
    Ok(Some(path))
}

/// The newest commit on the main branch.
fn head() -> Result<String, ()> {
    main_commit(&get(REFS, 1024 * 1024)?).ok_or(())
}

fn main_commit(refs: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(refs);
    let end = text.find(" refs/heads/main\n")?;
    let commit = text.get(end.checked_sub(40)?..end)?;
    let hex = commit.bytes().all(|byte| byte.is_ascii_hexdigit());
    hex.then(|| commit.to_string())
}

fn metadata(name: &str, commit: &str) -> Result<File, ()> {
    let url = format!("{METADATA}{name}?ref={commit}");
    serde_json::from_slice(&get(&url, 4 * 1024 * 1024)?).map_err(drop)
}

fn trusted(url: &str) -> bool {
    url.starts_with(DOWNLOADS) && !url.contains("..")
}

fn download(file: &File) -> Result<Vec<u8>, ()> {
    if !trusted(&file.download_url) || file.size > MAX_BYTES as u64 {
        return Err(());
    }
    let bytes = get(&file.download_url, MAX_BYTES)?;
    let valid = bytes.len() as u64 == file.size
        && bytes.starts_with(b"MZ")
        && blob_hash(&bytes).is_some_and(|hash| hash == file.sha);
    valid.then_some(bytes).ok_or(())
}

/// The hash git gives a file: SHA-1 of a short header followed by the contents.
fn blob_hash(data: &[u8]) -> Option<String> {
    let mut blob = format!("blob {}\0", data.len()).into_bytes();
    blob.extend_from_slice(data);
    let mut hash = [0u8; 20];
    let status = unsafe {
        BCryptHash(
            BCRYPT_SHA1_ALG_HANDLE,
            ptr::null(),
            0,
            blob.as_ptr(),
            u32::try_from(blob.len()).ok()?,
            hash.as_mut_ptr(),
            hash.len() as u32,
        )
    };
    (status >= 0).then(|| hash.iter().map(|byte| format!("{byte:02x}")).collect())
}

struct Handle(*mut core::ffi::c_void);

impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            WinHttpCloseHandle(self.0);
        }
    }
}

fn handle(raw: *mut core::ffi::c_void) -> Result<Handle, ()> {
    (!raw.is_null()).then(|| Handle(raw)).ok_or(())
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

/// HTTPS GET that succeeds only on status 200 with at most `limit` bytes.
fn get(url: &str, limit: usize) -> Result<Vec<u8>, ()> {
    let (host, path) = url
        .strip_prefix("https://")
        .and_then(|rest| rest.split_once('/'))
        .ok_or(())?;
    unsafe {
        let session = handle(WinHttpOpen(
            wide("Dynamo-updater").as_ptr(),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            ptr::null(),
            ptr::null(),
            0,
        ))?;
        WinHttpSetTimeouts(session.0, 10_000, 10_000, 15_000, 30_000);
        let connection = handle(WinHttpConnect(session.0, wide(host).as_ptr(), 443, 0))?;
        let request = handle(WinHttpOpenRequest(
            connection.0,
            wide("GET").as_ptr(),
            wide(&format!("/{path}")).as_ptr(),
            ptr::null(),
            ptr::null(),
            ptr::null(),
            WINHTTP_FLAG_SECURE,
        ))?;
        if WinHttpSendRequest(request.0, ptr::null(), 0, ptr::null(), 0, 0, 0) == 0
            || WinHttpReceiveResponse(request.0, ptr::null_mut()) == 0
        {
            return Err(());
        }
        let mut status = 0u32;
        let mut size = 4u32;
        if WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            ptr::null(),
            (&mut status as *mut u32).cast(),
            &mut size,
            ptr::null_mut(),
        ) == 0
            || status != 200
        {
            return Err(());
        }
        // Bounds a server that trickles data below the receive timeout.
        let started = SystemTime::now();
        let mut result = Vec::new();
        let mut buffer = [0u8; 32 * 1024];
        loop {
            let mut read = 0u32;
            if WinHttpReadData(
                request.0,
                buffer.as_mut_ptr().cast(),
                buffer.len() as u32,
                &mut read,
            ) == 0
            {
                return Err(());
            }
            if read == 0 {
                return Ok(result);
            }
            if result.len() + read as usize > limit
                || started
                    .elapsed()
                    .is_ok_and(|t| t > Duration::from_secs(15 * 60))
            {
                return Err(());
            }
            result.extend_from_slice(&buffer[..read as usize]);
        }
    }
}

/// Swaps the staged file in as the installed executable.
pub fn apply(staged: &Path) -> Result<(), String> {
    swap(&crate::install::installed_exe(), staged)
}

fn swap(target: &Path, staged: &Path) -> Result<(), String> {
    if !staged.is_file() {
        return Err("staged update is missing".into());
    }
    let old = target.with_extension("exe.old");
    if old.exists() {
        fs::remove_file(&old).map_err(|e| format!("cannot remove old version: {e}"))?;
    }
    fs::rename(target, &old).map_err(|e| format!("cannot move current version: {e}"))?;
    fs::rename(staged, target).map_err(|e| match fs::rename(&old, target) {
        Ok(()) => format!("cannot install update: {e}"),
        Err(restore) => format!("cannot install update: {e}; restore failed: {restore}"),
    })
}

/// Starts the installed executable; release the single-instance mutex first.
pub fn relaunch() -> Result<(), String> {
    std::process::Command::new(crate::install::installed_exe())
        .spawn()
        .map(drop)
        .map_err(|e| format!("cannot relaunch: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashes_like_git() {
        // `echo abc | git hash-object --stdin`
        assert_eq!(
            blob_hash(b"abc\n").as_deref(),
            Some("8baef1b4abc478178b004d62031cf7fe6db6f903")
        );
    }

    #[test]
    fn finds_the_main_commit() {
        let sha = "a".repeat(40);
        let refs = format!("0000003d{sha} refs/heads/main\n0000");
        assert_eq!(main_commit(refs.as_bytes()), Some(sha));
        assert_eq!(main_commit(b"0000"), None);
    }

    #[test]
    fn rejects_foreign_urls() {
        assert!(trusted(&format!("{DOWNLOADS}main/Dynamo.exe")));
        for bad in [
            "http://raw.githubusercontent.com/vaibhavkr2008/Dynamo/main/Dynamo.exe",
            "https://raw.githubusercontent.com.evil.test/vaibhavkr2008/Dynamo/main/Dynamo.exe",
            "https://raw.githubusercontent.com/someone/Dynamo/main/Dynamo.exe",
            "https://raw.githubusercontent.com/vaibhavkr2008/Dynamo/../x/Dynamo.exe",
        ] {
            assert!(!trusted(bad), "{bad}");
        }
    }

    #[test]
    fn swap_replaces_and_restores() {
        let dir = std::env::temp_dir().join(format!("dynamo-update-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let target = dir.join("Dynamo.exe");
        let staged = dir.join("Dynamo.exe.new");
        let old = dir.join("Dynamo.exe.old");
        fs::write(&target, "one").unwrap();
        fs::write(&staged, "two").unwrap();
        fs::write(&old, "zero").unwrap();
        swap(&target, &staged).unwrap();
        assert_eq!(fs::read_to_string(&target).unwrap(), "two");
        assert_eq!(fs::read_to_string(&old).unwrap(), "one");
        assert!(swap(&target, &staged).is_err());
        assert_eq!(fs::read_to_string(&target).unwrap(), "two");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    #[ignore = "uses the network"]
    fn real_download_from_main_matches_hash() {
        // Island.exe is what main holds until the renamed build is pushed.
        let file = ["Dynamo.exe", "Island.exe"]
            .into_iter()
            .find_map(|name| metadata(name, &head().expect("main commit")).ok())
            .expect("file metadata");
        download(&file).expect("verified download");
    }
}
