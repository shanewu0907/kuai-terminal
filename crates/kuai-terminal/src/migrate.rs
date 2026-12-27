//! Migrate the user-owned entry point without uninstalling Python or pipx.
use crate::{config, hook, manage::{local, usage}};
use serde_json::{json, Value};
use sha2::{Digest,Sha256};
use std::{env, fs, io, path::{Path,PathBuf}};

fn error(e: io::Error) -> String { e.to_string() }
fn hash(data: &[u8]) -> String { format!("{:x}", Sha256::digest(data)) }
fn read(path: &Path) -> Result<Vec<u8>,String> { fs::read(path).map_err(error) }
fn fingerprint(path: &Path) -> Result<String,String> {
    if path.is_symlink() {
        let link = fs::read_link(path).map_err(error)?;
        return Ok(format!("link:{}",hash(link.as_os_str().as_encoded_bytes())));
    }
    if !path.is_file() { return Err(usage()); }
    Ok(hash(&read(path)?))
}
fn changed() -> String {
    local(["File changed. Aborted.","檔案已變更，操作取消。","文件已更改，操作取消。","ファイルが変更されたため中止しました。","파일 변경으로 중단되었습니다."])
}
fn bytes_if_present(path: &Path) -> Result<Vec<u8>,String> {
    match fs::read(path) {
        Ok(bytes) => Ok(bytes),
        Err(e) if e.kind()==io::ErrorKind::NotFound && !path.is_symlink() => Ok(Vec::new()),
        Err(e) => Err(error(e)),
    }
}

struct Migration {
    bin: PathBuf,
    rc: PathBuf,
    cfg: PathBuf,
    exe: PathBuf,
    dir: PathBuf,
}

impl Migration {
    fn apply(&self, check: bool) -> Result<(),String> {
        let original = bytes_if_present(&self.rc)?;
        let previous = fingerprint(&self.bin)?;
        let packaged = self.exe == Path::new("/usr/bin/kuai");
        let new = if packaged {
            format!("link:{}",hash(self.exe.as_os_str().as_encoded_bytes()))
        } else { fingerprint(&self.exe)? };
        let old_binary = hash(&read(&self.bin)?);
        let settings = bytes_if_present(&self.cfg)?;
        config::load_at(&self.cfg)?;
        let has_hook = hook::without_block(&original)? != original;
        let target = if has_hook { hook::with_block(&original,&self.bin)? } else { original.clone() };
        let state = json!({
            "entry": self.bin, "rc": self.rc, "hook": target != original,
            "previous":previous, "previous_binary":old_binary, "new":new,
            "rc_before":hash(&original), "rc_after":hash(&target),
            "config":hash(&settings), "backup":self.dir,
        });
        println!("{state:#}");
        if self.dir.try_exists().map_err(error)? || self.dir.is_symlink() {
            return Err(local(["Backup exists","已有備份","已有备份","バックアップが存在します","백업이 있습니다"]));
        }
        if check || (previous==new && target==original) { return Ok(()); }
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            fs::DirBuilder::new().mode(0o700).create(&self.dir).map_err(error)?;
        }
        #[cfg(not(unix))]
        fs::create_dir(&self.dir).map_err(error)?;
        let stage = self.dir.join("new");
        let backup = self.dir.join("previous");
        let result = (|| {
            #[cfg(unix)]
            if packaged {
                // The package manager must remain the owner of future upgrades.
                std::os::unix::fs::symlink(&self.exe, &stage).map_err(error)?;
            } else { fs::copy(&self.exe, &stage).map_err(error)?; }
            #[cfg(not(unix))]
            fs::copy(&self.exe, &stage).map_err(error)?;
            fs::write(self.dir.join("config.json"),&settings).map_err(error)?;
            fs::write(self.dir.join("rc"),&original).map_err(error)?;
            fs::write(self.dir.join("manifest.json"), state.to_string()).map_err(error)?;
            if self.bin.is_symlink() {
                fs::hard_link(&self.bin, &backup).map_err(error)?;
            } else { fs::copy(&self.bin, &backup).map_err(error)?; }
            if fingerprint(&stage)? != new || fingerprint(&backup)? != previous ||
                bytes_if_present(&self.cfg)? != settings || fingerprint(&self.bin)? != previous ||
                hash(&read(&self.bin)?) != old_binary {
                return Err(changed());
            }
            fs::rename(&stage,&self.bin).map_err(error)?;
            if target != original {
                let update = hook::update(&self.rc, |data| {
                    if data != original { return Err(changed()); }
                    Ok(target)
                });
                if let Err(e) = update {
                    if fingerprint(&self.bin)? == new { fs::rename(&backup,&self.bin).map_err(error)?; }
                    return Err(e);
                }
            }
            Ok(())
        })();
        if result.is_err() && fingerprint(&self.bin).ok().as_ref()==Some(&previous) {
            self.cleanup();
        }
        result
    }

    fn cleanup(&self) {
        for name in ["new","previous","manifest.json","config.json","rc"] {
            let _ = fs::remove_file(self.dir.join(name));
        }
        let _ = fs::remove_dir(&self.dir);
    }

    fn undo(&self) -> Result<(),String> {
        if self.dir.is_symlink() { return Err(changed()); }
        let state: Value = serde_json::from_slice(&read(&self.dir.join("manifest.json"))?)
            .map_err(|e|e.to_string())?;
        let backup = self.dir.join("previous");
        let original = read(&self.dir.join("rc"))?;
        if state["entry"] != json!(self.bin) || state["rc"] != json!(self.rc)
            || state["previous"] != fingerprint(&backup)? || state["new"] != fingerprint(&self.bin)?
            || state["rc_before"] != hash(&original) { return Err(changed()); }
        if backup.is_symlink() {
            let path = self.bin.parent().unwrap().join(fs::read_link(&backup).map_err(error)?);
            if state["previous_binary"] != hash(&read(&path)?) { return Err(changed()); }
        }
        let current = bytes_if_present(&self.rc)?;
        let restore = state["hook"] == true;
        if restore {
            hook::update(&self.rc, |data| {
                if state["rc_after"] != hash(data) { return Err(changed()); }
                Ok(original.clone())
            })?;
        }
        if let Err(e) = fs::rename(&backup,&self.bin) {
            if restore {
                hook::update(&self.rc, |data| {
                    if data != original { return Err(changed()); }
                    Ok(current)
                })?;
            }
            return Err(error(e));
        }
        // Settings were never overwritten. Preserve any later user changes.
        self.cleanup();
        println!("{}",local(["Restored","已回復","已恢复","復元しました","복원했습니다"]));
        Ok(())
    }
}

pub fn run(shell: Option<&str>, args: &[String]) -> Result<(),String> {
    let home = env::home_dir().ok_or_else(usage)?;
    let bin_dir = home.join(".local/bin");
    let default = env::var("SHELL").unwrap_or_default();
    let shell = shell.unwrap_or_else(|| default.rsplit('/').next().unwrap_or(""));
    let zdot = env::var_os("ZDOTDIR").map(PathBuf::from);
    let task = Migration {
        bin: bin_dir.join("kuai"), dir: bin_dir.join(".kuai-migration"),
        exe: env::current_exe().map_err(error)?,
        rc: hook::rc_path(shell,Some(&home),zdot.as_deref())?,
        cfg: config::current_config_path()?,
    };
    match args.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        [] => task.apply(false),
        ["--check"|"-n"] => task.apply(true),
        ["--undo"|"-u"] => task.undo(),
        _ => Err(usage()),
    }
}
