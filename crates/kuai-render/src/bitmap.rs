use crate::{Rgb, Sprite, Tint};

impl Tint {
    /// Map an indexed image palette at a given scanline using the same
    /// wrapper mask and turn phase as the character renderer.
    pub fn image_color(self, frame: usize, y: usize, height: usize, rgb: [u8;3]) -> [u8;3] {
        let sprite = &crate::DESKTOP;
        self.row(sprite, frame, y * sprite.height / height.max(1)).apply(rgb)
    }

    // Tie the effect to the source frame so dropped ticks and cached loops agree.
    pub(crate) fn row(self, sprite: &Sprite, frame: usize, y: usize) -> Self {
        if !matches!(self, Self::Rainbow | Self::Breathing | Self::Cycle | Self::Custom(_)) {
            return self;
        }
        let phase = (frame + sprite.frames - sprite.front) % sprite.frames;
        let turn = phase as f64 / sprite.frames as f64;
        // The back has green ink in the printed instructions. Fade out
        // around the side seam before that ink becomes visible.
        let angle = turn.min(1.0 - turn);
        if angle >= 0.28 { return Self::None; }
        // Fit one full color sweep into the visible half of a revolution.
        let turn = turn * 2.0;
        let target = match self {
            Self::Custom(rgb) => rgb,
            Self::Rainbow => Self::wheel(turn + y as f64 / sprite.height as f64),
            Self::Cycle => Self::wheel(turn),
            Self::Breathing => {
                let light = 0.65 + 0.35 * (turn * std::f64::consts::TAU).cos();
                [142.0, 255.0, 38.0].map(|c| (c * light).round() as u8)
            }
            _ => unreachable!(),
        };
        let t = ((0.28 - angle) / 0.10).clamp(0.0, 1.0);
        Self::Blend(target, (255.0 * t * t * (3.0 - 2.0 * t)).round() as u8)
    }

    fn wheel(turn: f64) -> Rgb {
        let hue = turn.fract() * 6.0;
        [0.0, 4.0, 2.0].map(|offset| {
            let level = (((hue + offset) % 6.0 - 3.0).abs() - 1.0).clamp(0.0, 1.0);
            (level * 255.0).round() as u8
        })
    }

    pub(crate) fn apply(self, rgb: Rgb) -> Rgb {
        if self == Self::None { return rgb; }
        let [r,g,b] = rgb.map(f64::from);
        if self == Self::Gray {
            return [((0.299*r + 0.587*g + 0.114*b) * 0.7).round() as u8; 3];
        }
        let value = r.max(g).max(b);
        let delta = value - r.min(g).min(b);
        if delta * 255.0 <= value * 50.0 { return rgb; }
        let sector = if value == r {
            ((g-b)/delta).rem_euclid(6.0)
        } else if value == g {
            (b-r)/delta + 2.0
        } else {
            (r-g)/delta + 4.0
        };
        if !(45.0..=135.0).contains(&(sector*255.0/6.0)) { return rgb; }
        if let Self::Blend(target, weight) = self {
            // Keep the neutral component, including fine print and highlights.
            // A soft saturation threshold avoids false color on mixed edge pixels.
            let mix = (weight as f64 / 255.0) * ((delta / value - 0.20) * 4.0).clamp(0.0, 1.0);
            let base = value - delta;
            return std::array::from_fn(|i| {
                let source = f64::from(rgb[i]);
                let tinted = base + delta * f64::from(target[i]) / 255.0;
                (source + (tinted - source) * mix).round() as u8
            });
        }
        // Both target hues are in the first HSV sector.
        let hue = if self == Self::Yellow { 32.0 } else { 0.0 };
        let v = (value * 1.25).min(255.0);
        let chroma = v * delta / value;
        [v, v-chroma + chroma*hue*6.0/255.0, v-chroma].map(|x| x.round() as u8)
    }
}

/// Top-down premultiplied BGRA, tightly packed.
pub struct Bitmap {
    pub width: usize,
    pub height: usize,
    pub data: Vec<u8>,
}

/// Bilinear interpolation in premultiplied space keeps transparent edges clean.
pub fn to_bgra(s: &Sprite, frame: usize, tint: Tint, scale: f32) -> Bitmap {
    assert!(scale.is_finite() && scale > 0.0);
    let size = |n| ((n as f32 * scale).round() as usize).max(1);
    let (width, height) = (size(s.width), size(s.height));
    let mut data = Vec::with_capacity(width.checked_mul(height).unwrap().checked_mul(4).unwrap());
    let source = s.frame(frame);
    let colors: Vec<_> = (0..s.height).map(|y| tint.row(s, frame, y)).collect();
    let sample = |i: usize, src: usize, dst: usize| {
        let pos = ((i as f64 + 0.5) * src as f64 / dst as f64 - 0.5).clamp(0.0, (src-1) as f64);
        let lo = pos as usize;
        [(lo, 1.0-pos.fract()), ((lo+1).min(src-1), pos.fract())]
    };
    for y in 0..height {
        let ys = sample(y, s.height, height);
        for x in 0..width {
            let mut pixel = [0.0; 4];
            for (sy, wy) in ys {
                for (sx, wx) in sample(x, s.width, width) {
                    if wx*wy == 0.0 { continue; }
                    let ([r,g,b], a) = source.pixel(sy*s.width+sx, colors[sy]);
                    let weight = wx * wy * a as f64 / 255.0;
                    for (channel, value) in pixel.iter_mut().zip([b,g,r,255]) {
                        *channel += weight * value as f64;
                    }
                }
            }
            data.extend(pixel.map(|v| v.round() as u8));
        }
    }
    Bitmap { width, height, data }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::DESKTOP;

    #[test]
    fn animated_colors_follow_rotation() {
        let s = &crate::DESKTOP;
        let front = s.front;
        let back = (front + s.frames / 2) % s.frames;
        let sample = |mode: Tint, frame, row| mode.row(s, frame, row).apply([0,255,0]);
        assert_eq!(sample(Tint::Cycle, front, 0), [255,0,0]);
        assert_ne!(sample(Tint::Cycle, front + 12, 0), sample(Tint::Cycle, front, 0));
        assert_eq!(sample(Tint::Rainbow, front, s.height / 2), [0,255,255]);
        assert!(sample(Tint::Breathing, front, 0)[1] > sample(Tint::Breathing, front + 15, 0)[1]);
        assert_eq!(Tint::Custom([1,2,3]).row(s, front, 0).apply([255,0,0]), [255,0,0]);
        for mode in [Tint::Cycle, Tint::Breathing, Tint::Rainbow, Tint::Custom([255,0,200])] {
            assert_eq!(mode.row(s, back, 0), Tint::None);
            for frame in 28..=72 {
                for y in 0..s.height {
                    assert_eq!(mode.row(s, frame, y), Tint::None);
                }
            }
        }
        let red = Tint::Custom([255,0,0]).row(s, front, 0);
        assert_eq!(red.apply([40,180,40]), [180,40,40]);
        assert_eq!(red.apply([200,250,200]), [200,250,200]);
    }

    #[test]
    fn hue_and_saturation() {
        assert_eq!(Tint::Yellow.apply([0,160,0]), [200,151,0]);
        assert_eq!(Tint::Red.apply([0,240,0]), [255,0,0]);
        assert_eq!(Tint::Red.apply([205,255,205]), [205,255,205]);
        assert_eq!(Tint::Yellow.apply([0,0,200]), [0,0,200]);
        assert_eq!(Tint::Gray.apply([100;3]), [70;3]);
    }

    #[test]
    fn desktop_pixels() {
        let s = &DESKTOP;
        assert_eq!((s.width,s.height,s.frames), (168,204,100));
        let image = to_bgra(s, s.front, Tint::None, 1.0);
        let source = s.frame(s.front);
        for (i, pixel) in image.data.chunks_exact(4).enumerate() {
            let ([r,g,b], a) = source.pixel(i, Tint::None);
            assert_eq!(pixel, if a == 0 { [0;4] } else { [b,g,r,255] });
        }
        for tint in [Tint::None, Tint::Yellow, Tint::Red, Tint::Gray] {
            let image = to_bgra(s, 99, tint, 1.5);
            assert_eq!((image.width, image.height, image.data.len()), (252,306,252*306*4));
            assert!(image.data.chunks_exact(4).any(|p| (1..255).contains(&p[3])));
            assert!(image.data.chunks_exact(4).all(|p| p[..3].iter().all(|&v| v <= p[3])));
        }
    }
}
