use crate::tr;
use serde_json::Value;
use std::{env, net::IpAddr, path::Path, sync::OnceLock};
use sysinfo::{
    CpuRefreshKind, DiskRefreshKind, Disks, MemoryRefreshKind, ProcessRefreshKind,
    ProcessesToUpdate, System,
};

pub const FIELDS: &str = "host,os,uptime,kernel,cpu,ram,gpu,disk,shell,terminal,desktop,colors";
const DEFAULT_FIELDS: &str = "host,os,uptime";
const FIELD_COUNT: usize = 12;
static VALUES: [OnceLock<Option<String>>; FIELD_COUNT] = [const { OnceLock::new() }; FIELD_COUNT];

pub fn valid(fields: &str) -> bool {
    let mut seen = 0u16;
    fields.split(',').all(|field| {
        let Some(index) = FIELDS.split(',').position(|name| name == field) else {
            return false;
        };
        let bit = 1 << index;
        let unique = seen & bit == 0;
        seen |= bit;
        unique
    })
}

pub fn label(field: &str) -> &str {
    match field {
        "host" => tr("主機", "Host"),
        "os" => tr("作業系統", "OS"),
        "uptime" => tr("開機時間", "Uptime"),
        "kernel" => tr("核心", "Kernel"),
        "cpu" => "CPU",
        "ram" => tr("記憶體", "RAM"),
        "gpu" => "GPU",
        "disk" => tr("磁碟", "Disk"),
        "shell" => "Shell",
        "terminal" => tr("終端機", "Terminal"),
        "desktop" => tr("桌面", "Desktop"),
        "colors" => tr("色塊", "Palette"),
        _ => field,
    }
}

fn sanitize(text: &str) -> String {
    text.chars()
        .filter(|&ch| {
            !ch.is_control()
                && !matches!(ch, '\u{00ad}' | '\u{061c}' | '\u{200b}'..='\u{200f}'
                    | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}')
        })
        .take(160)
        .collect::<String>()
        .trim()
        .to_owned()
}

fn short_host(value: &str) -> Option<String> {
    let host = sanitize(value);
    if host.parse::<IpAddr>().is_ok() || host.contains(':') {
        return None;
    }
    host.split('.').next().filter(|s| !s.is_empty()).map(str::to_owned)
}

fn usage(used: u64, total: u64) -> Option<String> {
    if total == 0 {
        return None;
    }
    let gib = (1u64 << 30) as f64;
    let percent = used as f64 / total as f64 * 100.0;
    Some(format!("{:.1} / {:.1} GiB ({percent:.0}%)", used as f64 / gib, total as f64 / gib))
}

fn disk_usage() -> Option<String> {
    // The system volume is useful even when removable or private mounts are present.
    #[cfg(windows)]
    let root = format!("{}\\", env::var("SystemDrive").ok()?);
    #[cfg(not(windows))]
    let root = "/";
    let disks = Disks::new_with_refreshed_list_specifics(DiskRefreshKind::nothing());
    let mut entries = Vec::from(disks);
    let disk = entries.iter_mut().find(|disk| disk.mount_point() == Path::new(&root))?;
    disk.refresh_specifics(DiskRefreshKind::nothing().with_storage());
    let total = disk.total_space();
    usage(total.saturating_sub(disk.available_space()), total)
}

fn env_value(keys: &[&str]) -> Option<String> {
    keys.iter().find_map(|key| env::var(key).ok().filter(|value| !value.trim().is_empty()))
}

fn parent_shell() -> Option<String> {
    let mut system = System::new();
    let mut pid = sysinfo::get_current_pid().ok()?;
    for _ in 0..4 {
        system.refresh_processes_specifics(
            ProcessesToUpdate::Some(&[pid]),
            true,
            ProcessRefreshKind::nothing().without_tasks(),
        );
        let process = system.process(pid)?;
        let name = process.name().to_string_lossy();
        let normalized = name.to_ascii_lowercase();
        let shell_name = normalized.trim_start_matches('-').trim_end_matches(".exe");
        if matches!(
            shell_name,
            "sh" | "bash" | "dash" | "ash" | "zsh" | "fish" | "ksh" | "csh"
                | "tcsh" | "nu" | "xonsh" | "elvish" | "cmd" | "powershell" | "pwsh"
        ) {
            return Some(name.trim_start_matches('-').to_owned());
        }
        pid = process.parent()?;
    }
    None
}

fn shell() -> Option<String> {
    if let Some(name) = parent_shell() {
        return Some(name);
    }
    let value = env_value(&["SHELL", "COMSPEC"])?;
    value.rsplit(['/', '\\']).next().map(str::to_owned)
}

fn terminal() -> Option<String> {
    if env::var_os("WT_SESSION").is_some() {
        return Some("Windows Terminal".into());
    }
    env_value(&["TERM_PROGRAM", "TERMINAL_EMULATOR", "TERM"])
}

fn desktop() -> Option<String> {
    if cfg!(windows) {
        Some("Windows".into())
    } else if cfg!(target_os = "macos") {
        Some("Aqua".into())
    } else {
        env_value(&["XDG_CURRENT_DESKTOP", "XDG_SESSION_DESKTOP", "DESKTOP_SESSION"])
    }
}

#[cfg(windows)]
fn graphics_devices() -> Vec<String> {
    #[repr(C)]
    struct DisplayDevice {
        size: u32,
        name: [u16; 32],
        description: [u16; 128],
        state: u32,
        id: [u16; 128],
        key: [u16; 128],
    }
    #[link(name = "user32")]
    unsafe extern "system" {
        fn EnumDisplayDevicesW(
            device: *const u16, index: u32, output: *mut DisplayDevice, flags: u32,
        ) -> i32;
    }
    let mut names = Vec::new();
    for index in 0..32 {
        let mut device = DisplayDevice {
            size: size_of::<DisplayDevice>() as u32,
            name: [0; 32],
            description: [0; 128],
            state: 0,
            id: [0; 128],
            key: [0; 128],
        };
        // Null selects display adapters, and the struct supplies the API's full writable buffer.
        if unsafe { EnumDisplayDevicesW(std::ptr::null(), index, &mut device, 0) } == 0 {
            break;
        }
        const MIRRORING_DRIVER: u32 = 0x0000_0008;
        if device.state & MIRRORING_DRIVER == 0 {
            let end = device.description.iter().position(|&ch| ch == 0).unwrap_or(device.description.len());
            names.push(String::from_utf16_lossy(&device.description[..end]));
        }
    }
    names
}

#[cfg(target_os = "linux")]
fn graphics_devices() -> Vec<String> {
    use std::fs;

    fn describe(path: &Path) -> Option<String> {
        let name = path.file_name()?.to_str()?.strip_prefix("card")?;
        if name.is_empty() || !name.bytes().all(|ch| ch.is_ascii_digit()) {
            return None;
        }
        let data = fs::read_to_string(path.join("device/uevent")).ok()?;
        let driver = data.lines().find_map(|line| line.strip_prefix("DRIVER="));
        let pci = data.lines().find_map(|line| line.strip_prefix("PCI_ID="));
        match (driver, pci) {
            (Some(driver), Some(pci)) => Some(format!("{driver} ({pci})")),
            (Some(value), None) | (None, Some(value)) => Some(value.to_owned()),
            _ => None,
        }
    }

    fs::read_dir("/sys/class/drm")
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .filter_map(|entry| describe(&entry.path()))
        .collect()
}

#[cfg(target_os = "macos")]
fn graphics_devices() -> Vec<String> {
    let result = std::process::Command::new("/usr/sbin/system_profiler")
        .args(["SPDisplaysDataType", "-json", "-detailLevel", "mini", "-timeout", "2"])
        .output()
        .ok()
        .filter(|output| output.status.success())
        .and_then(|output| serde_json::from_slice::<Value>(&output.stdout).ok());
    result.iter()
        .filter_map(|data| data["SPDisplaysDataType"].as_array())
        .flatten()
        .filter_map(|card| card["sppci_model"].as_str().or_else(|| card["_name"].as_str()))
        .map(str::to_owned)
        .collect()
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
fn graphics_devices() -> Vec<String> {
    Vec::new()
}

fn collect(field: &str) -> Option<String> {
    match field {
        "host" => short_host(&System::host_name()?),
        "os" => System::long_os_version().or_else(|| Some(env::consts::OS.into())),
        "uptime" => {
            let minutes = System::uptime() / 60;
            Some(format!("{}d {}h {}m", minutes / 1440, minutes / 60 % 24, minutes % 60))
        }
        "kernel" => System::kernel_version(),
        "cpu" => {
            let mut system = System::new();
            system.refresh_cpu_list(CpuRefreshKind::nothing());
            let cpus = system.cpus();
            let model = cpus.iter().map(|cpu| cpu.brand().trim()).find(|name| !name.is_empty());
            let model = model.unwrap_or(env::consts::ARCH);
            Some(format!("{model} × {}", cpus.len().max(1)))
        }
        "ram" => {
            let mut system = System::new();
            system.refresh_memory_specifics(MemoryRefreshKind::nothing().with_ram());
            usage(system.used_memory(), system.total_memory())
        }
        "gpu" => {
            let mut names = graphics_devices();
            names.sort();
            names.dedup();
            Some(names.join(" / "))
        }
        "disk" => disk_usage(),
        "shell" => shell(),
        "terminal" => terminal(),
        "desktop" => desktop(),
        _ => None,
    }
}

fn accent(name: &str) -> Option<u8> {
    match name {
        "green" => Some(32),
        "blue" => Some(34),
        "cyan" => Some(36),
        "yellow" => Some(33),
        "pink" => Some(35),
        _ => None,
    }
}

fn palette(ansi: bool) -> String {
    if ansi {
        (40..48).map(|code| format!("\x1b[{code}m  \x1b[0m")).collect()
    } else {
        "■■■■■■■■".into()
    }
}

pub fn lines(options: &Value, ansi: bool) -> Vec<String> {
    format_lines(options, ansi, |index, field| {
        VALUES[index].get_or_init(|| {
            collect(field).map(|value| sanitize(&value)).filter(|value| !value.is_empty())
        }).clone()
    })
}

fn format_lines(
    options: &Value,
    ansi: bool,
    mut value: impl FnMut(usize, &str) -> Option<String>,
) -> Vec<String> {
    if options["info"] != true {
        return Vec::new();
    }
    let fields = options["fields"].as_str().filter(|fields| valid(fields)).unwrap_or(DEFAULT_FIELDS);
    let accent = ansi.then(|| accent(options["accent"].as_str().unwrap_or_default())).flatten();
    fields.split(',').filter_map(|field| {
        let index = FIELDS.split(',').position(|name| name == field)?;
        let label = label(field);
        let text = if field == "colors" { palette(ansi) } else { value(index, field)? };
        Some(match accent {
            Some(code) => format!("\x1b[{code}m{label}\x1b[0m  {text}"),
            None => format!("{label}  {text}"),
        })
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn field_list_is_nonempty_known_and_unique() {
        assert_eq!(FIELDS.split(',').count(), FIELD_COUNT);
        assert!(valid(FIELDS));
        assert!(valid("colors,ram,host"));
        for invalid in ["", "host,", "host, host", "gpu,gpu", "ip", "domain"] {
            assert!(!valid(invalid), "{invalid}");
        }
    }

    #[test]
    fn short_host_drops_dns_suffixes_and_ips() {
        assert_eq!(short_host("box.company.test"), Some("box".into()));
        assert_eq!(short_host("192.0.2.1"), None);
        assert_eq!(short_host("2001:db8::1"), None);
        assert_eq!(sanitize(" x\x1b]52;\x07\u{202e}\u{200b}\ny "), "x]52;y");
    }

    #[test]
    fn disabled_does_not_call_collector_and_enabled_keeps_field_order() {
        assert!(format_lines(&json!({"info":false,"fields":FIELDS}), true, |_, _| unreachable!()).is_empty());
        let options = json!({"info":true,"fields":"ram,gpu,host,colors","accent":"cyan"});
        let mock = |_, field: &str| (field != "gpu").then(|| field.to_owned());
        let plain = format_lines(&options, false, mock);
        assert_eq!(plain.len(), 3);
        assert!(plain[0].ends_with("ram"));
        assert!(plain[1].ends_with("host"));
        assert!(plain[2].ends_with("■■■■■■■■"));
        assert!(plain.iter().all(|line| !line.contains('\x1b')));
        let colored = format_lines(&options, true, mock);
        assert!(colored[0].starts_with("\x1b[36m"));
        assert!(colored[2].contains("\x1b[47m"));
    }
}
