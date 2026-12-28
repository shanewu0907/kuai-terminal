use crate::player::{Player, Size, Terminal};
use std::{
    io::{self, IsTerminal, Write},
    mem::zeroed,
    sync::atomic::{AtomicBool, AtomicI32, Ordering::Relaxed},
    time::Instant,
};

static STOP: AtomicI32 = AtomicI32::new(0);
static RESIZE: AtomicBool = AtomicBool::new(false);

extern "C" fn notify(sig: i32) {
    if sig == libc::SIGWINCH { RESIZE.store(true, Relaxed); }
    else { STOP.store(sig, Relaxed); }
}

struct Console {
    start: Instant,
    saved: Option<libc::termios>,
    handlers: Vec<(i32, libc::sigaction)>,
}

fn check(status: i32) -> io::Result<()> {
    if status < 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
}

impl Console {
    fn prepare(&mut self) -> io::Result<()> {
        // This process has one terminal session. Handlers only set atomic flags.
        unsafe {
            for sig in [libc::SIGINT, libc::SIGTERM, libc::SIGHUP, libc::SIGQUIT,
                        libc::SIGTSTP, libc::SIGWINCH] {
                let mut old = zeroed::<libc::sigaction>();
                check(libc::sigaction(sig, std::ptr::null(), &mut old))?;
                if old.sa_sigaction == libc::SIG_IGN && sig != libc::SIGWINCH { continue; }
                let mut action = zeroed::<libc::sigaction>();
                action.sa_sigaction = notify as *const () as usize;
                libc::sigemptyset(&mut action.sa_mask);
                check(libc::sigaction(sig, &action, std::ptr::null_mut()))?;
                self.handlers.push((sig, old));
            }
            if io::stdin().is_terminal() {
                let mut attrs = zeroed::<libc::termios>();
                check(libc::tcgetattr(0, &mut attrs))?;
                self.saved = Some(attrs);
                attrs.c_lflag &= !(libc::ICANON | libc::ECHO);
                attrs.c_lflag |= libc::NOFLSH;
                attrs.c_cc[libc::VMIN] = 1;
                attrs.c_cc[libc::VTIME] = 0;
                check(libc::tcsetattr(0, libc::TCSANOW, &attrs))?;
            }
        }
        Ok(())
    }
}

impl Drop for Console {
    fn drop(&mut self) {
        unsafe {
            if let Some(saved) = &self.saved { libc::tcsetattr(0, libc::TCSANOW, saved); }
            for (sig, old) in &self.handlers { libc::sigaction(*sig, old, std::ptr::null_mut()); }
        }
    }
}

impl Terminal for Console {
    fn size(&self) -> Size {
        unsafe {
            let mut size = zeroed::<libc::winsize>();
            if libc::ioctl(1, libc::TIOCGWINSZ, &mut size) < 0 { return (0,0); }
            (size.ws_col, size.ws_row)
        }
    }
    fn now(&self) -> f64 { self.start.elapsed().as_secs_f64() }
    fn resized(&self) -> bool { RESIZE.swap(false, Relaxed) }
    fn stopped(&self) -> bool { STOP.load(Relaxed) != 0 }
    fn write(&mut self, text: &str) -> io::Result<()> {
        let mut out = io::stdout().lock();
        out.write_all(text.as_bytes())?;
        out.flush()
    }
    fn key(&mut self) -> io::Result<Vec<u8>> {
        let mut bytes=Vec::new();
        loop {
            let mut fd=libc::pollfd{fd:0,events:libc::POLLIN,revents:0};
            let ready=unsafe{libc::poll(&mut fd,1,if bytes.is_empty(){80}else{30})};
            if ready<0 && io::Error::last_os_error().kind()==io::ErrorKind::Interrupted {break;}
            check(ready)?;
            if ready==0 {break;}
            let mut byte=0u8;
            let n=unsafe{libc::read(0,(&mut byte as *mut u8).cast(),1)};
            if n==0 {return Err(io::ErrorKind::UnexpectedEof.into());}
            check(n as i32)?;
            bytes.push(byte);
            if bytes[0]!=27 || bytes.len()>=3 {break;}
        }
        Ok(bytes)
    }
    fn wait(&mut self, seconds: f64) -> io::Result<bool> {
        let deadline = self.now() + seconds;
        // Atomically unblock signals while sleeping, even for an indefinite
        // wait when a resized window can no longer fit the smallest sprite.
        loop {
            let remaining = deadline - self.now();
            if remaining <= 0.0 { return Ok(false); }
            let n = unsafe {
                let mut mask = zeroed::<libc::sigset_t>();
                let mut previous = zeroed::<libc::sigset_t>();
                libc::sigemptyset(&mut mask);
                for &(sig, _) in &self.handlers { libc::sigaddset(&mut mask, sig); }
                let mut fds = zeroed::<libc::fd_set>();
                libc::FD_ZERO(&mut fds);
                if self.saved.is_some() { libc::FD_SET(0, &mut fds); }
                let mut timeout = libc::timespec {
                    tv_sec: remaining as _,
                    tv_nsec: (remaining.fract() * 1e9) as _,
                };
                let timeout = if remaining.is_finite() { &raw mut timeout } else { std::ptr::null_mut() };
                check(libc::sigprocmask(libc::SIG_BLOCK, &mask, &mut previous))?;
                let ready = if self.stopped() || RESIZE.load(Relaxed) {
                    Ok(0)
                } else {
                    let n = libc::pselect(1, &mut fds, std::ptr::null_mut(), std::ptr::null_mut(),
                        timeout, &previous);
                    check(n).map(|()| n)
                };
                check(libc::sigprocmask(libc::SIG_SETMASK, &previous, std::ptr::null_mut()))?;
                match ready {
                    Ok(0) => return Ok(false),
                    Ok(n) => n,
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                    Err(e) => return Err(e),
                }
            };
            if n > 0 {
                let mut bytes = [0u8;1024];
                let n = unsafe { libc::read(0, bytes.as_mut_ptr().cast(), bytes.len()) };
                if n >= 0 { return Ok(true); }
            }
            if n != 0 && io::Error::last_os_error().kind() != io::ErrorKind::Interrupted {
                return Err(io::Error::last_os_error());
            }
            if self.now() >= deadline { return Ok(false); }
        }
    }
}

fn query(tty: &mut Console, request: &str, end: u8) -> io::Result<Vec<u8>> {
    tty.write(request)?;
    let deadline = tty.now() + 0.45;
    let mut reply = Vec::new();
    while reply.len() < 128 && !tty.stopped() {
        let ms = ((deadline - tty.now()) * 1000.0).ceil() as i32;
        if ms <= 0 { break; }
        let mut fd = libc::pollfd { fd: 0, events: libc::POLLIN, revents: 0 };
        if unsafe { libc::poll(&mut fd, 1, ms) } <= 0 { break; }
        let mut byte = 0u8;
        if unsafe { libc::read(0, (&mut byte as *mut u8).cast(), 1) } != 1 { break; }
        reply.push(byte);
        if byte == end { return Ok(reply); }
        if reply[0] != 27 { break; }
    }
    Ok(Vec::new())
}

fn supports_sixel(tty: &mut Console) -> io::Result<bool> {
    if tty.saved.is_none() { return Ok(false); }
    let reply = query(tty,"\x1b[c",b'c')?;
    let Some(params) = reply.strip_prefix(b"\x1b[?").and_then(|v| v.strip_suffix(b"c")) else {
        return Ok(false);
    };
    if !params.split(|&b| b==b';').skip(1).any(|p| p==b"4") {
        return Ok(false);
    }
    // ConPTY can report SIXEL even when the xterm.js image addon is off.
    // Ask the frontend for its own color register count in this case.
    if params == b"61;4" {
        let response = query(tty,"\x1b[?1;1;0S",b'S')?;
        if let Some(count) = response.strip_prefix(b"\x1b[?1;0;").and_then(|v| v.strip_suffix(b"S")) {
            return Ok(std::str::from_utf8(count).ok().and_then(|s| s.parse::<u32>().ok()).unwrap_or(0) >= 256);
        }
        let version = query(tty,"\x1b[>q",b'\\')?;
        if version.starts_with(b"\x1bP>|xterm.js") { return Ok(false); }
    }
    Ok(true)
}

pub fn configure(options:&serde_json::Value)->io::Result<Option<serde_json::Value>> {
    let mut tty=Console { start:Instant::now(),saved:None,handlers:vec![] };
    if !crate::tui::usable(tty.size()) {return Err(io::ErrorKind::Unsupported.into());}
    tty.prepare()?;
    crate::tui::run(&mut tty,options)
}

pub fn run(options: &mut serde_json::Value, still: bool) -> io::Result<u8> {
    let mut tty = Console { start: Instant::now(), saved: None, handlers: vec![] };
    let player = Player::new(options);
    let foreground = unsafe { libc::tcgetpgrp(1) == libc::getpgrp() };
    let mut prepared = false;
    if options["display"] == "gif" && foreground && io::stdin().is_terminal() {
        tty.prepare()?;
        prepared = true;
        if supports_sixel(&mut tty)? {
            crate::graphics::play(&mut tty, &player, options, still)?;
            return Ok(match STOP.load(Relaxed) { libc::SIGTSTP => 0, sig => sig as u8 });
        }
    }
    if prepared && !crate::interactive() {
        return tty.write("Kuai Kuai\n").map(|_| 0);
    }
    if still || player.sprite(tty.size()).is_none() || !foreground {
        player.still(&mut tty)?;
        return Ok(0);
    }
    if !prepared { tty.prepare()?; }
    player.play(&mut tty)?;
    Ok(match STOP.load(Relaxed) { libc::SIGTSTP => 0, sig => sig as u8 })
}
