use crate::{Rgb, Sprite, Tint};

impl Tint {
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
                    let ([r,g,b], a) = source.pixel(sy*s.width+sx, tint);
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
