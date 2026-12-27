use crate::{config, hook, i18n::locale};
use serde_json::{Value, json};
use std::{fs, path::{Path, PathBuf}};

pub fn local(values: [&str; 5]) -> String {
    values[match locale() {
        "zh-TW" => 1, "zh-CN" => 2, "ja" => 3, "ko" => 4, _ => 0,
    }].into()
}

pub fn help() -> String {
    let heading = local(["Settings and presets", "設定與預設組", "设置和预设", "設定とプリセット", "설정 및 프리셋"]);
    let budget = local(["Playback targets (CPU %, cache MiB)", "播放目標（CPU %、快取 MiB）", "播放目标（CPU %、缓存 MiB）", "再生目標（CPU %、キャッシュ MiB）", "재생 목표 (CPU %, 캐시 MiB)"]);
    let migration = local(["Migrate a previous installation", "遷移舊版", "迁移旧版", "旧版から移行", "이전 버전 마이그레이션"]);
    format!("{heading}
  -w, --save    kuai -b red -w
  conf, config  get/g KEY | set/s KEY VALUE | list/l | reset/r [KEY]
                import/i FILE | export/e FILE
  ps, preset    save/s NAME | load/o NAME | list/l | delete/d NAME
  kuai conf s playback once|always|cooldown
  kuai conf s cooldown 600
  kuai conf s lang auto|en|zh-TW|zh-CN|ja|ko
{budget}
  -P, --performance auto|eco|balanced|smooth   -e, --eco
  -f, --fps 1..30   -u, --max-cpu 1..100   -M, --max-memory 16..4096
  -B, --benchmark
{migration}
  mg, migrate [--check|-n | --undo|-u] [-p bash|zsh]")
}

pub fn usage() -> String {
    local(["Invalid arguments", "參數錯誤", "参数错误", "引数が無効です", "잘못된 인수"]) + " (kuai -h)"
}

fn write(path: &Path, data: &Value) -> Result<(),String> {
    let mut bytes = serde_json::to_vec_pretty(data).map_err(|e| e.to_string())?;
    bytes.push(b'\n');
    hook::save_config(path, &bytes)
}

pub fn save(data: &Value) -> Result<(), String> {
    write(&config::current_config_path()?, &config::validate(data.clone())?)
}

fn print_json(data: &Value) {
    if let Some(text) = data.as_str() { println!("{text}"); }
    else { println!("{data:#}"); }
}

fn read_file(path: &Path) -> Result<Value,String> {
    let raw = fs::read(path).map_err(|err| format!("{}: {err}", path.display()))?;
    let data = serde_json::from_slice(&raw).map_err(|err| err.to_string())?;
    config::validate(data)
}

fn set(current: &mut Value, key: &str, raw: &str) -> Result<(),String> {
    if current.get(key).is_none() { return Err(usage()); }
    let value = match (key,raw) {
        ("height","auto") => Value::Null,
        ("height"|"max_cpu"|"max_memory"|"fps"|"seconds_per_turn"|"cooldown"|"loops"|"info"|"keep", _) =>
            serde_json::from_str(raw).map_err(|_| usage())?,
        _ => json!(raw),
    };
    if key == "height" { current["size_mode"] = json!(if value.is_null() { "auto" } else { "fixed" }); }
    current[key] = value;
    Ok(())
}

fn settings(params: &[&str]) -> Result<(), String> {
    match params {
        ["import"|"i", file] => return save(&read_file(Path::new(file))?),
        ["reset"|"r"] => return save(&config::defaults()),
        _ => {}
    }
    let mut current = config::load()?;
    match params {
        [] | ["list"|"l"] => print_json(&current),
        ["get"|"g", key] => print_json(current.get(*key).ok_or_else(usage)?),
        ["set"|"s", key, value] => {
            set(&mut current, key, value)?;
            save(&current)?;
        }
        ["reset"|"r", key] => {
            current[*key] = config::defaults().get(*key).ok_or_else(usage)?.clone();
            if *key == "height" { current["size_mode"] = json!("auto"); }
            save(&current)?;
        }
        ["export"|"e", file] => {
            let path = Path::new(file);
            if path.symlink_metadata().is_ok() {
                return Err(local(["File exists","檔案已存在","文件已存在","ファイルが既に存在します","파일이 이미 있습니다"]));
            }
            write(path, &current)?;
        }
        _ => return Err(usage()),
    }
    Ok(())
}

fn preset_path(dir: &Path, name: &str) -> Result<PathBuf,String> {
    if !(1..=64).contains(&name.len()) ||
        !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') {
        return Err(usage());
    }
    let path = dir.join(format!("{name}.json"));
    if path.is_symlink() || dir.is_symlink() { return Err(usage()); }
    Ok(path)
}

fn presets(params: &[&str]) -> Result<(),String> {
    let dir = config::current_config_path()?.with_file_name("presets");
    match params {
        [] | ["list"|"l"] => {
            if !dir.try_exists().map_err(|e| e.to_string())? { return Ok(()); }
            let mut names = vec![];
            for entry in fs::read_dir(&dir).map_err(|e| e.to_string())? {
                let path = entry.map_err(|e| e.to_string())?.path();
                if let Some(name) = path.file_stem().and_then(|n| n.to_str()) {
                    if path.is_file() && preset_path(&dir, name).ok().as_ref() == Some(&path) {
                        names.push(name.to_owned());
                    }
                }
            }
            names.sort();
            for name in names { println!("{name}"); }
        }
        [op, name] => {
            let path = preset_path(&dir, name)?;
            match *op {
                "save"|"s" => write(&path, &config::load()?)?,
                "load"|"o" => save(&read_file(&path)?)?,
                "delete"|"d" => fs::remove_file(&path).map_err(|e| e.to_string())?,
                _ => return Err(usage()),
            }
        }
        _ => return Err(usage()),
    }
    Ok(())
}

pub fn run(command: &str, args: &[String]) -> Result<(),String> {
    let args: Vec<_> = args.iter().map(String::as_str).collect();
    if command == "config" { settings(&args) } else { presets(&args) }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn typed_values_and_paths() {
        let mut data = config::defaults();
        for (key,value) in [("height","22"),("info","true"),("fps","15"),("color","256")] {
            set(&mut data,key,value).unwrap();
        }
        assert_eq!(data["size_mode"], "fixed");
        assert_eq!(data["color"], "256");
        assert!(config::validate(data).is_ok());
        for name in ["", ".", "..", "../config", "a/b", "x\\y"] {
            assert!(preset_path(Path::new("presets"), name).is_err());
        }
    }
}
