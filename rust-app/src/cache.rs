use serde::de::DeserializeOwned;
use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub fn cache_dir() -> PathBuf {
    let base = std::env::var_os("XDG_CACHE_HOME")
        .or_else(|| std::env::var_os("LOCALAPPDATA"))
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))
        .or_else(|| std::env::var_os("USERPROFILE").map(|h| PathBuf::from(h).join("AppData/Local")))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("aniplayer")
}

pub fn posters_dir() -> PathBuf {
    cache_dir().join("posters")
}

pub fn catalog_dir() -> PathBuf {
    cache_dir().join("catalog")
}

pub fn url_hash(s: &str) -> String {
    // Deterministic FNV-1a 64-bit hash (no extra dependencies)
    let mut hash: u64 = 0xcbf29ce484222325;
    for b in s.as_bytes() {
        hash ^= *b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{hash:016x}")
}

pub fn load_poster_bytes(url: &str) -> Option<Vec<u8>> {
    let path = posters_dir().join(format!("{}.img", url_hash(url)));
    fs::read(path).ok().filter(|b| !b.is_empty())
}

pub fn save_poster_bytes(url: &str, bytes: &[u8]) {
    if bytes.is_empty() {
        return;
    }
    let dir = posters_dir();
    if fs::create_dir_all(&dir).is_err() {
        return;
    }
    let path = dir.join(format!("{}.img", url_hash(url)));
    let tmp = dir.join(format!("{}.{}.tmp", url_hash(url), std::process::id()));
    if fs::write(&tmp, bytes).is_ok() {
        let _ = fs::rename(&tmp, &path);
    }
}

pub fn load_json_cache<T: DeserializeOwned>(name: &str, max_age_secs: u64) -> Option<T> {
    let path = catalog_dir().join(format!("{name}.json"));
    let meta = fs::metadata(&path).ok()?;
    if max_age_secs > 0 {
        let modified = meta.modified().ok()?;
        let age = SystemTime::now().duration_since(modified).ok()?.as_secs();
        if age > max_age_secs {
            return None;
        }
    }
    let raw = fs::read_to_string(&path).ok()?;
    serde_json::from_str(&raw).ok()
}

pub fn save_json_cache<T: Serialize>(name: &str, val: &T) {
    let dir = catalog_dir();
    if fs::create_dir_all(&dir).is_err() {
        return;
    }
    let Ok(json) = serde_json::to_string(val) else {
        return;
    };
    let path = dir.join(format!("{name}.json"));
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let tmp = dir.join(format!("{name}.{}.{ts}.tmp", std::process::id()));
    if fs::write(&tmp, json).is_ok() {
        let _ = fs::rename(&tmp, &path);
    }
}

fn dir_size(path: &Path) -> u64 {
    let Ok(entries) = fs::read_dir(path) else {
        return 0;
    };
    let mut total = 0u64;
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            total = total.saturating_add(dir_size(&p));
        } else if let Ok(m) = entry.metadata() {
            total = total.saturating_add(m.len());
        }
    }
    total
}

pub fn cache_size_bytes() -> u64 {
    dir_size(&cache_dir())
}

pub fn clear_cache() {
    let _ = fs::remove_dir_all(posters_dir());
    let _ = fs::remove_dir_all(catalog_dir());
}
