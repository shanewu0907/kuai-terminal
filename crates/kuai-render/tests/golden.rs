use kuai_render::{Color, Glyph, Tint, encode_rows, select};
use sha2::{Digest, Sha256};
use std::collections::HashSet;

#[test]
fn matches_python_3_1() {
    let mut seen = HashSet::new();
    let mut mismatches = 0;
    for line in include_str!("../../../tests/golden/frames.txt").lines() {
        let mut fields = line.split_ascii_whitespace();
        let name = fields.next().unwrap();
        let mode = fields.next().unwrap();
        let frame: usize = fields.next().unwrap().parse().unwrap();
        let expected = fields.next().unwrap();
        assert!(fields.next().is_none() && seen.insert((name,mode,frame)));
        let (kind, size) = name.split_once('-').unwrap();
        let (glyph,sx,sy) = match kind {
            "half" => (Glyph::Half,1,2),
            "quadrant" => (Glyph::Quadrant,2,2),
            "sextant" => (Glyph::Sextant,2,3),
            _ => panic!("{kind}"),
        };
        let color = match mode {
            "mono" => Color::Mono,
            "truecolor" => Color::Truecolor,
            "256" => Color::Ansi256,
            _ => panic!("{mode}"),
        };
        let (w,h) = size.split_once('x').unwrap();
        let (w,h) = (w.parse::<u16>().unwrap(), h.parse::<u16>().unwrap());
        let sprite = select(w+1, h+2, None, glyph).unwrap();
        assert_eq!((sprite.width,sprite.height,sprite.frames), (w as usize*sx,h as usize*sy,100));
        let rows = encode_rows(sprite,frame,glyph,color,Tint::None);
        let actual = format!("{:x}", Sha256::digest(rows.join("\n").as_bytes()));
        if actual != expected {
            mismatches += 1;
            if mismatches <= 5 { eprintln!("{line} got {actual}"); }
        }
    }
    assert_eq!(seen.len(), 39*3*100);
    assert_eq!(mismatches, 0);
    println!("{} frame hashes matched", seen.len());
}
