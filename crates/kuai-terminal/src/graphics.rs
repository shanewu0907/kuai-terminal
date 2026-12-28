//! Offline GIF playback for terminals with SIXEL support.
use crate::player::{Player, Size, Terminal};
use kuai_render::Tint;
use serde_json::Value;
use std::{fmt::Write, io};

const SOURCE: &[u8] = include_bytes!("../../../assets/skins/kuai/rotation.gif");
const W: usize = 320;
const H: usize = 378;
const N: usize = 100;
pub const DECODED: usize = (W * H + 768) * N;
const END: &str = "\x1b\\";
const RESTORE: &str = "\x1b[?2026l\x1b[?1049l\x1b[?25h";

struct Frame {
    palette: [[u8;3];256],
    pixels: Vec<u8>,
    transparent: u8,
}

fn decode(still: bool) -> io::Result<Vec<Frame>> {
    let bad = |e| io::Error::new(io::ErrorKind::InvalidData, e);
    let mut reader = gif::DecodeOptions::new().read_info(SOURCE).map_err(bad)?;
    let mut frames = Vec::new();
    while let Some(meta) = reader.next_frame_info().map_err(bad)? {
        // The bundled GIF is encoded as independent full-canvas frames.
        if (meta.width as usize, meta.height as usize, meta.left, meta.top) != (W,H,0,0)
            || frames.len() >= N {
            return Err(io::Error::other("Unexpected GIF layout"));
        }
        let transparent = meta.transparent.ok_or_else(|| io::Error::other("Missing GIF mask"))?;
        let mut palette = [[0;3];256];
        for (dst, rgb) in palette.iter_mut().zip(reader.palette().map_err(bad)?.chunks_exact(3)) {
            dst.copy_from_slice(rgb);
        }
        let mut pixels = vec![0;W*H];
        reader.read_into_buffer(&mut pixels).map_err(bad)?;
        frames.push(Frame { palette, pixels, transparent });
        if still { break; }
    }
    if frames.len() != if still { 1 } else { N } {
        return Err(io::Error::other("Incomplete GIF"));
    }
    Ok(frames)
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

fn sixel(out: &mut String, f: &Frame, index: usize, tint: Tint, (width,height): (usize,usize)) {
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
        let [r,g,b] = rgb.map(|v| (v as u16 * 100 + 127) / 255);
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
                if pixel == f.transparent { continue; }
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

pub fn play(tty: &mut impl Terminal, player: &Player, opts: &Value, still: bool) -> io::Result<()> {
    let frames = decode(still)?;
    let seconds = opts["seconds_per_turn"].as_f64().unwrap();
    let loops = opts["loops"].as_u64().unwrap();
    let duration = if loops == 0 { f64::INFINITY } else { seconds*loops as f64 };
    let step = (seconds/N as f64).max(1.0/player.limits.fps);
    let mut buf = String::new();
    let front = |tty: &mut dyn Terminal, buf: &mut String| {
        buf.clear();
        buf.push('\r');
        sixel(buf,&frames[0],0,player.tint,dimensions(tty.size(),opts));
        buf.push('\n');
        for line in &player.info { writeln!(buf,"{line}").unwrap(); }
        tty.write(buf)
    };
    if still { return front(tty,&mut buf); }
    let result = (|| {
        tty.write("\x1b[?1049h\x1b[2J\x1b[?25l")?;
        let start = tty.now();

        while !tty.stopped() {
            let elapsed = tty.now()-start;
            if elapsed >= duration { break; }
            let size = dimensions(tty.size(),opts);
            let i = ((elapsed / seconds * N as f64 + 1e-9) as usize) % N;
            let _ = tty.resized();
            buf.clear();
            // Wipe the previous silhouette inside the synchronized update.
            buf.push_str("\x1b[?2026h\x1b[H\x1b[2J");
            sixel(&mut buf,&frames[i],i,player.tint,size);
            buf.push_str("\x1b[?2026l");
            let encode = tty.now()-start-elapsed;
            tty.write(&buf)?;
            let now = tty.now()-start;
            // Waiting for SSH throughput is not CPU work. Skip missed
            // frames without multiplying network latency by the CPU limit.
            let next = (elapsed+step).max(elapsed+encode/player.limits.cpu);
            if tty.wait((next.min(duration)-now).max(0.0))? { break; }
        }
        Ok::<_,io::Error>(())
    })();
    if result.is_err() { let _ = tty.write(END); }
    let restore = tty.write(RESTORE);
    result?;
    restore?;
    if opts["keep"] == true { front(tty,&mut buf)?; }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn gif_layout_and_packets() {
        let frames = decode(false).unwrap();
        assert_eq!(frames.len(),100);
        for f in &frames {
            let clear = f.pixels.iter().filter(|&&p| p==f.transparent).count();
            assert!((W*H/4..W*H*95/100).contains(&clear));
            assert_eq!(f.pixels[0], f.transparent);
            assert_ne!(f.pixels[H/2*W+W/2],f.transparent);
        }
        let opts = crate::config::defaults();
        assert_eq!(dimensions((100,40),&opts),(W,H));
        assert_eq!(dimensions((80,24),&opts),(311,368));
        for i in [0,25,50,99] {
            let mut buf = String::new();
            sixel(&mut buf,&frames[i],i,Tint::None,(W,H));
            assert!(buf.starts_with("\x1bP0;1;0q\"1;1;320;378"));
            assert!(buf.ends_with(END) && buf.is_ascii());
        }
    }
}
