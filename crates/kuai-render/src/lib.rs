//! Embedded sprite data and pure frame rendering.
mod bitmap;
mod rows;

pub use bitmap::{Bitmap, to_bgra};
pub use rows::{encode_lit, encode_pixels, encode_rows};
use flate2::read::GzDecoder;
use std::{cell::RefCell, io::Read, rc::Rc};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Glyph { Half, Quadrant, Sextant }
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Color { Truecolor, Ansi256, Mono }
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tint { None, Yellow, Red, Gray, Custom([u8; 3]), Blend([u8; 3], u8), Rainbow, Breathing, Cycle }

type Rgb = [u8; 3];

pub struct Sprite {
    pub width: usize,
    pub height: usize,
    pub frames: usize,
    pub front: usize,
    rgb: &'static [u8],
    mask: Option<&'static [u8]>,
}

include!(concat!(env!("OUT_DIR"), "/sprites.rs"));

struct Pixels {
    source: &'static [u8],
    rgb: Vec<u8>,
    mask: Option<Vec<u8>>,
}

fn inflate(data: &[u8], len: usize) -> Vec<u8> {
    let mut out = vec![0; len];
    let mut decoder = GzDecoder::new(data);
    decoder.read_exact(&mut out).unwrap();
    assert_eq!(decoder.read(&mut [0]).unwrap(), 0, "Unexpected sprite data length");
    out
}

impl Sprite {
    pub fn decoded_bytes(&self) -> usize {
        self.width * self.height * self.frames * (3 + usize::from(self.mask.is_some()))
    }

    fn frame(&self, frame: usize) -> Frame {
        // Keep only the active size. Release it before inflating a replacement.
        thread_local! {
            static ACTIVE: RefCell<Option<Rc<Pixels>>> = const { RefCell::new(None) };
        }
        assert!(frame < self.frames);
        let area = self.width * self.height;
        let len = area * self.frames;
        let pixels = ACTIVE.with_borrow_mut(|active| {
            if active.as_ref().is_some_and(|p| !std::ptr::eq(p.source, self.rgb)) {
                *active = None;
            }
            active.get_or_insert_with(|| Rc::new(Pixels {
                source: self.rgb,
                rgb: inflate(self.rgb, len * 3),
                mask: self.mask.map(|mask| inflate(mask, len)),
            })).clone()
        });
        Frame { pixels, start: area * frame }
    }
}

struct Frame {
    pixels: Rc<Pixels>,
    start: usize,
}

impl Frame {
    fn pixel(&self, i: usize, tint: Tint) -> (Rgb, u8) {
        let i = self.start + i;
        let rgb = self.pixels.rgb[3*i..3*i+3].try_into().unwrap();
        (tint.apply(rgb), self.pixels.mask.as_ref().map_or(255, |m| m[i]))
    }
}

impl Glyph {
    fn grid(self) -> (usize, usize) {
        match self {
            Self::Half => (1, 2),
            Self::Quadrant => (2, 2),
            Self::Sextant => (2, 3),
        }
    }
}

pub fn select(cols: u16, rows: u16, height: Option<u16>, glyph: Glyph) -> Option<&'static Sprite> {
    let (sx, sy) = glyph.grid();
    let available = rows.saturating_sub(2);
    let limit = height.filter(|&h| h > 0).unwrap_or(available).min(available);
    VARIANTS.iter().filter(|(g, s)| {
        *g == glyph && s.width / sx < cols as usize && s.height / sy <= limit as usize
    }).max_by_key(|(_, s)| (s.height / sy, s.width / sx)).map(|(_, s)| s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selection_boundaries() {
        assert_eq!(VARIANTS.len(), 39);
        for &(g, ref s) in &VARIANTS {
            let (sx, sy) = g.grid();
            let (w, h) = ((s.width / sx) as u16, (s.height / sy) as u16);
            let picks = |cols, rows, limit| select(cols, rows, limit, g)
                .is_some_and(|chosen| std::ptr::eq(chosen, s));
            assert!(picks(w+1, h+2, None));
            assert!(picks(500, 500, Some(h)));
            assert!(!picks(w, h+2, None));
            assert!(!picks(w+1, h+1, Some(h)));
            assert!(!picks(w+1, h+2, Some(h-1)));
            assert!(select(500, 1, None, g).is_none());
        }
    }
}
