use serde_json::Value;
use std::{env, fs, sync::OnceLock};

pub const LANGUAGES: &str = "auto / zh-TW / zh-CN / en / ja / ko";
static LOCALE: OnceLock<&'static str> = OnceLock::new();
static MESSAGES: OnceLock<Value> = OnceLock::new();

pub fn valid_setting(name: &str) -> bool {
    matches!(name, "auto" | "zh-TW" | "zh-CN" | "en" | "ja" | "ko")
}

fn canonical(name: &str) -> Option<&'static str> {
    let tag = name.split(['.', '@']).next()?.replace('_', "-").to_ascii_lowercase();
    let mut parts = tag.split('-');
    match parts.next()? {
        "en" => Some("en"),
        "ja" => Some("ja"),
        "ko" => Some("ko"),
        "zh" => Some(match parts.next() {
            Some("hans" | "cn" | "sg" | "my") => "zh-CN",
            _ => "zh-TW",
        }),
        _ => None,
    }
}

#[cfg(windows)]
fn native_language() -> Option<String> {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetUserDefaultLocaleName(name: *mut u16, count: i32) -> i32;
    }
    let mut buf = [0u16; 85];
    // The API writes at most buf.len() UTF-16 units, including a trailing NUL.
    let len = unsafe { GetUserDefaultLocaleName(buf.as_mut_ptr(), buf.len() as i32) };
    (len > 0).then(|| String::from_utf16_lossy(&buf[..len as usize - 1]))
}

#[cfg(not(windows))]
fn native_language() -> Option<String> {
    None
}

fn system_locale() -> &'static str {
    ["LC_ALL", "LC_MESSAGES", "LANG", "LANGUAGE"].iter()
        .find_map(|key| env::var(key).ok().filter(|v| !v.is_empty()))
        .or_else(native_language)
        .and_then(|name| name.split(':').find_map(canonical))
        .unwrap_or("en")
}

fn argument(tokens: &[String]) -> Option<&str> {
    for (i, token) in tokens.iter().enumerate().rev() {
        let (key, inline) = token.split_once('=').map_or((token.as_str(), None), |(k,v)| (k, Some(v)));
        if matches!(key, "-L" | "--lang") {
            return Some(inline.or_else(|| tokens.get(i + 1).map(String::as_str)).unwrap_or(""));
        }
    }
    None
}

fn saved_language() -> Option<String> {
    // Read just the preference before validation so errors use the configured language.
    let path = crate::config::current_config_path().ok()?;
    let data: Value = serde_json::from_slice(&fs::read(path).ok()?).ok()?;
    let lang = data.get("lang")?.as_str()?;
    valid_setting(lang).then(|| lang.to_owned())
}

pub fn init(tokens: &[String]) -> Result<(), String> {
    let selected = argument(tokens).map(str::to_owned)
        .or_else(|| env::var("KUAI_LANG").ok().filter(|v| !v.is_empty()))
        .or_else(saved_language);
    let code = match selected.as_deref() {
        Some("auto") | None => system_locale(),
        Some(name) => canonical(name).ok_or_else(|| format!("--lang: {LANGUAGES}"))?,
    };
    let _ = LOCALE.set(code);
    Ok(())
}

pub fn locale() -> &'static str {
    LOCALE.get().copied().unwrap_or(if cfg!(test) { "zh-TW" } else { "en" })
}

// English source strings are catalog keys. Each binary embeds all locales.
fn catalog(code: &str) -> &'static str {
    match code {
        "zh-CN" => include_str!("locales/zh-CN.json"),
        "ja" => include_str!("locales/ja.json"),
        "ko" => include_str!("locales/ko.json"),
        _ => "{}",
    }
}

pub fn tr(zh: &'static str, en: &'static str) -> &'static str {
    match locale() {
        "zh-TW" => zh,
        "en" => en,
        code => MESSAGES.get_or_init(|| serde_json::from_str(catalog(code)).unwrap_or_default())
            .get(en).and_then(Value::as_str).unwrap_or(en),
    }
}

pub fn help() -> &'static str {
    match locale() {
        "zh-TW" => include_str!("locales/zh-TW.txt"),
        "zh-CN" => include_str!("locales/zh-CN.txt"),
        "ja" => include_str!("locales/ja.txt"),
        "ko" => include_str!("locales/ko.txt"),
        _ => include_str!("locales/en.txt"),
    }.trim_end()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_locale_names() {
        for (name, code) in [
            ("zh_HK.UTF-8", "zh-TW"), ("zh-Hant", "zh-TW"), ("zh_CN", "zh-CN"),
            ("zh-Hans-SG", "zh-CN"), ("ja_JP.UTF-8", "ja"), ("ko_KR", "ko"), ("en_US", "en"),
        ] {
            assert_eq!(canonical(name), Some(code));
        }
        assert_eq!(canonical("C.UTF-8"), None);
        assert_eq!(canonical("fr_FR"), None);
        let tokens = ["--lang=en", "-L", "ja"].map(String::from);
        assert_eq!(argument(&tokens), Some("ja"));
        assert_eq!(argument(&tokens[..1]), Some("en"));
    }

    #[test]
    fn catalogs_have_matching_keys() {
        let expected: Value = serde_json::from_str(catalog("zh-CN")).unwrap();
        for code in ["zh-CN", "ja", "ko"] {
            let data: Value = serde_json::from_str(catalog(code)).unwrap();
            for key in expected.as_object().unwrap().keys() {
                assert!(!data[key].as_str().unwrap().is_empty(), "{code}: {key}");
            }
            assert_eq!(expected.as_object().unwrap().len(), data.as_object().unwrap().len());
        }
    }
}
