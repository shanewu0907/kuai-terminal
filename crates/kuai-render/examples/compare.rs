//! Reproduce the README comparison against the archived Python renderer.
use kuai_render::{Color, Glyph, Tint, encode_rows, select};
use std::time::Instant;
use sha2::{Digest, Sha256};

fn main() {
    let sprite = select(109, 66, None, Glyph::Quadrant).unwrap();
    let mut times = Vec::new();
    for _ in 0..3 {
        let start = Instant::now();
        let frames: Vec<_> = (0..100).map(|i|
            encode_rows(sprite, i, Glyph::Quadrant, Color::Truecolor, Tint::None).join("\n")
        ).collect();
        times.push(start.elapsed().as_secs_f64() * 1000.0);
        let mut hash = Sha256::new();
        for frame in frames { hash.update(frame.as_bytes()); }
        println!("{:x}", hash.finalize());
    }
    println!("Rust ms per 100 frames: {times:?}");
}
