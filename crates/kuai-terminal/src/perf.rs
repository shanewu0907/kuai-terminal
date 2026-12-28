use crate::player::{Player, Size, Terminal};
use serde_json::{json, Value};
use std::{io, time::Instant};

pub struct Limits {
    pub fps: f64,
    pub cpu: f64,
    pub bytes: usize,
}

impl Limits {
    pub fn new(options: &Value) -> Self {
        let (fps, cpu, mib) = match options["performance"].as_str() {
            Some("eco") => (12, 5, 16),
            Some("balanced") => (24, 15, 32),
            Some("smooth") => (30, 30, 64),
            _ => (30, 10, 32),
        };
        let bytes = options["max_memory"].as_u64().unwrap_or(mib) << 20;
        Self {
            fps: options["fps"].as_u64().unwrap_or(fps) as f64,
            cpu: options["max_cpu"].as_u64().unwrap_or(cpu) as f64 / 100.0,
            bytes: usize::try_from(bytes).unwrap_or(usize::MAX),
        }
    }
}

#[derive(Default)]
struct Usage {
    cpu_ms: Option<f64>,
    peak_rss_bytes: Option<u64>,
}

#[cfg(unix)]
fn usage() -> Usage {
    let mut ru = unsafe { std::mem::zeroed::<libc::rusage>() };
    if unsafe { libc::getrusage(libc::RUSAGE_SELF, &mut ru) } != 0 {
        return Usage::default();
    }
    let ms = |t: libc::timeval| t.tv_sec as f64 * 1000.0 + t.tv_usec as f64 / 1000.0;
    Usage {
        cpu_ms: Some(ms(ru.ru_utime) + ms(ru.ru_stime)),
        peak_rss_bytes: Some(ru.ru_maxrss as u64 * if cfg!(target_os = "macos") { 1 } else { 1024 }),
    }
}

#[cfg(windows)]
fn usage() -> Usage {
    use std::ffi::c_void;
    type Handle = *mut c_void;
    #[repr(C)]
    #[derive(Default)]
    struct Counters {
        cb: u32,
        faults: u32,
        peak_working_set: usize,
        remaining: [usize; 7],
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentProcess() -> Handle;
        fn GetProcessTimes(handle: Handle, created: *mut u64, exited: *mut u64,
                           kernel: *mut u64, user: *mut u64) -> i32;
        fn K32GetProcessMemoryInfo(handle: Handle, counters: *mut Counters, size: u32) -> i32;
    }
    let (mut created, mut exited, mut kernel, mut user) = (0, 0, 0, 0);
    let mut counters = Counters::default();
    let size = size_of::<Counters>() as u32;
    unsafe {
        let handle = GetCurrentProcess();
        let times = GetProcessTimes(handle, &mut created, &mut exited, &mut kernel, &mut user);
        let memory = K32GetProcessMemoryInfo(handle, &mut counters, size);
        Usage {
            cpu_ms: (times != 0).then_some((kernel + user) as f64 / 10000.0),
            peak_rss_bytes: (memory != 0).then_some(counters.peak_working_set as u64),
        }
    }
}

#[cfg(not(any(unix, windows)))]
fn usage() -> Usage { Usage::default() }

// Real rendering and output assembly. Only the waits and terminal are simulated.
struct Sink {
    start: Instant,
    skipped_wait: f64,
    bytes: usize,
    frames: usize,
}

impl Terminal for Sink {
    fn size(&self) -> Size { (80, 24) }
    fn now(&self) -> f64 { self.start.elapsed().as_secs_f64() + self.skipped_wait }
    fn write(&mut self, text: &str) -> io::Result<()> {
        self.bytes += text.len();
        self.frames += usize::from(text.starts_with("\x1b[?2026h"));
        Ok(())
    }
    fn wait(&mut self, seconds: f64) -> io::Result<bool> {
        self.skipped_wait += seconds;
        Ok(false)
    }
}

pub fn benchmark(options: &Value) -> Result<(), String> {
    let mut opts = options.clone();
    opts["loops"] = json!(2);
    opts["keep"] = json!(false);
    opts["info"] = json!(false);
    if opts["color"] == "auto" { opts["color"] = json!("truecolor"); }
    let before = usage();
    let mut sink = Sink { start: Instant::now(), skipped_wait: 0.0, bytes: 0, frames: 0 };
    let player = Player::new(&opts);
    let gif = opts["display"] == "gif";
    if gif {
        crate::graphics::play(&mut sink, &player, &opts, false).map_err(|e| e.to_string())?;
    } else {
        player.play(&mut sink).map_err(|e| e.to_string())?;
    }
    let elapsed = sink.start.elapsed().as_secs_f64();
    let after = usage();
    let cpu_ms = after.cpu_ms.zip(before.cpu_ms).map(|(end, start)| end - start);
    let metrics = json!({
        "mode": "offline", "display": opts["display"], "columns": 80, "rows": 24, "loops": 2,
        "performance": opts["performance"], "glyph": opts["glyph"], "color": opts["color"],
        "fps_limit": player.limits.fps, "cpu_target_percent": player.limits.cpu * 100.0,
        "cache_limit_bytes": player.limits.bytes,
        "decoded_bytes": if let Some(frames)=&player.theme { crate::graphics::decoded_bytes(frames.len()) } else if gif { crate::graphics::DECODED } else { player.sprite(sink.size()).map_or(0, |s| s.decoded_bytes()) },
        "frames": sink.frames, "bytes": sink.bytes, "elapsed_ms": elapsed * 1000.0,
        "simulated_seconds": elapsed + sink.skipped_wait,
        "cpu_ms": cpu_ms, "peak_rss_bytes": after.peak_rss_bytes,
    });
    println!("{metrics}");
    Ok(())
}
