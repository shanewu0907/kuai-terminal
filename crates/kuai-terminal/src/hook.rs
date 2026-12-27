use crate::tr;
use sha2::{Digest, Sha256};
use std::env;
use std::fs::{self, File, Metadata, OpenOptions};
use std::io::{self, Write};
use std::ops::Range;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

const BEGIN: &[u8] = b"# >>> kuai-terminal >>>";
const END: &[u8] = b"# <<< kuai-terminal <<<";
fn damaged_markers() -> &'static str { tr("kuai-terminal 標記不完整或重複，請手動檢查，檔案未變更", "Incomplete or duplicate kuai-terminal markers. File unchanged.") }
static TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(0);

pub fn run(install: bool, shell: Option<&str>) -> Result<(), String> {
    let shell = shell.filter(|value| !value.is_empty()).map(str::to_owned);
    let shell = shell.unwrap_or_else(|| {
        env::var("SHELL")
            .unwrap_or_default()
            .rsplit(std::path::is_separator)
            .next()
            .unwrap_or_default()
            .to_owned()
    });
    let zdot = env::var_os("ZDOTDIR").map(PathBuf::from);
    let home = env::home_dir();
    let path = rc_path(&shell, home.as_deref(), zdot.as_deref())?;

    let (changed, backup) = if install {
        let executable = env::current_exe().map_err(|err| format!("{}: {err}", tr("無法取得執行檔路徑", "Cannot resolve executable")))?;
        if !executable.is_file() {
            return Err(format!("{}: {}", tr("執行檔不存在", "Executable missing"), executable.display()));
        }
        update(&path, |data| with_block(data, &executable))?
    } else {
        update(&path, without_block)?
    };

    let status = match (install, changed) {
        (true, true) => tr("已更新", "Updated"),
        (true, false) => tr("已是最新設定", "Already up to date"),
        (false, true) => tr("已移除啟動區塊", "Removed startup block"),
        (false, false) => tr("未找到 kuai-terminal 啟動區塊", "No startup block found"),
    };
    println!("{status}: {}", path.display());
    if let Some(backup) = backup {
        println!("{}: {}", tr("備份", "Backup"), backup.display());
    }
    Ok(())
}

pub fn save_config(path: &Path, data: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent().filter(|parent| !parent.as_os_str().is_empty()) {
        fs::create_dir_all(parent).map_err(|err| file_error(parent, tr("無法建立設定目錄", "Cannot create settings directory"), err))?;
    }
    let target = real_path(path).map_err(|err| file_error(path, tr("無法解析設定檔路徑", "Cannot resolve settings path"), err))?;
    replace_file(&target, data, |_, _| Ok(()))
}

pub fn rc_path(shell: &str, home: Option<&Path>, zdot: Option<&Path>) -> Result<PathBuf, String> {
    let (directory, name) = match shell {
        "bash" => (home, ".bashrc"),
        "zsh" => (zdot.filter(|path| path.is_absolute()).or(home), ".zshrc"),
        _ => return Err(tr("無法判斷 shell，請指定 --shell bash 或 --shell zsh", "Specify --shell bash or --shell zsh").into()),
    };
    directory
        .map(|directory| directory.join(name))
        .ok_or_else(|| tr("無法取得家目錄", "Home directory unavailable").into())
}

fn shell_quote(path: &Path) -> Result<Vec<u8>, String> {
    let path = path.as_os_str().as_encoded_bytes();
    if path.contains(&b'\n') || path.contains(&b'\r') {
        return Err(tr("執行檔路徑包含換行字元，無法安裝啟動區塊", "Executable path contains a newline").into());
    }
    if !path.is_empty()
        && path.iter().all(|&byte| byte.is_ascii_alphanumeric() || b"_@%+=:,./-".contains(&byte))
    {
        return Ok(path.to_vec());
    }
    let mut quoted = vec![b'\''];
    for &byte in path {
        if byte == b'\'' {
            quoted.extend_from_slice(b"'\"'\"'");
        } else {
            quoted.push(byte);
        }
    }
    quoted.push(b'\'');
    Ok(quoted)
}

fn block(newline_added: bool, executable: &Path) -> Result<Vec<u8>, String> {
    let executable = shell_quote(executable)?;
    let mut data = BEGIN.to_vec();
    if newline_added {
        data.extend_from_slice(b" nl");
    }
    data.extend_from_slice(b"\ncase $- in *i*)\n  if [ -t 0 ] && [ -t 1 ] && [ \"${TERM:-dumb}\" != dumb ] && [ -x ");
    data.extend_from_slice(&executable);
    data.extend_from_slice(b" ]; then\n    ");
    data.extend_from_slice(&executable);
    data.extend_from_slice(b" --startup || :\n  fi ;;\nesac\n");
    data.extend_from_slice(END);
    data.push(b'\n');
    Ok(data)
}

fn find_block(data: &[u8]) -> Result<Option<(Range<usize>, bool)>, String> {
    let mut found = None;
    let mut beginning = None;
    let mut offset = 0;
    for line in data.split_inclusive(|&byte| byte == b'\n') {
        let end_offset = offset + line.len();
        let text = line.strip_suffix(b"\n").unwrap_or(line);
        let text = text.strip_suffix(b"\r").unwrap_or(text);
        if line.starts_with(BEGIN) {
            if beginning.is_some() || found.is_some() || !line.ends_with(b"\n") {
                return Err(damaged_markers().into());
            }
            let newline_added = match text.strip_prefix(BEGIN) {
                Some(b"") => false,
                Some(b" nl") => true,
                _ => return Err(damaged_markers().into()),
            };
            beginning = Some((offset, newline_added));
        } else if line.starts_with(END) {
            let (start, newline_added) = beginning.take().ok_or(damaged_markers())?;
            if text != END {
                return Err(damaged_markers().into());
            }
            found = Some((start..end_offset, newline_added));
        } else if beginning.is_some()
            && (line.starts_with(b"# >>> kuai-terminal") || line.starts_with(b"# <<< kuai-terminal"))
        {
            return Err(damaged_markers().into());
        }
        offset = end_offset;
    }
    if beginning.is_some() {
        return Err(damaged_markers().into());
    }
    Ok(found)
}

pub fn with_block(data: &[u8], executable: &Path) -> Result<Vec<u8>, String> {
    if let Some((range, newline_added)) = find_block(data)? {
        let mut updated = data[..range.start].to_vec();
        updated.extend(block(newline_added, executable)?);
        updated.extend_from_slice(&data[range.end..]);
        return Ok(updated);
    }
    let newline_added = !data.is_empty() && !data.ends_with(b"\n");
    let mut updated = data.to_vec();
    if newline_added {
        updated.push(b'\n');
    }
    updated.extend(block(newline_added, executable)?);
    Ok(updated)
}

pub fn without_block(data: &[u8]) -> Result<Vec<u8>, String> {
    let Some((range, newline_added)) = find_block(data)? else {
        return Ok(data.to_vec());
    };
    let before = &data[..range.start];
    let after = &data[range.end..];
    let before = if newline_added && after.is_empty() {
        before.strip_suffix(b"\n").unwrap_or(before)
    } else {
        before
    };
    Ok([before, after].concat())
}

fn real_path(path: &Path) -> io::Result<PathBuf> {
    let path = std::path::absolute(path)?;
    resolve_links(&path, &mut 40)
}

// Resolve one component at a time so a dangling symlink can still point to a
// new file and `..` is applied after traversing a symlink.
fn resolve_links(path: &Path, links_left: &mut usize) -> io::Result<PathBuf> {
    let mut resolved = PathBuf::new();
    for part in path.components() {
        match part {
            Component::ParentDir => {
                resolved.pop();
            }
            Component::Normal(name) => {
                resolved.push(name);
                match fs::symlink_metadata(&resolved) {
                    Ok(metadata) if metadata.is_symlink() => {
                        if *links_left == 0 {
                            return Err(io::Error::other(tr("符號連結層數過多", "Too many symbolic links")));
                        }
                        *links_left -= 1;
                        let destination = fs::read_link(&resolved)?;
                        resolved.pop();
                        resolved = resolve_links(&resolved.join(destination), links_left)?;
                    }
                    Ok(_) => {}
                    Err(err) if err.kind() == io::ErrorKind::NotFound => {}
                    Err(err) => return Err(err),
                }
            }
            _ => resolved.push(part.as_os_str()),
        }
    }
    Ok(resolved)
}

fn file_error(path: &Path, action: &str, err: io::Error) -> String {
    format!("{action} {}: {err}", path.display())
}

fn read(path: &Path) -> io::Result<Option<(Vec<u8>, Metadata)>> {
    let mut file = match File::open(path) {
        Ok(file) => file,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(err),
    };
    let metadata = file.metadata()?;
    let mut data = Vec::new();
    io::Read::read_to_end(&mut file, &mut data)?;
    Ok(Some((data, metadata)))
}

struct PendingFile(PathBuf);

impl Drop for PendingFile {
    fn drop(&mut self) {
        if !self.0.as_os_str().is_empty() {
            #[cfg(windows)]
            if let Ok(metadata) = fs::metadata(&self.0) {
                let mut permissions = metadata.permissions();
                if permissions.readonly() {
                    permissions.set_readonly(false);
                    let _ = fs::set_permissions(&self.0, permissions);
                }
            }
            let _ = fs::remove_file(&self.0);
        }
    }
}

fn open_new(path: PathBuf) -> io::Result<(PendingFile, File)> {
    let mut options = OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let file = options.open(&path)?;
    Ok((PendingFile(path), file))
}

fn create_unique(mut path_at: impl FnMut(usize) -> PathBuf) -> io::Result<(PendingFile, File)> {
    for index in 0..1000 {
        match open_new(path_at(index)) {
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => continue,
            result => return result,
        }
    }
    Err(io::Error::new(io::ErrorKind::AlreadyExists, tr("沒有可用的檔名", "No available filename")))
}

fn backup_time(now: SystemTime) -> String {
    // UTC keeps this independent of the platform's local-time APIs.
    let seconds = now.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
    let mut days = seconds / 86_400;
    let mut year = 1970 + days / 146_097 * 400;
    days %= 146_097;
    let leap = |year| year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let year_length = |year| if leap(year) { 366 } else { 365 };
    while days >= year_length(year) {
        days -= year_length(year);
        year += 1;
    }
    let february = if leap(year) { 29 } else { 28 };
    let months = [31, february, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    let mut month = 1;
    for length in months {
        if days < length {
            break;
        }
        days -= length;
        month += 1;
    }
    let day = days + 1;
    let hour = seconds / 3600 % 24;
    let minute = seconds / 60 % 60;
    let second = seconds % 60;
    format!("{year:04}{month:02}{day:02}{hour:02}{minute:02}{second:02}")
}

fn backup(path: &Path, data: &[u8], metadata: &Metadata) -> io::Result<PathBuf> {
    let timestamp = backup_time(SystemTime::now());
    let (mut pending, mut file) = create_unique(|index| {
        let mut name = path.as_os_str().to_os_string();
        name.push(format!(".kuai-backup-{timestamp}"));
        if index > 0 {
            name.push(format!("-{index}"));
        }
        PathBuf::from(name)
    })?;
    file.write_all(data)?;
    file.set_permissions(metadata.permissions())?;
    file.sync_all()?;
    Ok(std::mem::take(&mut pending.0))
}

fn replace_file(
    path: &Path,
    data: &[u8],
    prepare: impl FnOnce(&PendingFile, &File) -> Result<(), String>,
) -> Result<(), String> {
    let parent = path.parent().ok_or_else(|| format!("{}: {}", tr("無法取得上層目錄", "Cannot resolve parent directory"), path.display()))?;
    let (mut pending, mut file) = create_unique(|_| {
        let sequence = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        parent.join(format!(".kuai-{}-{sequence}", std::process::id()))
    })
    .map_err(|err| file_error(parent, tr("無法建立暫存檔", "Cannot create temporary file"), err))?;
    file.write_all(data)
        .and_then(|()| file.sync_all())
        .map_err(|err| file_error(&pending.0, tr("無法寫入暫存檔", "Cannot write temporary file"), err))?;
    prepare(&pending, &file)?;
    drop(file);
    fs::rename(&pending.0, path).map_err(|err| file_error(path, tr("無法更新檔案", "Cannot update file"), err))?;
    pending.0.clear();
    Ok(())
}

fn copy_metadata(pending: &PendingFile, file: &File, original: Option<&Metadata>) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::{MetadataExt, PermissionsExt, chown};
        if let Some(original) = original {
            let created = file.metadata()?;
            if (original.uid(), original.gid()) != (created.uid(), created.gid()) {
                chown(&pending.0, Some(original.uid()), Some(original.gid()))?;
            }
        } else {
            return file.set_permissions(fs::Permissions::from_mode(0o644));
        }
    }
    #[cfg(not(unix))]
    let _ = pending;
    if let Some(original) = original {
        file.set_permissions(original.permissions())?;
    }
    Ok(())
}

pub(crate) fn update(
    path: &Path,
    change: impl FnOnce(&[u8]) -> Result<Vec<u8>, String>,
) -> Result<(bool, Option<PathBuf>), String> {
    let path = real_path(path).map_err(|err| file_error(path, tr("無法解析 shell 設定檔路徑", "Cannot resolve shell configuration"), err))?;
    let original = read(&path).map_err(|err| file_error(&path, tr("無法讀取 shell 設定檔", "Cannot read shell configuration"), err))?;
    let data = original.as_ref().map_or(&[][..], |(data, _)| data.as_slice());
    let digest = original.as_ref().map(|(data, _)| Sha256::digest(data));
    let new = change(data)?;
    if new.as_slice() == data {
        return Ok((false, None));
    }
    let backup = original
        .as_ref()
        .map(|(data, metadata)| backup(&path, data, metadata))
        .transpose()
        .map_err(|err| file_error(&path, tr("無法建立備份", "Cannot create backup"), err))?;
    replace_file(&path, &new, |pending, file| {
        copy_metadata(pending, file, original.as_ref().map(|(_, metadata)| metadata))
            .map_err(|err| file_error(&pending.0, tr("無法設定暫存檔權限或擁有者", "Cannot set permissions or owner"), err))?;
        let current = read(&path)
            .map_err(|err| file_error(&path, tr("無法重新讀取 shell 設定檔", "Cannot reread shell configuration"), err))?
            .map(|(data, _)| Sha256::digest(data));
        if current != digest {
            return Err(format!("{}: {}", path.display(), tr("在處理期間已變更，更新已取消，請重試", "File changed during update. Aborted.")));
        }
        Ok(())
    })?;
    Ok((true, backup))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            let root = env::temp_dir();
            loop {
                let sequence = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
                let dir = root.join(format!("kuai-hook-test-{}-{sequence}", std::process::id()));
                match fs::create_dir(&dir) {
                    Ok(()) => return Self(dir),
                    Err(err) if err.kind() == io::ErrorKind::AlreadyExists => continue,
                    Err(err) => panic!("{err}"),
                }
            }
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).unwrap();
        }
    }

    fn install_fixture(data: &[u8]) -> Result<Vec<u8>, String> {
        with_block(data, Path::new("/opt/kuai/kuai"))
    }

    #[test]
    fn shell_startup_block_matches_frozen_python() {
        let data = with_block(b"", Path::new("/a path/it's/kuai")).unwrap();
        assert_eq!(data.as_slice(), b"# >>> kuai-terminal >>>\n\
case $- in *i*)\n  if [ -t 0 ] && [ -t 1 ] && [ \"${TERM:-dumb}\" != dumb ] && [ -x '/a path/it'\"'\"'s/kuai' ]; then\n    '/a path/it'\"'\"'s/kuai' --startup || :\n  fi ;;\nesac\n\
# <<< kuai-terminal <<<\n");
        assert!(with_block(b"", Path::new("/bad\npath")).is_err());
    }

    #[test]
    fn roundtrip_idempotent_and_backup() {
        let temp = TempDir::new();
        let path = temp.0.join(".bashrc");
        for raw in [b"".as_slice(), b"a=1\n", b"a=1", b"a\r\n\xff\x00b", b"\n\n"] {
            fs::write(&path, raw).unwrap();
            let (changed, backup) = update(&path, install_fixture).unwrap();
            assert!(changed);
            assert_eq!(fs::read(backup.unwrap()).unwrap().as_slice(), raw);
            let installed = fs::read(&path).unwrap();
            assert!(installed.starts_with(raw));
            assert_eq!(update(&path, install_fixture).unwrap(), (false, None));
            let (changed, backup) = update(&path, without_block).unwrap();
            assert!(changed);
            assert_eq!(fs::read(backup.unwrap()).unwrap(), installed);
            assert_eq!(fs::read(&path).unwrap().as_slice(), raw);
            assert_eq!(update(&path, without_block).unwrap(), (false, None));
        }
        assert_eq!(fs::read_dir(&temp.0).unwrap().count(), 11);
    }

    #[test]
    fn missing_file_only_created_on_install() {
        let temp = TempDir::new();
        let path = temp.0.join(".bashrc");
        assert_eq!(update(&path, without_block).unwrap(), (false, None));
        assert!(!path.exists());
        assert_eq!(update(&path, install_fixture).unwrap(), (true, None));
    }

    #[test]
    fn old_crlf_block_can_be_replaced_without_affecting_other_bytes() {
        let old = b"a\n# >>> kuai-terminal >>> nl\r\n/old/python -c startup\r\n# <<< kuai-terminal <<<\r\n\xfflater\n";
        let installed = install_fixture(old).unwrap();
        assert!(find_block(&installed).unwrap().unwrap().1);
        assert!(!installed.windows(11).any(|window| window == b"/old/python"));
        assert_eq!(without_block(&installed).unwrap(), b"a\n\xfflater\n");
        assert_eq!(without_block(b"# >>> kuai-terminal >>>\n# <<< kuai-terminal <<<\r").unwrap(), b"");
    }

    #[test]
    fn damaged_markers_leave_file_unchanged() {
        let temp = TempDir::new();
        let path = temp.0.join(".bashrc");
        let good = install_fixture(b"").unwrap();
        for raw in [
            [BEGIN, b"\n"].concat(),
            [END, b"\n"].concat(),
            [good.as_slice(), good.as_slice()].concat(),
            [BEGIN, b"\nkeep\n", &good].concat(),
            [BEGIN, b"\n# >>> kuai-terminal malformed\n", END].concat(),
            [BEGIN, b" invalid\n", END].concat(),
            [BEGIN, b"\n", END, b" invalid"].concat(),
        ] {
            fs::write(&path, &raw).unwrap();
            assert!(update(&path, install_fixture).is_err());
            assert!(update(&path, without_block).is_err());
            assert_eq!(fs::read(&path).unwrap(), raw);
        }
        assert_eq!(fs::read_dir(&temp.0).unwrap().count(), 1);
    }

    #[test]
    fn concurrent_change_aborts_and_removes_temporary_file() {
        let temp = TempDir::new();
        let path = temp.0.join(".bashrc");
        fs::write(&path, b"one\n").unwrap();
        assert!(update(&path, |data| {
            fs::write(&path, b"other\n").unwrap();
            install_fixture(data)
        })
        .is_err());
        assert_eq!(fs::read(&path).unwrap(), b"other\n");
        assert_eq!(fs::read_dir(&temp.0).unwrap().count(), 2);
        assert!(!fs::read_dir(&temp.0).unwrap().any(|entry| {
            entry.unwrap().file_name().to_string_lossy().starts_with(".kuai-")
        }));
    }

    #[test]
    fn shell_selection_respects_absolute_zdotdir() {
        let temp = TempDir::new();
        let home = temp.0.join("home");
        let zdot = temp.0.join("zdot");
        assert_eq!(rc_path("bash", Some(&home), Some(&zdot)).unwrap(), home.join(".bashrc"));
        assert_eq!(rc_path("zsh", Some(&home), Some(&zdot)).unwrap(), zdot.join(".zshrc"));
        assert_eq!(rc_path("zsh", Some(&home), Some(Path::new("relative"))).unwrap(), home.join(".zshrc"));
        assert!(rc_path("fish", Some(&home), None).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn updates_preserve_symlink_and_unix_mode() {
        use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
        let temp = TempDir::new();
        let path = temp.0.join(".bashrc");
        let target = temp.0.join("target");
        symlink("target", &path).unwrap();
        assert_eq!(update(&path, install_fixture).unwrap(), (true, None));
        assert_eq!(fs::metadata(&target).unwrap().mode() & 0o777, 0o644);
        fs::set_permissions(&target, fs::Permissions::from_mode(0o640)).unwrap();
        let previous = fs::metadata(&target).unwrap();
        let (_, backup) = update(&path, without_block).unwrap();
        let current = fs::metadata(&target).unwrap();
        assert_eq!(current.mode() & 0o777, 0o640);
        assert_eq!(fs::metadata(backup.unwrap()).unwrap().mode() & 0o777, 0o640);
        assert_eq!((current.uid(), current.gid()), (previous.uid(), previous.gid()));
        assert!(path.is_symlink());
    }

    #[test]
    fn config_creates_parents_and_replaces_previous_contents() {
        let temp = TempDir::new();
        let file = temp.0.join("kuai-terminal").join("config.json");
        save_config(&file, b"{\"one\":true}\n").unwrap();
        assert_eq!(fs::read(&file).unwrap(), b"{\"one\":true}\n");
        save_config(&file, b"{}\n").unwrap();
        assert_eq!(fs::read(&file).unwrap(), b"{}\n");
        assert_eq!(fs::read_dir(file.parent().unwrap()).unwrap().count(), 1);
    }

    #[test]
    fn utc_backup_timestamp_includes_leap_day_and_time() {
        assert_eq!(backup_time(UNIX_EPOCH + Duration::from_secs(951_827_696)), "20000229123456");
    }
}
