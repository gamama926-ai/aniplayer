use std::collections::hash_map::DefaultHasher;
use std::fs;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, SystemTime};

const TTS_CACHE_MAX_BYTES: u64 = 100 * 1024 * 1024; // 100 MB LRU cap

static ACTIVE_CHILD: OnceLock<Mutex<Option<Child>>> = OnceLock::new();
static WRITE_COUNT: AtomicUsize = AtomicUsize::new(0);

fn child_lock() -> &'static Mutex<Option<Child>> {
    ACTIVE_CHILD.get_or_init(|| Mutex::new(None))
}

fn tts_cache_dir() -> PathBuf {
    let base = std::env::var_os("XDG_CACHE_HOME")
        .or_else(|| std::env::var_os("LOCALAPPDATA"))
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))
        .or_else(|| std::env::var_os("USERPROFILE").map(|h| PathBuf::from(h).join("AppData/Local")))
        .unwrap_or_else(|| PathBuf::from("/tmp"));
    base.join("aniplayer").join("tts")
}

pub fn clips_dir() -> PathBuf {
    let base = std::env::var_os("XDG_DATA_HOME")
        .or_else(|| std::env::var_os("APPDATA"))
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
        .or_else(|| std::env::var_os("USERPROFILE").map(|h| PathBuf::from(h).join("AppData/Roaming")))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("aniplayer").join("clips")
}

fn cache_path_for(text: &str, lang: &str) -> PathBuf {
    let mut h = DefaultHasher::new();
    lang.hash(&mut h);
    text.hash(&mut h);
    let key = h.finish();
    tts_cache_dir().join(format!("{lang}_{key:016x}.mp3"))
}

/// Keeps the TTS cache under `TTS_CACHE_MAX_BYTES` by evicting oldest files first.
pub fn prune_cache_if_needed() {
    let dir = tts_cache_dir();
    let Ok(rd) = fs::read_dir(&dir) else {
        return;
    };
    let mut entries: Vec<(PathBuf, u64, SystemTime)> = Vec::new();
    let mut total: u64 = 0;
    for entry in rd.flatten() {
        if let Ok(meta) = entry.metadata() {
            if meta.is_file() {
                let len = meta.len();
                let mtime = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
                total = total.saturating_add(len);
                entries.push((entry.path(), len, mtime));
            }
        }
    }
    if total <= TTS_CACHE_MAX_BYTES {
        return;
    }
    entries.sort_by_key(|(_, _, t)| *t);
    let target = (TTS_CACHE_MAX_BYTES * 8) / 10;
    for (p, len, _) in entries {
        if total <= target {
            break;
        }
        if fs::remove_file(&p).is_ok() {
            total = total.saturating_sub(len);
        }
    }
}

fn stop_previous() {
    if let Ok(mut guard) = child_lock().lock() {
        if let Some(mut c) = guard.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

fn set_active_child(child: Child) {
    if let Ok(mut guard) = child_lock().lock() {
        if let Some(mut prev) = guard.take() {
            let _ = prev.kill();
            let _ = prev.wait();
        }
        *guard = Some(child);
    }
}

fn fetch_google_tts(text: &str, lang: &str, dest: &PathBuf) -> bool {
    let tl = if lang == "ja" { "ja" } else { "en" };
    let trimmed: String = text.chars().take(180).collect();
    let encoded = urlencoding::encode(trimmed.trim());
    let url = format!(
        "https://translate.google.com/translate_tts?ie=UTF-8&client=tw-ob&tl={tl}&q={encoded}"
    );
    let Ok(client) = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(5))
        .user_agent("Mozilla/5.0")
        .build()
    else {
        return false;
    };
    let Ok(resp) = client.get(&url).send() else {
        return false;
    };
    if !resp.status().is_success() {
        return false;
    }
    let Ok(bytes) = resp.bytes() else {
        return false;
    };
    if bytes.len() < 256 {
        return false;
    }
    if let Some(parent) = dest.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let ok = fs::write(dest, &bytes).is_ok();
    if ok && WRITE_COUNT.fetch_add(1, Ordering::Relaxed) % 24 == 0 {
        prune_cache_if_needed();
    }
    ok
}

fn play_audio_file(path: &Path) -> bool {
    let Ok(child) = Command::new("ffplay")
        .args(["-nodisp", "-autoexit", "-loglevel", "quiet"])
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    else {
        return false;
    };
    set_active_child(child);
    true
}

fn play_espeak_fallback(text: &str, lang: &str) {
    let voice = if lang == "ja" { "ja" } else { "en-us" };
    if let Ok(child) = Command::new("espeak-ng")
        .args(["-v", voice, "-s", "150", text])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        set_active_child(child);
    }
}

/// Speaks `text` in `lang` ("en" or "ja") asynchronously without blocking UI.
/// Uses cached neural-quality Google TTS played via ffplay, falling back to offline espeak-ng.
pub fn speak(text: &str, lang: &str) {
    let clean = text.trim().to_string();
    if clean.is_empty() {
        return;
    }
    let lang = if lang == "ja" { "ja" } else { "en" }.to_string();
    std::thread::spawn(move || {
        stop_previous();
        let path = cache_path_for(&clean, &lang);
        let ready = path.exists() || fetch_google_tts(&clean, &lang, &path);
        if ready && play_audio_file(&path) {
            return;
        }
        play_espeak_fallback(&clean, &lang);
    });
}

/// Plays a captured anime audio clip if present on disk; otherwise falls back to TTS.
pub fn speak_or_clip(clip_path: &str, fallback_text: &str, lang: &str) {
    let clip = clip_path.trim();
    if !clip.is_empty() && Path::new(clip).exists() {
        let p = PathBuf::from(clip);
        std::thread::spawn(move || {
            stop_previous();
            let _ = play_audio_file(&p);
        });
        return;
    }
    speak(fallback_text, lang);
}

/// Prefetches TTS audio into cache in the background (for zero-latency next card playback).
pub fn prefetch(text: &str, lang: &str) {
    let clean = text.trim().to_string();
    if clean.is_empty() {
        return;
    }
    let lang = if lang == "ja" { "ja" } else { "en" }.to_string();
    let path = cache_path_for(&clean, &lang);
    if path.exists() {
        return;
    }
    std::thread::spawn(move || {
        let _ = fetch_google_tts(&clean, &lang, &path);
    });
}

/// Extracts a short (~4.2s) MP3 audio clip from the currently playing stream/file around `center_sec`
/// in a background thread so the user gets real anime voice acting in vocab reviews.
pub fn capture_episode_clip_async(source_url: String, center_sec: f64, dest_path: PathBuf) {
    if source_url.trim().is_empty() || dest_path.exists() {
        return;
    }
    std::thread::spawn(move || {
        if let Some(parent) = dest_path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let start = (center_sec - 1.5).max(0.0);
        let tmp = dest_path.with_extension("tmp.mp3");
        let ffmpeg_bin = if Path::new("/usr/bin/ffmpeg").exists() {
            "/usr/bin/ffmpeg"
        } else {
            "ffmpeg"
        };
        let status = Command::new(ffmpeg_bin)
            .args([
                "-y",
                "-allowed_extensions",
                "ALL",
                "-extension_picky",
                "0",
                "-ss",
                &format!("{start:.2}"),
                "-i",
                &source_url,
                "-t",
                "4.2",
                "-vn",
                "-ac",
                "1",
                "-ar",
                "24000",
                "-b:a",
                "64k",
                "-loglevel",
                "error",
            ])
            .arg(&tmp)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        if matches!(status, Ok(s) if s.success()) {
            let _ = fs::rename(&tmp, &dest_path);
        } else {
            let _ = fs::remove_file(&tmp);
        }
    });
}
