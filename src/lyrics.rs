use crate::system::Media;
use serde::Deserialize;
use std::{collections::VecDeque, ffi::c_void, ptr, sync::mpsc, thread};
use windows_sys::Win32::Networking::WinHttp::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Track {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration: u64,
}

impl Track {
    pub fn from_media(media: &Media) -> Option<Self> {
        if media.title.trim().is_empty() || media.artist.trim().is_empty() {
            return None;
        }
        Some(Self {
            title: media.title.clone(),
            artist: media.artist.clone(),
            album: media.album.clone(),
            duration: media.duration_ms.div_ceil(1000),
        })
    }
}

#[derive(Clone, Debug)]
pub struct Line {
    pub at_ms: u64,
    pub text: String,
}

#[derive(Clone, Debug, Default)]
pub enum Lyrics {
    #[default]
    Idle,
    Loading,
    Synced(Vec<Line>),
    Plain(Vec<Line>),
    Instrumental,
    Unavailable,
    Offline,
}

impl Lyrics {
    pub fn lines(&self) -> &[Line] {
        match self {
            Self::Synced(lines) | Self::Plain(lines) => lines,
            _ => &[],
        }
    }

    pub fn active_line(&self, position: u64, offset: i32) -> usize {
        match self {
            Self::Synced(lines) => {
                let adjusted = position.saturating_add_signed(offset as i64);
                lines
                    .partition_point(|line| line.at_ms <= adjusted)
                    .saturating_sub(1)
            }
            _ => 0,
        }
    }

    pub fn status(&self) -> &'static str {
        match self {
            Self::Idle => "Play a song to view its lyrics",
            Self::Loading => "Finding lyrics…",
            Self::Synced(_) => "Synced lyrics",
            Self::Plain(_) => "Unsynced lyrics",
            Self::Instrumental => "Instrumental track",
            Self::Unavailable => "Lyrics unavailable for this track",
            Self::Offline => "Lyrics connection unavailable",
        }
    }
}

pub struct Service {
    sender: mpsc::Sender<Track>,
    pub receiver: mpsc::Receiver<(Track, Lyrics)>,
}

impl Service {
    pub fn start() -> Self {
        let (sender, requests) = mpsc::channel::<Track>();
        let (results, receiver) = mpsc::channel();
        thread::Builder::new()
            .name("island-lyrics".into())
            .spawn(move || {
                let mut cache = VecDeque::<(Track, Lyrics)>::new();
                while let Ok(mut track) = requests.recv() {
                    while let Ok(newest) = requests.try_recv() {
                        track = newest;
                    }
                    let lyrics = match cache.iter().find(|(key, _)| key == &track) {
                        Some((_, lyrics)) => lyrics.clone(),
                        None => {
                            let lyrics = lookup(&track);
                            if !matches!(lyrics, Lyrics::Offline) {
                                cache.push_front((track.clone(), lyrics.clone()));
                                cache.truncate(8);
                            }
                            lyrics
                        }
                    };
                    if results.send((track, lyrics)).is_err() {
                        break;
                    }
                }
            })
            .expect("start lyrics worker");
        Self { sender, receiver }
    }

    pub fn request(&self, track: Track) {
        let _ = self.sender.send(track);
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Record {
    #[serde(default)]
    track_name: String,
    #[serde(default)]
    artist_name: String,
    #[serde(default)]
    duration: f64,
    #[serde(default)]
    instrumental: bool,
    synced_lyrics: Option<String>,
    plain_lyrics: Option<String>,
}

fn lookup(track: &Track) -> Lyrics {
    let mut query = format!(
        "track_name={}&artist_name={}",
        encode(&track.title),
        encode(&track.artist)
    );
    if !track.album.is_empty() {
        query.push_str(&format!("&album_name={}", encode(&track.album)));
    }
    if (1..=3600).contains(&track.duration) {
        query.push_str(&format!("&duration={}", track.duration));
    }
    match get(&format!("/api/get?{query}")) {
        Ok((200, bytes)) => {
            if let Ok(record) = serde_json::from_slice::<Record>(&bytes) {
                return decode(record);
            }
        }
        Ok((404, _)) => {}
        _ => return Lyrics::Offline,
    }
    let search = format!(
        "/api/search?track_name={}&artist_name={}",
        encode(&track.title),
        encode(&track.artist)
    );
    match get(&search) {
        Ok((200, bytes)) => {
            let Ok(records) = serde_json::from_slice::<Vec<Record>>(&bytes) else {
                return Lyrics::Unavailable;
            };
            let title = normalized(&track.title);
            let artist = normalized(&track.artist);
            let best = records
                .into_iter()
                .filter(|record| {
                    normalized(&record.track_name) == title
                        && (normalized(&record.artist_name) == artist
                            || normalized(&record.artist_name).contains(&artist))
                        && (track.duration == 0
                            || (record.duration - track.duration as f64).abs() <= 12.0)
                })
                .min_by_key(|record| {
                    (
                        record.synced_lyrics.is_none(),
                        (record.duration - track.duration as f64).abs() as u64,
                    )
                });
            best.map(decode).unwrap_or(Lyrics::Unavailable)
        }
        Ok((404, _)) => Lyrics::Unavailable,
        _ => Lyrics::Offline,
    }
}

fn normalized(value: &str) -> String {
    value
        .chars()
        .filter(|ch| ch.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

fn decode(record: Record) -> Lyrics {
    if record.instrumental {
        return Lyrics::Instrumental;
    }
    if let Some(text) = record.synced_lyrics {
        let mut lines = parse_lrc(&text);
        if !lines.is_empty() {
            if lines[0].at_ms > 0 {
                lines.insert(
                    0,
                    Line {
                        at_ms: 0,
                        text: String::new(),
                    },
                );
            }
            return Lyrics::Synced(lines);
        }
    }
    if let Some(text) = record.plain_lyrics {
        let lines: Vec<_> = text
            .lines()
            .filter(|line| !line.trim().is_empty())
            .take(500)
            .map(|line| Line {
                at_ms: 0,
                text: line.trim().chars().take(200).collect(),
            })
            .collect();
        if !lines.is_empty() {
            return Lyrics::Plain(lines);
        }
    }
    Lyrics::Unavailable
}

pub fn parse_lrc(text: &str) -> Vec<Line> {
    let mut lines = Vec::new();
    let mut offset = 0i64;
    for raw in text.lines().take(1500) {
        let mut rest = raw.trim();
        if let Some(value) = rest
            .strip_prefix("[offset:")
            .and_then(|value| value.strip_suffix(']'))
        {
            offset = value.trim().parse().unwrap_or(0);
            continue;
        }
        let mut timestamps = Vec::new();
        while let Some(value) = rest.strip_prefix('[') {
            let Some((tag, tail)) = value.split_once(']') else {
                break;
            };
            let Some((minute, second)) = tag.split_once(':') else {
                break;
            };
            let (Ok(minute), Ok(second)) = (minute.parse::<u64>(), second.parse::<f64>()) else {
                break;
            };
            if minute > 300 || !(0.0..60.0).contains(&second) {
                break;
            }
            timestamps.push(minute * 60_000 + (second * 1000.0).round() as u64);
            rest = tail;
        }
        if rest.len() > 1500 {
            continue;
        }
        for at_ms in timestamps {
            lines.push(Line {
                at_ms,
                text: rest.trim().chars().take(240).collect(),
            });
        }
    }
    for line in &mut lines {
        line.at_ms = line.at_ms.saturating_add_signed(offset);
    }
    lines.sort_by_key(|line| line.at_ms);
    lines.truncate(1500);
    lines
}

fn encode(value: &str) -> String {
    let mut encoded = String::new();
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.~".contains(&byte) {
            encoded.push(byte as char);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

struct Handle(*mut c_void);
impl Drop for Handle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                WinHttpCloseHandle(self.0);
            }
        }
    }
}
fn handle(pointer: *mut c_void) -> Result<Handle, ()> {
    if pointer.is_null() {
        Err(())
    } else {
        Ok(Handle(pointer))
    }
}
fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(Some(0)).collect()
}

fn get(path: &str) -> Result<(u32, Vec<u8>), ()> {
    unsafe {
        let session = handle(WinHttpOpen(
            wide("Island/0.3.0 (desktop lyrics)").as_ptr(),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            ptr::null(),
            ptr::null(),
            0,
        ))?;
        WinHttpSetTimeouts(session.0, 4000, 4000, 6000, 6000);
        let connection = handle(WinHttpConnect(
            session.0,
            wide("lrclib.net").as_ptr(),
            443,
            0,
        ))?;
        let request = handle(WinHttpOpenRequest(
            connection.0,
            wide("GET").as_ptr(),
            wide(path).as_ptr(),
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
        {
            return Err(());
        }
        let mut result = Vec::new();
        let mut buffer = [0u8; 8192];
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
                break;
            }
            if result.len() + read as usize > 1_500_000 {
                return Err(());
            }
            result.extend_from_slice(&buffer[..read as usize]);
        }
        Ok((status, result))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lrc_timestamps_and_offsets() {
        let lines =
            parse_lrc("[offset:100]\n[00:02.50]First\n[00:05.1][00:08.12]Repeat\n[ar:Artist]");
        assert_eq!(
            lines.iter().map(|line| line.at_ms).collect::<Vec<_>>(),
            vec![2600, 5200, 8220]
        );
        assert_eq!(Lyrics::Synced(lines).active_line(6000, 0), 1);
    }
}
