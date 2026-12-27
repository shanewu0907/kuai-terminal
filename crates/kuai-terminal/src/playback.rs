//! State used exclusively by interactive --startup invocations.
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{env, fs, io, path::Path, time::{SystemTime, UNIX_EPOCH}};

fn record(base: &Path, id: Option<&str>, now: u64, cooldown: u64) -> io::Result<bool> {
    fs::create_dir_all(base)?;
    let lock = fs::OpenOptions::new().create(true).truncate(false).read(true).write(true)
        .open(base.join("startup.lock"))?;
    if lock.try_lock().is_err() { return Ok(false); }
    let path = base.join("startup.json");
    let mut seen: std::collections::BTreeMap<String,u64> = match fs::read(&path) {
        Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_default(),
        Err(e) if e.kind()==io::ErrorKind::NotFound => Default::default(),
        Err(e) => return Err(e),
    };
    let key = id.unwrap_or("cooldown");
    if seen.get(key).is_some_and(|&last| id.is_some() || (now >= last && now-last < cooldown)) {
        return Ok(false);
    }
    if seen.len() >= 256 {
        if let Some(oldest) = seen.iter().filter(|(k,_)| k.as_str() != "cooldown")
            .min_by_key(|(_,t)| **t).map(|(k,_)| k.clone()) {
            seen.remove(&oldest);
        }
    }
    seen.insert(key.to_owned(), now);
    crate::hook::save_config(&path, &serde_json::to_vec(&seen)?).map_err(io::Error::other)?;
    Ok(true)
}

pub fn allow(settings: &Value, ssh: bool) -> bool {
    if settings["playback"] == "always" { return true; }
    if ["TMUX","STY"].iter().any(|k| env::var_os(k).is_some_and(|v| !v.is_empty())) {
        return false;
    }
    let cooldown = settings["playback"] == "cooldown";
    if !ssh && !cooldown {
        return env::var("SHLVL").ok().and_then(|s| s.parse::<u32>().ok()).unwrap_or(1) <= 1;
    }
    let Some(base) = env::var_os("XDG_STATE_HOME").map(std::path::PathBuf::from)
        .filter(|p| p.is_absolute()).or_else(|| env::home_dir().map(|h| h.join(".local/state"))) else {
        return false;
    };
    let id = if cooldown { None } else {
        let mut h = Sha256::new();
        for k in ["SSH_CONNECTION","SSH_CLIENT","SSH_TTY"] {
            h.update(env::var_os(k).unwrap_or_default().as_encoded_bytes());
            h.update([0]);
        }
        Some(format!("{:x}",h.finalize()))
    };
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
    record(&base.join("kuai-terminal"), id.as_deref(), now, settings["cooldown"].as_u64().unwrap_or(600))
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn session_and_cooldown() {
        let path = env::temp_dir().join(format!("kuai-session-{}", std::process::id()));
        fs::create_dir(&path).unwrap();
        let check = |id,now| record(&path, id, now, 60).unwrap();
        assert!(check(Some("a"),100));
        assert!(!check(Some("a"),200));
        assert!(check(Some("b"),200));
        assert!(check(None,200));
        assert!(!check(None,259));
        assert!(check(None,260));
        for f in ["startup.json","startup.lock"] { fs::remove_file(path.join(f)).unwrap(); }
        fs::remove_dir(path).unwrap();
    }
}
