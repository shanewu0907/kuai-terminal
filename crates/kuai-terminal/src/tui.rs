use crate::{config, motion, player::{Player, Size, Terminal}, system_info, tr};
use serde_json::{Value, json};
use std::{fmt::Write as _, io};
use unicode_width::UnicodeWidthChar;

const ENTER: &str = "\x1b[?1049h\x1b[?25l";
const LEAVE: &str = "\x1b[?2026l\x1b[0m\x1b[?25h\x1b[?1049l";
const TINTS: &str = "green,yellow,red,gray,blue,purple,pink,orange,white,black,random,lucky,rainbow,breathing,cycle";
const CATEGORIES: &[&[&str]] = &[
    &["tint", "display", "color", "glyph", "size_mode", "height"],
    &["animation", "seconds_per_turn", "loops", "keep", "playback", "cooldown"],
    &["info", "fields", "layout", "accent"],
    &["performance", "fps", "max_cpu", "max_memory"],
    &["scope", "updates", "lang"],
];

pub fn usable((columns, rows): Size) -> bool {
    columns >= 50 && rows >= 14
}

fn category(index: usize) -> &'static str {
    match index {
        0 => tr("外觀", "Appearance"),
        1 => tr("播放", "Playback"),
        2 => tr("系統資訊", "System information"),
        3 => tr("效能", "Performance"),
        _ => tr("一般", "General"),
    }
}

fn label(key: &str) -> &str {
    match key {
        "tint" => tr("包裝顏色", "Bag color"),
        "display" => tr("顯示格式", "Display"),
        "color" => tr("終端色彩", "Terminal colors"),
        "glyph" => tr("字元模式", "Glyph"),
        "size_mode" => tr("畫面大小", "Size mode"),
        "height" => tr("列高", "Height"),
        "animation" => tr("動畫", "Animation"),
        "seconds_per_turn" => tr("每圈秒數", "Seconds per turn"),
        "loops" => tr("播放圈數", "Turns"),
        "keep" => tr("保留正面", "Keep front frame"),
        "playback" => tr("自動播放頻率", "Autoplay frequency"),
        "cooldown" => tr("冷卻秒數", "Cooldown seconds"),
        "info" => tr("顯示資訊", "Show information"),
        "fields" => tr("欄位與順序", "Fields and order"),
        "layout" => tr("資訊版面", "Layout"),
        "accent" => tr("資訊色彩", "Accent"),
        "performance" => tr("效能模式", "Performance mode"),
        "fps" => tr("每秒影格上限", "FPS limit"),
        "max_cpu" => tr("CPU 上限 %", "CPU limit %"),
        "max_memory" => tr("記憶體上限 MiB", "Memory limit MiB"),
        "scope" => tr("自動播放範圍", "Autoplay scope"),
        "updates" => tr("更新模式", "Update mode"),
        "lang" => tr("語言", "Language"),
        _ => key,
    }
}

fn choices(key: &str) -> Option<&'static str> {
    match key {
        "tint" => Some(TINTS),
        "display" => Some("8bit,gif"),
        "color" => Some("auto,truecolor,256,mono"),
        "glyph" => Some("auto,sextant,quadrant,half"),
        "size_mode" => Some("auto,fixed"),
        "animation" => Some(motion::NAMES),
        "keep" | "info" => Some("false,true"),
        "playback" => Some("once,always,cooldown"),
        "layout" => Some("side,below,compact"),
        "accent" => Some("plain,green,blue,cyan,yellow,pink"),
        "performance" => Some("auto,eco,balanced,smooth"),
        "scope" => Some("all,ssh,manual"),
        "updates" => Some("manual,notify,download"),
        "lang" => Some("auto,zh-TW,zh-CN,en,ja,ko"),
        _ => None,
    }
}

fn display(value: &Value) -> String {
    match value {
        Value::Null => "auto".into(),
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

fn parse(key: &str, input: &str) -> Value {
    let text = input.trim();
    match key {
        "info" | "keep" | "height" | "seconds_per_turn" | "loops" | "cooldown"
        | "fps" | "max_cpu" | "max_memory" => {
            if text == "auto" {
                Value::Null
            } else {
                serde_json::from_str(text).unwrap_or_else(|_| json!(text))
            }
        }
        _ => json!(text),
    }
}

fn updated(options: &Value, key: &str, input: &str) -> Result<Value, String> {
    let mut next = options.clone();
    next[key] = parse(key, input);
    if key == "size_mode" && next[key] == "fixed" && next["height"].is_null() {
        next["height"] = json!(34);
    }
    if key == "height" {
        next["size_mode"] = json!(if next[key].is_null() { "auto" } else { "fixed" });
    }
    config::validate(next)
}

fn swatch(value: &str, ansi: bool) -> String {
    if !ansi {
        return String::new();
    }
    let code = match value {
        "green" => 34,
        "yellow" => 226,
        "red" => 196,
        "gray" => 244,
        "blue" => 33,
        "purple" => 135,
        "pink" => 205,
        "orange" => 208,
        "white" => 255,
        "black" => 16,
        "cyan" => 51,
        _ => return String::new(),
    };
    format!(" \x1b[48;5;{code}m  \x1b[0m")
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Key {
    Up,
    Down,
    Left,
    Right,
    Enter,
    Escape,
    Backspace,
    Clear,
    Character(char),
}

fn keys(input: &[u8]) -> Vec<Key> {
    let mut keys = Vec::new();
    let mut i = 0;
    while let Some(&byte) = input.get(i) {
        i += 1;
        let key = match byte {
            0x1b => match input.get(i..i + 2) {
                Some([b'[' | b'O', arrow @ (b'A'..=b'D')]) => {
                    i += 2;
                    match arrow {
                        b'A' => Key::Up,
                        b'B' => Key::Down,
                        b'C' => Key::Right,
                        _ => Key::Left,
                    }
                }
                Some([b'[', _]) => {
                    // Modifiers and other CSI keys are not text input.
                    i += 1;
                    while let Some(&ch) = input.get(i) {
                        i += 1;
                        if (0x40..=0x7e).contains(&ch) {
                            break;
                        }
                    }
                    continue;
                }
                _ => Key::Escape,
            },
            b'\r' | b'\n' => Key::Enter,
            0x08 | 0x7f => Key::Backspace,
            0x15 => Key::Clear,
            b' '..=b'~' => Key::Character(char::from(byte)),
            _ => continue,
        };
        keys.push(key);
    }
    keys
}

enum Edit {
    Choice { key: &'static str, values: Vec<&'static str>, selected: usize },
    Text { key: &'static str, text: String },
}

impl Edit {
    fn current(&self) -> (&'static str, &str) {
        match self {
            Self::Choice { key, values, selected } => (key, values[*selected]),
            Self::Text { key, text } => (key, text),
        }
    }
}

struct Menu {
    draft: Value,
    section: Option<usize>,
    selected: usize,
    edit: Option<Edit>,
    message: String,
}

enum Action {
    Continue,
    Save(Value),
    Cancel,
}

fn navigate(selected: &mut usize, length: usize, direction: Key) {
    match direction {
        Key::Up | Key::Left => *selected = (*selected + length - 1) % length,
        Key::Down | Key::Right => *selected = (*selected + 1) % length,
        _ => {}
    }
}

impl Menu {
    fn new(draft: Value) -> Self {
        Self { draft, section: None, selected: 0, edit: None, message: String::new() }
    }

    fn effective(&self) -> Option<Value> {
        let (key, input) = self.edit.as_ref()?.current();
        updated(&self.draft, key, input).ok()
    }

    fn select(&mut self, key: Key) -> Action {
        self.message.clear();
        if let Some(edit) = self.edit.as_mut() {
            match key {
                Key::Enter => {
                    let (name, input) = edit.current();
                    match updated(&self.draft, name, input) {
                        Ok(options) => {
                            self.draft = options;
                            self.edit = None;
                        }
                        Err(message) => self.message = message,
                    };
                }
                Key::Escape => self.edit = None,
                _ => match edit {
                    Edit::Choice { key: name, values, selected } => {
                        if key == Key::Character('e') && matches!(*name, "animation" | "tint") {
                            self.edit = Some(Edit::Text { key: name, text: display(&self.draft[*name]) });
                        } else {
                            navigate(selected, values.len(), key);
                        }
                    }
                    Edit::Text { text, .. } => match key {
                        Key::Backspace => { text.pop(); }
                        Key::Clear => text.clear(),
                        Key::Character(ch) if text.len() < 256 => text.push(ch),
                        _ => {}
                    },
                },
            }
            return Action::Continue;
        }

        let Some(section) = self.section else {
            let categories = CATEGORIES.len();
            match key {
                Key::Escape | Key::Character('q') => return Action::Cancel,
                Key::Enter if self.selected < categories => {
                    self.section = Some(self.selected);
                    self.selected = 0;
                }
                Key::Enter if self.selected == categories => {
                    match config::validate(self.draft.clone()) {
                        Ok(value) => return Action::Save(value),
                        Err(message) => self.message = message,
                    }
                }
                Key::Enter if self.selected == categories + 1 => {
                    self.draft = config::defaults();
                    self.message = tr("已恢復預設。選擇儲存後套用。", "Defaults restored. Choose Save to apply.").into();
                }
                Key::Enter => return Action::Cancel,
                _ => navigate(&mut self.selected, categories + 3, key),
            }
            return Action::Continue;
        };

        match key {
            Key::Escape | Key::Left => {
                self.section = None;
                self.selected = section;
            }
            Key::Enter | Key::Right => {
                let name = CATEGORIES[section][self.selected];
                let text = display(&self.draft[name]);
                self.edit = Some(match choices(name) {
                    Some(list) => {
                        let values: Vec<_> = list.split(',').collect();
                        let selected = values.iter().position(|&value| value == text).unwrap_or(0);
                        Edit::Choice { key: name, values, selected }
                    }
                    None => Edit::Text { key: name, text },
                });
            }
            _ => navigate(&mut self.selected, CATEGORIES[section].len(), key),
        }
        Action::Continue
    }
}

fn clipped(text: &str, width: usize) -> &str {
    let mut remaining = width;
    let end = text.char_indices().find_map(|(index, ch)| {
        let size = UnicodeWidthChar::width(ch).unwrap_or(0);
        if size > remaining {
            return Some(index);
        }
        remaining -= size;
        None
    });
    &text[..end.unwrap_or(text.len())]
}

fn put(output: &mut String, row: usize, column: usize, text: &str) {
    let _ = write!(output, "\x1b[{row};{column}H{text}\x1b[0m");
}

fn menu_line(output: &mut String, width: usize, row: usize, selected: bool, name: &str, suffix: &str) {
    let marker = if selected { "> " } else { "  " };
    let text = format!("{marker}{name}");
    put(output, row, 1, &format!("{}{suffix}", clipped(&text, width.saturating_sub(4))));
}

fn render(menu: &Menu, player: &Player, size: Size, elapsed: f64) -> String {
    let mut output = String::from("\x1b[?2026h\x1b[0m\x1b[H\x1b[2J");
    if !usable(size) {
        let note = tr("請放大視窗至 50 × 14。Esc 可返回。", "Resize to 50 × 14. Esc goes back.");
        if size.0 > 1 && size.1 > 0 {
            put(&mut output, 1, 1, clipped(note, usize::from(size.0 - 1)));
        }
        output.push_str("\x1b[?2026l");
        return output;
    }

    let columns = usize::from(size.0);
    let rows = usize::from(size.1);
    let menu_width = (columns / 2).clamp(25, 42);
    let list_height = rows - 5;
    let title = match (&menu.edit, menu.section) {
        (Some(edit), _) => label(edit.current().0),
        (None, Some(section)) => category(section),
        (None, None) => tr("乖乖設定", "Kuai settings"),
    };
    put(&mut output, 1, 1, clipped(title, menu_width - 1));

    match &menu.edit {
        Some(Edit::Choice { key, values, selected }) => {
            let start = selected.saturating_sub(list_height - 1);
            let show_color = matches!(*key, "tint" | "accent")
                && menu.draft["color"] != "mono"
                && !(menu.draft["color"] == "auto" && std::env::var_os("NO_COLOR").is_some());
            for (i, option) in values.iter().enumerate().skip(start).take(list_height) {
                menu_line(&mut output, menu_width, i - start + 2, i == *selected, option, &swatch(option, show_color));
            }
        }
        Some(Edit::Text { key, text }) => {
            let field_hint = match *key {
                "fields" => Some(system_info::FIELDS),
                "animation" => Some(motion::NAMES),
                "tint" => Some("#RRGGBB / R,G,B"),
                _ => None,
            };
            let visible = &text[text.len().saturating_sub(menu_width - 3)..];
            put(&mut output, 3, 1, &format!("> {visible}"));
            if let Some(hint) = field_hint {
                let mut line = String::new();
                let mut row = 5;
                for word in hint.split_inclusive(',') {
                    if line.len() + word.len() >= menu_width {
                        put(&mut output, row, 1, &line);
                        row += 1;
                        line.clear();
                    }
                    line.push_str(word);
                }
                put(&mut output, row, 1, &line);
            }
        }
        None => {
            if let Some(section) = menu.section {
                for (i, key) in CATEGORIES[section].iter().enumerate() {
                    let entry = format!("{}  {}", label(key), display(&menu.draft[*key]));
                    menu_line(&mut output, menu_width, i + 2, i == menu.selected, &entry, "");
                }
            } else {
                for i in 0..CATEGORIES.len() + 3 {
                    let name = match i.checked_sub(CATEGORIES.len()) {
                        Some(0) => tr("儲存並離開", "Save and exit"),
                        Some(1) => tr("恢復預設", "Restore defaults"),
                        Some(_) => tr("取消離開", "Cancel"),
                        None => category(i),
                    };
                    menu_line(&mut output, menu_width, i + 2, i == menu.selected, name, "");
                }
            }
        }
    }

    let preview_column = menu_width + 2;
    let width = columns - preview_column;
    put(&mut output, 1, preview_column, tr("預覽", "Preview"));
    for (i, line) in player.preview((width as u16, list_height as u16), elapsed).iter().take(list_height).enumerate() {
        put(&mut output, i + 2, preview_column, line);
    }

    if !menu.message.is_empty() {
        put(&mut output, rows - 2, 1, clipped(&menu.message, columns - 1));
    }
    let guide = match &menu.edit {
        Some(Edit::Text { .. }) => tr("Ctrl+U 清空 · Enter 確認 · Esc 返回", "Ctrl+U clear · Enter apply · Esc back"),
        Some(Edit::Choice { key: "tint" | "animation", .. }) => {
            tr("方向鍵選擇 · e 自訂 · Enter 確認 · Esc 返回", "Arrows select · e custom · Enter apply · Esc back")
        }
        Some(Edit::Choice { .. }) => tr("方向鍵選擇 · Enter 確認 · Esc 返回", "Arrows select · Enter apply · Esc back"),
        None => tr("↑↓ 選擇 · Enter 開啟 · Esc 返回", "↑↓ Select · Enter open · Esc back"),
    };
    put(&mut output, rows - 1, 1, clipped(guide, columns - 1));
    output.push_str("\x1b[?2026l");
    output
}

pub fn run(tty: &mut impl Terminal, options: &Value) -> io::Result<Option<Value>> {
    let mut menu = Menu::new(options.clone());
    let mut preview_options = menu.draft.clone();
    let mut player = Player::new(&preview_options);
    let mut started = tty.now();
    let result = (|| {
        tty.write(ENTER)?;
        while !tty.stopped() {
            let effective = menu.effective();
            let current = effective.as_ref().unwrap_or(&menu.draft);
            if *current != preview_options {
                preview_options = current.clone();
                player = Player::new(current);
                started = tty.now();
            }
            tty.write(&render(&menu, &player, tty.size(), tty.now() - started))?;
            for key in keys(&tty.key()?) {
                match menu.select(key) {
                    Action::Continue => {}
                    Action::Save(settings) => return Ok(Some(settings)),
                    Action::Cancel => return Ok(None),
                }
            }
        }
        Ok(None)
    })();
    let restored = tty.write(LEAVE);
    match result {
        Ok(value) => restored.map(|()| value),
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn previews_choice_and_cancels_without_changing_draft() {
        let mut menu = Menu::new(config::defaults());
        menu.select(Key::Enter);
        menu.select(Key::Enter);
        menu.select(Key::Down);
        assert_eq!(menu.effective().unwrap()["tint"], "yellow");
        assert_eq!(menu.draft["tint"], "green");
        menu.select(Key::Escape);
        assert_eq!(menu.draft["tint"], "green");
        menu.select(Key::Enter);
        menu.select(Key::Down);
        menu.select(Key::Enter);
        assert_eq!(menu.draft["tint"], "yellow");
        menu.select(Key::Escape);
        assert!(matches!(menu.select(Key::Escape), Action::Cancel));
    }

    #[test]
    fn settings_restore_stages_defaults_and_only_save_returns_settings() {
        let options = config::validate(json!({"height":24,"tint":"pink"})).unwrap();
        let mut menu = Menu::new(options);
        menu.selected = CATEGORIES.len() + 1;
        assert!(matches!(menu.select(Key::Enter), Action::Continue));
        assert_eq!(menu.draft, config::defaults());
        menu.select(Key::Up);
        assert!(matches!(menu.select(Key::Enter), Action::Save(value) if value == config::defaults()));
    }

    #[test]
    fn editors_use_config_validation_and_keep_the_order_of_info_fields() {
        let defaults = config::defaults();
        assert_eq!(updated(&defaults, "fields", "ram,host,os").unwrap()["fields"], "ram,host,os");
        assert!(updated(&defaults, "fields", "host,host").is_err());
        assert!(updated(&defaults, "animation", "spin,,fade").is_err());
        assert_eq!(updated(&defaults, "height", "24").unwrap()["size_mode"], "fixed");
        assert_eq!(updated(&defaults, "size_mode", "fixed").unwrap()["height"], 34);
    }

    #[test]
    fn arrow_sequences_and_batched_input_are_distinct() {
        assert_eq!(keys(b"\x1b[A\x1bOB\r\x1b"), [Key::Up, Key::Down, Key::Enter, Key::Escape]);
        assert_eq!(keys(b"\x1b[1;5A#\x7f"), [Key::Character('#'), Key::Backspace]);
    }

    struct Fake { keys: Vec<Vec<u8>>, output: String }

    impl Terminal for Fake {
        fn size(&self) -> Size { (50, 14) }
        fn now(&self) -> f64 { 0.0 }
        fn write(&mut self, text: &str) -> io::Result<()> { self.output.push_str(text); Ok(()) }
        fn wait(&mut self, _: f64) -> io::Result<bool> { Ok(false) }
        fn key(&mut self) -> io::Result<Vec<u8>> {
            self.keys.pop().ok_or_else(|| io::Error::from(io::ErrorKind::UnexpectedEof))
        }
    }

    #[test]
    fn fullscreen_restores_terminal_on_cancel_and_input_failure() {
        let defaults = config::defaults();
        let mut cancel = Fake { keys: vec![b"\x1b".to_vec()], output: String::new() };
        assert!(run(&mut cancel, &defaults).unwrap().is_none());
        assert!(cancel.output.starts_with(ENTER));
        assert!(cancel.output.ends_with(LEAVE));
        let mut eof = Fake { keys: vec![], output: String::new() };
        assert!(run(&mut eof, &defaults).is_err());
        assert!(eof.output.ends_with(LEAVE));
    }
}
