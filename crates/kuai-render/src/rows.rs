use crate::{Color, Glyph, Rgb, Sprite, Tint};
use std::fmt::Write;

// Match Python 3.12 sum() on finite floating-point inputs.
fn compensated(values: impl IntoIterator<Item = f64>) -> f64 {
    let (mut sum, mut correction) = (0.0_f64, 0.0);
    for value in values {
        let next = sum + value;
        correction += if sum.abs() >= value.abs() {
            (sum - next) + value
        } else {
            (value - next) + sum
        };
        sum = next;
    }
    sum + correction
}

const LEVELS: [u8; 6] = [0, 95, 135, 175, 215, 255];

fn palette(index: u8) -> Rgb {
    if index >= 232 {
        [8 + (index - 232) * 10; 3]
    } else {
        let n = (index - 16) as usize;
        [LEVELS[n/36], LEVELS[n/6%6], LEVELS[n%6]]
    }
}

fn to_256(rgb: [f64; 3]) -> u8 {
    // Exact midpoints go to the lower cube level.
    let [r,g,b] = rgb.map(|v| [47.5,115.0,155.0,195.0,235.0].partition_point(|&x| x < v) as u8);
    let cube = 16 + 36*r + 6*g + b;
    let gray = 232 + ((compensated(rgb) / 3.0 - 8.0) / 10.0).round_ties_even().clamp(0.0,23.0) as u8;
    let distance = |index| compensated(palette(index).into_iter().zip(rgb)
        .map(|(p,q)| (p as f64 - q).powi(2)));
    if distance(gray) < distance(cube) { gray } else { cube }
}

fn block(bits: usize, glyph: Glyph) -> char {
    match glyph {
        Glyph::Half => [' ', '▀', '▄', '█'][bits],
        Glyph::Quadrant => " ▘▝▀▖▌▞▛▗▚▐▜▄▙▟█".chars().nth(bits).unwrap(),
        Glyph::Sextant => match bits {
            0 => ' ', 21 => '▌', 42 => '▐', 63 => '█',
            _ => char::from_u32(0x1fb00 + bits as u32 - 1
                - u32::from(bits > 21) - u32::from(bits > 42)).unwrap(),
        }
    }
}

type Sum = [i64; 3];

fn center(total: Sum, count: i64, mode: Color) -> (Rgb, i64) {
    if count == 0 { return ([0; 3], 0); }
    let mean = total.map(|v| v as f64 / count as f64);
    let rgb = if mode == Color::Ansi256 {
        palette(to_256(mean))
    } else {
        mean.map(|v| v.round_ties_even() as u8)
    };
    let error = total.into_iter().zip(rgb).map(|(s, c)| {
        let c = c as i64;
        count*c*c - 2*s*c
    }).sum();
    (rgb, error)
}

fn partition(colors: &[Rgb], coverage: usize, mode: Color) -> (usize, Option<Rgb>, Option<Rgb>) {
    if coverage == 0 { return (0, None, None); }
    let full = (1 << colors.len()) - 1;
    if coverage != full {
        let mut total = [0; 3];
        for (i, color) in colors.iter().enumerate() {
            if coverage & (1 << i) != 0 {
                for c in 0..3 { total[c] += color[c] as i64; }
            }
        }
        return (coverage, Some(center(total, coverage.count_ones() as i64, mode).0), None);
    }
    if colors.len() == 2 { return (1, Some(colors[0]), Some(colors[1])); }

    let mut sums = [[0; 3]; 64];
    for bits in 1..=full {
        let old = bits & (bits-1);
        let color = colors[bits.trailing_zeros() as usize];
        for c in 0..3 { sums[bits][c] = sums[old][c] + color[c] as i64; }
    }
    let group = |bits: usize| center(sums[bits], bits.count_ones() as i64, mode);
    let mut best = (i64::MAX, 0, None, None);
    // Pixel zero anchors the foreground. Keep the first partition on ties.
    for bits in (1..=full).step_by(2) {
        let (fg, a) = group(bits);
        let (bg, b) = group(full ^ bits);
        if a+b < best.0 { best = (a+b, bits, Some(fg), Some(bg)); }
    }
    (best.1, best.2, best.3)
}

fn mono(colors: &[Rgb], coverage: usize) -> char {
    if coverage == 0 { return ' '; }
    let luma = compensated(colors.iter().enumerate()
        .filter(|(i,_)| coverage & (1 << i) != 0)
        .map(|(_,rgb)| rgb.iter().map(|&v| v as f64).sum::<f64>() / 3.0))
        / coverage.count_ones() as f64;
    b" .:-=+*#%@"[(luma*9.0/255.0).round_ties_even() as usize] as char
}

#[derive(Clone, Copy, PartialEq)]
enum Ink { Default, Index(u8), True(Rgb) }

impl Ink {
    fn new(rgb: Rgb, mode: Color) -> Self {
        if mode == Color::Ansi256 {
            Self::Index(to_256(rgb.map(f64::from)))
        } else {
            Self::True(rgb)
        }
    }

    fn emit(self, row: &mut String, kind: u8, last: &mut Option<Self>) {
        if *last == Some(self) { return; }
        match self {
            Self::Default => row.push_str("\x1b[49m"),
            Self::Index(i) => write!(row, "\x1b[{kind};5;{i}m").unwrap(),
            Self::True([r,g,b]) => write!(row, "\x1b[{kind};2;{r};{g};{b}m").unwrap(),
        }
        *last = Some(self);
    }
}

/// Render one frame without line separators. Use the glyph passed to select().
pub fn encode_rows(s: &Sprite, frame: usize, glyph: Glyph, color: Color, tint: Tint) -> Vec<String> {
    encode_lit(s, frame, glyph, color, tint, 255)
}

/// Render a built-in sprite with a brightness multiplier.
pub fn encode_lit(s: &Sprite, frame: usize, glyph: Glyph, color: Color, tint: Tint, light: u8) -> Vec<String> {
    let data = s.frame(frame);
    encode_pixels(s, frame, glyph, color, tint, light, |i| data.pixel(i, Tint::None))
}

/// Encode a custom image sampled at the same resolution as a built-in sprite.
pub fn encode_pixels(s: &Sprite, frame: usize, glyph: Glyph, color: Color, tint: Tint, light:u8,
    mut sample: impl FnMut(usize)->([u8;3],u8)) -> Vec<String> {
    let (sx, sy) = glyph.grid();
    assert_eq!((s.width % sx, s.height % sy), (0, 0));
    // Resolve once per source row, never per pixel.
    let mut rows = Vec::with_capacity(s.height / sy);
    for y in (0..s.height).step_by(sy) {
        let mut colors_by_row = [tint; 3];
        for (offset, color) in colors_by_row[..sy].iter_mut().enumerate() {
            *color = tint.row(s, frame, y + offset);
        }
        let mut row = String::new();
        let (mut last_fg, mut last_bg) = (None, None);
        for x in (0..s.width).step_by(sx) {
            let mut pixels = [[0; 3]; 6];
            let colors = &mut pixels[..sx*sy];
            let mut coverage = 0;
            for (i, rgb) in colors.iter_mut().enumerate() {
                let (pixel, alpha) = sample((y+i/sx)*s.width + x+i%sx);
                let pixel = colors_by_row[i/sx].apply(pixel);
                *rgb = if light==255 {pixel} else {pixel.map(|v| ((v as u16*light as u16+127)/255) as u8)};
                if alpha != 0 { coverage |= 1 << i; }
            }
            if color == Color::Mono {
                row.push(mono(colors, coverage));
                continue;
            }
            let (bits, fg, bg) = partition(colors, coverage, color);
            if let Some(rgb) = fg { Ink::new(rgb, color).emit(&mut row, 38, &mut last_fg); }
            bg.map_or(Ink::Default, |rgb| Ink::new(rgb, color)).emit(&mut row, 48, &mut last_bg);
            row.push(block(bits, glyph));
        }
        if color != Color::Mono { row.push_str("\x1b[0m"); }
        rows.push(row);
    }
    rows
}
