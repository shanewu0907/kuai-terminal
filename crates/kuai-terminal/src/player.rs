#![cfg_attr(not(unix), allow(dead_code))]
use kuai_render::{select, encode_rows, Color, Glyph, Tint, Sprite};
use serde_json::Value;
use std::{env, fs, io, fmt::Write, rc::Rc};
use crate::perf::Limits;
use unicode_width::UnicodeWidthStr;

pub type Size = (u16,u16);
const CLEAR: &str = "\x1b[0m\x1b[2J\x1b[H";
const END: &str = "\x1b[?2026l";
const LEAVE: &str = "\x1b[0m\x1b[?1049l";

pub trait Terminal {
    fn size(&self) -> Size;
    fn now(&self) -> f64;
    fn write(&mut self, text: &str) -> io::Result<()>;
    fn wait(&mut self, seconds: f64) -> io::Result<bool>;
    fn resized(&self) -> bool { false }
    fn stopped(&self) -> bool { false }
}

fn var(key: &str) -> String { env::var(key).unwrap_or_default() }

pub fn info() -> Vec<String> {
    let mut lines = Vec::new();
    if let Ok(name) = fs::read_to_string("/proc/sys/kernel/hostname") { lines.push(name); }
    let os = fs::read_to_string("/etc/os-release").ok().and_then(|s|
        s.lines().find_map(|l| l.strip_prefix("PRETTY_NAME=").map(|v| v.trim_matches('"').to_string())));
    lines.push(os.unwrap_or_else(|| env::consts::OS.into()));
    if let Some(secs) = fs::read_to_string("/proc/uptime").ok()
        .and_then(|s| s.split_whitespace().next()?.parse::<f64>().ok()) {
        let m = secs as u64 / 60;
        lines.push(format!("up {}d {}h {}m", m/1440, m/60%24, m%60));
    }
    for line in &mut lines {
        line.retain(|c| !c.is_control() && !matches!(c, '\u{200b}'..='\u{200f}'|'\u{2028}'..='\u{202e}'|'\u{2060}'..='\u{206f}'));
    }
    lines.retain(|s| !s.is_empty());
    lines
}

fn color(mode: &str) -> Color {
    match mode {
        "truecolor" => Color::Truecolor,
        "256" => Color::Ansi256,
        "mono" => Color::Mono,
        _ if !var("NO_COLOR").is_empty() => Color::Mono,
        _ if matches!(var("COLORTERM").to_lowercase().as_str(),"truecolor"|"24bit")
            || var("TERM").ends_with("-direct") => Color::Truecolor,
        _ if var("TERM").contains("256color") => Color::Ansi256,
        _ => Color::Mono,
    }
}

pub struct Player {
    glyph: Glyph,
    color: Color,
    tint: Tint,
    height: Option<u16>,
    info: Vec<String>,
    seconds: f64,
    loops: u64,
    keep: bool,
    pub limits: Limits,
}

#[derive(Default)]
struct RowCache {
    frames: Vec<Option<Rc<Vec<String>>>>,
    bytes: usize,
}

impl RowCache {
    fn get(&mut self, frame: usize, count: usize, budget: usize,
           render: impl FnOnce() -> Vec<String>) -> Rc<Vec<String>> {
        if let Some(Some(rows)) = self.frames.get(frame) {
            return rows.clone();
        }
        let rows = Rc::new(render());
        let cost = rows.capacity() * size_of::<String>() + rows.iter().map(String::capacity).sum::<usize>()
            + size_of::<Vec<String>>() + 2 * size_of::<usize>();
        let slots = count * size_of::<Option<Rc<Vec<String>>>>();
        if self.bytes + cost + slots <= budget {
            self.frames.resize(count, None);
            self.frames[frame] = Some(rows.clone());
            self.bytes += cost;
        }
        rows
    }
}

impl Player {
    pub fn new(o: &Value) -> Self {
        let glyph = match o["glyph"].as_str() {
            Some("quadrant") => Glyph::Quadrant,
            Some("sextant") => Glyph::Sextant,
            _ => Glyph::Half,
        };
        Self {
            tint: match o["tint"].as_str() {
                Some("yellow") => Tint::Yellow,
                Some("red") => Tint::Red,
                Some("gray") => Tint::Gray,
                _ => Tint::None,
            },
            glyph, color: color(o["color"].as_str().unwrap()),
            height: if o["size_mode"] == "fixed" { o["height"].as_u64().map(|n| n as u16) } else { None },
            info: if o["info"] == true { info() } else { vec![] },
            seconds: o["seconds_per_turn"].as_f64().unwrap(),
            loops: o["loops"].as_u64().unwrap(),
            keep: o["keep"] == true,
            limits: Limits::new(o),
        }
    }

    pub fn sprite(&self, (cols,rows): Size) -> Option<&'static Sprite> {
        let mut height = self.height;
        let stride = if self.glyph == Glyph::Sextant { 3 } else { 2 };
        loop {
            let sprite = select(cols, rows, height, self.glyph)?;
            if sprite.decoded_bytes() <= self.limits.bytes { return Some(sprite); }
            let next = (sprite.height / stride).checked_sub(1)?;
            if next == 0 { return None; }
            height = Some(next as u16);
        }
    }

    fn lines(&self, sprite: &Sprite, frame: usize, cols: u16) -> Vec<String> {
        let mut rows = encode_rows(sprite, frame, self.glyph, self.color, self.tint);
        let width = sprite.width / if self.glyph == Glyph::Half { 1 } else { 2 };
        if self.info.len() <= rows.len() && self.info.iter().all(|s| width + 3 + s.width() <= cols as usize) {
            let offset = (rows.len()-self.info.len())/2;
            for (row, text) in rows[offset..].iter_mut().zip(&self.info) {
                row.push_str("  ");
                row.push_str(text);
            }
        }
        rows
    }

    fn front(&self, size: Size) -> String {
        self.sprite(size).map_or_else(|| "Kuai Kuai".into(),
            |s| self.lines(s, s.front, size.0).join("\n")) + "\n"
    }

    pub fn still(&self, tty: &mut impl Terminal) -> io::Result<()> {
        for _ in 0..3 {
            let size = tty.size();
            let text = self.front(size);
            if tty.size() == size { return tty.write(&text); }
        }
        Ok(())
    }

    pub fn play(&self, tty: &mut impl Terminal) -> io::Result<()> {
        let mut size = tty.size();
        let Some(initial) = self.sprite(size) else { return self.still(tty); };
        let step = (self.seconds / initial.frames as f64).max(1.0/self.limits.fps);
        let duration = if self.loops == 0 { f64::INFINITY } else { self.seconds*self.loops as f64 };
        let mut cache = RowCache::default();
        let mut drawn = Rc::new(Vec::new());
        let mut packet = String::new();
        let mut syncing = false;
        let mut alternate = true;
        let result = (|| {
            tty.write("\x1b[?1049h\x1b[2J\x1b[H\x1b[?25l")?;
            let start = tty.now();
            let mut pending = false;
            while !tty.stopped() {
                let elapsed = tty.now()-start;
                if elapsed >= duration { break; }
                let current = tty.size();
                let changed = tty.resized() || current != size || pending;
                size = current;
                pending = false;
                if changed {
                    drawn = Rc::new(Vec::new());
                    cache = RowCache::default();
                }
                packet.clear();
                packet.push_str("\x1b[?2026h");
                let header = packet.len();
                if changed { packet.push_str(CLEAR); }
                let sprite = self.sprite(size);
                if let Some(s) = sprite {
                    let frame = (s.front + (elapsed/self.seconds*s.frames as f64 + 1e-9) as usize) % s.frames;
                    let budget = if self.loops == 1 { 0 } else { self.limits.bytes - s.decoded_bytes() };
                    let lines = cache.get(frame, s.frames, budget, || self.lines(s,frame,size.0));
                    if tty.resized() || tty.size() != size {
                        pending = true;
                        packet.clear();
                    } else {
                        for (i,line) in lines.iter().enumerate() {
                            if drawn.get(i) != Some(line) {
                                write!(packet,"\x1b[{};1H{line}\x1b[0m\x1b[K",i+1).unwrap();
                            }
                        }
                        write!(packet,"\x1b[{};1H",lines.len()+1).unwrap();
                        drawn = lines;
                    }
                }
                if packet.len() > header {
                    syncing = true;
                    packet.push_str(END);
                    tty.write(&packet)?;
                    syncing = false;
                }
                let now = tty.now()-start;
                // Wall time includes slow terminal writes, a conservative CPU estimate.
                // Advance by phase instead of replaying missed ticks in a burst.
                let tick = (elapsed / step + 1e-9).floor() + 1.0;
                let next = if pending { now } else if sprite.is_none() { duration } else {
                    (tick * step).max(elapsed + (now-elapsed) / self.limits.cpu)
                };
                if tty.stopped() || tty.wait((next.min(duration)-now).max(0.0))? { break; }
            }
            drop(cache);
            drop(drawn);
            tty.write(LEAVE)?;
            alternate = false;
            if self.keep { self.still(tty)?; }
            Ok(())
        })();
        if syncing { let _ = tty.write(END); }
        if alternate { let _ = tty.write(LEAVE); }
        let _ = tty.write("\x1b[0m\x1b[?25h");
        result
    }
}

#[cfg(not(unix))]
pub fn windows_static(o: &Value) -> io::Result<()> {
    use std::io::Write;
    let size = (var("COLUMNS").parse().unwrap_or(80),var("LINES").parse().unwrap_or(24));
    io::stdout().write_all(Player::new(o).front(size).as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Fake { size: Size, time: f64, ticks: usize, case: &'static str, bytes: Vec<u8> }
    impl Terminal for Fake {
        fn size(&self) -> Size { self.size }
        fn now(&self) -> f64 { self.time }
        fn write(&mut self, s:&str) -> io::Result<()> {
            if self.case == "slow" && s.starts_with("\x1b[?2026h") { self.time += 0.02; }
            if self.case == "failure" && s.starts_with("\x1b[?2026h") {
                self.bytes.extend(b"\x1b[?2026h");
                return Err(io::Error::other("partial write"));
            }
            self.bytes.extend(s.as_bytes());
            Ok(())
        }
        fn wait(&mut self, seconds:f64) -> io::Result<bool> {
            // A resize signal interrupts even an indefinite wait.
            self.time += if self.case == "resize" { seconds.min(1.0/30.0) } else { seconds };
            self.ticks += 1;
            if self.case == "resize" {
                self.size = match self.ticks { 1 => (12,8), 2 => (26,16), _ => (32,20) };
            }
            Ok(self.case == "key" && self.ticks == 2)
        }
    }
    #[test]
    fn budget_and_deadline() {
        let options = crate::config::validate(serde_json::json!({
            "glyph":"sextant", "seconds_per_turn":1, "max_memory":16, "max_cpu":10
        })).unwrap();
        let p = Player::new(&options);
        let large = p.sprite((500,500)).unwrap();
        assert!(large.decoded_bytes() <= 16 << 20);
        assert!(large.width < select(500,500,None,Glyph::Sextant).unwrap().width);
        let mut tty = Fake {size:(32,20),time:0.0,ticks:0,case:"slow",bytes:vec![]};
        p.play(&mut tty).unwrap();
        assert_eq!(tty.ticks, 5);
        assert_eq!(tty.time, 1.0);
    }

    #[test]
    fn cached_frames_respect_budget() {
        let mut cache = RowCache::default();
        let first = cache.get(0, 100, 4096, || vec!["row".into()]);
        let second = cache.get(0, 100, 4096, || unreachable!());
        assert!(Rc::ptr_eq(&first, &second));
        cache.get(1, 100, 4096, || vec!["x".repeat(4096)]);
        assert!(cache.frames[1].is_none());
    }

    #[test]
    fn bag_colors_are_distinct_and_green_is_original() {
        let frame = |tint: &str| {
            let options = crate::config::validate(serde_json::json!({
                "color":"truecolor", "tint":tint
            })).unwrap();
            Player::new(&options).front((42,25))
        };
        let original = select(42,25,None,Glyph::Half).unwrap();
        let green = encode_rows(original, original.front, Glyph::Half, Color::Truecolor, Tint::None);
        assert_eq!(frame("green"), green.join("\n") + "\n");
        let frames: std::collections::HashSet<_> =
            ["green","yellow","red","gray"].map(frame).into_iter().collect();
        assert_eq!(frames.len(), 4);
    }

    #[test]
    fn playback_bytes() {
        let p = Player::new(&crate::config::validate(serde_json::json!({
            "seconds_per_turn":0.125,"color":"truecolor"
        })).unwrap());
        for (case, expected) in [
            ("normal", include_bytes!("../../../tests/golden/normal.ansi").as_slice()),
            ("resize", include_bytes!("../../../tests/golden/resize.ansi").as_slice()),
            ("key", include_bytes!("../../../tests/golden/key.ansi").as_slice()),
            ("failure", &[]),
        ] {
            let mut tty = Fake {size:(32,20),time:0.0,ticks:0,case,bytes:vec![]};
            let result = p.play(&mut tty);
            if case == "failure" {
                assert!(result.is_err());
                assert!(tty.bytes.ends_with(b"\x1b[?2026l\x1b[0m\x1b[?1049l\x1b[0m\x1b[?25h"));
            } else {
                result.unwrap();
                assert!(tty.bytes == expected, "{case} mismatch, {} vs {}",tty.bytes.len(),expected.len());
            }
        }
    }
}
