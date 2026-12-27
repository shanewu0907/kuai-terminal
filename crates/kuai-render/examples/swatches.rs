//! Write the four real front frames side by side as raw premultiplied BGRA.
use kuai_render::{DESKTOP, Tint, to_bgra};
use std::io::{self, Write};

fn main() -> io::Result<()> {
    let frames = [Tint::None, Tint::Yellow, Tint::Red, Tint::Gray]
        .map(|t| to_bgra(&DESKTOP, DESKTOP.front, t, 1.0));
    let stride = DESKTOP.width * 4;
    let mut out = io::stdout().lock();
    for y in 0..DESKTOP.height {
        for frame in &frames {
            out.write_all(&frame.data[y*stride..(y+1)*stride])?;
        }
    }
    Ok(())
}
