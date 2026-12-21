use std::{
    collections::{HashMap, VecDeque},
    ffi::{c_char, c_void},
    fs,
    io::{BufRead, BufReader},
    mem,
    os::windows::process::CommandExt,
    path::PathBuf,
    process::{Child, Command, Stdio},
    ptr,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc, Mutex,
    },
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, FreeLibrary, FILETIME, HMODULE, HWND},
    System::{
        LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32},
        Memory::{GetProcessHeap, HeapAlloc},
        SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX},
        Threading::{
            GetSystemTimes, OpenProcess, QueryFullProcessImageNameW, CREATE_NO_WINDOW,
            PROCESS_QUERY_LIMITED_INFORMATION,
        },
    },
    UI::WindowsAndMessaging::GetWindowThreadProcessId,
};

#[derive(Clone, Default, Debug)]
pub struct Metrics {
    pub app: String,
    pub fps: Option<f32>,
    pub one_percent: Option<f32>,
    pub frame_ms: Option<f32>,
    pub cpu: Option<f32>,
    pub memory: Option<f32>,
    pub memory_gb: Option<f32>,
    pub gpu: GpuMetrics,
    pub frames: Vec<f32>,
    pub capture_status: String,
}

#[derive(Clone, Default, Debug)]
pub struct GpuMetrics {
    pub name: String,
    pub load: Option<f32>,
    pub power: Option<f32>,
    pub temp: Option<f32>,
    pub clock: Option<u32>,
}

pub struct Session {
    stop: Arc<AtomicBool>,
    pub updates: mpsc::Receiver<Metrics>,
    worker: Option<thread::JoinHandle<()>>,
}

impl Session {
    pub fn start(pid: u32, name: String) -> Self {
        let (sender, updates) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let signal = stop.clone();
        let worker = thread::Builder::new()
            .name("island-performance".into())
            .spawn(move || sample(pid, name, signal, sender))
            .expect("performance worker");
        Self {
            stop,
            updates,
            worker: Some(worker),
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

pub fn foreground_process(hwnd: HWND) -> (u32, String) {
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return (pid, "System".into());
        }
        let mut path = [0u16; 1024];
        let mut len = path.len() as u32;
        let success = QueryFullProcessImageNameW(process, 0, path.as_mut_ptr(), &mut len);
        CloseHandle(process);
        if success == 0 {
            return (pid, "Application".into());
        }
        let path = String::from_utf16_lossy(&path[..len as usize]);
        let name = std::path::Path::new(&path)
            .file_stem()
            .and_then(|name| name.to_str())
            .unwrap_or("Application")
            .to_owned();
        (pid, name)
    }
}

fn sample(pid: u32, app: String, stop: Arc<AtomicBool>, output: mpsc::Sender<Metrics>) {
    let mut metrics = Metrics {
        app,
        capture_status: "Starting frame capture…".into(),
        ..Metrics::default()
    };
    let _ = output.send(metrics.clone());
    let mut gpu = GpuReader::new();
    let mut cpu = CpuReader::default();
    let capture = PresentCapture::start(pid);
    let mut capture = capture.ok();
    while !stop.load(Ordering::Relaxed) {
        metrics.cpu = cpu.sample();
        (metrics.memory, metrics.memory_gb) = memory_usage();
        metrics.gpu = gpu.sample();
        if let Some(capture) = &mut capture {
            let (fps, low, frame_ms, frames) = capture.stats();
            metrics.fps = fps;
            metrics.one_percent = low;
            metrics.frame_ms = frame_ms;
            metrics.frames = frames;
            metrics.capture_status = if fps.is_some() {
                "Live presented frames".into()
            } else if capture.child.try_wait().ok().flatten().is_some() {
                "Frame capture unavailable".into()
            } else {
                "Waiting for rendered frames".into()
            };
        } else {
            metrics.capture_status = "Frame capture unavailable".into();
        }
        if output.send(metrics.clone()).is_err() {
            break;
        }
        for _ in 0..8 {
            if stop.load(Ordering::Relaxed) {
                break;
            }
            thread::sleep(Duration::from_millis(100));
        }
    }
}

fn memory_usage() -> (Option<f32>, Option<f32>) {
    unsafe {
        let mut status: MEMORYSTATUSEX = mem::zeroed();
        status.dwLength = mem::size_of::<MEMORYSTATUSEX>() as u32;
        if GlobalMemoryStatusEx(&mut status) == 0 {
            return (None, None);
        }
        (
            Some(status.dwMemoryLoad as f32),
            Some((status.ullTotalPhys - status.ullAvailPhys) as f32 / 1_073_741_824.0),
        )
    }
}

#[derive(Default)]
struct CpuReader {
    previous: Option<(u64, u64)>,
}
impl CpuReader {
    fn sample(&mut self) -> Option<f32> {
        unsafe {
            let (mut idle, mut kernel, mut user): (FILETIME, FILETIME, FILETIME) =
                (mem::zeroed(), mem::zeroed(), mem::zeroed());
            if GetSystemTimes(&mut idle, &mut kernel, &mut user) == 0 {
                return None;
            }
            let ticks =
                |time: FILETIME| ((time.dwHighDateTime as u64) << 32) | time.dwLowDateTime as u64;
            let current = (ticks(idle), ticks(kernel) + ticks(user));
            let previous = self.previous.replace(current)?;
            let total = current.1.saturating_sub(previous.1);
            if total == 0 {
                return None;
            }
            Some(
                (100.0 * (1.0 - current.0.saturating_sub(previous.0) as f32 / total as f32))
                    .clamp(0.0, 100.0),
            )
        }
    }
}

const PRESENTMON: &[u8] = include_bytes!("../assets/PresentMon-2.6.1-x64.exe");
const PRESENTMON_LICENSE: &str = include_str!("../assets/PresentMon-LICENSE.txt");

fn presentmon_path() -> Option<PathBuf> {
    let dir = PathBuf::from(std::env::var_os("LOCALAPPDATA")?)
        .join("Island")
        .join("telemetry");
    fs::create_dir_all(&dir).ok()?;
    let path = dir.join("PresentMon-2.6.1-x64.exe");
    if !fs::read(&path).is_ok_and(|existing| existing.as_slice() == PRESENTMON) {
        let temp = path.with_extension("tmp");
        fs::write(&temp, PRESENTMON).ok()?;
        fs::rename(&temp, &path).ok()?;
    }
    let _ = fs::write(dir.join("LICENSE.txt"), PRESENTMON_LICENSE);
    Some(path)
}

struct Frame {
    at: Instant,
    chain: String,
    ms: f32,
}
struct PresentCapture {
    child: Child,
    path: PathBuf,
    session: String,
    frames: Arc<Mutex<VecDeque<Frame>>>,
}

impl PresentCapture {
    fn start(pid: u32) -> Result<Self, ()> {
        if pid == 0 || pid == std::process::id() {
            return Err(());
        }
        let path = presentmon_path().ok_or(())?;
        let session = format!("Island-{}-{}", std::process::id(), pid);
        let mut child = Command::new(&path)
            .args([
                "--process_id",
                &pid.to_string(),
                "--output_stdout",
                "--no_console_stats",
                "--v1_metrics",
                "--no_track_input",
                "--no_track_gpu",
                "--no_track_display",
                "--terminate_on_proc_exit",
                "--session_name",
                &session,
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .stdin(Stdio::null())
            .spawn()
            .map_err(|_| ())?;
        let stdout = child.stdout.take().ok_or(())?;
        let frames = Arc::new(Mutex::new(VecDeque::<Frame>::new()));
        let buffer = frames.clone();
        thread::spawn(move || {
            let mut columns = None;
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                let fields = csv_fields(&line);
                if let Some(header) = frame_columns(&fields) {
                    columns = Some(header);
                    continue;
                }
                let Some((time, chain)) = columns else {
                    continue;
                };
                let Some(ms) = fields
                    .get(time)
                    .and_then(|value| value.trim().parse::<f32>().ok())
                    .filter(|ms| (0.1..=1000.0).contains(ms))
                else {
                    continue;
                };
                if let Ok(mut buffer) = buffer.lock() {
                    buffer.push_back(Frame {
                        at: Instant::now(),
                        chain: fields.get(chain).cloned().unwrap_or_default(),
                        ms,
                    });
                    while buffer.len() > 1200 {
                        buffer.pop_front();
                    }
                }
            }
        });
        Ok(Self {
            child,
            path,
            session,
            frames,
        })
    }

    fn stats(&self) -> (Option<f32>, Option<f32>, Option<f32>, Vec<f32>) {
        let Ok(mut frames) = self.frames.lock() else {
            return (None, None, None, vec![]);
        };
        while frames
            .front()
            .is_some_and(|frame| frame.at.elapsed() > Duration::from_secs(4))
        {
            frames.pop_front();
        }
        let mut counts = HashMap::new();
        for frame in frames.iter() {
            *counts.entry(frame.chain.as_str()).or_insert(0usize) += 1;
        }
        let Some((chain, _)) = counts.into_iter().max_by_key(|(_, count)| *count) else {
            return (None, None, None, vec![]);
        };
        let values: Vec<f32> = frames
            .iter()
            .filter(|frame| frame.chain == chain)
            .map(|frame| frame.ms)
            .collect();
        if values.len() < 2 {
            return (None, None, None, vec![]);
        }
        let mean = values.iter().sum::<f32>() / values.len() as f32;
        let graph = values.iter().rev().take(36).rev().copied().collect();
        let mut sorted = values;
        sorted.sort_by(|left, right| left.total_cmp(right));
        let slow = sorted[((sorted.len() - 1) as f32 * 0.99).round() as usize];
        (Some(1000.0 / mean), Some(1000.0 / slow), Some(mean), graph)
    }
}

impl Drop for PresentCapture {
    fn drop(&mut self) {
        if self.child.try_wait().ok().flatten().is_none() {
            let _ = self.child.kill();
            let _ = self.child.wait();
            let _ = Command::new(&self.path)
                .args([
                    "--session_name",
                    &self.session,
                    "--terminate_existing_session",
                ])
                .creation_flags(CREATE_NO_WINDOW)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
    }
}

fn csv_fields(line: &str) -> Vec<String> {
    let mut fields = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    for ch in line.chars() {
        match ch {
            '"' => quoted = !quoted,
            ',' if !quoted => {
                fields.push(mem::take(&mut field));
            }
            _ => field.push(ch),
        }
    }
    fields.push(field);
    fields
}

fn frame_columns(fields: &[String]) -> Option<(usize, usize)> {
    let frame = fields.iter().position(|f| {
        f.trim().eq_ignore_ascii_case("msBetweenPresents")
            || f.trim().eq_ignore_ascii_case("FrameTime")
    })?;
    let chain = fields
        .iter()
        .position(|f| f.trim().eq_ignore_ascii_case("SwapChainAddress"))
        .unwrap_or(0);
    Some((frame, chain))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn presentmon_actual_header_is_supported() {
        assert_eq!(
            frame_columns(&csv_fields(
                "Application,ProcessID,SwapChainAddress,TimeInSeconds,msBetweenPresents"
            )),
            Some((4, 2))
        );
    }
}

enum GpuReader {
    Amd(Amd),
    None,
}
impl GpuReader {
    fn new() -> Self {
        Amd::new().map(Self::Amd).unwrap_or(Self::None)
    }
    fn sample(&mut self) -> GpuMetrics {
        match self {
            Self::Amd(amd) => amd.sample(),
            Self::None => GpuMetrics::default(),
        }
    }
}

#[repr(C)]
struct AdapterInfo {
    size: i32,
    index: i32,
    udid: [c_char; 256],
    bus: i32,
    device: i32,
    function: i32,
    vendor: i32,
    name: [c_char; 256],
    display: [c_char; 256],
    present: i32,
    exist: i32,
    driver: [c_char; 256],
    driver_ext: [c_char; 256],
    pnp: [c_char; 256],
    os_index: i32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Sensor {
    supported: i32,
    value: i32,
}
#[repr(C)]
struct SensorData {
    size: i32,
    sensors: [Sensor; 256],
}

type Context = *mut c_void;
type Destroy = unsafe extern "system" fn(Context) -> i32;
type Query = unsafe extern "system" fn(Context, i32, *mut SensorData) -> i32;
struct Amd {
    library: HMODULE,
    context: Context,
    destroy: Destroy,
    query: Query,
    adapters: Vec<(i32, String)>,
}

unsafe extern "system" fn allocate(size: i32) -> *mut c_void {
    HeapAlloc(GetProcessHeap(), 0, size.max(0) as usize)
}

impl Amd {
    fn new() -> Option<Self> {
        unsafe {
            let name: Vec<u16> = "atiadlxx.dll".encode_utf16().chain(Some(0)).collect();
            let library =
                LoadLibraryExW(name.as_ptr(), ptr::null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
            if library.is_null() {
                return None;
            }
            macro_rules! function {
                ($name:literal, $kind:ty) => {
                    match GetProcAddress(library, concat!($name, "\0").as_ptr()) {
                        Some(value) => mem::transmute::<_, $kind>(value),
                        None => {
                            FreeLibrary(library);
                            return None;
                        }
                    }
                };
            }
            let create = function!(
                "ADL2_Main_Control_Create",
                unsafe extern "system" fn(
                    unsafe extern "system" fn(i32) -> *mut c_void,
                    i32,
                    *mut Context,
                ) -> i32
            );
            let destroy = function!("ADL2_Main_Control_Destroy", Destroy);
            let number = function!(
                "ADL2_Adapter_NumberOfAdapters_Get",
                unsafe extern "system" fn(Context, *mut i32) -> i32
            );
            let info = function!(
                "ADL2_Adapter_AdapterInfo_Get",
                unsafe extern "system" fn(Context, *mut AdapterInfo, i32) -> i32
            );
            let query = function!("ADL2_New_QueryPMLogData_Get", Query);
            let mut context = ptr::null_mut();
            if create(allocate, 1, &mut context) != 0 || context.is_null() {
                FreeLibrary(library);
                return None;
            }
            let mut instance = Self {
                library,
                context,
                destroy,
                query,
                adapters: Vec::new(),
            };
            let mut count = 0;
            if number(context, &mut count) != 0 || !(1..=64).contains(&count) {
                return None;
            }
            let mut list: Vec<AdapterInfo> = (0..count)
                .map(|_| {
                    let mut value: AdapterInfo = mem::zeroed();
                    value.size = mem::size_of::<AdapterInfo>() as i32;
                    value
                })
                .collect();
            if info(
                context,
                list.as_mut_ptr(),
                (list.len() * mem::size_of::<AdapterInfo>()) as i32,
            ) != 0
            {
                return None;
            }
            let mut devices = Vec::new();
            for adapter in list {
                let name = String::from_utf8_lossy(
                    &adapter
                        .name
                        .iter()
                        .take_while(|&&ch| ch != 0)
                        .map(|&ch| ch as u8)
                        .collect::<Vec<_>>(),
                )
                .into_owned();
                let identity = (adapter.bus, adapter.device, adapter.function);
                if name.is_empty() || devices.contains(&identity) {
                    continue;
                }
                devices.push(identity);
                instance.adapters.push((adapter.index, name));
            }
            Some(instance)
        }
    }

    fn sample(&self) -> GpuMetrics {
        let mut best = GpuMetrics::default();
        let mut best_score = -1.0;
        for (index, name) in &self.adapters {
            let mut data = SensorData {
                size: mem::size_of::<SensorData>() as i32,
                sensors: [Sensor {
                    supported: 0,
                    value: 0,
                }; 256],
            };
            if unsafe { (self.query)(self.context, *index, &mut data) } != 0 {
                continue;
            }
            let sensor = |index: usize| {
                (data.sensors[index].supported != 0 && data.sensors[index].value >= 0)
                    .then_some(data.sensors[index].value as f32)
            };
            let load = sensor(19).filter(|value| *value <= 100.0);
            let power = sensor(23)
                .or_else(|| sensor(30))
                .filter(|value| *value <= 1500.0);
            let temp = sensor(8)
                .or_else(|| sensor(27))
                .filter(|value| *value <= 150.0);
            let clock = sensor(1).map(|value| value as u32);
            let score = load.unwrap_or(0.0)
                + power.unwrap_or(0.0) * 0.15
                + if name.contains("RX ") { 10.0 } else { 0.0 };
            if score > best_score {
                best_score = score;
                best = GpuMetrics {
                    name: name.clone(),
                    load,
                    power,
                    temp,
                    clock,
                };
            }
        }
        best
    }
}

impl Drop for Amd {
    fn drop(&mut self) {
        unsafe {
            (self.destroy)(self.context);
            FreeLibrary(self.library);
        }
    }
}
