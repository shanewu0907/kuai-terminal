mod config;
mod motion;
mod theme;
mod system_info;
mod tui;
mod update;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows as platform;
#[cfg(unix)]
use terminal as platform;
mod tint;
mod hook;
mod player;
mod graphics;
#[cfg(unix)]
mod terminal;

use serde_json::{Value, json};
use std::{env, io::{self, IsTerminal, Write}, process::ExitCode};

mod i18n;
mod manage;
mod migrate;
mod perf;
mod playback;
use i18n::tr;

fn expand(key: &str) -> &str {
    match key {
        "cfg" => "configure", "in" => "install-hook", "rm" => "uninstall-hook",
        "-s" => "--seconds-per-turn", "-l" => "--loops", "-H" => "--height",
        "-m" => "--size-mode", "-i" => "--info", "-I" => "--no-info",
        "-k" => "--keep", "-C" => "--clear", "-c" => "--color",
        "-G" => "--gif", "-8" => "--8bit",
        "-g" => "--glyph", "-S" => "--static", "-p" => "--shell",
        "-v" | "-V" => "--version", "-h" => "--help", "-b" => "--tint",
        "-L" => "--lang", "-a" => "--startup",
        "-w" => "--save", "-f" => "--fps", "-P" => "--performance",
        "-u" => "--max-cpu", "-M" => "--max-memory", "-e" => "--eco",
        "-B" => "--benchmark", "conf" => "config", "ps" => "preset",
        "th" => "theme", "dr" => "doctor", "up" => "update", "un" => "uninstall",
        "-T" => "--theme", "-F" => "--fields", "-D" => "--layout", "-A" => "--accent",
        "-U" => "--updates", "mg" => "migrate", _ => key,
    }
}

#[derive(Default)]
struct Args {
    command: Option<String>,
    shell: Option<String>,
    startup: bool,
    theme: Option<String>,
    text: bool,
    still: bool,
    save: bool,
    language: Option<String>,
    params: Vec<String>,
    options: serde_json::Map<String, Value>,
}

fn parse(input: impl Iterator<Item=String>) -> Result<Args,String> {
    let mut args = Args::default();
    let mut input = input.peekable();
    while let Some(token) = input.next() {
        let (key, inline) = token.split_once('=').map_or((token.as_str(),None), |(k,v)| (k,Some(v)));
        let key = if key == "-a" && (inline.is_some() || input.peek().is_some_and(|v| !v.starts_with('-'))) {
            "--animation"
        } else { expand(key) };
        let error = || format!("{} {token} (-h)", tr("參數無效或缺少數值", "Invalid or missing argument"));
        let mut value = || inline.map(str::to_owned).or_else(|| input.next()).ok_or_else(error);
        let field = key.trim_start_matches("--").replace('-', "_");
        let option = match key {
            "--lang" => { args.language = Some(value()?); continue; }
            _ if matches!(args.command.as_deref(),Some("theme"|"update"|"doctor"|"uninstall")) => {
                args.params.push(token);
                continue;
            }
            "--text" if args.command.as_deref()==Some("configure") && inline.is_none() => {args.text=true;continue;}
            "--theme" => {args.theme=Some(value()?);continue;}
            "--help" | "--version" if inline.is_none() => {
                args.command = Some(key.to_owned());
                return Ok(args);
            }
            _ if matches!(args.command.as_deref(), Some("config"|"preset")) ||
                (args.command.as_deref() == Some("migrate") && key != "--shell") => {
                args.params.push(token);
                continue;
            }
            "--save" if inline.is_none() => { args.save = true; continue; }
            "--gif" | "--8bit" if inline.is_none() => {
                let display = if key == "--gif" { "gif" } else { "8bit" };
                args.options.insert("display".into(), json!(display));
                continue;
            }
            "--eco" if inline.is_none() => {
                args.options.insert("performance".into(), json!("eco"));
                continue;
            }
            "--animation" | "--fields" | "--layout" | "--accent" | "--updates" | "--performance" => json!(value()?),
            "--max-cpu" | "--max-memory" | "--fps" => json!(value()?.parse::<i64>().map_err(|_| error())?),
            "--tint" => {
                let tint = value()?;
                if tint::Choice::parse(&tint).is_none() {
                    return Err(format!("--tint: {}", tint::HINT));
                }
                json!(tint)
            }
            "--seconds-per-turn" => json!(value()?.parse::<f64>().map_err(|_| error())?),
            "--height" | "--loops" => {
                let v = value()?;
                if key == "--height" && v == "auto" { Value::Null }
                else { json!(v.parse::<i64>().map_err(|_| error())?) }
            }
            "--shell" | "--color" | "--glyph" | "--size-mode" => {
                let v = value()?;
                if key == "--shell" {
                    if !matches!(v.as_str(), "bash"|"zsh") { return Err(error()); }
                    args.shell = Some(v);
                    continue;
                }
                let choices: &[&str] = match key {
                    "--color" => &["auto","mono","256","truecolor"],
                    "--glyph" => &["auto","half","quadrant","sextant"],
                    _ => &["auto","fixed"],
                };
                if !choices.contains(&v.as_str()) { return Err(error()); }
                json!(v)
            }
            _ if inline.is_some() => return Err(error()),
            "--info" | "--no-info" => {
                args.options.insert("info".into(), json!(key == "--info"));
                continue;
            }
            "--keep" | "--clear" => {
                let keep = json!(key == "--keep");
                if args.options.insert("keep".into(), keep.clone()).is_some_and(|prev| prev != keep) {
                    return Err(tr("--keep 和 --clear 只能選一個", "Choose either --keep or --clear").into());
                }
                continue;
            }
            "--startup" => { args.startup = true; continue; }
            "--static" => { args.still = true; continue; }
            "theme" | "update" | "doctor" | "uninstall" | "config" | "preset" | "migrate" | "--benchmark" |
            "configure" | "install-hook" | "uninstall-hook" => {
                if args.command.is_some() { return Err(error()); }
                args.command = Some(key.to_string());
                continue;
            }
            _ => return Err(error()),
        };
        args.options.insert(field, option);
    }
    if args.command.as_deref()==Some("theme") && args.params.first().is_some_and(|v| matches!(v.as_str(),"preview"|"p")) {
        if args.params.len()!=2 || args.theme.is_some() {return Err(manage::usage());}
        args.theme=args.params.pop();
        args.command=None;
    }
    if args.theme.is_some() && (args.save || args.startup ||
        !matches!(args.command.as_deref(),None|Some("--benchmark"))) {return Err(manage::usage());}
    if args.shell.is_some() && !matches!(args.command.as_deref(), Some("install-hook"|"uninstall-hook"|"migrate")) {
        return Err(tr("--shell 僅適用於 install-hook 或 uninstall-hook", "--shell requires install-hook or uninstall-hook").into());
    }
    if args.startup && (args.command.is_some() || args.save) { return Err(manage::usage()); }
    if args.command.is_some() && args.command.as_deref() != Some("--benchmark")
        && (!args.options.is_empty() || args.save || args.still) { return Err(manage::usage()); }
    Ok(args)
}

fn interactive() -> bool {
    io::stdout().is_terminal() && match env::var("TERM").as_deref() {
        Ok("dumb") => false, Ok("") | Err(_) => cfg!(windows), _ => true
    }
}

fn merge(mut options: Value, args: Args) -> Result<Value,String> {
    if args.options.contains_key("height") && !args.options.contains_key("size_mode") {
        options["size_mode"] = json!(if args.options["height"].is_null() { "auto" } else { "fixed" });
    }
    if args.save && args.language.is_some() {
        options["lang"] = json!(if args.language.as_deref() == Some("auto") { "auto" } else { i18n::locale() });
    }
    options.as_object_mut().unwrap().extend(args.options);
    config::validate(options)
}

fn choose_theme(name:Option<&str>) -> Result<(),String> {
    let saved;
    let choice = match name {
        Some(v) => Some(v),
        None => {saved=theme::selected()?;saved.as_deref()}
    };
    match choice {
        None | Some("builtin") => Ok(()),
        Some(n) => graphics::select_theme(n),
    }
}

fn configure(text:bool)->Result<u8,String>{
    if text || !interactive() || !io::stdin().is_terminal() {return config::configure().map(|_|0);}
    let settings=config::load().unwrap_or_else(|_|config::defaults());
    choose_theme(None)?;
    match platform::configure(&settings) {
        Ok(Some(data))=>manage::save(&data)?,
        Ok(None)=>(),
        Err(e) if e.kind()==io::ErrorKind::Unsupported =>config::configure()?,
        Err(e)=>return Err(e.to_string()),
    }
    Ok(0)
}

fn run(args: Args) -> Result<u8,String> {
    let selected=args.theme.clone();
    let still = args.still;
    let save = args.save;
    let benchmark = args.command.as_deref() == Some("--benchmark");
    let startup = args.startup;
    if matches!(args.command.as_deref(), Some("-h"|"--help"|"--version")) {
        let text = if args.command.as_deref() == Some("--version") { env!("CARGO_PKG_VERSION") } else { i18n::help() };
        writeln!(io::stdout(), "{text}").map_err(|e| e.to_string())?;
        if args.command.as_deref() != Some("--version") { println!("{}", manage::help()); }
        return Ok(0);
    }
    let mut options = if startup {
        if !interactive() || !io::stdin().is_terminal() { return Ok(0); }
        let mut settings = config::load()?;
        let ssh = ["SSH_CONNECTION","SSH_CLIENT","SSH_TTY"].iter()
            .any(|k| env::var_os(k).is_some_and(|s| !s.is_empty()));
        if settings["scope"] != "all" && !(settings["scope"] == "ssh" && ssh) { return Ok(0); }
        if !playback::allow(&settings, ssh) { return Ok(0); }
        for name in ["glyph", "display"] {
            if let Some(value) = args.options.get(name) { settings[name] = value.clone(); }
        }
        settings
    } else {
        match args.command.as_deref() {
            Some("configure") => return configure(args.text),
            Some("theme") => return theme::run(&args.params).map(|_|0),
            Some(cmd @ ("update"|"doctor"|"uninstall")) => return update::run(cmd,&args.params).map(|_|0),
            Some("config"|"preset") => return manage::run(args.command.as_deref().unwrap(), &args.params).map(|_| 0),
            Some("migrate") => return migrate::run(args.shell.as_deref(), &args.params).map(|_| 0),
            Some("--benchmark") => (),
            Some(cmd) => return hook::run(cmd == "install-hook", args.shell.as_deref()).map(|_| 0),
            None => (),
        }
        match merge(config::load()?, args) {
            Ok(settings) => settings,
            Err(e) => { eprintln!("kuai: {e}"); return Ok(2); }
        }
    };
    if save { manage::save(&options)?; }
    if benchmark || io::stdout().is_terminal() || selected.is_some() {choose_theme(selected.as_deref())?;}
    if benchmark { return perf::benchmark(&options).map(|_| 0); }
    // A Windows SSH client can pass TERM=dumb even when the integrated
    // terminal supports images. Only an explicit image request may probe it.
    if !interactive() && !(options["display"] == "gif" && io::stdin().is_terminal() && io::stdout().is_terminal()) {
        let mut out = io::stdout().lock();
        writeln!(out, "Kuai Kuai").map_err(|e| e.to_string())?;
        if options["info"] == true {
            for line in system_info::lines(&options,false) { writeln!(out,"{line}").map_err(|e| e.to_string())?; }
        }
        return Ok(0);
    }
    let mode=options["updates"].as_str().unwrap_or("manual").to_owned();
    let check=(!startup && mode!="manual").then(||std::thread::spawn(move||update::periodic(&mode)));
    let signal=platform::run(&mut options,still).map_err(|e|e.to_string())?;
    if let Some(worker)=check {
        match worker.join() {
            Ok(Ok(Some(message))) | Ok(Err(message)) => eprintln!("kuai: {message}"),
            _=>(),
        }
    }
    Ok(if startup || signal==0 {0} else {128+signal})
}

fn main() -> ExitCode {
    let tokens: Vec<_> = env::args().skip(1).collect();
    if let Err(e) = i18n::init(&tokens) { eprintln!("kuai: {e}"); return 2.into(); }
    let args = match parse(tokens.into_iter()) {
        Ok(a) => a,
        Err(e) => { eprintln!("kuai: {e}"); return 2.into(); }
    };
    let startup = args.startup;
    match run(args) {
        Ok(code) => code.into(),
        Err(e) => {
            if !startup { eprintln!("kuai: {e}"); }
            u8::from(!startup).into()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shortcuts() {
        let args = |s: &str| parse(s.split_whitespace().map(str::to_owned));
        assert_eq!(args("cfg").unwrap().command.as_deref(), Some("configure"));
        assert_eq!(args("in -p bash").unwrap().shell.as_deref(), Some("bash"));
        assert_eq!(args("rm").unwrap().command.as_deref(), Some("uninstall-hook"));
        assert_eq!(args("-v").unwrap().command.as_deref(), Some("--version"));
        assert!(args("-vb").is_err());
        assert!(args("-b ultraviolet").is_err());
        let short = args("-b red -s 2 -l 3 -H 22 -m fixed -c 256 -g half -I -C -S").unwrap();
        assert!(short.still);
        assert_eq!(short.options, args("--tint red --seconds-per-turn 2 --loops 3 --height 22 --size-mode fixed --color 256 --glyph half --no-info --clear --static").unwrap().options);
    }

    #[test]
    fn overrides() {
        let opts = |s: &str| merge(config::validate(json!({"height":34})).unwrap(),
            parse(s.split_whitespace().map(str::to_string)).unwrap());
        assert_eq!(opts("--height auto").unwrap()["size_mode"], "auto");
        assert_eq!(opts("--height=54").unwrap()["size_mode"], "fixed");
        assert_eq!(opts("--size-mode auto").unwrap()["height"], 34);
        assert_eq!(opts("--no-info --glyph sextant").unwrap()["glyph"], "sextant");
        assert!(opts("--loops -1").is_err());
        assert!(parse(["--keep","--clear"].into_iter().map(str::to_string)).is_err());
    }
}
