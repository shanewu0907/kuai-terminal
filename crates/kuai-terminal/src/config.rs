use crate::tr;
use serde_json::{Value, json};
use std::env;
use std::fs;
use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};

pub fn defaults() -> Value {
    json!({
        "scope": "all",
        "seconds_per_turn": 4,
        "loops": 1,
        "height": null,
        "info": false,
        "keep": true,
        "color": "auto",
        "glyph": "auto",
        "display": "8bit",
        "tint": "green",
        "animation": "spin",
        "updates": "manual",
        "fields": "host,os,uptime",
        "layout": "side",
        "accent": "plain",
        "size_mode": "auto",
        "playback": "once",
        "cooldown": 600,
        "performance": "auto",
        "fps": null,
        "max_cpu": null,
        "max_memory": null,
        "lang": "auto"
    })
}

fn config_path(xdg: &Path, home: impl FnOnce() -> Option<PathBuf>) -> Result<PathBuf, String> {
    let root = if xdg.has_root() {
        xdg.to_path_buf()
    } else {
        home()
            .ok_or_else(|| tr("無法取得家目錄", "Home directory unavailable").to_string())?
            .join(".config")
    };
    Ok(root.join("kuai-terminal").join("config.json"))
}

#[cfg(windows)]
fn config_home() -> Option<PathBuf> {
    if let Some(profile) = env::var_os("USERPROFILE") {
        return Some(PathBuf::from(profile));
    }
    let path = env::var_os("HOMEPATH")?;
    let drive = env::var_os("HOMEDRIVE").unwrap_or_default();
    Some(PathBuf::from(drive).join(path))
}

#[cfg(not(windows))]
fn config_home() -> Option<PathBuf> {
    match env::var_os("HOME") {
        Some(home) if home.is_empty() => Some(PathBuf::from("/")),
        Some(home) => Some(PathBuf::from(home)),
        None => env::home_dir(),
    }
}

pub fn current_config_path() -> Result<PathBuf, String> {
    let xdg = env::var_os("XDG_CONFIG_HOME").unwrap_or_default();
    config_path(Path::new(&xdg), config_home)
}

fn check(key: &str, value: &Value) -> Result<(), String> {
    let (valid, hint) = match key {
        "animation" => (value.as_str().is_some_and(crate::motion::valid), crate::motion::NAMES),
        "updates" => (matches!(value.as_str(), Some("manual"|"notify"|"download")), "manual / notify / download"),
        "fields" => (value.as_str().is_some_and(crate::system_info::valid), crate::system_info::FIELDS),
        "layout" => (matches!(value.as_str(), Some("side"|"below"|"compact")), "side / below / compact"),
        "accent" => (matches!(value.as_str(), Some("plain"|"green"|"blue"|"cyan"|"yellow"|"pink")), "plain / green / blue / cyan / yellow / pink"),
        "playback" => (
            matches!(value.as_str(), Some("once" | "always" | "cooldown")),
            "once / always / cooldown",
        ),
        "performance" => (
            matches!(value.as_str(), Some("auto" | "eco" | "balanced" | "smooth")),
            "auto / eco / balanced / smooth",
        ),
        "lang" => (
            value.as_str().is_some_and(crate::i18n::valid_setting),
            crate::i18n::LANGUAGES,
        ),
        "cooldown" => (
            value.as_u64().is_some_and(|n| (1..=86400).contains(&n)),
            tr("1 至 86400 的整數", "an integer from 1 to 86400"),
        ),
        "fps" => (
            value.is_null() || value.as_u64().is_some_and(|n| (1..=30).contains(&n)),
            tr("null 或 1 至 30 的整數", "null or an integer from 1 to 30"),
        ),
        "max_cpu" => (
            value.is_null() || value.as_u64().is_some_and(|n| (1..=100).contains(&n)),
            tr("null 或 1 至 100 的整數", "null or an integer from 1 to 100"),
        ),
        "max_memory" => (
            value.is_null() || value.as_u64().is_some_and(|n| (16..=4096).contains(&n)),
            tr("null 或 16 至 4096 的整數（MiB）", "null or an integer from 16 to 4096 (MiB)"),
        ),
        "scope" => (
            matches!(value.as_str(), Some("all" | "ssh" | "manual")),
            tr("all、ssh 或 manual", "all, ssh or manual"),
        ),
        "color" => (
            matches!(value.as_str(), Some("auto" | "truecolor" | "256" | "mono")),
            tr("auto、truecolor、256 或 mono", "auto, truecolor, 256 or mono"),
        ),
        "tint" => (value.as_str().and_then(crate::tint::Choice::parse).is_some(), crate::tint::HINT),
        "display" => (matches!(value.as_str(), Some("8bit" | "gif")), "8bit / gif"),
        "glyph" => (
            matches!(
                value.as_str(),
                Some("auto" | "sextant" | "quadrant" | "half")
            ),
            tr("auto、sextant、quadrant 或 half", "auto, sextant, quadrant or half"),
        ),
        "size_mode" => (
            matches!(value.as_str(), Some("auto" | "fixed")),
            tr("auto 或 fixed", "auto or fixed"),
        ),
        "info" | "keep" => (value.is_boolean(), tr("true 或 false", "true or false")),
        "seconds_per_turn" => (
            value.as_f64().is_some_and(|n| (0.1..=3600.0).contains(&n)),
            tr("0.1 至 3600 的數值", "a number from 0.1 to 3600"),
        ),
        "loops" => (
            value
                .as_i64()
                .is_some_and(|n| (0..=1_000_000).contains(&n)),
            tr("0 至 1000000 的整數（0 為無限循環）", "an integer from 0 to 1000000 (0 for unlimited)"),
        ),
        "height" => (
            value.is_null() || value.as_i64().is_some_and(|n| (2..=500).contains(&n)),
            tr("null（自動）或 2 至 500 的整數", "null (auto) or an integer from 2 to 500"),
        ),
        _ => return Err(format!("{} {key}", tr("未知的設定欄位", "Unknown setting"))),
    };
    if valid {
        Ok(())
    } else {
        Err(format!("{key} {} {hint}", tr("必須為", "must be")))
    }
}

pub fn validate(data: Value) -> Result<Value, String> {
    let fields = data
        .as_object()
        .ok_or_else(|| tr("設定檔的最外層必須是 JSON 物件", "Expected a JSON object").to_string())?;
    let mut result = defaults();
    for (key, value) in fields {
        check(key, value)?;
        result[key] = value.clone();
    }
    if !fields.contains_key("size_mode") && !result["height"].is_null() {
        result["size_mode"] = json!("fixed");
    }
    if result["size_mode"] == "fixed" && result["height"].is_null() {
        return Err(tr("size_mode 為 fixed 時，請設定數值 height 或改選 auto", "Fixed size requires a height").to_string());
    }
    Ok(result)
}

pub fn load_at(path: &Path) -> Result<Value, String> {
    let contents = match fs::read_to_string(path) {
        Ok(contents) => contents,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(defaults()),
        Err(err) => return Err(format!("{}: {}: {err}", path.display(), tr("無法讀取設定檔", "Cannot read settings"))),
    };
    let data = serde_json::from_str(&contents)
        .map_err(|err| format!("{}: {}: {err}", path.display(), tr("無法解析 JSON", "Invalid JSON")))?;
    validate(data).map_err(|err| format!("{}: {err}", path.display()))
}

pub fn load() -> Result<Value, String> {
    load_at(&current_config_path()?)
}

fn questions() -> [(&'static str, &'static str); 10] { [
    (
        "scope",
        tr("自動播放範圍（all 所有互動式終端機、ssh、manual 手動）", "Autoplay (all, ssh, manual)"),
    ),
    ("seconds_per_turn", tr("每圈秒數", "Seconds per turn")),
    ("loops", tr("播放圈數（0 為無限循環）", "Turns (0 for unlimited)")),
    (
        "size_mode",
        tr("畫面大小（auto 配合視窗、fixed 使用儲存的高度）", "Size mode (auto, fixed)"),
    ),
    (
        "height",
        tr("畫面高度，以列為單位（素材最高 90 列，視窗較小時縮小）", "Height in rows (largest asset: 90)"),
    ),
    ("info", tr("顯示系統資訊 y/n", "Show system info y/n")),
    ("keep", tr("結束後保留正面影格 y/n", "Keep front frame y/n")),
    ("color", tr("色彩模式（auto、truecolor、256、mono）", "Terminal colors (auto, truecolor, 256, mono)")),
    ("glyph", tr("字元模式（auto、sextant、quadrant、half）", "Glyph (auto, sextant, quadrant, half)")),
    ("tint", tr("包裝顏色（選項見 kuai -h）", "Bag color (see kuai -h)")),
] }

fn display_answer(value: &Value) -> String {
    match value {
        Value::Null => "auto".into(),
        Value::Bool(true) => "y".into(),
        Value::Bool(false) => "n".into(),
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

fn parse_number<T: std::str::FromStr>(answer: &str) -> Option<T> {
    let bytes = answer.as_bytes();
    let separators_valid = bytes.iter().enumerate().all(|(i, &byte)| {
        byte != b'_'
            || (i > 0
                && bytes[i - 1].is_ascii_digit()
                && bytes.get(i + 1).is_some_and(u8::is_ascii_digit))
    });
    if !separators_valid {
        return None;
    }
    answer.replace('_', "").parse().ok()
}

fn parse_answer(key: &str, answer: &str) -> Option<Value> {
    match key {
        "seconds_per_turn" => parse_number::<f64>(answer).map(|n| json!(n)),
        "loops" | "height" => parse_number::<i64>(answer).map(|n| json!(n)),
        "info" | "keep" => match answer {
            "y" | "yes" | "true" => Some(json!(true)),
            "n" | "no" | "false" => Some(json!(false)),
            _ => None,
        },
        _ => Some(json!(answer)),
    }
}

fn configure_settings(
    mut current: Value,
    mut input: impl BufRead,
    output: &mut impl Write,
) -> Result<Value, String> {
    let io_error = |err: io::Error| format!("{}: {err}", tr("設定時無法讀寫終端機", "Terminal I/O error"));
    let mut line = String::new();
    for (key, label) in questions() {
        if key == "height" {
            if current["size_mode"] == "auto" {
                continue;
            }
            if current[key].is_null() {
                current[key] = json!(34);
            }
        }
        loop {
            write!(output, "{label} [{}]{}", display_answer(&current[key]), tr("：", ": ")).map_err(io_error)?;
            output.flush().map_err(io_error)?;
            line.clear();
            if input.read_line(&mut line).map_err(io_error)? == 0 {
                writeln!(output).map_err(io_error)?;
                return Err(tr("已取消，設定維持原樣。", "Cancelled. Settings unchanged.").into());
            }
            let answer = line.trim().to_lowercase();
            if answer.is_empty() {
                break;
            }
            let Some(value) = parse_answer(key, &answer) else {
                writeln!(output, "{}", tr("輸入格式錯誤，請重試。", "Invalid input. Try again.")).map_err(io_error)?;
                continue;
            };
            match check(key, &value) {
                Ok(()) => {
                    current[key] = value;
                    break;
                }
                Err(err) => writeln!(output, "{err}").map_err(io_error)?,
            }
        }
    }
    validate(current)
}

pub fn configure() -> Result<(), String> {
    let path = current_config_path()?;
    let current = load_at(&path).unwrap_or_else(|err| {
        eprintln!("{}: {err}", tr("現有設定有誤，將使用預設值", "Invalid settings, using defaults"));
        defaults()
    });
    let mut output = io::stdout().lock();
    let updated = configure_settings(current, io::stdin().lock(), &mut output)?;
    let mut serialized = serde_json::to_vec_pretty(&updated)
        .map_err(|err| format!("{}: {err}", tr("無法產生 JSON 設定", "Cannot serialize settings")))?;
    serialized.push(b'\n');
    crate::hook::save_config(&path, &serialized)?;
    let output_error = |err: io::Error| format!("{}: {err}", tr("無法顯示儲存結果", "Cannot show result"));
    writeln!(output, "{}: {}", tr("已儲存", "Saved"), path.display()).map_err(output_error)?;
    if updated["scope"] != "manual" {
        writeln!(output, "{}", tr("若要在終端機啟動時播放，請執行 kuai install-hook。", "Run kuai in to enable the startup hook."))
            .map_err(output_error)?;
    }
    output.flush().map_err(output_error)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merges_defaults_and_infers_legacy_size_mode() {
        assert_eq!(validate(json!({})).unwrap(), defaults());
        let legacy = validate(json!({"scope": "ssh", "height": 34})).unwrap();
        assert_eq!(legacy["size_mode"], "fixed");
        assert_eq!(legacy["glyph"], "auto");
        assert_eq!(legacy["height"], 34);
        assert_eq!(legacy["scope"], "ssh");
        assert_eq!(
            validate(json!({"height": null})).unwrap()["size_mode"],
            "auto"
        );
        let auto = validate(json!({"size_mode": "auto", "height": 34})).unwrap();
        assert_eq!(auto["size_mode"], "auto");
        assert_eq!(auto["height"], 34);
    }

    #[test]
    fn validates_playback_limits_and_language() {
        for (key, low, high) in [
            ("cooldown", 1, 86400), ("fps", 1, 30),
            ("max_cpu", 1, 100), ("max_memory", 16, 4096),
        ] {
            for n in [low, high] {
                assert!(check(key, &json!(n)).is_ok());
            }
            for invalid in [json!(low - 1), json!(high + 1), json!(1.5), json!("1")] {
                assert!(check(key, &invalid).is_err());
            }
            assert_eq!(check(key, &Value::Null).is_ok(), key != "cooldown");
        }
        assert!(validate(json!({"playback":"always","performance":"eco","lang":"ko"})).is_ok());
        for bad in [json!({"playback":"daily"}), json!({"performance":"high"}), json!({"lang":"fr"})] {
            assert!(validate(bad).is_err());
        }
    }

    #[test]
    fn rejects_invalid_settings() {
        for bad in [
            json!([]),
            json!({"x": 1}),
            json!({"scope": "nope"}),
            json!({"scope": []}),
            json!({"loops": true}),
            json!({"loops": -1}),
            json!({"loops": 1.0}),
            json!({"loops": 1_000_001}),
            json!({"height": 1}),
            json!({"height": 501}),
            json!({"height": "5"}),
            json!({"height": "auto"}),
            json!({"info": 1}),
            json!({"keep": null}),
            json!({"color": 256}),
            json!({"tint":"ultraviolet"}),
            json!({"glyph": "invalid"}),
            json!({"glyph": 6}),
            json!({"size_mode": "other"}),
            json!({"size_mode": "fixed"}),
            json!({"seconds_per_turn": 0}),
            json!({"seconds_per_turn": 3601}),
            json!({"seconds_per_turn": true}),
        ] {
            assert!(validate(bad.clone()).is_err(), "accepted {bad}");
        }
        assert!(validate(json!({"seconds_per_turn": 0.1, "height": 2, "loops": 0})).is_ok());
        assert!(
            validate(json!({"seconds_per_turn": 3600, "height": 500, "loops": 1_000_000})).is_ok()
        );
    }

    #[test]
    fn selects_absolute_xdg_path_or_home() {
        let root = std::env::current_dir().unwrap();
        let xdg = root.join("xdg");
        let suffix = Path::new("kuai-terminal").join("config.json");
        assert_eq!(config_path(&xdg, || None).unwrap(), xdg.join(&suffix));
        assert_eq!(
            config_path(Path::new("relative"), || Some(root.clone())).unwrap(),
            root.join(".config").join(&suffix)
        );
        #[cfg(windows)]
        assert_eq!(
            config_path(Path::new(r"\config"), || None).unwrap(),
            Path::new(r"\config").join(&suffix)
        );
    }

    #[test]
    fn retries_invalid_answers_and_keeps_blank_answers() {
        let answers = "bad\n MANUAL \n2.5\n0\nauto\ny\nn\n\nsextant\nred\n";
        let mut output = Vec::new();
        let actual = configure_settings(defaults(), answers.as_bytes(), &mut output).unwrap();
        assert_eq!(
            actual,
            json!({
                "animation":"spin","updates":"manual","fields":"host,os,uptime","layout":"side","accent":"plain",
                "scope": "manual", "seconds_per_turn": 2.5, "loops": 0,
                "size_mode": "auto", "height": null, "info": true, "keep": false,
                "color": "auto", "glyph": "sextant", "tint": "red", "display": "8bit",
                "playback": "once", "cooldown": 600, "performance": "auto",
                "fps": null, "max_cpu": null, "max_memory": null, "lang": "auto"
            })
        );
        assert_eq!(
            String::from_utf8(output).unwrap().matches(&check("scope", &json!("bad")).unwrap_err()).count(),
            1
        );
    }

    #[test]
    fn fixed_size_defaults_to_34_and_auto_keeps_the_previous_height() {
        let mut output = Vec::new();
        let fixed = configure_settings(
            defaults(),
            &b"\n\n\nfixed\n\n\n\n\n\n\n"[..],
            &mut output,
        )
        .unwrap();
        assert_eq!(fixed["size_mode"], "fixed");
        assert_eq!(fixed["height"], 34);
        output.clear();
        let auto = configure_settings(fixed, &b"\n\n\nauto\n\n\n\n\n\n"[..], &mut output).unwrap();
        assert_eq!(auto["size_mode"], "auto");
        assert_eq!(auto["height"], 34);
        assert!(!String::from_utf8(output).unwrap().contains(questions()[4].1));
    }

    #[test]
    fn end_of_input_cancels_configuration() {
        let mut output = Vec::new();
        let err = configure_settings(defaults(), &b"manual\n"[..], &mut output).unwrap_err();
        assert!(err.contains(tr("已取消，設定維持原樣。", "Cancelled. Settings unchanged.")));
    }

    #[test]
    fn accepts_numeric_separators_only_between_digits() {
        assert_eq!(parse_answer("loops", "1_000"), Some(json!(1000)));
        assert_eq!(parse_answer("seconds_per_turn", "1.0_5"), Some(json!(1.05)));
        assert_eq!(parse_answer("loops", "1__000"), None);
        assert_eq!(parse_answer("seconds_per_turn", "1._5"), None);
    }
}
