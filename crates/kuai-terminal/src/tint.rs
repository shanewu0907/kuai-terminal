use kuai_render::Tint;
use std::hash::{BuildHasher, RandomState};

pub const HINT: &str = "green / yellow / red / gray / blue / purple / pink / orange / white / black / #RRGGBB / R,G,B (0..255) / random / lucky / rainbow / breathing / cycle";

#[derive(Debug, PartialEq)]
pub enum Choice {
    Fixed(Tint),
    Random,
    Lucky,
}

impl Choice {
    pub fn parse(text: &str) -> Option<Self> {
        let color = match text {
            "green" => Tint::None,
            "yellow" => Tint::Yellow,
            "red" => Tint::Red,
            "gray" => Tint::Gray,
            "blue" => Tint::Custom([32, 124, 255]),
            "purple" => Tint::Custom([160, 64, 255]),
            "pink" => Tint::Custom([255, 105, 180]),
            "orange" => Tint::Custom([255, 128, 0]),
            "white" => Tint::Custom([255; 3]),
            "black" => Tint::Custom([0; 3]),
            "rainbow" => Tint::Rainbow,
            "breathing" => Tint::Breathing,
            "cycle" => Tint::Cycle,
            "lucky" => return Some(Self::Lucky),
            "random" => return Some(Self::Random),
            _ => Tint::Custom(parse_rgb(text)?),
        };
        Some(Self::Fixed(color))
    }

    pub fn resolve(self) -> Tint {
        match self {
            Self::Fixed(color) => color,
            Self::Lucky => lucky(RandomState::new().hash_one("lucky") % 45),
            Self::Random => {
                // Pick once per player. Keep the saved setting as "random".
                let bytes = RandomState::new().hash_one("kuai").to_le_bytes();
                Tint::Custom([bytes[0], bytes[1], bytes[2]])
            }
        }
    }
}

// 36 of 45 outcomes are original green. No arbitrary RGB or animated effects.
fn lucky(ticket: u64) -> Tint {
    const OTHER: [&str;9] = ["yellow","red","gray","blue","purple","pink","orange","white","black"];
    if ticket < 36 { return Tint::None; }
    Choice::parse(OTHER[(ticket-36) as usize]).unwrap().resolve()
}

fn parse_rgb(text: &str) -> Option<[u8; 3]> {
    if let Some(hex) = text.strip_prefix('#') {
        if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let [_, r, g, b] = u32::from_str_radix(hex, 16).ok()?.to_be_bytes();
        return Some([r, g, b]);
    }
    let mut fields = text.split(',');
    let mut rgb = [0; 3];
    for channel in &mut rgb {
        let field = fields.next()?;
        if field.len() > 3 || !field.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        *channel = field.parse().ok()?;
    }
    fields.next().is_none().then_some(rgb)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn four_in_five_are_original_green() {
        assert_eq!((0..45).map(lucky).filter(|&t| t == Tint::None).count(),36);
        for i in 36..45 { for j in i+1..45 { assert_ne!(lucky(i),lucky(j)); } }
    }

    #[test]
    fn strict_rgb_and_hex() {
        let pink = Choice::parse("pink");
        assert_eq!(pink, Choice::parse("#ff69B4"));
        assert_eq!(pink, Choice::parse("255,105,180"));
        for bad in ["#fff", "#GG9999", "aabbcc", "#+ff000", "0,0,256", "-1,2,3",
                    "0,+1,2", "0,,0", "0,0", "0,1,2,3", "＃123456", ""] {
            assert_eq!(Choice::parse(bad), None, "{bad}");
        }
        assert_eq!(Choice::parse("random"), Some(Choice::Random));
        assert!(matches!(Choice::Random.resolve(), Tint::Custom(_)));
    }
}
