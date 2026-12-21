use crate::{
    calls::{self, CallAction, CallScanner, CallState},
    config::Settings,
    notifications::{self, Notice},
};
use std::{
    fs, mem,
    path::PathBuf,
    ptr,
    sync::{
        mpsc::{self, Receiver, Sender},
        Arc,
    },
    thread,
    time::{Duration, Instant},
};
use windows::{
    Media::Control::*,
    Storage::Streams::DataReader,
    Win32::{
        Devices::FunctionDiscovery::PKEY_Device_FriendlyName,
        Media::Audio::{Endpoints::IAudioEndpointVolume, *},
        System::{
            Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_ALL, STGM_READ},
            WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED},
        },
    },
};
use windows_sys::Win32::{
    Devices::{DeviceAndDriverInstallation::*, Properties::*},
    System::Power::*,
    UI::Shell::{FOLDERID_Downloads, SHGetKnownFolderPath},
};

#[derive(Clone, Default, Debug, PartialEq, Eq)]
pub struct Media {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub app: String,
    pub playing: bool,
    pub artwork: Arc<Vec<u8>>,
    pub position_ms: u64,
    pub duration_ms: u64,
    pub updated_ms: u64,
}

impl Media {
    pub fn position(&self) -> u64 {
        let now = unix_ms();
        let extra = if self.playing && self.updated_ms > 0 {
            now.saturating_sub(self.updated_ms)
        } else {
            0
        };
        let position = self.position_ms.saturating_add(extra);
        if self.duration_ms > 0 {
            position.min(self.duration_ms)
        } else {
            self.position_ms
        }
    }
}

fn unix_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

#[derive(Clone, Default, Debug, PartialEq, Eq)]
pub struct AudioDevice {
    pub name: String,
    pub id: String,
}

#[derive(Clone, Default, Debug, PartialEq, Eq)]
pub struct Audio {
    pub volume: Option<u8>,
    pub muted: bool,
    pub output: AudioDevice,
    pub devices: Vec<AudioDevice>,
}

#[derive(Clone, Default, Debug, PartialEq, Eq)]
pub struct Battery {
    pub percent: Option<u8>,
    pub plugged: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceBattery {
    pub name: String,
    pub percent: u8,
    pub audio_device: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Download {
    pub name: String,
    pub bytes: u64,
}

#[derive(Clone, Default, Debug, PartialEq, Eq)]
pub struct Snapshot {
    pub media: Media,
    pub audio: Audio,
    pub battery: Battery,
    pub notifications: Vec<Notice>,
    pub notification_source: &'static str,
    pub calls: Vec<CallState>,
    pub bluetooth: Vec<DeviceBattery>,
    pub downloads: Vec<Download>,
    pub message: String,
}

#[derive(Clone)]
pub enum Command {
    Configure(Settings),
    Volume(u8),
    ToggleMute,
    Output(String),
    PlayPause,
    Previous,
    Next,
    Seek(u64),
    Call(usize, CallAction),
    Stop,
}

pub fn start(settings: Settings) -> (Sender<Command>, Receiver<Snapshot>) {
    let (command_tx, command_rx) = mpsc::channel();
    let (snapshot_tx, snapshot_rx) = mpsc::channel();
    thread::Builder::new()
        .name("island-integrations".into())
        .spawn(move || run(settings, command_rx, snapshot_tx))
        .expect("start integration worker");
    (command_tx, snapshot_rx)
}

fn run(mut settings: Settings, commands: Receiver<Command>, output: Sender<Snapshot>) {
    let initialized = unsafe { RoInitialize(RO_INIT_MULTITHREADED).is_ok() };
    let mut scanner = CallScanner::new();
    let mut audio = CoreAudio::new();
    let mut manager = None;
    let mut snapshot = Snapshot::default();
    let mut sent = Snapshot::default();
    let mut fast = Instant::now() - Duration::from_secs(5);
    let mut slow = fast;
    let mut very_slow = Instant::now() - Duration::from_secs(60);
    let mut initialized_snapshot = false;
    let mut pending_calls: Vec<(Notice, Instant)> = Vec::new();
    loop {
        let mut command = commands.recv_timeout(Duration::from_millis(350)).ok();
        while let Some(action) = command {
            let result = match action {
                Command::Stop => {
                    if initialized {
                        unsafe {
                            RoUninitialize();
                        }
                    }
                    return;
                }
                Command::Configure(new) => {
                    settings = new;
                    fast = Instant::now() - Duration::from_secs(5);
                    slow = fast;
                    very_slow = Instant::now() - Duration::from_secs(60);
                    true
                }
                Command::Volume(level) => audio.set_volume(level),
                Command::ToggleMute => audio.toggle_mute(eRender),
                Command::Output(id) => change_output(&id),
                Command::PlayPause => media_action(&manager, 0),
                Command::Previous => media_action(&manager, 1),
                Command::Next => media_action(&manager, 2),
                Command::Seek(position) => manager
                    .as_ref()
                    .and_then(|manager| manager.GetCurrentSession().ok())
                    .and_then(|session| {
                        session
                            .TryChangePlaybackPositionAsync(
                                (position.saturating_mul(10_000)).min(i64::MAX as u64) as i64,
                            )
                            .ok()
                    })
                    .and_then(|op| op.get().ok())
                    .unwrap_or(false),
                Command::Call(hwnd, action) => scanner.invoke(hwnd, action),
            };
            snapshot.message = if result {
                String::new()
            } else {
                "Control unavailable · open the source app".into()
            };
            fast = Instant::now() - Duration::from_secs(5);
            command = commands.try_recv().ok();
        }
        let now = Instant::now();
        if now.duration_since(fast) >= Duration::from_millis(850) {
            fast = now;
            if settings.audio {
                audio.refresh(&mut snapshot.audio);
            } else {
                snapshot.audio = Audio::default();
            }
            if settings.battery {
                snapshot.battery = battery();
            } else {
                snapshot.battery = Battery::default();
            }
            if settings.media {
                if manager.is_none() {
                    manager = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
                        .and_then(|op| op.get())
                        .ok();
                }
                update_media(&manager, &mut snapshot.media);
            } else {
                manager = None;
                snapshot.media = Media::default();
            }
        }
        if now.duration_since(slow) >= Duration::from_secs(2) {
            slow = now;
            if settings.notifications {
                let (mut notices, source) = notifications::read();
                notices.retain(|n| {
                    settings.allows_notification(&n.app) && settings.allows_notification(&n.app_id)
                });
                if initialized_snapshot && settings.calls {
                    for notice in notices.iter().filter(|n| {
                        !snapshot
                            .notifications
                            .iter()
                            .any(|old| old.id == n.id && old.app_id == n.app_id)
                    }) {
                        if incoming_call_notice(notice) && notice.is_recent() {
                            let mut notice = notice.clone();
                            notice.app = notifications::friendly_app(&format!(
                                "{} {}",
                                notice.app, notice.app_id
                            ));
                            pending_calls.retain(|(old, _)| old.app != notice.app);
                            pending_calls.push((notice, now));
                        }
                    }
                }
                snapshot.notifications = notices;
                snapshot.notification_source = source;
            } else {
                snapshot.notifications.clear();
                snapshot.notification_source = "Notifications disabled";
            }
            if settings.calls {
                let mut detected = scanner.scan();
                for call in &mut detected {
                    if let Some(old) = snapshot
                        .calls
                        .iter()
                        .find(|old| old.app == call.app && !old.app_id.is_empty())
                    {
                        call.caller = old.caller.clone();
                        call.avatar_path = old.avatar_path.clone();
                        call.app_id = old.app_id.clone();
                    }
                }
                pending_calls.retain(|(notice, started)| {
                    now.duration_since(*started) < Duration::from_secs(35)
                        && !snapshot.calls.iter().any(|call| {
                            call.app == notice.app
                                && !call.actions.is_empty()
                                && !detected.iter().any(|new| new.app == call.app)
                        })
                });
                for (notice, _) in &pending_calls {
                    let caller = if notice.title.to_lowercase().contains("incoming call")
                        && !notice.body.is_empty()
                    {
                        &notice.body
                    } else {
                        &notice.title
                    };
                    if let Some(call) = detected.iter_mut().find(|call| call.app == notice.app) {
                        call.caller = caller.clone();
                        call.app_id = notice.app_id.clone();
                        call.avatar_path = notice.avatar_path.clone();
                    } else {
                        detected.push(CallState {
                            hwnd: calls::window_for_app(&notice.app),
                            app: notice.app.clone(),
                            caller: caller.clone(),
                            incoming: true,
                            muted: false,
                            actions: vec![],
                            bounds: [0; 4],
                            app_id: notice.app_id.clone(),
                            avatar_path: notice.avatar_path.clone(),
                        });
                    }
                }
                snapshot.calls = detected;
            } else {
                snapshot.calls.clear();
                scanner = CallScanner::new();
                pending_calls.clear();
            }
            snapshot.downloads = if settings.downloads {
                downloads()
            } else {
                vec![]
            };
        }
        if now.duration_since(very_slow) >= Duration::from_secs(15) {
            very_slow = now;
            if settings.audio {
                audio.refresh_devices(&mut snapshot.audio);
            }
            snapshot.bluetooth = if settings.bluetooth {
                bluetooth_batteries()
            } else {
                vec![]
            };
        }
        if !initialized_snapshot || snapshot != sent {
            sent = snapshot.clone();
            if output.send(sent.clone()).is_err() {
                break;
            }
            initialized_snapshot = true;
        }
    }
    if initialized {
        unsafe {
            RoUninitialize();
        }
    }
}

struct CoreAudio {
    enumerator: Option<IMMDeviceEnumerator>,
}

impl CoreAudio {
    fn new() -> Self {
        Self {
            enumerator: unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok() },
        }
    }

    fn device(&self, flow: EDataFlow) -> Option<IMMDevice> {
        unsafe {
            self.enumerator
                .as_ref()?
                .GetDefaultAudioEndpoint(flow, eMultimedia)
                .ok()
        }
    }

    fn endpoint(&self, flow: EDataFlow) -> Option<IAudioEndpointVolume> {
        unsafe { self.device(flow)?.Activate(CLSCTX_ALL, None).ok() }
    }

    fn refresh(&mut self, snapshot: &mut Audio) {
        if self.enumerator.is_none() {
            *self = Self::new();
        }
        unsafe {
            if let Some(endpoint) = self.endpoint(eRender) {
                snapshot.volume = endpoint
                    .GetMasterVolumeLevelScalar()
                    .ok()
                    .map(|v| (v.clamp(0.0, 1.0) * 100.0).round() as u8);
                snapshot.muted = endpoint.GetMute().is_ok_and(|v| v.as_bool());
            } else {
                snapshot.volume = None;
            }
            snapshot.output = self
                .device(eRender)
                .and_then(device_info)
                .unwrap_or_default();
            if snapshot.devices.is_empty()
                || !snapshot
                    .devices
                    .iter()
                    .any(|device| device.id == snapshot.output.id)
            {
                self.refresh_devices(snapshot);
            }
        }
    }

    fn refresh_devices(&self, snapshot: &mut Audio) {
        snapshot.devices.clear();
        unsafe {
            if let Some(enumerator) = &self.enumerator {
                if let Ok(devices) = enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) {
                    for i in 0..devices.GetCount().unwrap_or(0).min(24) {
                        if let Some(info) = devices.Item(i).ok().and_then(device_info) {
                            snapshot.devices.push(info);
                        }
                    }
                }
            }
        }
    }

    fn set_volume(&self, value: u8) -> bool {
        unsafe {
            self.endpoint(eRender).is_some_and(|endpoint| {
                endpoint
                    .SetMasterVolumeLevelScalar(value.min(100) as f32 / 100.0, ptr::null())
                    .is_ok()
            })
        }
    }

    fn toggle_mute(&self, flow: EDataFlow) -> bool {
        unsafe {
            self.endpoint(flow).is_some_and(|endpoint| {
                endpoint
                    .GetMute()
                    .is_ok_and(|mute| endpoint.SetMute(!mute.as_bool(), ptr::null()).is_ok())
            })
        }
    }
}

fn device_info(device: IMMDevice) -> Option<AudioDevice> {
    unsafe {
        let id = device.GetId().ok()?;
        let id_string = id.to_string().ok();
        CoTaskMemFree(Some(id.0.cast()));
        let id = id_string?;
        let name = device
            .OpenPropertyStore(STGM_READ)
            .and_then(|store| store.GetValue(&PKEY_Device_FriendlyName))
            .map(|value| value.to_string())
            .unwrap_or_else(|_| "Audio device".into());
        Some(AudioDevice { name, id })
    }
}

fn change_output(id: &str) -> bool {
    use std::ffi::c_void;
    use windows_sys::{
        core::GUID,
        Win32::System::Com::{CoCreateInstance as create, CLSCTX_ALL as context},
    };
    // The locally installed Windows audio policy COM service exposes the default endpoint selector.
    // If the interface is unavailable, the UI reports the failure and offers Sound Settings.
    let clsid = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);
    let iid = GUID::from_u128(0xf8679f50_850a_41cf_9c72_430f290290c8);
    let id: Vec<u16> = id.encode_utf16().chain(Some(0)).collect();
    unsafe {
        let mut object: *mut c_void = ptr::null_mut();
        if create(&clsid, ptr::null_mut(), context, &iid, &mut object) < 0 || object.is_null() {
            return false;
        }
        let table = *(object as *mut *mut *mut c_void);
        let set: unsafe extern "system" fn(*mut c_void, *const u16, i32) -> i32 =
            mem::transmute(*table.add(13));
        let release: unsafe extern "system" fn(*mut c_void) -> u32 = mem::transmute(*table.add(2));
        let mut success = true;
        for role in 0..3 {
            success &= set(object, id.as_ptr(), role) >= 0;
        }
        release(object);
        success
    }
}

fn update_media(
    manager: &Option<GlobalSystemMediaTransportControlsSessionManager>,
    current: &mut Media,
) {
    let Some(session) = manager.as_ref().and_then(|m| m.GetCurrentSession().ok()) else {
        *current = Media::default();
        return;
    };
    let Ok(properties) = session.TryGetMediaPropertiesAsync().and_then(|op| op.get()) else {
        return;
    };
    let title = properties
        .Title()
        .map(|s| s.to_string())
        .unwrap_or_default();
    let artist = properties
        .Artist()
        .map(|s| s.to_string())
        .unwrap_or_default();
    let album = properties
        .AlbumTitle()
        .map(|s| s.to_string())
        .unwrap_or_default();
    let app = session
        .SourceAppUserModelId()
        .map(|s| notifications::friendly_app(&s.to_string()))
        .unwrap_or_default();
    let playing = session
        .GetPlaybackInfo()
        .and_then(|p| p.PlaybackStatus())
        .is_ok_and(|p| p == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing);
    if title != current.title || artist != current.artist || app != current.app {
        current.artwork = Arc::new(artwork(&properties).unwrap_or_default());
        current.position_ms = 0;
        current.duration_ms = 0;
        current.updated_ms = 0;
    }
    current.title = title;
    current.artist = artist;
    current.album = album;
    current.app = app;
    current.playing = playing;
    if let Ok(timeline) = session.GetTimelineProperties() {
        let start = timeline.StartTime().map(|v| v.Duration).unwrap_or(0);
        let end = timeline.EndTime().map(|v| v.Duration).unwrap_or(0);
        current.position_ms = timeline
            .Position()
            .map(|v| v.Duration.saturating_sub(start).max(0) as u64 / 10_000)
            .unwrap_or(0);
        current.duration_ms = end.saturating_sub(start).max(0) as u64 / 10_000;
        let timestamp = timeline
            .LastUpdatedTime()
            .map(|v| v.UniversalTime.max(0) as u64 / 10_000)
            .unwrap_or(0);
        current.updated_ms = timestamp.saturating_sub(11_644_473_600_000);
    }
}

fn artwork(
    properties: &GlobalSystemMediaTransportControlsSessionMediaProperties,
) -> Option<Vec<u8>> {
    let stream = properties
        .Thumbnail()
        .ok()?
        .OpenReadAsync()
        .ok()?
        .get()
        .ok()?;
    let size = stream.Size().ok()?;
    if size == 0 || size > 2_000_000 {
        return None;
    }
    let reader = DataReader::CreateDataReader(&stream.GetInputStreamAt(0).ok()?).ok()?;
    let loaded = reader.LoadAsync(size as u32).ok()?.get().ok()?;
    let mut buffer = vec![0; loaded as usize];
    reader.ReadBytes(&mut buffer).ok()?;
    Some(buffer)
}

fn media_action(
    manager: &Option<GlobalSystemMediaTransportControlsSessionManager>,
    action: u8,
) -> bool {
    let Some(session) = manager.as_ref().and_then(|m| m.GetCurrentSession().ok()) else {
        return false;
    };
    let operation = match action {
        1 => session.TrySkipPreviousAsync(),
        2 => session.TrySkipNextAsync(),
        _ => session.TryTogglePlayPauseAsync(),
    };
    operation.and_then(|op| op.get()).unwrap_or(false)
}

fn incoming_call_notice(notice: &Notice) -> bool {
    let app = notifications::friendly_app(&format!("{} {}", notice.app, notice.app_id));
    if !["WhatsApp", "Discord", "Teams", "Telegram"].contains(&app.as_str()) {
        return false;
    }
    let text = format!("{} {}", notice.title, notice.body).to_lowercase();
    [
        "incoming call",
        "incoming voice call",
        "incoming video call",
        "calling you",
        "incoming audio call",
    ]
    .iter()
    .any(|phrase| text.contains(phrase))
}

fn battery() -> Battery {
    unsafe {
        let mut power: SYSTEM_POWER_STATUS = mem::zeroed();
        if GetSystemPowerStatus(&mut power) == 0 {
            return Battery::default();
        }
        Battery {
            percent: (power.BatteryLifePercent <= 100 && power.BatteryFlag != 128)
                .then_some(power.BatteryLifePercent),
            plugged: power.ACLineStatus == 1,
        }
    }
}

fn bluetooth_batteries() -> Vec<DeviceBattery> {
    let key = DEVPROPKEY {
        fmtid: windows_sys::core::GUID::from_u128(0x104ea319_6ee2_4701_bd47_8ddbf425bbe5),
        pid: 2,
    };
    let mut result = Vec::<DeviceBattery>::new();
    unsafe {
        let devices = SetupDiGetClassDevsW(
            ptr::null(),
            ptr::null(),
            ptr::null_mut(),
            DIGCF_PRESENT | DIGCF_ALLCLASSES,
        );
        if devices == -1isize {
            return result;
        }
        for index in 0..4096 {
            let mut device: SP_DEVINFO_DATA = mem::zeroed();
            device.cbSize = mem::size_of::<SP_DEVINFO_DATA>() as u32;
            if SetupDiEnumDeviceInfo(devices, index, &mut device) == 0 {
                break;
            }
            let mut kind = 0;
            let mut percentage = 0u8;
            if SetupDiGetDevicePropertyW(
                devices,
                &device,
                &key,
                &mut kind,
                &mut percentage,
                1,
                ptr::null_mut(),
                0,
            ) == 0
                || percentage > 100
            {
                continue;
            }
            let mut name = [0u16; 256];
            let mut name_kind = 0;
            let bytes = (name.len() * 2) as u32;
            if SetupDiGetDevicePropertyW(
                devices,
                &device,
                &DEVPKEY_Device_FriendlyName,
                &mut name_kind,
                name.as_mut_ptr().cast(),
                bytes,
                ptr::null_mut(),
                0,
            ) == 0
            {
                SetupDiGetDevicePropertyW(
                    devices,
                    &device,
                    &DEVPKEY_Device_DeviceDesc,
                    &mut name_kind,
                    name.as_mut_ptr().cast(),
                    bytes,
                    ptr::null_mut(),
                    0,
                );
            }
            let mut name = String::from_utf16_lossy(
                &name[..name.iter().position(|&v| v == 0).unwrap_or(name.len())],
            );
            let lower_name = name.to_lowercase();
            let audio_device = ["hands-free", "headphone", "headset", "earbuds", "avrcp"]
                .iter()
                .any(|kind| lower_name.contains(kind));
            for suffix in [" Hands-Free AG", " Hands-Free", " Avrcp Transport"] {
                if name.ends_with(suffix) {
                    name.truncate(name.len() - suffix.len());
                    break;
                }
            }
            if let Some(existing) = result.iter_mut().find(|item| item.name == name) {
                existing.audio_device |= audio_device;
                if audio_device {
                    existing.percent = percentage;
                }
            } else if !name.is_empty() {
                result.push(DeviceBattery {
                    name,
                    percent: percentage,
                    audio_device,
                });
            }
        }
        SetupDiDestroyDeviceInfoList(devices);
    }
    result
}

pub fn downloads_path() -> PathBuf {
    unsafe {
        let mut path = ptr::null_mut();
        if SHGetKnownFolderPath(&FOLDERID_Downloads, 0, ptr::null_mut(), &mut path) >= 0
            && !path.is_null()
        {
            let mut size = 0;
            while *path.add(size) != 0 {
                size += 1;
            }
            let value = String::from_utf16_lossy(std::slice::from_raw_parts(path, size));
            windows_sys::Win32::System::Com::CoTaskMemFree(path.cast());
            return PathBuf::from(value);
        }
    }
    PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default()).join("Downloads")
}

fn downloads() -> Vec<Download> {
    let Ok(entries) = fs::read_dir(downloads_path()) else {
        return vec![];
    };
    let mut result = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let lower = name.to_ascii_lowercase();
        if ![".crdownload", ".part", ".download", ".opdownload"]
            .iter()
            .any(|ext| lower.ends_with(ext))
        {
            continue;
        }
        if let Ok(meta) = entry.metadata() {
            if meta.is_file() {
                result.push(Download {
                    name,
                    bytes: meta.len(),
                });
            }
        }
    }
    result.sort_by(|a, b| a.name.cmp(&b.name));
    result.truncate(20);
    result
}
