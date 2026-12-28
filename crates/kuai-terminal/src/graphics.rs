//! Offline GIF playback for terminals with SIXEL support.
use crate::{motion::Pose, player::{Player, Size, Terminal}};
use kuai_render::{Color, Glyph, Sprite, Tint, encode_pixels};
use serde_json::Value;
use std::{fmt::Write, io, sync::{Arc, Mutex, OnceLock}};

const SOURCE: &[u8] = include_bytes!("../../../assets/skins/kuai/rotation.gif");
const W: usize = 320;
const H: usize = 378;
const N: usize = 100;
pub const DECODED: usize = decoded_bytes(N);

pub const fn decoded_bytes(count: usize) -> usize { (W * H + 768) * count }
const END: &str = "\x1b\\";
const RESTORE: &str = "\x1b[?2026l\x1b[?1049l\x1b[?25h";

pub(crate) struct Frame {
    palette: [[u8;3];256],
    pixels: Vec<u8>,
    transparent: Option<u8>,
}

fn decode(source: &[u8], still: bool, builtin: bool) -> io::Result<Vec<Frame>> {
    let bad = |e| io::Error::new(io::ErrorKind::InvalidData, e);
    let mut reader = gif::DecodeOptions::new().read_info(source).map_err(bad)?;
    if (reader.width() as usize, reader.height() as usize) != (W,H) {
        return Err(io::Error::other("Unexpected GIF canvas"));
    }
    let mut frames = Vec::new();
    while let Some(meta) = reader.next_frame_info().map_err(bad)? {
        // The bundled GIF is encoded as independent full-canvas frames.
        if (meta.width as usize, meta.height as usize, meta.left, meta.top) != (W,H,0,0)
            || frames.len() >= N {
            return Err(io::Error::other("Unexpected GIF layout"));
        }
        let transparent = meta.transparent;
        if builtin && transparent.is_none() {
            return Err(io::Error::other("Missing GIF mask"));
        }
        let mut palette = [[0;3];256];
        for (dst, rgb) in palette.iter_mut().zip(reader.palette().map_err(bad)?.chunks_exact(3)) {
            dst.copy_from_slice(rgb);
        }
        let mut pixels = vec![0;W*H];
        reader.read_into_buffer(&mut pixels).map_err(bad)?;
        frames.push(Frame { palette, pixels, transparent });
        if still { break; }
    }
    if frames.is_empty() || (builtin && !still && frames.len() != N) {
        return Err(io::Error::other("Incomplete GIF"));
    }
    Ok(frames)
}

static THEME: OnceLock<Mutex<Option<Arc<Vec<Frame>>>>> = OnceLock::new();

pub fn select_theme(name: &str) -> Result<(), String> {
    let frames = if name == "builtin" {
        None
    } else {
        let bytes = crate::theme::load(name)?;
        Some(Arc::new(decode(&bytes, false, false).map_err(|e| format!("{name}: {e}"))?))
    };
    *THEME.get_or_init(Mutex::default).lock().map_err(|e| e.to_string())? = frames;
    Ok(())
}

pub(crate) fn selected_theme() -> Option<Arc<Vec<Frame>>> {
    THEME.get()?.lock().ok()?.clone()
}

pub(crate) fn rows(frames: &[Frame], sprite: &Sprite, pose: Pose, glyph: Glyph, color: Color, tint: Tint) -> Vec<String> {
    let frame = &frames[pose.frame];
    let tint_frame = (sprite.front + pose.frame * sprite.frames / frames.len()) % sprite.frames;
    encode_pixels(sprite, tint_frame, glyph, color, tint, pose.light, |i| {
        let x = (2 * (i % sprite.width) + 1) * W / (2 * sprite.width);
        let y = (2 * (i / sprite.width) + 1) * H / (2 * sprite.height);
        let pixel = frame.pixels[y * W + x];
        (frame.palette[pixel as usize], if Some(pixel) == frame.transparent { 0 } else { 255 })
    })
}

fn dimensions((cols, rows): Size, opts: &Value) -> (usize, usize) {
    // SSH often reports only cells. Reserve a row for the cursor.
    let rows = if opts["size_mode"] == "fixed" {
        rows.saturating_sub(1).min(opts["height"].as_u64().unwrap_or(90) as u16)
    } else { rows.saturating_sub(1) };
    let h = H.min(rows as usize * 16).min(cols.saturating_sub(1) as usize * 8 * H / W);
    (W * h / H, h)
}

fn repeat(out: &mut String, count: usize, byte: u8) {
    let c = (byte+63) as char;
    if count > 3 { write!(out,"!{count}{c}").unwrap(); }
    else { out.extend(std::iter::repeat_n(c,count)); }
}

fn sixel(out: &mut String, f: &Frame, index: usize, tint: Tint, light: u8, (width,height): (usize,usize)) {
    if width == 0 || height == 0 { return; }
    write!(out,"\x1bP0;1;0q\"1;1;{width};{height}").unwrap();
    // Only a spatial gradient needs a different palette at each scanline.
    // For that case use a fixed color cube and remap the original indices.
    let gradient = tint == Tint::Rainbow && !(28..=72).contains(&index);
    for (i, &rgb) in f.palette.iter().enumerate() {
        let rgb = if gradient {
            if i >= 216 { break; }
            [(i/36) as u8*51, (i/6%6) as u8*51, (i%6) as u8*51]
        } else { tint.image_color(index,0,H,rgb) };
        let [r,g,b] = rgb.map(|v| {
            let value = (v as u16 * light as u16 + 127) / 255;
            (value * 100 + 127) / 255
        });
        write!(out,"#{i};2;{r};{g};{b}").unwrap();
    }
    let mut bits = vec![[0u8;W];256];
    let mut map: [u8;256] = std::array::from_fn(|i| i as u8);
    let xs: Vec<_> = (0..width).map(|x| (2*x+1)*W/(2*width)).collect();
    for y in (0..height).step_by(6) {
        if y > 0 { out.push('-'); }
        let mut left = [W;256];
        let mut right = [0usize;256];
        // A SIXEL band shares one gradient lookup table. Map only
        // colors that are present in the six visible scanlines.
        let mut mapped = [false;256];
        let middle = (y+3).min(height-1)*H/height;
        for dy in 0..6.min(height-y) {
            let sy = (2*(y+dy)+1)*H/(2*height);
            for (x,&sx) in xs.iter().enumerate() {
                let pixel = f.pixels[sy*W+sx];
                if Some(pixel) == f.transparent { continue; }
                let p = pixel as usize;
                if gradient && !mapped[p] {
                    let [r,g,b] = tint.image_color(index,middle,H,f.palette[p])
                        .map(|v| ((v as u16+25)/51) as u8);
                    map[p] = 36*r+6*g+b;
                    mapped[p] = true;
                }
                let c = map[p] as usize;
                bits[c][x] |= 1 << dy;
                left[c] = left[c].min(x);
                right[c] = right[c].max(x+1);
            }
        }
        for c in 0..256 {
            if left[c] == W { continue; }
            write!(out,"$#{c}").unwrap();
            repeat(out,left[c],0);
            let mut x = left[c];
            while x < right[c] {
                let start = x;
                let code = bits[c][x];
                while x < right[c] && bits[c][x] == code { x+=1; }
                repeat(out,x-start,code);
            }
            bits[c][left[c]..right[c]].fill(0);
        }
    }
    out.push_str(END);
}

const CELL_WIDTH: usize = 8;
const CELL_HEIGHT: usize = 16;

struct Canvas {
    pixels: (usize, usize),
    cols: usize,
    rows: usize,
    side: bool,
    below: Vec<String>,
}

fn canvas(size: Size, opts: &Value, player: &Player, padded: bool) -> Canvas {
    let (x, y) = if padded { player.padding() } else { (0, 0) };
    let available = (size.0.saturating_sub(x), size.1.saturating_sub(y));
    let mut pixels = dimensions(available, opts);
    let cols = pixels.0.div_ceil(CELL_WIDTH) + x as usize;
    let rows = pixels.1.div_ceil(CELL_HEIGHT) + y as usize;
    let side = player.info_side(cols, rows, size.0);
    let mut below = if side { Vec::new() } else { player.info_below(size.0) };
    if !below.is_empty() {
        let art = dimensions((available.0, available.1.saturating_sub(below.len() as u16)), opts);
        if art.0 > 0 && art.1 > 0 { pixels = art; }
        below.truncate((available.1 as usize).saturating_sub(pixels.1.div_ceil(CELL_HEIGHT) + 1));
    }
    Canvas { pixels, cols, rows: pixels.1.div_ceil(CELL_HEIGHT) + y as usize, side, below }
}

pub fn play(tty: &mut impl Terminal, player: &Player, opts: &Value, still: bool) -> io::Result<()> {
    let builtin;
    let frames = if let Some(theme) = &player.theme {
        theme.as_slice()
    } else {
        builtin = decode(SOURCE, still, true)?;
        builtin.as_slice()
    };
    let duration = player.duration();
    let step = player.step(frames.len());
    let mut buf = String::new();
    let front = |tty: &mut dyn Terminal, buf: &mut String| {
        let size = tty.size();
        let canvas = canvas(size, opts, player, false);
        buf.clear();
        buf.push('\r');
        if canvas.pixels.0 == 0 || canvas.pixels.1 == 0 {
            buf.push_str("Kuai Kuai");
        } else if canvas.side {
            // Reserve space so the image and text can share the same origin
            // even when the shell is at the bottom of the scroll region.
            buf.extend(std::iter::repeat_n('\n', canvas.rows));
            write!(buf, "\x1b[{}A\r\x1b7", canvas.rows).unwrap();
            sixel(buf, &frames[0], 0, player.tint, 255, canvas.pixels);
            buf.push_str("\x1b8\r");
            let info = player.info_lines();
            let top = (canvas.rows - info.len()) / 2;
            if top > 0 { write!(buf, "\x1b[{top}B").unwrap(); }
            for (i, line) in info.iter().enumerate() {
                if i > 0 { buf.push_str("\x1b[B\r"); }
                write!(buf, "\x1b[{}C{line}", canvas.cols + 2).unwrap();
            }
            let remaining = canvas.rows + 1 - top - info.len();
            write!(buf, "\x1b[{remaining}B\r").unwrap();
            return tty.write(buf);
        } else {
            sixel(buf, &frames[0], 0, player.tint, 255, canvas.pixels);
        }
        buf.push('\n');
        for line in canvas.below { writeln!(buf, "{line}").unwrap(); }
        tty.write(buf)
    };
    if still { return front(tty, &mut buf); }
    let result = (|| {
        tty.write("\x1b[?1049h\x1b[2J\x1b[?25l")?;
        let start = tty.now();
        while !tty.stopped() {
            let elapsed = tty.now() - start;
            if elapsed >= duration { break; }
            let canvas = canvas(tty.size(), opts, player, true);
            let pose = player.pose(elapsed, frames.len());
            let _ = tty.resized();
            buf.clear();
            // Wipe the previous silhouette inside the synchronized update.
            buf.push_str("\x1b[?2026h\x1b[H\x1b[2J");
            if pose.x > 0 || pose.y > 0 {
                write!(buf, "\x1b[{};{}H", pose.y + 1, pose.x + 1).unwrap();
            }
            let tint_frame = pose.frame * N / frames.len();
            if canvas.pixels.0 == 0 || canvas.pixels.1 == 0 {
                buf.push_str("Kuai Kuai");
            } else {
                sixel(&mut buf, &frames[pose.frame], tint_frame, player.tint, pose.light, canvas.pixels);
            }
            if canvas.side {
                let info = player.info_lines();
                let start = (canvas.rows - info.len()) / 2 + 1;
                for (i, line) in info.iter().enumerate() {
                    write!(buf, "\x1b[{};{}H{line}", start + i, canvas.cols + 3).unwrap();
                }
            } else {
                for (i, line) in canvas.below.iter().enumerate() {
                    write!(buf, "\x1b[{};1H{line}", canvas.rows.max(1) + i + 1).unwrap();
                }
            }
            buf.push_str("\x1b[?2026l");
            let encode = tty.now() - start - elapsed;
            tty.write(&buf)?;
            let now = tty.now() - start;
            // Slow terminal writes already advance the playback clock.
            let next = (elapsed + step).max(elapsed + encode / player.limits.cpu);
            if tty.wait((next.min(duration) - now).max(0.0))? { break; }
        }
        Ok::<_, io::Error>(())
    })();
    if result.is_err() { let _ = tty.write(END); }
    let restore = tty.write(RESTORE);
    result?;
    restore?;
    if opts["keep"] == true { front(tty, &mut buf)?; }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn opaque_custom_frame_draws_and_fades() {
        use gif::{Encoder, Frame as GifFrame};
        let mut bytes = Vec::new();
        {
            let mut encoder = Encoder::new(&mut bytes, W as u16, H as u16, &[0,0,0,255,255,255]).unwrap();
            let frame = GifFrame {
                width: W as u16,
                height: H as u16,
                buffer: vec![1; W * H].into(),
                ..Default::default()
            };
            encoder.write_frame(&frame).unwrap();
        }
        let frames = decode(&bytes, false, false).unwrap();
        assert_eq!(frames.len(), 1);
        assert_eq!(frames[0].transparent, None);
        let sprite = kuai_render::select(80, 24, None, Glyph::Half).unwrap();
        let pose = Pose { frame: 0, x: 0, y: 0, light: 255 };
        let visible = rows(&frames, sprite, pose, Glyph::Half, Color::Mono, Tint::None);
        let dark = rows(&frames, sprite, Pose { light: 0, ..pose }, Glyph::Half, Color::Mono, Tint::None);
        assert!(visible.iter().all(|line| line.starts_with('@')));
        assert!(dark.iter().all(|line| line.trim().is_empty()));
        let mut buf = String::new();
        sixel(&mut buf, &frames[0], 0, Tint::None, 0, (W,H));
        assert!(buf.contains("#1;2;0;0;0"));
        assert!(buf.contains("$#1!320~"));
    }

    #[test]
    fn gif_layout_and_packets() {
        let frames = decode(SOURCE, false, true).unwrap();
        assert_eq!(frames.len(),100);
        for f in &frames {
            let clear = f.pixels.iter().filter(|&&p| Some(p)==f.transparent).count();
            assert!((W*H/4..W*H*95/100).contains(&clear));
            assert_eq!(Some(f.pixels[0]), f.transparent);
            assert_ne!(Some(f.pixels[H/2*W+W/2]),f.transparent);
        }
        let opts = crate::config::defaults();
        assert_eq!(dimensions((100,40),&opts),(W,H));
        assert_eq!(dimensions((80,24),&opts),(311,368));
        for i in [0,25,50,99] {
            let mut buf = String::new();
            sixel(&mut buf,&frames[i],i,Tint::None,255,(W,H));
            assert!(buf.starts_with("\x1bP0;1;0q\"1;1;320;378"));
            assert!(buf.ends_with(END) && buf.is_ascii());
        }
    }
}
