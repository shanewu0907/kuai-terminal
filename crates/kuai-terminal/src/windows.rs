use crate::player::{Player, Size, Terminal};
use serde_json::Value;
use std::{
    cell::Cell,
    env,
    ffi::c_void,
    io::{self, Write},
    mem::MaybeUninit,
    sync::atomic::{AtomicBool, Ordering::Relaxed},
    time::Instant,
};

type Handle = *mut c_void;

const STD_INPUT_HANDLE: u32 = -10i32 as u32;
const STD_OUTPUT_HANDLE: u32 = -11i32 as u32;
const ENABLE_PROCESSED_INPUT: u32 = 0x0001;
const ENABLE_LINE_INPUT: u32 = 0x0002;
const ENABLE_ECHO_INPUT: u32 = 0x0004;
const ENABLE_WINDOW_INPUT: u32 = 0x0008;
const ENABLE_MOUSE_INPUT: u32 = 0x0010;
const ENABLE_QUICK_EDIT_MODE: u32 = 0x0040;
const ENABLE_EXTENDED_FLAGS: u32 = 0x0080;
const ENABLE_VIRTUAL_TERMINAL_INPUT: u32 = 0x0200;
const ENABLE_PROCESSED_OUTPUT: u32 = 0x0001;
const ENABLE_VIRTUAL_TERMINAL_PROCESSING: u32 = 0x0004;
const KEY_EVENT: u16 = 0x0001;
const WINDOW_BUFFER_SIZE_EVENT: u16 = 0x0004;
const WAIT_OBJECT_0: u32 = 0;
const WAIT_TIMEOUT: u32 = 258;
const CTRL_C_EVENT: u32 = 0;
const CTRL_BREAK_EVENT: u32 = 1;

static INTERRUPTED: AtomicBool = AtomicBool::new(false);

unsafe extern "system" fn control_handler(event: u32) -> i32 {
    if matches!(event, CTRL_C_EVENT | CTRL_BREAK_EVENT) {
        INTERRUPTED.store(true, Relaxed);
        1
    } else {
        0
    }
}

#[repr(C)]
struct Coord {
    x: i16,
    y: i16,
}

#[repr(C)]
struct SmallRect {
    left: i16,
    top: i16,
    right: i16,
    bottom: i16,
}

#[repr(C)]
struct ScreenBufferInfo {
    size: Coord,
    cursor_position: Coord,
    attributes: u16,
    window: SmallRect,
    maximum_window_size: Coord,
}

#[repr(C)]
struct CursorInfo {
    size: u32,
    visible: i32,
}

#[derive(Clone, Copy)]
#[repr(C)]
struct KeyEvent {
    down: i32,
    repeat_count: u16,
    virtual_key: u16,
    virtual_scan: u16,
    unicode_char: u16,
    control_state: u32,
}

#[repr(C)]
union InputEvent {
    key: KeyEvent,
}

// KEY_EVENT_RECORD is the largest and most strictly aligned union member.
#[repr(C)]
struct InputRecord {
    event_type: u16,
    event: InputEvent,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetStdHandle(kind: u32) -> Handle;
    fn GetConsoleMode(console: Handle, mode: *mut u32) -> i32;
    fn SetConsoleMode(console: Handle, mode: u32) -> i32;
    fn GetConsoleScreenBufferInfo(console: Handle, info: *mut ScreenBufferInfo) -> i32;
    fn GetConsoleCursorInfo(console: Handle, info: *mut CursorInfo) -> i32;
    fn SetConsoleCursorInfo(console: Handle, info: *const CursorInfo) -> i32;
    fn SetConsoleCtrlHandler(handler: unsafe extern "system" fn(u32) -> i32, add: i32) -> i32;
    fn WaitForSingleObject(handle: Handle, milliseconds: u32) -> u32;
    fn ReadConsoleInputW(
        input: Handle,
        records: *mut InputRecord,
        length: u32,
        count: *mut u32,
    ) -> i32;
}

fn check(success: i32) -> io::Result<()> {
    if success == 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
}

#[derive(Clone, Copy)]
struct ConsoleMode {
    handle: Handle,
    saved: u32,
}

impl ConsoleMode {
    fn from_std(kind: u32) -> Option<Self> {
        let handle = unsafe { GetStdHandle(kind) };
        let mut saved = 0;
        check(unsafe { GetConsoleMode(handle, &mut saved) }).ok()?;
        Some(Self { handle, saved })
    }

    fn set(self, mode: u32) -> io::Result<()> {
        check(unsafe { SetConsoleMode(self.handle, mode) })
    }
}

struct Console {
    output: ConsoleMode,
    vt_enabled: bool,
    input: Option<ConsoleMode>,
    has_handler: bool,
    cursor: Option<CursorInfo>,
    start: Instant,
    viewport: Cell<Size>,
    resized: Cell<bool>,
    high_surrogate: Option<u16>,
    pending_key: Option<Vec<u8>>,
}

impl Console {
    fn new() -> Option<Self> {
        let console = Self {
            output: ConsoleMode::from_std(STD_OUTPUT_HANDLE)?,
            vt_enabled: false,
            input: None,
            has_handler: false,
            cursor: None,
            start: Instant::now(),
            viewport: Cell::new((0, 0)),
            resized: Cell::new(false),
            high_surrogate: None,
            pending_key: None,
        };
        console.viewport.set(console.read_size());
        Some(console)
    }

    fn enable_vt(&mut self) -> io::Result<()> {
        self.output.set(self.output.saved | ENABLE_PROCESSED_OUTPUT | ENABLE_VIRTUAL_TERMINAL_PROCESSING)?;
        self.vt_enabled = true;
        let mut cursor = MaybeUninit::uninit();
        if unsafe { GetConsoleCursorInfo(self.output.handle, cursor.as_mut_ptr()) } != 0 {
            self.cursor = Some(unsafe { cursor.assume_init() });
        }
        Ok(())
    }

    fn enable_input(&mut self) -> io::Result<bool> {
        let Some(input) = ConsoleMode::from_std(STD_INPUT_HANDLE) else {
            return Ok(false);
        };
        INTERRUPTED.store(false, Relaxed);
        check(unsafe { SetConsoleCtrlHandler(control_handler, 1) })?;
        self.has_handler = true;
        let clear = ENABLE_LINE_INPUT | ENABLE_ECHO_INPUT | ENABLE_MOUSE_INPUT
            | ENABLE_QUICK_EDIT_MODE | ENABLE_VIRTUAL_TERMINAL_INPUT;
        let set = ENABLE_PROCESSED_INPUT | ENABLE_WINDOW_INPUT | ENABLE_EXTENDED_FLAGS;
        input.set(input.saved & !clear | set)?;
        self.input = Some(input);
        Ok(true)
    }

    fn read_size(&self) -> Size {
        let mut info = MaybeUninit::uninit();
        if unsafe { GetConsoleScreenBufferInfo(self.output.handle, info.as_mut_ptr()) } == 0 {
            return (0, 0);
        }
        let win = unsafe { info.assume_init() }.window;
        let extent = |first: i16, last: i16| {
            u16::try_from(i32::from(last) - i32::from(first) + 1).unwrap_or(0)
        };
        (extent(win.left, win.right), extent(win.top, win.bottom))
    }

    fn event(&mut self, milliseconds: u32) -> io::Result<Option<Vec<u8>>> {
        let Some(input) = self.input else { return Ok(None); };
        match unsafe { WaitForSingleObject(input.handle, milliseconds) } {
            WAIT_TIMEOUT => return Ok(None),
            WAIT_OBJECT_0 => (),
            _ => return Err(io::Error::last_os_error()),
        }
        let mut record = MaybeUninit::uninit();
        let mut read = 0;
        check(unsafe { ReadConsoleInputW(input.handle, record.as_mut_ptr(), 1, &mut read) })?;
        if read == 0 {
            return Ok(None);
        }
        let record = unsafe { record.assume_init() };
        match record.event_type {
            KEY_EVENT => {
                let key = unsafe { record.event.key };
                Ok((key.down != 0).then(|| encode_key(key, &mut self.high_surrogate)).flatten())
            }
            WINDOW_BUFFER_SIZE_EVENT => {
                self.size();
                Ok(None)
            }
            _ => Ok(None),
        }
    }
}

fn encode_key(event: KeyEvent, high: &mut Option<u16>) -> Option<Vec<u8>> {
    let code = event.unicode_char;
    if (0xd800..=0xdbff).contains(&code) {
        *high = Some(code);
        return None;
    }
    if code != 0 {
        let text = match high.take() {
            Some(first) if (0xdc00..=0xdfff).contains(&code) => {
                String::from_utf16_lossy(&[first, code])
            }
            _ => String::from_utf16_lossy(&[code]),
        };
        return Some(text.into_bytes());
    }
    let key: &[u8] = match event.virtual_key {
        0x21 => b"\x1b[5~",
        0x22 => b"\x1b[6~",
        0x23 => b"\x1b[F",
        0x24 => b"\x1b[H",
        0x25 => b"\x1b[D",
        0x26 => b"\x1b[A",
        0x27 => b"\x1b[C",
        0x28 => b"\x1b[B",
        0x2d => b"\x1b[2~",
        0x2e => b"\x1b[3~",
        0x70 => b"\x1bOP",
        0x71 => b"\x1bOQ",
        0x72 => b"\x1bOR",
        0x73 => b"\x1bOS",
        0x74 => b"\x1b[15~",
        0x75 => b"\x1b[17~",
        0x76 => b"\x1b[18~",
        0x77 => b"\x1b[19~",
        0x78 => b"\x1b[20~",
        0x79 => b"\x1b[21~",
        0x7a => b"\x1b[23~",
        0x7b => b"\x1b[24~",
        _ => return None,
    };
    *high = None;
    Some(key.to_vec())
}

impl Drop for Console {
    fn drop(&mut self) {
        if let Some(cursor) = &self.cursor {
            unsafe { SetConsoleCursorInfo(self.output.handle, cursor) };
        }
        if self.vt_enabled {
            let _ = self.output.set(self.output.saved);
        }
        if let Some(input) = self.input {
            let _ = input.set(input.saved);
        }
        if self.has_handler {
            unsafe { SetConsoleCtrlHandler(control_handler, 0) };
        }
    }
}

impl Terminal for Console {
    fn size(&self) -> Size {
        let size = self.read_size();
        if self.viewport.replace(size) != size {
            self.resized.set(true);
        }
        size
    }

    fn now(&self) -> f64 { self.start.elapsed().as_secs_f64() }

    fn resized(&self) -> bool { self.resized.replace(false) }

    fn stopped(&self) -> bool { self.has_handler && INTERRUPTED.load(Relaxed) }

    fn write(&mut self, text: &str) -> io::Result<()> {
        let mut out = io::stdout().lock();
        out.write_all(text.as_bytes())?;
        out.flush()
    }

    fn wait(&mut self, seconds: f64) -> io::Result<bool> {
        let deadline = self.now() + seconds;
        loop {
            if self.pending_key.is_some() {
                return Ok(true);
            }
            self.size();
            let remaining = deadline - self.now();
            if self.stopped() || self.resized.get() || remaining <= 0.0 || self.input.is_none() {
                return Ok(false);
            }
            // A viewport-only resize need not queue a buffer resize event.
            self.pending_key = self.event((remaining * 1000.0).ceil().min(100.0) as u32)?;
        }
    }

    fn key(&mut self) -> io::Result<Vec<u8>> {
        self.resized.set(false);
        self.wait(0.08)?;
        Ok(self.pending_key.take().unwrap_or_default())
    }
}

fn query(tty: &mut Console, request: &str, end: u8) -> io::Result<Vec<u8>> {
    if tty.pending_key.is_some() || tty.stopped() {
        return Ok(Vec::new());
    }
    tty.write(request)?;
    let deadline = tty.now() + 0.45;
    let mut reply = Vec::new();
    while reply.len() < 128 && !tty.stopped() {
        let remaining = deadline - tty.now();
        if remaining <= 0.0 { break; }
        let Some(key) = tty.event((remaining * 1000.0).ceil().min(100.0) as u32)? else { continue; };
        if key.len() != 1 || (reply.is_empty() && key != b"\x1b") {
            tty.pending_key = Some(key);
            break;
        }
        reply.extend(key);
        if reply.last() == Some(&end) { return Ok(reply); }
    }
    if reply == b"\x1b" && tty.pending_key.is_none() {
        tty.pending_key = Some(reply);
    }
    Ok(Vec::new())
}

fn supports_sixel(tty: &mut Console) -> io::Result<bool> {
    let reply = query(tty, "\x1b[c", b'c')?;
    let Some(params) = reply.strip_prefix(b"\x1b[?").and_then(|v| v.strip_suffix(b"c")) else {
        return Ok(false);
    };
    if !params.split(|&b| b == b';').skip(1).any(|p| p == b"4") {
        return Ok(false);
    }
    if params == b"61;4" {
        // ConPTY can advertise SIXEL independently of the frontend.
        let color_reply = query(tty, "\x1b[?1;1;0S", b'S')?;
        if let Some(count) = color_reply.strip_prefix(b"\x1b[?1;0;").and_then(|v| v.strip_suffix(b"S")) {
            return Ok(std::str::from_utf8(count).ok().and_then(|s| s.parse::<u32>().ok()).unwrap_or(0) >= 256);
        }
        let version = query(tty, "\x1b[>q", b'\\')?;
        if version.starts_with(b"\x1bP>|xterm.js") {
            return Ok(false);
        }
    }
    Ok(true)
}

pub fn run(options: &mut Value, still: bool) -> io::Result<u8> {
    let Some(mut tty) = Console::new() else {
        let mut out = io::stdout().lock();
        writeln!(out, "Kuai Kuai")?;
        if options["info"] == true {
            for line in crate::system_info::lines(options,false) { writeln!(out, "{line}")?; }
        }
        return Ok(0);
    };
    let mut render = options.clone();
    if tty.enable_vt().is_err() {
        render["color"] = "mono".into();
        Player::new(&render).still(&mut tty)?;
        return Ok(0);
    }
    if render["color"] == "auto"
        && env::var_os("TERM").is_none_or(|value| value.is_empty())
        && env::var_os("NO_COLOR").is_none_or(|value| value.is_empty())
    {
        render["color"] = "truecolor".into();
    }
    let player = Player::new(&render);
    let wants_sixel = options["display"] == "gif";
    let has_input = (wants_sixel || (!still && player.sprite(tty.size()).is_some()))
        && tty.enable_input()?;
    if wants_sixel && has_input && supports_sixel(&mut tty)? && !tty.stopped() {
        crate::graphics::play(&mut tty, &player, options, still)?;
    } else if still || !has_input {
        player.still(&mut tty)?;
    } else if !tty.stopped() {
        player.play(&mut tty)?;
    }
    Ok(if tty.stopped() { 2 } else { 0 })
}

pub fn configure(options: &Value) -> io::Result<Option<Value>> {
    let needs_console = || io::Error::other(crate::i18n::tr(
        "全螢幕設定需要可互動的 Windows 主控台",
        "Full-screen settings require an interactive Windows console",
    ));
    let mut tty = Console::new().ok_or_else(needs_console)?;
    tty.enable_vt()?;
    if !tty.enable_input()? { return Err(needs_console()); }
    if !crate::tui::usable(tty.size()) {return Err(io::ErrorKind::Unsupported.into());}
    crate::tui::run(&mut tty, options)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_match_windows_abi() {
        assert_eq!(size_of::<ScreenBufferInfo>(), 22);
        assert_eq!(size_of::<KeyEvent>(), 16);
        assert_eq!(size_of::<InputRecord>(), 20);
        assert_eq!(std::mem::offset_of!(InputRecord, event), 4);
    }

    #[test]
    fn decodes_navigation_control_and_unicode() {
        let encode = |virtual_key, unicode_char, high: &mut Option<u16>| {
            encode_key(KeyEvent {
                down: 1,
                repeat_count: 1,
                virtual_key,
                virtual_scan: 0,
                unicode_char,
                control_state: 0,
            }, high)
        };
        let mut high = None;
        assert_eq!(encode(0x26, 0, &mut high).unwrap(), b"\x1b[A");
        assert_eq!(encode(0x28, 0, &mut high).unwrap(), b"\x1b[B");
        assert_eq!(encode(0x0d, 13, &mut high).unwrap(), b"\r");
        assert_eq!(encode(0x41, 1, &mut high).unwrap(), b"\x01");
        assert!(encode(0x10, 0, &mut high).is_none());
        assert_eq!(encode(0, 0x4e56, &mut high).unwrap(), "乖".as_bytes());
        assert!(encode(0, 0xd83d, &mut high).is_none());
        assert_eq!(encode(0, 0xde00, &mut high).unwrap(), "😀".as_bytes());
    }
}
