//! Standalone release management. Package-owned and development binaries are read-only.
use crate::{config, manage::usage, tr};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    env, fs,
    fs::{File, OpenOptions},
    io::{self, IsTerminal, Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{SystemTime, UNIX_EPOCH},
};

const VERSION: &str = env!("CARGO_PKG_VERSION");
const REPO: &str = "shanewu0907/kuai-terminal";
const MAX_METADATA: u64 = 4 * 1024 * 1024;
const MAX_ARTIFACT: u64 = 256 * 1024 * 1024;
const DAY: u64 = 86400;

fn error(err: impl std::fmt::Display) -> String {
    err.to_string()
}

fn integrity() -> String {
    tr("檔案完整性驗證失敗。", "File integrity verification failed.").into()
}

fn regular(path: &Path) -> Result<fs::Metadata, String> {
    let metadata = fs::symlink_metadata(path).map_err(error)?;
    if !metadata.is_file() {
        return Err(integrity());
    }
    Ok(metadata)
}

fn digest(path: &Path) -> Result<String, String> {
    if regular(path)?.len() > MAX_ARTIFACT {
        return Err(integrity());
    }
    let mut sha = Sha256::new();
    let mut file = File::open(path).map_err(error)?;
    io::copy(&mut file, &mut sha).map_err(error)?;
    Ok(format!("{:x}", sha.finalize()))
}

fn valid_digest(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|b| b.is_ascii_hexdigit())
}

fn clock() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()
}

fn ssh() -> bool {
    ["SSH_CONNECTION", "SSH_CLIENT", "SSH_TTY"]
        .iter()
        .any(|name| env::var_os(name).is_some_and(|value| !value.is_empty()))
}

fn standalone_path() -> Option<PathBuf> {
    if cfg!(windows) {
        return env::var_os("LOCALAPPDATA")
            .filter(|root| Path::new(root).is_absolute())
            .map(|root| PathBuf::from(root).join("Programs/kuai/kuai.exe"));
    }
    env::home_dir().filter(|home| home.is_absolute()).map(|home| home.join(".local/bin/kuai"))
}

fn current_exe() -> Result<PathBuf, String> {
    env::current_exe().and_then(fs::canonicalize).map_err(error)
}

fn standalone(exe: &Path, expected: &Path) -> bool {
    // Require the installed file itself. A symlink to a package or test binary
    // must not turn that binary into a standalone installation.
    let Some(parent) = expected.parent() else { return false };
    let Some(grandparent) = parent.parent() else { return false };
    let no_redirect = [parent, grandparent].iter().all(|path| {
        fs::symlink_metadata(path).is_ok_and(|m| m.is_dir() && !m.file_type().is_symlink())
    });
    if !no_redirect || regular(expected).is_err() || !fs::canonicalize(expected).is_ok_and(|path| path == exe) {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        // Exact installation path and user ownership of the binary and directories.
        let user = unsafe { libc::geteuid() };
        [expected, parent, grandparent].iter().all(|path| {
            fs::metadata(path).is_ok_and(|m| m.uid() == user && m.mode() & 0o022 == 0)
        })
    }
    #[cfg(not(unix))]
    {
        true
    }
}

fn package_manager(exe: &Path) -> Option<&'static str> {
    let path = exe.to_string_lossy().to_ascii_lowercase().replace('\\', "/");
    for (marker, manager) in [
        ("/cellar/", "Homebrew"),
        ("/scoop/apps/", "Scoop"),
        ("/microsoft/winget/packages/", "WinGet"),
        ("/microsoft/winget/links/", "WinGet"),
        ("/chocolatey/", "Chocolatey"),
        ("/pipx/venvs/", "pipx"),
    ] {
        if path.contains(marker) {
            return Some(manager);
        }
    }
    if exe.parent().is_some_and(|path| path.ends_with(".cargo/bin"))
        || env::var_os("CARGO_HOME").is_some_and(|home| exe.starts_with(PathBuf::from(home).join("bin")))
    {
        return Some("Cargo");
    }
    if !cfg!(target_os = "linux") || !exe.starts_with("/usr") {
        return None;
    }
    for (tool, argument, manager) in [
        ("/usr/bin/dpkg-query", "-S", "APT/dpkg"),
        ("/usr/bin/rpm", "-qf", "RPM"),
        ("/usr/bin/pacman", "-Qo", "pacman"),
        ("/sbin/apk", "--who-owns", "APK"),
    ] {
        let mut command = Command::new(tool);
        if manager == "APK" {
            command.arg("info");
        }
        if command.arg(argument).arg(exe).stdin(Stdio::null()).stdout(Stdio::null())
            .stderr(Stdio::null()).status().is_ok_and(|s| s.success())
        {
            return Some(manager);
        }
    }
    None
}

fn require_standalone(exe: &Path) -> Result<(), String> {
    if let Some(manager) = package_manager(exe) {
        return Err(format!("{} {manager}", tr("請使用原套件管理器處理", "Use the original package manager:")));
    }
    if standalone_path().is_some_and(|path| standalone(exe, &path)) {
        Ok(())
    } else {
        Err(format!("{} {}", tr("未能確認為獨立安裝", "Standalone installation could not be verified:"), exe.display()))
    }
}

// Match the version grammar used by packaging/package.py.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
struct Version {
    numbers: [u64; 3],
    channel: u8,
    revision: u64,
}

impl Version {
    fn parse(text: &str) -> Option<Self> {
        fn number(value: &str) -> Option<u64> {
            let parsed: u64 = value.parse().ok()?;
            (parsed.to_string() == value).then_some(parsed)
        }
        let (core, suffix) = text.split_once('-').map_or((text, None), |(a, b)| (a, Some(b)));
        let mut parts = core.split('.');
        let numbers = [number(parts.next()?)?, number(parts.next()?)?, number(parts.next()?)?];
        if parts.next().is_some() {
            return None;
        }
        let (channel, revision) = match suffix {
            None => (2, 0),
            Some(suffix) => {
                let (label, revision) = suffix.split_once('.')?;
                (match label {
                    "alpha" => 0,
                    "beta" => 1,
                    _ => return None,
                }, number(revision)?)
            }
        };
        Some(Self { numbers, channel, revision })
    }
}

#[derive(Clone, Copy)]
enum Channel<'a> {
    Stable,
    Beta,
    Exact(&'a str),
}

fn update_args(args: &[String]) -> Result<(bool, Channel<'_>), String> {
    let mut channel = Channel::Stable;
    let mut check = false;
    let mut args = args.iter().map(String::as_str);
    while let Some(arg) = args.next() {
        let (key, value) = arg.split_once('=').map_or((arg, None), |(a, b)| (a, Some(b)));
        match (key, value) {
            ("--check" | "-n", None) if !check => check = true,
            ("--beta" | "-b", None) if matches!(channel, Channel::Stable) => channel = Channel::Beta,
            ("--version" | "-v", _) if matches!(channel, Channel::Stable) => {
                let value = value.or_else(|| args.next()).ok_or_else(usage)?;
                Version::parse(value).ok_or_else(usage)?;
                channel = Channel::Exact(value);
            }
            _ => return Err(usage()),
        }
    }
    Ok((check, channel))
}

fn platform() -> Result<String, String> {
    let os = match env::consts::OS {
        "linux" => "linux",
        "macos" => "macos",
        "windows" => "windows",
        _ => return Err(tr("不支援此平台的更新程式。", "Updates are unavailable on this platform.").into()),
    };
    let arch = match env::consts::ARCH {
        "x86_64" => "x86_64",
        "aarch64" => "arm64",
        _ => return Err(tr("不支援此架構的更新程式。", "Updates are unavailable on this architecture.").into()),
    };
    Ok(format!("{os}-{arch}"))
}

fn curl(url: &str, limit: u64) -> Command {
    let mut command = Command::new("curl");
    // Ignore ~/.curlrc and allow GitHub's asset redirects only over HTTPS.
    command.args([
        "-q", "--fail", "--silent", "--show-error", "--location", "--max-redirs", "5",
        "--proto", "=https", "--proto-redir", "=https", "--connect-timeout", "5",
        "--max-time", if limit == MAX_ARTIFACT { "60" } else { "10" },
        "--max-filesize", &limit.to_string(),
        "--header", "User-Agent: kuai-terminal",
        "--header", "Accept: application/vnd.github+json",
        "--", url,
    ]);
    command
}

fn transfer(mut cmd: Command, mut output: impl Write, limit: u64) -> Result<(), String> {
    let mut child = cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null())
        .spawn().map_err(error)?;
    let pumped = io::copy(&mut child.stdout.take().unwrap().take(limit + 1), &mut output);
    if !matches!(pumped, Ok(count) if count <= limit) {
        let _ = child.kill();
    }
    let status = child.wait().map_err(error)?;
    if !status.success() || pumped.map_err(error)? > limit {
        return Err(tr("無法取得或解開版本檔案。", "Could not fetch or extract release assets.").into());
    }
    Ok(())
}

fn response(url: &str) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    transfer(curl(url, MAX_METADATA), &mut bytes, MAX_METADATA)?;
    Ok(bytes)
}

fn select(data: &[u8], channel: Channel<'_>) -> Result<String, String> {
    let release: Value = serde_json::from_slice(data).map_err(error)?;
    let entries = release.as_array().map(Vec::as_slice).unwrap_or_else(|| std::slice::from_ref(&release));
    entries.iter().filter_map(|entry| {
        let tag = entry["tag_name"].as_str()?.strip_prefix('v')?;
        let version = Version::parse(tag)?;
        if entry["draft"].as_bool()? {
            return None;
        }
        let prerelease = entry["prerelease"].as_bool()?;
        let matches = match channel {
            Channel::Stable => !prerelease && version.channel == 2,
            Channel::Beta => prerelease && version.channel == 1,
            Channel::Exact(wanted) => tag == wanted && prerelease == (version.channel != 2),
        };
        matches.then_some((version, tag))
    }).max().map(|(_, tag)| tag.to_owned()).ok_or_else(|| {
        tr("找不到符合條件的已發布版本。", "No matching published release was found.").into()
    })
}

fn release_version(channel: Channel<'_>) -> Result<String, String> {
    let base = format!("https://api.github.com/repos/{REPO}/releases");
    let url = match channel {
        Channel::Stable => format!("{base}/latest"),
        Channel::Beta => format!("{base}?per_page=100"),
        Channel::Exact(version) => format!("{base}/tags/v{version}"),
    };
    select(&response(&url)?, channel)
}

fn lookup_checksum(data: &[u8], name: &str) -> Result<String, String> {
    let text = std::str::from_utf8(data).map_err(error)?;
    let mut matches = text.lines().filter_map(|line| {
        let (hash, file) = line.split_once(char::is_whitespace)?;
        (file.trim_start().trim_start_matches('*') == name).then_some(hash)
    });
    let hash = matches.next().filter(|hash| valid_digest(hash)).ok_or_else(integrity)?;
    if matches.next().is_some() {
        return Err(integrity());
    }
    Ok(hash.to_ascii_lowercase())
}

struct Release {
    version: String,
    basename: String,
    asset: String,
    url: String,
}

impl Release {
    fn new(version: String) -> Result<Self, String> {
        let basename = format!("kuai-terminal-{version}-{}", platform()?);
        let asset = format!("{basename}.tar.gz");
        let url = format!("https://github.com/{REPO}/releases/download/v{version}");
        Ok(Self { version, basename, asset, url })
    }

    fn checksum(&self) -> Result<String, String> {
        lookup_checksum(&response(&format!("{}/SHA256SUMS", self.url))?, &self.asset)
    }

    fn member(&self) -> String {
        format!("{}/kuai{}", self.basename, env::consts::EXE_SUFFIX)
    }

    fn extract(&self, archive: &Path, output: &Path) -> Result<(), String> {
        let member = self.member();
        let mut list = Command::new("tar");
        list.env_remove("TAR_OPTIONS").args(["-tvzf"]).arg(archive).args(["--", &member]);
        let mut description = Vec::new();
        transfer(list, &mut description, 4096)?;
        let description = std::str::from_utf8(&description).map_err(error)?;
        let mut lines = description.lines();
        let expected = format!(" {member}");
        if !lines.next().is_some_and(|line| line.starts_with('-') && line.ends_with(&expected))
            || lines.next().is_some()
        {
            return Err(integrity());
        }
        let mut extract = Command::new("tar");
        extract.env_remove("TAR_OPTIONS").args(["-xOzf"]).arg(archive).args(["--", &member]);
        let mut file = new_file(output)?;
        transfer(extract, &mut file, MAX_ARTIFACT)?;
        file.sync_all().map_err(error)?;
        executable(output)
    }
}

fn new_file(path: &Path) -> Result<File, String> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path).map_err(error)
}

fn executable(path: &Path) -> Result<(), String> {
    // Require the native binary signature before installing a tar member.
    let mut bytes = [0; 4];
    File::open(path).and_then(|mut f| f.read_exact(&mut bytes)).map_err(error)?;
    let valid = match env::consts::OS {
        "linux" => bytes == *b"\x7fELF",
        "macos" => bytes == [0xcf, 0xfa, 0xed, 0xfe],
        "windows" => bytes.starts_with(b"MZ"),
        _ => false,
    };
    if !valid {
        return Err(integrity());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).map_err(error)?;
    }
    Ok(())
}

fn private_directory() -> fs::DirBuilder {
    let builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        let mut builder = builder;
        builder.mode(0o700);
        builder
    }
    #[cfg(not(unix))]
    builder
}

struct Stage(PathBuf);

impl Stage {
    fn new(directory: &Path) -> Result<Self, String> {
        let tick = SystemTime::now().duration_since(UNIX_EPOCH).map_err(error)?.as_nanos();
        let path = directory.join(format!(".stage-{}-{tick}", std::process::id()));
        private_directory().create(&path).map_err(error)?;
        Ok(Self(path))
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        for name in ["binary", "previous", "archive", "stamp"] {
            let _ = fs::remove_file(self.0.join(name));
        }
        let _ = fs::remove_dir(&self.0);
    }
}

struct State {
    directory: PathBuf,
    _lock: File,
}

impl State {
    fn open(exe: &Path) -> Result<Self, String> {
        let directory = exe.parent().ok_or_else(integrity)?.join(".kuai-update");
        match private_directory().create(&directory) {
            Ok(()) => {}
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => {}
            Err(err) => return Err(error(err)),
        }
        let metadata = fs::symlink_metadata(&directory).map_err(error)?;
        if !metadata.is_dir() || metadata.file_type().is_symlink() {
            return Err(integrity());
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            if metadata.uid() != unsafe { libc::geteuid() } || metadata.mode() & 0o077 != 0 {
                return Err(integrity());
            }
        }
        let lock = directory.join("lock");
        if lock.symlink_metadata().is_ok_and(|meta| !meta.is_file()) {
            return Err(integrity());
        }
        let lock = OpenOptions::new().read(true).write(true).create(true).truncate(false)
            .open(lock).map_err(error)?;
        lock.try_lock().map_err(|_| {
            tr("另一個更新或移除程序正在使用此安裝。", "Another update or uninstall is using this installation.")
        })?;
        Ok(Self { directory, _lock: lock })
    }

    fn archive(&self, release: &Release, checksum: &str) -> Result<PathBuf, String> {
        let path = self.directory.join("download.tar.gz");
        if digest(&path).is_ok_and(|hash| hash == checksum) {
            return Ok(path);
        }
        let stage = Stage::new(&self.directory)?;
        let archive = stage.0.join("archive");
        let mut file = new_file(&archive)?;
        transfer(curl(&format!("{}/{}", release.url, release.asset), MAX_ARTIFACT), &mut file, MAX_ARTIFACT)?;
        file.sync_all().map_err(error)?;
        drop(file);
        if digest(&archive)? != checksum {
            return Err(integrity());
        }
        fs::rename(archive, &path).map_err(error)?;
        Ok(path)
    }

    fn previous_path(&self, current_hash: &str) -> PathBuf {
        self.directory.join(format!("previous-{current_hash}"))
    }

    fn backup(&self, stage: &Stage, exe: &Path, before: &str, after: &str) -> Result<(), String> {
        let path = stage.0.join("previous");
        let mut file = new_file(&path)?;
        file.write_all(before.as_bytes()).map_err(error)?;
        io::copy(&mut File::open(exe).map_err(error)?, &mut file).map_err(error)?;
        file.sync_all().map_err(error)?;
        drop(file);
        let mut backup = File::open(&path).map_err(error)?;
        let mut header = [0; 64];
        backup.read_exact(&mut header).map_err(error)?;
        let mut sha = Sha256::new();
        io::copy(&mut backup, &mut sha).map_err(error)?;
        if header != before.as_bytes() || format!("{:x}", sha.finalize()) != before {
            return Err(integrity());
        }
        fs::rename(path, self.previous_path(after)).map_err(error)?;
        sync_directory(&self.directory)
    }

    fn restore(&self, current_hash: &str, path: &Path) -> Result<(), String> {
        let previous = self.previous_path(current_hash);
        if !previous.try_exists().map_err(error)? {
            return Err(tr("沒有目前執行檔對應的上一版備份。", "No rollback copy matches this executable.").into());
        }
        if regular(&previous)?.len() > MAX_ARTIFACT + 64 {
            return Err(integrity());
        }
        let mut backup = File::open(previous).map_err(error)?;
        let mut header = [0; 64];
        backup.read_exact(&mut header).map_err(error)?;
        let checksum = std::str::from_utf8(&header).map_err(error)?;
        let mut binary = new_file(path)?;
        io::copy(&mut backup, &mut binary).map_err(error)?;
        binary.sync_all().map_err(error)?;
        drop(binary);
        if !valid_digest(checksum) || digest(path)? != checksum {
            return Err(integrity());
        }
        executable(path)
    }

    fn due(&self) -> Result<bool, String> {
        let stamp = self.directory.join("last-check");
        let now = clock();
        if stamp.symlink_metadata().is_ok_and(|m| m.is_file() && m.len() < 30)
            && fs::read_to_string(&stamp).ok().and_then(|s| s.parse::<u64>().ok())
                .is_some_and(|previous| now.abs_diff(previous) < DAY)
        {
            return Ok(false);
        }
        let stage = Stage::new(&self.directory)?;
        let pending = stage.0.join("stamp");
        new_file(&pending)?.write_all(now.to_string().as_bytes()).map_err(error)?;
        fs::rename(pending, stamp).map_err(error)?;
        Ok(true)
    }
}

fn sync_directory(path: &Path) -> Result<(), String> {
    #[cfg(unix)]
    File::open(path).and_then(|file| file.sync_all()).map_err(error)?;
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

fn confirmation(message: &str, exe: &Path) -> Result<bool, String> {
    if !io::stdin().is_terminal() {
        return Err(tr("需要在互動終端確認此操作。", "This action requires confirmation in an interactive terminal.").into());
    }
    eprintln!("{message} {}", exe.display());
    eprint!("{}", tr("輸入 y 確認 [y/N] ", "Enter y to confirm [y/N] "));
    io::stderr().flush().map_err(error)?;
    let mut reply = String::new();
    io::stdin().read_line(&mut reply).map_err(error)?;
    Ok(reply.trim().eq_ignore_ascii_case("y"))
}

#[cfg(not(windows))]
fn commit(exe: &Path, before: &str, replacement: Option<(&Path, &str)>, _state: &State) -> Result<(), String> {
    if digest(exe)? != before {
        return Err(integrity());
    }
    if let Some((binary, checksum)) = replacement {
        if digest(binary)? != checksum {
            return Err(integrity());
        }
        fs::rename(binary, exe).map_err(error)?;
    } else {
        fs::remove_file(exe).map_err(error)?;
    }
    sync_directory(exe.parent().ok_or_else(integrity)?)
}

#[cfg(windows)]
fn commit(exe: &Path, before: &str, replacement: Option<(&Path, &str)>, state: &State) -> Result<(), String> {
    use std::os::windows::process::CommandExt;

    // Windows locks the running executable. A short-lived helper waits for
    // this process, then locks the state and rechecks both files before acting.
    const SCRIPT: &str = r#"
$ErrorActionPreference = 'Stop'
$log = Join-Path $env:KUAI_STATE 'last-error'
$stage = $env:KUAI_STAGED
try {
    $parent = Get-Process -Id ([int]$env:KUAI_PARENT) -ErrorAction SilentlyContinue
    if ($null -ne $parent) { $parent.WaitForExit() }
    $lock = [IO.File]::Open((Join-Path $env:KUAI_STATE 'lock'), 'Open', 'ReadWrite', 'None')
    try {
        $target = $env:KUAI_TARGET
        function Verify([string]$path, [string]$digest) {
            if (((Get-Item -LiteralPath $path -Force).Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0 -or
                (Get-FileHash -Algorithm SHA256 -LiteralPath $path).Hash -ne $digest) {
                throw 'File integrity verification failed.'
            }
        }
        Verify $target $env:KUAI_BEFORE
        if ($stage) {
            Verify $stage $env:KUAI_AFTER
            [IO.File]::Replace($stage, $target, [System.Management.Automation.Language.NullString]::Value)
        } else {
            [IO.File]::Delete($target)
        }
        if ([IO.File]::Exists($log)) { [IO.File]::Delete($log) }
    } finally { $lock.Dispose() }
} catch {
    [IO.File]::WriteAllText($log, $_.Exception.Message)
} finally {
    if ($stage -and [IO.File]::Exists($stage)) { [IO.File]::Delete($stage) }
}
"#;
    let system = env::var_os("SystemRoot").ok_or_else(integrity)?;
    let shell = PathBuf::from(system).join("System32/WindowsPowerShell/v1.0/powershell.exe");
    let mut command = Command::new(shell);
    command.creation_flags(0x08000000).args(["-NoLogo", "-NoProfile", "-NonInteractive", "-Command", SCRIPT])
        .env("KUAI_PARENT", std::process::id().to_string())
        .env("KUAI_TARGET", exe)
        .env("KUAI_BEFORE", before)
        .env("KUAI_STATE", &state.directory)
        .env_remove("KUAI_AFTER")
        .env_remove("KUAI_STAGED");
    let pending = if let Some((binary, checksum)) = replacement {
        if digest(binary)? != checksum {
            return Err(integrity());
        }
        let name = binary.parent().and_then(Path::file_name).ok_or_else(integrity)?;
        let staged = state.directory.join(name).with_extension("binary");
        fs::rename(binary, &staged).map_err(error)?;
        command.env("KUAI_STAGED", &staged).env("KUAI_AFTER", checksum);
        Some(staged)
    } else {
        None
    };
    if let Err(err) = command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() {
        if let Some(path) = pending {
            let _ = fs::remove_file(path);
        }
        return Err(error(err));
    }
    println!("{}", tr("將在此程序結束後套用操作。", "The change will be applied after this process exits."));
    Ok(())
}

fn replace(state: &State, stage: &Stage, exe: &Path, before: &str, binary: &Path) -> Result<(), String> {
    let after = digest(binary)?;
    if after == before {
        return Ok(());
    }
    state.backup(stage, exe, before, &after)?;
    commit(exe, before, Some((binary, &after)), state)?;
    #[cfg(not(windows))]
    println!("{}", tr("執行檔已更新。", "Executable replaced."));
    Ok(())
}

fn doctor(exe: &Path) -> Result<(), String> {
    println!("kuai {VERSION} ({}/{})", env::consts::OS, env::consts::ARCH);
    println!("{} {}", tr("執行檔", "Executable:"), exe.display());
    let manager = package_manager(exe);
    let managed = standalone_path().is_some_and(|path| standalone(exe, &path));
    println!("{} {}", tr("安裝來源", "Installation:"), manager.unwrap_or(if managed {
        tr("獨立安裝", "standalone")
    } else {
        tr("未知或可攜式執行檔", "unknown or portable executable")
    }));
    let settings_path = config::current_config_path()?;
    println!("{} {}", tr("設定檔", "Settings:"), settings_path.display());
    if let Err(err) = config::load_at(&settings_path) {
        println!("{} {err}", tr("設定檔檢查失敗", "Settings validation failed:"));
    }
    println!("{} stdin={} stdout={} ssh={}", tr("終端環境", "Terminal:"), io::stdin().is_terminal(), io::stdout().is_terminal(), ssh());
    println!("{} {}", tr("更新平台", "Release platform:"), platform().unwrap_or_else(|err| err));
    if let Some(state) = exe.parent().map(|parent| parent.join(".kuai-update")).filter(|_| managed) {
        if fs::symlink_metadata(&state).is_ok_and(|m| m.is_dir() && !m.file_type().is_symlink()) {
            let log = state.join("last-error");
            if regular(&log).is_ok_and(|m| m.len() < 4096) {
                println!("{} {:?}", tr("上次操作錯誤", "Previous operation error:"), fs::read_to_string(log).map_err(error)?);
            }
        }
    }
    Ok(())
}

pub fn run(command: &str, args: &[String]) -> Result<(), String> {
    let exe = current_exe()?;
    match command {
        "doctor" if args.is_empty() => return doctor(&exe),
        "uninstall" if args.is_empty() => {
            require_standalone(&exe)?;
            let before = digest(&exe)?;
            if confirmation(tr("是否移除執行檔？", "Remove the executable?"), &exe)? {
                let state = State::open(&exe)?;
                commit(&exe, &before, None, &state)?;
                #[cfg(not(windows))]
                println!("{}", tr("執行檔已移除。", "Executable removed."));
                println!("{}", tr("可用 kuai rm 移除登入區塊，請先執行該指令再解除安裝。", "Use kuai rm before uninstalling to remove login hooks."));
            }
            return Ok(());
        }
        "update" => {}
        _ => return Err(usage()),
    }
    if args == ["--rollback"] || args == ["-r"] {
        require_standalone(&exe)?;
        let state = State::open(&exe)?;
        let before = digest(&exe)?;
        let stage = Stage::new(&state.directory)?;
        let binary = stage.0.join("binary");
        state.restore(&before, &binary)?;
        if confirmation(tr("是否回復上一版？", "Restore the previous version?"), &exe)? {
            replace(&state, &stage, &exe, &before, &binary)?;
        }
        return Ok(());
    }
    let (check, channel) = update_args(args)?;
    if !check {
        require_standalone(&exe)?;
    }
    let release = Release::new(release_version(channel)?)?;
    println!("{VERSION} → {}", release.version);
    let current = Version::parse(VERSION).ok_or_else(integrity)?;
    let target = Version::parse(&release.version).ok_or_else(integrity)?;
    if check || target == current || (target < current && !matches!(channel, Channel::Exact(_))) {
        return Ok(());
    }
    let before = digest(&exe)?;
    let action = if target < current {
        tr("是否降級至指定版本？", "Downgrade to the specified version?")
    } else {
        tr("是否安裝此版本？", "Install this version?")
    };
    if !confirmation(action, &exe)? {
        return Ok(());
    }
    let state = State::open(&exe)?;
    if digest(&exe)? != before {
        return Err(integrity());
    }
    let archive_hash = release.checksum()?;
    let archive = state.archive(&release, &archive_hash)?;
    let stage = Stage::new(&state.directory)?;
    let binary = stage.0.join("binary");
    release.extract(&archive, &binary)?;
    if digest(&archive)? != archive_hash {
        return Err(integrity());
    }
    replace(&state, &stage, &exe, &before, &binary)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn channel_and_integrity() {
        let data=br#"[{"tag_name":"v4.0.0-beta.2","draft":false,"prerelease":true},
          {"tag_name":"v4.0.0-beta.11","draft":false,"prerelease":true},
          {"tag_name":"v4.0.0","draft":true,"prerelease":false},
          {"tag_name":"v3.2.0","draft":false,"prerelease":false}]"#;
        assert_eq!(select(data,Channel::Stable).unwrap(),"3.2.0");
        assert_eq!(select(data,Channel::Beta).unwrap(),"4.0.0-beta.11");
        assert!(select(data,Channel::Exact("4.0.0")).is_err());
        assert!(update_args(&["--version".into(),"../bad".into()]).is_err());
        let line=format!("{}  kuai.tar.gz\n","ab".repeat(32));
        assert!(lookup_checksum(line.as_bytes(),"kuai.tar.gz").is_ok());
        assert!(lookup_checksum(line.repeat(2).as_bytes(),"kuai.tar.gz").is_err());
    }
}

pub fn periodic(mode: &str) -> Result<Option<String>, String> {
    if !matches!(mode, "notify" | "download") || ssh() || !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        return Ok(None);
    }
    let exe = current_exe()?;
    if require_standalone(&exe).is_err() {
        return Ok(None);
    }
    let state = State::open(&exe)?;
    if !state.due()? {
        return Ok(None);
    }
    let release = Release::new(release_version(Channel::Stable)?)?;
    if Version::parse(&release.version) <= Version::parse(VERSION) {
        return Ok(None);
    }
    let message = if mode == "download" {
        state.archive(&release, &release.checksum()?)?;
        tr("已下載更新，請執行 kuai up 確認安裝。", "Update downloaded. Run kuai up to confirm installation.")
    } else {
        tr("有新版本可用，請執行 kuai up。", "An update is available. Run kuai up.")
    };
    Ok(Some(format!("{}: {message}", release.version)))
}
