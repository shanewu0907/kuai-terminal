use std::{env, fs, path::Path};

fn sprite(dir: &Path) -> String {
    let meta: serde_json::Value =
        serde_json::from_slice(&fs::read(dir.join("manifest.json")).unwrap()).unwrap();
    let field = |key: &str| meta[key].as_u64().unwrap();
    let (w, h, frames, front) = (field("width"), field("height"), field("frames"), field("front_frame"));
    assert!(w > 0 && h > 0 && field("fps") > 0 && front < frames);
    let bytes = |name: &str| {
        let path = dir.join(name).to_str().unwrap().replace('\\', "/");
        format!("include_bytes!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/{path}\"))")
    };
    let rgb = bytes("frames.rgb.gz");
    let mask = if dir.join("mask.bin.gz").exists() {
        format!("Some({})", bytes("mask.bin.gz"))
    } else {
        "None".into()
    };
    format!("Sprite {{ width: {w}, height: {h}, frames: {frames}, front: {front}, rgb: {rgb}, mask: {mask} }}")
}

fn main() {
    println!("cargo:rerun-if-env-changed=KUAI_SKIN");
    let skin = env::var("KUAI_SKIN").unwrap_or_else(|_| "kuai".into());
    assert!(!skin.is_empty() && skin.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b)));
    let root = Path::new("../../assets/skins").join(skin);
    println!("cargo:rerun-if-changed={}", root.display());
    let mut code = format!("pub static DESKTOP: Sprite = {};\n", sprite(&root));
    let mut paths: Vec<_> = fs::read_dir(root.join("variants")).unwrap()
        .map(|entry| entry.unwrap().path()).filter(|p| p.is_dir()).collect();
    paths.sort();
    code.push_str(&format!("static VARIANTS: [(Glyph, Sprite); {}] = [\n", paths.len()));
    for dir in paths {
        let glyph = match dir.file_name().unwrap().to_str().unwrap().split('-').next().unwrap() {
            "half" => "Half",
            "quadrant" => "Quadrant",
            "sextant" => "Sextant",
            other => panic!("Unknown glyph: {other}"),
        };
        code.push_str(&format!("(Glyph::{glyph}, {}),\n", sprite(&dir)));
    }
    code.push_str("];");
    fs::write(Path::new(&env::var_os("OUT_DIR").unwrap()).join("sprites.rs"), code).unwrap();
}
