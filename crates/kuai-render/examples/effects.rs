//! Stream one turn of the three effects as side-by-side BGRA frames.
use kuai_render::{DESKTOP, Tint, to_bgra};
use std::io::{self, Write};

fn main() -> io::Result<()> {
    let sprite = &DESKTOP;
    let stride = sprite.width * 4;
    let mut out = io::stdout().lock();
    eprintln!("{}x{}, {} frames", sprite.width * 3, sprite.height, sprite.frames);
    for index in 0..sprite.frames {
        let frame = (sprite.front + index) % sprite.frames;
        let bags = [Tint::Rainbow, Tint::Breathing, Tint::Cycle]
            .map(|tint| to_bgra(sprite, frame, tint, 1.0));
        for y in 0..sprite.height {
            for bag in &bags {
                out.write_all(&bag.data[y * stride..(y + 1) * stride])?;
            }
        }
    }
    Ok(())
}
