#![cfg_attr(not(unix), allow(dead_code))]
use crate::{graphics, motion::{Pose, Sequence}, perf::Limits};
use kuai_render::{select, encode_lit, Color, Glyph, Tint, Sprite};
#[cfg(test)]
use kuai_render::encode_rows;
use serde_json::Value;
use std::{env, io, fmt::Write, rc::Rc, sync::Arc};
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
    fn key(&mut self) -> io::Result<Vec<u8>> { Ok(Vec::new()) }
    fn resized(&self) -> bool { false }
    fn stopped(&self) -> bool { false }
}

fn var(key: &str) -> String { env::var(key).unwrap_or_default() }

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

// System information only uses SGR sequences for accents.
fn strip_sgr(text: &str) -> String {
    let mut parts = text.split("\x1b[");
    let mut plain = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        if let Some((_, rest)) = part.split_once('m') { plain.push_str(rest); }
    }
    plain
}

fn fit(text: &str, available: usize) -> String {
    use unicode_width::UnicodeWidthChar;
    let plain = strip_sgr(text);
    if plain.width() <= available { return text.to_owned(); }
    let mut clipped = String::new();
    let mut width = 0;
    for c in plain.chars() {
        width += c.width().unwrap_or(0);
        if width >= available { break; }
        clipped.push(c);
    }
    clipped.push('…');
    clipped
}

pub struct Player {
    glyph: Glyph,
    color: Color,
    pub(crate) tint: Tint,
    height: Option<u16>,
    info: Vec<String>,
    info_layout: String,
    sequence: Sequence,
    moving: bool,
    pub(crate) theme: Option<Arc<Vec<graphics::Frame>>>,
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
        let tint = crate::tint::Choice::parse(o["tint"].as_str().unwrap_or("green"))
            .expect("validated tint").resolve();
        let glyph = match o["glyph"].as_str() {
            Some("auto") if matches!(tint, Tint::Custom(_) | Tint::Rainbow | Tint::Breathing | Tint::Cycle)
                => Glyph::Quadrant,
            Some("quadrant") => Glyph::Quadrant,
            Some("sextant") => Glyph::Sextant,
            _ => Glyph::Half,
        };
        let color = color(o["color"].as_str().unwrap());
        let animation = o["animation"].as_str().unwrap_or("spin");
        Self {
            tint,
            glyph, color,
            height: if o["size_mode"] == "fixed" { o["height"].as_u64().map(|n| n as u16) } else { None },
            info: crate::system_info::lines(o, color != Color::Mono),
            info_layout: o["layout"].as_str().unwrap_or("side").to_owned(),
            sequence: Sequence::new(animation),
            moving: animation.split(',').any(|mode| matches!(mode, "bounce" | "shake" | "fade" | "random")),
            theme: graphics::selected_theme(),
            seconds: o["seconds_per_turn"].as_f64().unwrap(),
            loops: o["loops"].as_u64().unwrap(),
            keep: o["keep"] == true,
            limits: Limits::new(o),
        }
    }

    pub(crate) fn padding(&self) -> Size { self.sequence.padding() }

    pub(crate) fn pose(&self, elapsed: f64, count: usize) -> Pose {
        self.sequence.at(elapsed.max(0.0) / self.seconds, count)
    }

    pub(crate) fn step(&self, count: usize) -> f64 {
        let ticks = if self.moving { count.max(100) } else { count };
        (self.seconds / ticks as f64).max(1.0 / self.limits.fps)
    }

    pub(crate) fn duration(&self) -> f64 {
        if self.loops == 0 { f64::INFINITY }
        else { self.seconds * self.sequence.count() as f64 * self.loops as f64 }
    }

    pub(crate) fn info_side(&self, width: usize, height: usize, cols: u16) -> bool {
        !self.info.is_empty() && self.info_layout == "side" && self.info.len() <= height &&
            self.info.iter().all(|line| width + 3 + strip_sgr(line).width() <= cols as usize)
    }

    pub(crate) fn info_below(&self, cols: u16) -> Vec<String> {
        let available = cols.saturating_sub(1) as usize;
        if available == 0 { return Vec::new(); }
        if self.info_layout != "compact" {
            return self.info.iter().map(|line| fit(line, available)).collect();
        }
        let mut rows: Vec<String> = Vec::new();
        let mut width = 0;
        for line in &self.info {
            let line = fit(line, available);
            let line_width = strip_sgr(&line).width();
            if let Some(last) = rows.last_mut().filter(|_| width + 3 + line_width <= available) {
                last.push_str("   ");
                last.push_str(&line);
                width += 3 + line_width;
            } else {
                rows.push(line);
                width = line_width;
            }
        }
        rows
    }

    pub(crate) fn info_lines(&self) -> &[String] { &self.info }

    fn stride(&self) -> (usize, usize) {
        (if self.glyph == Glyph::Half { 1 } else { 2 },
         if self.glyph == Glyph::Sextant { 3 } else { 2 })
    }

    fn decoded_bytes(&self, sprite: &Sprite) -> usize {
        self.theme.as_ref().map_or_else(|| sprite.decoded_bytes(), |frames| graphics::decoded_bytes(frames.len()))
    }

    fn choose(&self, (cols, rows): Size) -> Option<&'static Sprite> {
        let mut height = self.height;
        loop {
            let sprite = select(cols, rows, height, self.glyph)?;
            if self.decoded_bytes(sprite) <= self.limits.bytes { return Some(sprite); }
            let next = (sprite.height / self.stride().1).checked_sub(1)?;
            if next == 0 { return None; }
            height = Some(next as u16);
        }
    }

    pub fn sprite(&self, size: Size) -> Option<&'static Sprite> {
        self.sprite_for(size, self.padding())
    }

    fn sprite_for(&self, (cols, rows): Size, (horizontal, vertical): Size) -> Option<&'static Sprite> {
        let art = (cols.saturating_sub(horizontal), rows.saturating_sub(vertical));
        let sprite = self.choose(art)?;
        if self.info.is_empty() || self.info_side(sprite.width / self.stride().0 + horizontal as usize,
            sprite.height / self.stride().1 + vertical as usize, cols) {
            return Some(sprite);
        }
        let info_height = self.info_below(cols).len() as u16;
        self.choose((art.0, art.1.saturating_sub(info_height))).or(Some(sprite))
    }

    fn count(&self, sprite: &Sprite) -> usize {
        self.theme.as_ref().map_or(sprite.frames, |frames| frames.len())
    }

    fn first(&self, sprite: &Sprite) -> usize { if self.theme.is_some() { 0 } else { sprite.front } }

    fn lines(&self, sprite: &Sprite, pose: Pose, size: Size, pad: Size) -> Vec<String> {
        let (cols, height) = size;
        let mut rows = if let Some(frames) = &self.theme {
            graphics::rows(frames, sprite, pose, self.glyph, self.color, self.tint)
        } else {
            encode_lit(sprite, pose.frame, self.glyph, self.color, self.tint, pose.light)
        };
        let width = sprite.width / self.stride().0 + pad.0 as usize;
        if pose.x > 0 {
            let prefix = " ".repeat(pose.x);
            for row in &mut rows { row.insert_str(0, &prefix); }
        }
        if pad.1 > 0 {
            let art_height = rows.len();
            rows.splice(..0, std::iter::repeat_n(String::new(), pose.y));
            rows.resize(art_height + pad.1 as usize, String::new());
        }
        if self.info_side(width, rows.len(), cols) {
            let offset = (rows.len() - self.info.len()) / 2;
            for (row, text) in rows[offset..].iter_mut().zip(&self.info) {
                let gap = if row.is_empty() { width + 2 } else { pad.0 as usize - pose.x + 2 };
                row.extend(std::iter::repeat_n(' ', gap));
                row.push_str(text);
            }
        } else {
            let space = (height as usize).saturating_sub(rows.len() + 1);
            rows.extend(self.info_below(cols).into_iter().take(space));
        }
        rows
    }

    fn fallback(&self, size: Size) -> Vec<String> {
        let mut rows = vec!["Kuai Kuai".into()];
        rows.extend(self.info_below(size.0).into_iter().take(size.1.saturating_sub(2) as usize));
        rows
    }

    pub fn preview(&self, size: Size, elapsed: f64) -> Vec<String> {
        let Some(sprite) = self.sprite(size) else { return self.fallback(size); };
        let count = self.count(sprite);
        let mut pose = self.pose(elapsed, count);
        pose.frame = (self.first(sprite) + pose.frame) % count;
        self.lines(sprite, pose, size, self.padding())
    }

    fn front(&self, size: Size) -> String {
        let rows = self.sprite_for(size, (0,0)).map_or_else(|| self.fallback(size), |sprite| {
            self.lines(sprite, Pose { frame: self.first(sprite), x: 0, y: 0, light: 255 }, size, (0,0))
        });
        rows.join("\n") + "\n"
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
        let step = self.step(self.count(initial));
        let duration = self.duration();
        let pad = self.padding();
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
                    let count = self.count(s);
                    let mut pose = self.pose(elapsed, count);
                    pose.frame = (self.first(s) + pose.frame) % count;
                    let lines = if self.moving {
                        Rc::new(self.lines(s, pose, size, pad))
                    } else {
                        let budget = if self.loops == 1 && self.sequence.count() == 1 { 0 }
                                     else { self.limits.bytes - self.decoded_bytes(s) };
                        cache.get(pose.frame, count, budget, || self.lines(s, pose, size, pad))
                    };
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
            ["green","yellow","red","gray","blue","purple","pink","orange","white","black",
             "rainbow","cycle","breathing"].map(frame).into_iter().collect();
        assert_eq!(frames.len(), 13);
        assert_eq!(frame("pink"), frame("#ff69B4"));
        assert_eq!(frame("pink"), frame("255,105,180"));
    }

    #[test]
    fn back_keeps_original_print_at_the_same_resolution() {
        for glyph in ["auto", "half", "quadrant", "sextant"] {
            for mode in ["truecolor","256","mono"] {
                let settings = crate::config::validate(serde_json::json!({
                    "tint":"rainbow", "glyph":glyph, "color":mode
                })).unwrap();
                let p = Player::new(&settings);
                if glyph == "auto" { assert_eq!(p.glyph, Glyph::Quadrant); }
                if glyph == "half" { assert_eq!(p.glyph, Glyph::Half); }
                let sprite = p.sprite((80,24)).unwrap();
                for frame in [30,40,50,60,70] {
                    let plain = encode_rows(sprite, frame, p.glyph, p.color, Tint::None);
                    assert_eq!(p.lines(sprite, Pose { frame, x: 0, y: 0, light: 255 }, (80,24), (0,0)), plain);
                }
            }
        }
    }

    #[test]
    fn effects_respect_terminal_color_and_resource_limits() {
        for effect in ["rainbow","cycle","breathing"] {
            for mode in ["mono","256","truecolor"] {
                let p = Player::new(&crate::config::validate(serde_json::json!({
                    "color":mode, "tint":effect, "max_memory":16, "seconds_per_turn":1,
                    "loops":2, "fps":10, "keep":false
                })).unwrap());
                let mut tty = Fake {size:(42,25),time:0.0,ticks:0,case:"normal",bytes:vec![]};
                p.play(&mut tty).unwrap();
                let output = String::from_utf8(tty.bytes).unwrap();
                assert_eq!(tty.ticks, 20);
                assert_eq!(output.contains("\x1b[38;2;"), mode=="truecolor");
                assert_eq!(output.contains("\x1b[38;5;"), mode=="256");
                if mode=="mono" {
                    assert!(!p.front((42,25)).contains('\x1b'));
                }
            }
        }
    }

    #[test]
    fn playlist_duration_and_preview() {
        let options = crate::config::validate(serde_json::json!({
            "animation": "shake,reverse,fade", "loops": 2, "seconds_per_turn": 1,
            "keep": false, "color": "truecolor"
        })).unwrap();
        let player = Player::new(&options);
        assert_eq!(player.duration(), 6.0);
        assert_ne!(player.preview((42,25), 0.125), player.preview((42,25), 0.375));
        let reverse = player.preview((42,25), 1.25);
        let faded = player.preview((42,25), 2.0);
        assert_ne!(reverse, faded);
        assert_eq!(reverse.len(), faded.len());
        let mut tty = Fake { size:(42,25), time:0.0, ticks:0, case:"normal", bytes:vec![] };
        player.play(&mut tty).unwrap();
        assert_eq!(tty.time, 6.0);
    }

    #[test]
    fn info_layout_fits_visible_columns() {
        let options = crate::config::defaults();
        let mut player = Player::new(&options);
        player.info = vec!["\x1b[36mOS\x1b[0m  Test".into(), "RAM  16".into()];
        assert!(player.info_side(12, 4, 23));
        assert!(!player.info_side(12, 4, 22));
        player.info_layout = "compact".into();
        assert_eq!(player.info_below(20).len(), 1);
        assert_eq!(player.info_below(9).len(), 2);
        assert_eq!(player.info_below(5), ["OS …", "RAM…"]);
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
