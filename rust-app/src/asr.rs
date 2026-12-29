use crate::api::DEFAULT_UA;
use crate::cache::url_hash;
use crate::models::{AsrModel, AudioMode};
use crate::subtitles::{parse_subtitles, SubCue};
use regex::Regex;
use reqwest::blocking::Client;
use serde_json::{json, Value};
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{IpAddr, Ipv4Addr};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::Duration;
use tokio::sync::mpsc;
use url::Url;

pub fn asr_runtime_dir() -> PathBuf {
    let base = std::env::var_os("XDG_DATA_HOME")
        .or_else(|| std::env::var_os("APPDATA"))
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
        .or_else(|| std::env::var_os("USERPROFILE").map(|h| PathBuf::from(h).join("AppData/Roaming")))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("aniplayer").join("asr")
}

pub fn asr_python_path() -> PathBuf {
    asr_runtime_dir().join("venv/bin/python")
}

pub fn asr_worker_path() -> PathBuf {
    asr_runtime_dir().join("worker.py")
}

pub fn is_asr_installed() -> bool {
    asr_python_path().exists() && asr_worker_path().exists()
}

pub fn asr_cache_dir() -> PathBuf {
    let base = std::env::var_os("XDG_CACHE_HOME")
        .or_else(|| std::env::var_os("LOCALAPPDATA"))
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))
        .or_else(|| std::env::var_os("USERPROFILE").map(|h| PathBuf::from(h).join("AppData/Local")))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("aniplayer").join("asr")
}

fn fast_scratch_dir() -> PathBuf {
    let shm = PathBuf::from("/dev/shm");
    if shm.is_dir() {
        shm
    } else {
        asr_cache_dir()
    }
}

pub fn asr_cache_path(
    anime_key: &str,
    episode: u32,
    mode: AudioMode,
    audio_idx: usize,
    model: AsrModel,
) -> PathBuf {
    let raw = format!(
        "{anime_key}|ep{episode}|{}|a{audio_idx}|{}",
        mode.as_str(),
        model.model_id()
    );
    asr_cache_dir().join(format!("{}.srt", url_hash(&raw)))
}

#[derive(Debug, Clone)]
pub struct AsrSource {
    pub media_url: String,
    pub referer: Option<String>,
    pub audio_index: Option<usize>,
    pub skip_ranges: Vec<(f64, f64)>,
}

#[derive(Debug, Clone)]
pub enum AsrEvent {
    Status {
        job_id: u64,
        text: String,
        pct: f32,
    },
    Cue {
        job_id: u64,
        cue: SubCue,
    },
    Done {
        job_id: u64,
        count: usize,
        device: String,
    },
    Error {
        job_id: u64,
        message: String,
    },
}

pub fn parse_worker_line(job_id: u64, line: &str) -> Option<AsrEvent> {
    let v: Value = serde_json::from_str(line.trim()).ok()?;
    match v.get("type")?.as_str()? {
        "status" => Some(AsrEvent::Status {
            job_id,
            text: v.get("text").and_then(Value::as_str).unwrap_or("").to_string(),
            pct: v.get("pct").and_then(Value::as_f64).unwrap_or(0.0) as f32,
        }),
        "progress" => Some(AsrEvent::Status {
            job_id,
            text: "Распознавание речи (GPU Batched)...".to_string(),
            pct: v.get("pct").and_then(Value::as_f64).unwrap_or(0.0) as f32,
        }),
        "cue" => {
            let start_ms = v.get("start_ms")?.as_i64()?;
            let end_ms = v.get("end_ms")?.as_i64()?;
            let text = v.get("text")?.as_str()?.trim().to_string();
            if text.is_empty() || end_ms <= start_ms {
                return None;
            }
            Some(AsrEvent::Cue {
                job_id,
                cue: SubCue {
                    start_ms,
                    end_ms,
                    text,
                },
            })
        }
        "done" => Some(AsrEvent::Done {
            job_id,
            count: v.get("count").and_then(Value::as_u64).unwrap_or(0) as usize,
            device: v
                .get("device")
                .and_then(Value::as_str)
                .unwrap_or("cpu")
                .to_string(),
        }),
        "error" => Some(AsrEvent::Error {
            job_id,
            message: v
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("Ошибка ASR")
                .to_string(),
        }),
        _ => None,
    }
}

fn format_srt_ts(ms_total: i64) -> String {
    let ms_total = ms_total.max(0);
    let h = ms_total / 3_600_000;
    let rem = ms_total % 3_600_000;
    let m = rem / 60_000;
    let rem = rem % 60_000;
    let s = rem / 1000;
    let ms = rem % 1000;
    format!("{h:02}:{m:02}:{s:02},{ms:03}")
}

fn write_srt_atomic(path: &Path, cues: &[SubCue]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let mut out = String::with_capacity(cues.len() * 64);
    for (idx, cue) in cues.iter().enumerate() {
        out.push_str(&format!(
            "{}\n{} --> {}\n{}\n\n",
            idx + 1,
            format_srt_ts(cue.start_ms),
            format_srt_ts(cue.end_ms),
            cue.text.trim()
        ));
    }
    let tmp = path.with_extension(format!("srt.{}.tmp", std::process::id()));
    fs::write(&tmp, out).map_err(|e| e.to_string())?;
    fs::rename(&tmp, path).map_err(|e| e.to_string())?;
    Ok(())
}

fn asr_http_client() -> Result<Client, String> {
    Client::builder()
        .local_address(IpAddr::V4(Ipv4Addr::UNSPECIFIED))
        .user_agent(DEFAULT_UA)
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(9))
        .pool_max_idle_per_host(8)
        .build()
        .map_err(|e| e.to_string())
}

/// Extracts the exact URI of the requested `#EXT-X-MEDIA:TYPE=AUDIO` track from a master HLS playlist.
fn pick_audio_only_uri(master_m3u8: &str, audio_index: Option<usize>) -> Option<String> {
    static RE_URI: OnceLock<Regex> = OnceLock::new();
    let re_uri = RE_URI.get_or_init(|| Regex::new(r#"URI="([^"]+)""#).unwrap());

    let mut tracks: Vec<(String, bool)> = Vec::new();
    for line in master_m3u8.lines() {
        let t = line.trim();
        if t.starts_with("#EXT-X-MEDIA:") && t.contains("TYPE=AUDIO") {
            if let Some(uri) = re_uri.captures(t).and_then(|c| c.get(1)).map(|m| m.as_str().to_string()) {
                let is_def = t.to_uppercase().contains("DEFAULT=YES");
                tracks.push((uri, is_def));
            }
        }
    }
    if tracks.is_empty() {
        return None;
    }
    if let Some(idx) = audio_index {
        if let Some((u, _)) = tracks.get(idx) {
            return Some(u.clone());
        }
    }
    tracks
        .iter()
        .find(|(_, def)| *def)
        .or_else(|| tracks.first())
        .map(|(u, _)| u.clone())
}

/// Picks the lowest-bandwidth variant URI from a muxed master HLS playlist (480p has the same AAC audio as 1080p!).
fn pick_lowest_bandwidth_uri(master_m3u8: &str) -> Option<String> {
    static RE_BW: OnceLock<Regex> = OnceLock::new();
    let re_bw = RE_BW.get_or_init(|| Regex::new(r"(?i)BANDWIDTH=(\d+)").unwrap());

    let lines: Vec<&str> = master_m3u8.lines().collect();
    let mut best: Option<(u64, String)> = None;
    let mut i = 0;
    while i < lines.len() {
        let t = lines[i].trim();
        if t.starts_with("#EXT-X-STREAM-INF") {
            let bw = re_bw
                .captures(t)
                .and_then(|c| c.get(1))
                .and_then(|m| m.as_str().parse::<u64>().ok())
                .unwrap_or(u64::MAX);
            let mut j = i + 1;
            while j < lines.len() && lines[j].trim().is_empty() {
                j += 1;
            }
            if j < lines.len() && !lines[j].trim().starts_with('#') {
                let uri = lines[j].trim().to_string();
                if best.as_ref().map(|(b, _)| bw < *b).unwrap_or(true) {
                    best = Some((bw, uri));
                }
            }
            i = j + 1;
            continue;
        }
        i += 1;
    }
    best.map(|(_, u)| u)
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct HlsKeySpec {
    uri: String,
    iv: Option<String>,
}

#[derive(Debug, Clone)]
struct HlsSegment {
    url: String,
    duration: f64,
    seq: u64,
    key: Option<HlsKeySpec>,
}

struct HlsSegmentList {
    init_segment: Option<String>,
    segments: Vec<HlsSegment>,
}

fn fetch_text_with_ref(client: &Client, url: &str, referer: Option<&str>) -> Result<String, String> {
    let mut req = client.get(url);
    if let Some(r) = referer {
        if !r.is_empty() {
            req = req.header("Referer", r);
        }
    }
    let resp = req.send().map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {}", resp.status()));
    }
    resp.text().map_err(|e| e.to_string())
}

fn parse_media_playlist(cur_url: &str, text: &str) -> Result<Option<HlsSegmentList>, String> {
    static RE_URI: OnceLock<Regex> = OnceLock::new();
    static RE_METHOD: OnceLock<Regex> = OnceLock::new();
    static RE_IV: OnceLock<Regex> = OnceLock::new();
    let re_uri = RE_URI.get_or_init(|| Regex::new(r#"URI="([^"]+)""#).unwrap());
    let re_method = RE_METHOD.get_or_init(|| Regex::new(r"(?i)METHOD=([A-Z0-9-]+)").unwrap());
    let re_iv = RE_IV.get_or_init(|| Regex::new(r"(?i)IV=(0x[0-9a-fA-F]+)").unwrap());

    let base = Url::parse(cur_url).map_err(|e| e.to_string())?;
    let mut init_segment = None;
    let mut segments = Vec::new();
    let mut next_dur = 4.0_f64;
    let mut cur_seq: u64 = 0;
    let mut cur_key: Option<HlsKeySpec> = None;

    for line in text.lines() {
        let t = line.trim();
        if t.is_empty() {
            continue;
        }
        if let Some(rest) = t.strip_prefix("#EXT-X-MEDIA-SEQUENCE:") {
            cur_seq = rest.trim().parse::<u64>().unwrap_or(0);
        } else if t.starts_with("#EXT-X-KEY:") {
            let method = re_method
                .captures(t)
                .and_then(|c| c.get(1))
                .map(|m| m.as_str().to_uppercase())
                .unwrap_or_default();
            if method == "NONE" || method.is_empty() {
                cur_key = None;
            } else if method == "AES-128" {
                let Some(rel) = re_uri.captures(t).and_then(|c| c.get(1)).map(|m| m.as_str()) else {
                    return Ok(None);
                };
                let abs_key = base
                    .join(rel)
                    .map(|u| u.to_string())
                    .unwrap_or_else(|_| rel.to_string());
                let iv = re_iv
                    .captures(t)
                    .and_then(|c| c.get(1))
                    .map(|m| m.as_str().to_string());
                cur_key = Some(HlsKeySpec { uri: abs_key, iv });
            } else {
                // Unsupported method (e.g. SAMPLE-AES): let ffmpeg fallback handle it
                return Ok(None);
            }
        } else if t.starts_with("#EXT-X-MAP:") {
            if let Some(rel) = re_uri.captures(t).and_then(|c| c.get(1)).map(|m| m.as_str()) {
                init_segment = Some(
                    base.join(rel)
                        .map(|u| u.to_string())
                        .unwrap_or_else(|_| rel.to_string()),
                );
            }
        } else if let Some(rest) = t.strip_prefix("#EXTINF:") {
            let num = rest.split(',').next().unwrap_or("4.0").trim();
            next_dur = num.parse::<f64>().unwrap_or(4.0).max(0.1);
        } else if !t.starts_with('#') {
            let abs = base
                .join(t)
                .map(|u| u.to_string())
                .unwrap_or_else(|_| t.to_string());
            segments.push(HlsSegment {
                url: abs,
                duration: next_dur,
                seq: cur_seq,
                key: cur_key.clone(),
            });
            cur_seq = cur_seq.saturating_add(1);
            next_dur = 4.0;
        }
    }

    if segments.is_empty() {
        return Ok(None);
    }
    Ok(Some(HlsSegmentList {
        init_segment,
        segments,
    }))
}

/// Resolves master HLS playlist down to audio-only (AniZone) or lowest-bandwidth (AniLibria) media playlist.
/// Returns `(resolved_playlist_url, Option<HlsSegmentList>)`.
fn resolve_hls_segments(
    client: &Client,
    source: &AsrSource,
) -> Result<(Option<String>, Option<HlsSegmentList>), String> {
    if !source.media_url.starts_with("http://") && !source.media_url.starts_with("https://") {
        return Ok((None, None));
    }
    let mut cur_url = source.media_url.clone();
    let mut text = fetch_text_with_ref(client, &cur_url, source.referer.as_deref())?;
    if !text.contains("#EXTM3U") {
        return Ok((None, None));
    }

    // If master playlist, drill straight down into audio-only track or lowest-bandwidth stream
    if text.contains("#EXT-X-STREAM-INF") || text.contains("#EXT-X-MEDIA:") {
        let base = Url::parse(&cur_url).map_err(|e| e.to_string())?;
        let next_rel = pick_audio_only_uri(&text, source.audio_index)
            .or_else(|| pick_lowest_bandwidth_uri(&text));
        if let Some(rel) = next_rel {
            cur_url = base.join(&rel).map(|u| u.to_string()).unwrap_or(rel);
            text = fetch_text_with_ref(client, &cur_url, source.referer.as_deref())?;
        }
    }

    let parsed = parse_media_playlist(&cur_url, &text)?;
    Ok((Some(cur_url), parsed))
}

fn fetch_bytes_retry(client: &Client, url: &str, referer: Option<&str>) -> Result<Vec<u8>, String> {
    let mut last_err = String::new();
    for attempt in 0..4 {
        let mut req = client.get(url);
        if let Some(r) = referer {
            if !r.is_empty() {
                req = req.header("Referer", r);
            }
        }
        match req.send() {
            Ok(resp) if resp.status().is_success() => match resp.bytes() {
                Ok(b) => return Ok(b.to_vec()),
                Err(e) => last_err = e.to_string(),
            },
            Ok(resp) => last_err = format!("HTTP {}", resp.status()),
            Err(e) => last_err = e.to_string(),
        }
        if attempt < 3 {
            thread::sleep(Duration::from_millis(120 * (attempt as u64 + 1)));
        }
    }
    Err(last_err)
}

/// Downloads a list of URLs in parallel (up to 6 concurrent HTTP keep-alive threads — fast & CDN-safe).
fn download_urls_parallel(
    client: &Client,
    urls: &[String],
    referer: Option<&str>,
    cancel: &Arc<AtomicBool>,
) -> Result<Vec<Vec<u8>>, String> {
    let total = urls.len();
    if total == 0 {
        return Ok(Vec::new());
    }
    let workers = total.min(6);
    let next_idx = Arc::new(AtomicUsize::new(0));
    let results: Arc<Mutex<Vec<Option<Vec<u8>>>>> = Arc::new(Mutex::new(vec![None; total]));
    let first_err: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));

    thread::scope(|s| {
        for _ in 0..workers {
            let next_idx = Arc::clone(&next_idx);
            let results = Arc::clone(&results);
            let first_err = Arc::clone(&first_err);
            let cancel = Arc::clone(cancel);
            s.spawn(move || loop {
                if cancel.load(Ordering::Relaxed) {
                    return;
                }
                if first_err.lock().map(|g| g.is_some()).unwrap_or(false) {
                    return;
                }
                let i = next_idx.fetch_add(1, Ordering::Relaxed);
                if i >= total {
                    return;
                }
                match fetch_bytes_retry(client, &urls[i], referer) {
                    Ok(bytes) => {
                        if let Ok(mut guard) = results.lock() {
                            guard[i] = Some(bytes);
                        }
                    }
                    Err(e) => {
                        if let Ok(mut guard) = first_err.lock() {
                            if guard.is_none() {
                                *guard = Some(e);
                            }
                        }
                        return;
                    }
                }
            });
        }
    });

    if cancel.load(Ordering::Relaxed) {
        return Err("cancelled".to_string());
    }
    if let Ok(mut g) = first_err.lock() {
        if let Some(e) = g.take() {
            return Err(e);
        }
    }

    let mut guard = results.lock().map_err(|_| "lock poisoned".to_string())?;
    let mut out = Vec::with_capacity(total);
    for slot in guard.iter_mut() {
        out.push(slot.take().unwrap_or_default());
    }
    Ok(out)
}

/// Builds a local `/dev/shm` HLS playlist string referencing local key files and segment files.
fn build_local_aes_playlist(
    segments: &[HlsSegment],
    key_index_map: &std::collections::HashMap<String, usize>,
    has_init: bool,
) -> String {
    let first_seq = segments.first().map(|s| s.seq).unwrap_or(0);
    let mut m3u8 = format!(
        "#EXTM3U\n#EXT-X-VERSION:3\n#EXT-X-TARGETDURATION:12\n#EXT-X-MEDIA-SEQUENCE:{first_seq}\n#EXT-X-PLAYLIST-TYPE:VOD\n"
    );
    if has_init {
        m3u8.push_str("#EXT-X-MAP:URI=\"init.mp4\"\n");
    }
    let mut last_key: Option<&HlsKeySpec> = None;
    for (idx, seg) in segments.iter().enumerate() {
        if seg.key.as_ref() != last_key {
            match &seg.key {
                Some(k) => {
                    if let Some(&kidx) = key_index_map.get(&k.uri) {
                        if let Some(ref iv) = k.iv {
                            m3u8.push_str(&format!(
                                "#EXT-X-KEY:METHOD=AES-128,URI=\"k{kidx}.key\",IV={iv}\n"
                            ));
                        } else {
                            m3u8.push_str(&format!(
                                "#EXT-X-KEY:METHOD=AES-128,URI=\"k{kidx}.key\"\n"
                            ));
                        }
                    }
                }
                None => {
                    m3u8.push_str("#EXT-X-KEY:METHOD=NONE\n");
                }
            }
            last_key = seg.key.as_ref();
        }
        m3u8.push_str(&format!("#EXTINF:{:.3},\ns{idx:05}.ts\n", seg.duration));
    }
    m3u8.push_str("#EXT-X-ENDLIST\n");
    m3u8
}

/// Downloads a chunk of HLS segments in 6 parallel threads (handling both plain and AES-128 rotating keys!)
/// and decodes it in RAM (/dev/shm) to 16kHz mono s16le PCM.
fn download_and_decode_chunk(
    client: &Client,
    init_bytes: Option<&[u8]>,
    segments: &[HlsSegment],
    referer: Option<&str>,
    scratch_dir: &Path,
    chunk_tag: &str,
    out_pcm: &Path,
    cancel: &Arc<AtomicBool>,
) -> Result<u64, String> {
    if segments.is_empty() {
        return Ok(0);
    }

    let has_aes = segments.iter().any(|s| s.key.is_some());
    let seg_urls: Vec<String> = segments.iter().map(|s| s.url.clone()).collect();

    if !has_aes {
        let parts = download_urls_parallel(client, &seg_urls, referer, cancel)?;
        let cap: usize = init_bytes.map(|b| b.len()).unwrap_or(0)
            + parts.iter().map(|p| p.len()).sum::<usize>();
        let mut merged = Vec::with_capacity(cap);
        if let Some(init) = init_bytes {
            merged.extend_from_slice(init);
        }
        for p in parts {
            merged.extend_from_slice(&p);
        }
        return decode_bytes_to_pcm(&merged, out_pcm);
    }

    // AES-128 path: download unique 16-byte keys + all audio segments in 6 parallel threads!
    let mut unique_keys: Vec<String> = Vec::new();
    let mut key_index_map: std::collections::HashMap<String, usize> =
        std::collections::HashMap::new();
    for seg in segments {
        if let Some(ref k) = seg.key {
            if !key_index_map.contains_key(&k.uri) {
                let idx = unique_keys.len();
                key_index_map.insert(k.uri.clone(), idx);
                unique_keys.push(k.uri.clone());
            }
        }
    }

    let key_blobs = download_urls_parallel(client, &unique_keys, referer, cancel)?;
    let seg_blobs = download_urls_parallel(client, &seg_urls, referer, cancel)?;

    let work_dir = scratch_dir.join(format!("aniplayer_aes_{chunk_tag}"));
    let _ = fs::remove_dir_all(&work_dir);
    fs::create_dir_all(&work_dir).map_err(|e| format!("Не удалось создать tmp в RAM: {e}"))?;

    let result = (|| -> Result<u64, String> {
        if let Some(init) = init_bytes {
            fs::write(work_dir.join("init.mp4"), init).map_err(|e| e.to_string())?;
        }
        for (i, kb) in key_blobs.iter().enumerate() {
            fs::write(work_dir.join(format!("k{i}.key")), kb).map_err(|e| e.to_string())?;
        }
        for (i, sb) in seg_blobs.iter().enumerate() {
            fs::write(work_dir.join(format!("s{i:05}.ts")), sb).map_err(|e| e.to_string())?;
        }
        let m3u8_text = build_local_aes_playlist(segments, &key_index_map, init_bytes.is_some());
        let playlist_path = work_dir.join("playlist.m3u8");
        fs::write(&playlist_path, m3u8_text).map_err(|e| e.to_string())?;

        let output = Command::new(if std::path::Path::new("/usr/bin/ffmpeg").exists() { "/usr/bin/ffmpeg" } else { "ffmpeg" })
            .args([
                "-y",
                "-loglevel",
                "error",
                "-allowed_extensions",
                "ALL",
                "-extension_picky",
                "0",
                "-protocol_whitelist",
                "file,crypto,data",
                "-i",
            ])
            .arg(&playlist_path)
            .args(["-vn", "-ac", "1", "-ar", "16000", "-f", "s16le"])
            .arg(out_pcm)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .output()
            .map_err(|e| format!("Не удалось запустить ffmpeg: {e}"))?;

        if !output.status.success() || !out_pcm.exists() {
            let err = String::from_utf8_lossy(&output.stderr);
            let _ = fs::remove_file(out_pcm);
            return Err(format!("ffmpeg AES decode failed: {}", err.trim()));
        }
        let meta = fs::metadata(out_pcm).map_err(|e| e.to_string())?;
        Ok(meta.len())
    })();

    let _ = fs::remove_dir_all(&work_dir);
    result
}

/// Decodes raw concatenated HLS media bytes directly via ffmpeg stdin -> raw 16kHz mono s16le PCM file in /dev/shm.
fn decode_bytes_to_pcm(media_bytes: &[u8], out_pcm: &Path) -> Result<u64, String> {
    let mut child = Command::new(if std::path::Path::new("/usr/bin/ffmpeg").exists() { "/usr/bin/ffmpeg" } else { "ffmpeg" })
        .args([
            "-y",
            "-loglevel",
            "error",
            "-i",
            "pipe:0",
            "-vn",
            "-ac",
            "1",
            "-ar",
            "16000",
            "-f",
            "s16le",
        ])
        .arg(out_pcm)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Не удалось запустить ffmpeg: {e}"))?;

    if let Some(mut stdin) = child.stdin.take() {
        // Ignore broken pipe if ffmpeg finishes early on trailing bytes
        let _ = stdin.write_all(media_bytes);
    }
    let output = child.wait_with_output().map_err(|e| e.to_string())?;
    if !output.status.success() || !out_pcm.exists() {
        let err = String::from_utf8_lossy(&output.stderr);
        let _ = fs::remove_file(out_pcm);
        return Err(format!("ffmpeg decode failed: {}", err.trim()));
    }
    let meta = fs::metadata(out_pcm).map_err(|e| e.to_string())?;
    Ok(meta.len())
}

/// Fallback full-stream extraction via ffmpeg (for local offline files or non-standard HLS).
fn extract_via_ffmpeg_fallback(
    source: &AsrSource,
    override_url: Option<&str>,
    out_pcm: &Path,
    cancel: &Arc<AtomicBool>,
) -> Result<u64, String> {
    let raw_url = override_url.unwrap_or(&source.media_url);
    let input_arg = raw_url
        .strip_prefix("file://")
        .unwrap_or(raw_url)
        .to_string();
    let mut ff_cmd = Command::new(if std::path::Path::new("/usr/bin/ffmpeg").exists() { "/usr/bin/ffmpeg" } else { "ffmpeg" });
    ff_cmd.args(["-y"]);
    if input_arg.starts_with("http://") || input_arg.starts_with("https://") {
        ff_cmd.args(["-allowed_extensions", "ALL", "-extension_picky", "0"]);
        if let Some(ref r) = source.referer {
            if !r.is_empty() {
                ff_cmd.args(["-headers", &format!("Referer: {r}\r\n")]);
            }
        }
    }
    ff_cmd
        .args([
            "-i",
            &input_arg,
            "-vn",
            "-ac",
            "1",
            "-ar",
            "16000",
            "-f",
            "s16le",
            "-loglevel",
            "error",
        ])
        .arg(out_pcm)
        .stdout(Stdio::null())
        .stderr(Stdio::piped());

    let mut child = ff_cmd
        .spawn()
        .map_err(|e| format!("Не удалось запустить ffmpeg: {e}"))?;

    loop {
        if cancel.load(Ordering::Relaxed) {
            let _ = child.kill();
            let _ = child.wait();
            let _ = fs::remove_file(out_pcm);
            return Err("cancelled".to_string());
        }
        match child.try_wait() {
            Ok(Some(status)) => {
                if !status.success() || !out_pcm.exists() {
                    let mut stderr = String::new();
                    if let Some(mut se) = child.stderr.take() {
                        let _ = se.read_to_string(&mut stderr);
                    }
                    let _ = fs::remove_file(out_pcm);
                    return Err(format!(
                        "Не удалось извлечь аудио: {}",
                        stderr.trim()
                    ));
                }
                let meta = fs::metadata(out_pcm).map_err(|e| e.to_string())?;
                return Ok(meta.len());
            }
            Ok(None) => thread::sleep(Duration::from_millis(120)),
            Err(e) => {
                let _ = fs::remove_file(out_pcm);
                return Err(format!("Ошибка ffmpeg: {e}"));
            }
        }
    }
}

/// Persistent background Python Whisper daemon keeping the loaded model warm in GPU VRAM.
struct PersistentWorker {
    child: Child,
    stdin: ChildStdin,
    reader: BufReader<ChildStdout>,
}

impl PersistentWorker {
    fn spawn() -> Result<Self, String> {
        let mut child = Command::new(asr_python_path())
            .arg(asr_worker_path())
            .arg("--daemon")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("Не удалось запустить Whisper daemon: {e}"))?;

        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| "Whisper stdin unavailable".to_string())?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| "Whisper stdout unavailable".to_string())?;
        let mut reader = BufReader::new(stdout);
        let mut ready_line = String::new();
        reader
            .read_line(&mut ready_line)
            .map_err(|e| format!("Whisper daemon failed to start: {e}"))?;
        if !ready_line.contains("\"ready\"") {
            let _ = child.kill();
            let _ = child.wait();
            return Err("Whisper daemon did not signal ready".to_string());
        }
        Ok(Self {
            child,
            stdin,
            reader,
        })
    }

    fn is_alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    fn send_cmd(&mut self, payload: &Value) -> Result<(), String> {
        let line = format!("{}\n", payload);
        self.stdin
            .write_all(line.as_bytes())
            .and_then(|_| self.stdin.flush())
            .map_err(|e| format!("Whisper IPC write error: {e}"))
    }

    fn kill_now(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

struct WorkerSlot {
    worker: Option<PersistentWorker>,
}

impl WorkerSlot {
    fn ensure(&mut self) -> Result<&mut PersistentWorker, String> {
        let alive = self.worker.as_mut().map(|w| w.is_alive()).unwrap_or(false);
        if !alive {
            if let Some(mut old) = self.worker.take() {
                old.kill_now();
            }
            self.worker = Some(PersistentWorker::spawn()?);
        }
        self.worker.as_mut().ok_or_else(|| "worker missing".to_string())
    }

    fn drop_worker(&mut self) {
        if let Some(mut w) = self.worker.take() {
            let _ = w.send_cmd(&json!({"cmd": "quit"}));
            w.kill_now();
        }
    }
}

fn run_daemon_chunk(
    slot: &Arc<Mutex<WorkerSlot>>,
    req_id: u64,
    model: AsrModel,
    audio_path: &Path,
    lang: &str,
    offset_sec: f64,
    skip_ranges: &[(f64, f64)],
    pct_start: f32,
    pct_end: f32,
    silent: bool,
    cancel: &Arc<AtomicBool>,
    mut on_event: impl FnMut(AsrEvent),
) -> Result<(Vec<SubCue>, String), String> {
    if cancel.load(Ordering::Relaxed) {
        return Err("cancelled".to_string());
    }
    let mut guard = slot.lock().map_err(|_| "worker lock poisoned".to_string())?;
    if cancel.load(Ordering::Relaxed) {
        return Err("cancelled".to_string());
    }
    let worker = guard.ensure()?;
    let skips: Vec<[f64; 2]> = skip_ranges.iter().map(|&(s, e)| [s, e]).collect();
    let cmd = json!({
        "cmd": "transcribe",
        "req_id": req_id,
        "model": model.model_id(),
        "audio": audio_path.to_string_lossy(),
        "lang": lang,
        "offset_sec": offset_sec,
        "skip_ranges": skips,
        "pct_start": pct_start,
        "pct_end": pct_end,
        "silent": silent,
    });
    if let Err(e) = worker.send_cmd(&cmd) {
        guard.drop_worker();
        return Err(e);
    }

    let mut cues = Vec::new();
    let mut line = String::new();
    loop {
        if cancel.load(Ordering::Relaxed) {
            // Stop immediately so next episode starts cleanly without waiting on old GPU batch
            guard.drop_worker();
            return Err("cancelled".to_string());
        }
        line.clear();
        let n = worker
            .reader
            .read_line(&mut line)
            .map_err(|e| format!("Whisper read error: {e}"))?;
        if n == 0 {
            guard.drop_worker();
            return Err("Whisper daemon exited unexpectedly".to_string());
        }
        let Ok(v) = serde_json::from_str::<Value>(line.trim()) else {
            continue;
        };
        if let Some(ev_req) = v.get("req_id").and_then(Value::as_u64) {
            if ev_req != req_id {
                continue;
            }
        }
        match v.get("type").and_then(Value::as_str).unwrap_or("") {
            "status" | "progress" => {
                if !silent {
                    if let Some(ev) = parse_worker_line(req_id, &line) {
                        on_event(ev);
                    }
                }
            }
            "cue" => {
                if let Some(ev) = parse_worker_line(req_id, &line) {
                    if let AsrEvent::Cue { ref cue, .. } = ev {
                        cues.push(cue.clone());
                    }
                    if !silent {
                        on_event(ev);
                    }
                }
            }
            "chunk_done" => {
                if silent {
                    if let Some(arr) = v.get("cues").and_then(Value::as_array) {
                        for item in arr {
                            if let Some(a) = item.as_array() {
                                if a.len() >= 3 {
                                    if let (Some(s), Some(e), Some(t)) =
                                        (a[0].as_i64(), a[1].as_i64(), a[2].as_str())
                                    {
                                        cues.push(SubCue {
                                            start_ms: s,
                                            end_ms: e,
                                            text: t.to_string(),
                                        });
                                    }
                                }
                            }
                        }
                    }
                }
                let dev = v
                    .get("device")
                    .and_then(Value::as_str)
                    .unwrap_or("cuda")
                    .to_string();
                return Ok((cues, dev));
            }
            "error" => {
                let msg = v
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("Ошибка Whisper")
                    .to_string();
                return Err(msg);
            }
            _ => {}
        }
    }
}

fn warmup_daemon(slot: &Arc<Mutex<WorkerSlot>>, req_id: u64, model: AsrModel) {
    if let Ok(mut guard) = slot.lock() {
        if let Ok(worker) = guard.ensure() {
            let cmd = json!({
                "cmd": "warmup",
                "req_id": req_id,
                "model": model.model_id(),
            });
            if worker.send_cmd(&cmd).is_ok() {
                let mut line = String::new();
                while let Ok(n) = worker.reader.read_line(&mut line) {
                    if n == 0 {
                        break;
                    }
                    if line.contains("\"warmed\"") || line.contains("\"error\"") {
                        break;
                    }
                    line.clear();
                }
            }
        }
    }
}

pub struct AsrManager {
    next_job_id: AtomicU64,
    active_cancel: Arc<Mutex<Option<Arc<AtomicBool>>>>,
    prefetch_cancel: Arc<Mutex<Option<Arc<AtomicBool>>>>,
    worker_slot: Arc<Mutex<WorkerSlot>>,
    tx: mpsc::UnboundedSender<AsrEvent>,
    pub rx: mpsc::UnboundedReceiver<AsrEvent>,
}

impl AsrManager {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::unbounded_channel();
        Self {
            next_job_id: AtomicU64::new(1),
            active_cancel: Arc::new(Mutex::new(None)),
            prefetch_cancel: Arc::new(Mutex::new(None)),
            worker_slot: Arc::new(Mutex::new(WorkerSlot { worker: None })),
            tx,
            rx,
        }
    }

    pub fn cancel(&self) {
        if let Ok(mut guard) = self.active_cancel.lock() {
            if let Some(flag) = guard.take() {
                flag.store(true, Ordering::Relaxed);
            }
        }
        self.cancel_prefetch();
    }

    pub fn cancel_prefetch(&self) {
        if let Ok(mut guard) = self.prefetch_cancel.lock() {
            if let Some(flag) = guard.take() {
                flag.store(true, Ordering::Relaxed);
            }
        }
    }

    pub fn shutdown(&self) {
        self.cancel();
        if let Ok(mut guard) = self.worker_slot.lock() {
            guard.drop_worker();
        }
    }

    pub fn start(
        &self,
        source: AsrSource,
        lang: String,
        model: AsrModel,
        cache_srt: PathBuf,
        ctx: egui::Context,
    ) -> u64 {
        self.cancel();
        let job_id = self.next_job_id.fetch_add(1, Ordering::Relaxed);
        let cancel_flag = Arc::new(AtomicBool::new(false));
        if let Ok(mut guard) = self.active_cancel.lock() {
            *guard = Some(Arc::clone(&cancel_flag));
        }

        let tx = self.tx.clone();
        let slot = Arc::clone(&self.worker_slot);

        thread::spawn(move || {
            run_asr_job(
                job_id,
                source,
                lang,
                model,
                cache_srt,
                cancel_flag,
                slot,
                false,
                Some((tx, ctx)),
            );
        });

        job_id
    }

    /// Silently pre-generates subtitles for `ep + 1` in the background while the user watches `ep`.
    pub fn prefetch(
        &self,
        source: AsrSource,
        lang: String,
        model: AsrModel,
        cache_srt: PathBuf,
    ) {
        if cache_srt.exists() || !is_asr_installed() {
            return;
        }
        self.cancel_prefetch();
        let job_id = self.next_job_id.fetch_add(1, Ordering::Relaxed);
        let cancel_flag = Arc::new(AtomicBool::new(false));
        if let Ok(mut guard) = self.prefetch_cancel.lock() {
            *guard = Some(Arc::clone(&cancel_flag));
        }

        let slot = Arc::clone(&self.worker_slot);
        thread::spawn(move || {
            run_asr_job(
                job_id,
                source,
                lang,
                model,
                cache_srt,
                cancel_flag,
                slot,
                true,
                None,
            );
        });
    }
}

#[allow(clippy::too_many_arguments)]
fn run_asr_job(
    job_id: u64,
    source: AsrSource,
    lang: String,
    model: AsrModel,
    cache_srt: PathBuf,
    cancel_flag: Arc<AtomicBool>,
    slot: Arc<Mutex<WorkerSlot>>,
    silent: bool,
    ui_chan: Option<(mpsc::UnboundedSender<AsrEvent>, egui::Context)>,
) {
    let send_ui = |ev: AsrEvent| {
        if let Some((ref tx, ref ctx)) = ui_chan {
            let _ = tx.send(ev);
            ctx.request_repaint();
        }
    };

    // Fast path: cached SRT exists on disk (0.00s!)
    if cache_srt.exists() {
        if let Ok(raw) = fs::read_to_string(&cache_srt) {
            let cues = parse_subtitles(&raw);
            if !cues.is_empty() {
                if !silent {
                    let count = cues.len();
                    for cue in cues {
                        if cancel_flag.load(Ordering::Relaxed) {
                            return;
                        }
                        send_ui(AsrEvent::Cue { job_id, cue });
                    }
                    send_ui(AsrEvent::Done {
                        job_id,
                        count,
                        device: "кэш".to_string(),
                    });
                }
                return;
            }
        }
    }

    if !is_asr_installed() {
        send_ui(AsrEvent::Error {
            job_id,
            message: "Whisper не установлен (~/.local/share/aniplayer/asr)".to_string(),
        });
        return;
    }

    let scratch = fast_scratch_dir();
    let pid = std::process::id();

    if !silent {
        send_ui(AsrEvent::Status {
            job_id,
            text: "Быстрая загрузка аудиодорожки (6 потоков)...".to_string(),
            pct: 2.0,
        });
    }

    // Warm up the persistent Whisper GPU model IN PARALLEL with HLS audio download!
    let warm_slot = Arc::clone(&slot);
    let warm_handle = thread::spawn(move || {
        warmup_daemon(&warm_slot, job_id, model);
    });

    // Try fast parallel HLS audio-only / lowest-bitrate extraction first (supports plain & AES-128!)
    let client_res = asr_http_client();
    let (resolved_url, hls_list) = match client_res.as_ref() {
        Ok(c) => resolve_hls_segments(c, &source).unwrap_or((None, None)),
        Err(_) => (None, None),
    };

    let mut all_cues: Vec<SubCue> = Vec::new();
    let mut used_device: String;

    if let (Ok(client), Some(hls)) = (client_res, hls_list) {
        let init_bytes = hls
            .init_segment
            .as_deref()
            .and_then(|u| fetch_bytes_retry(&client, u, source.referer.as_deref()).ok());

        // Split into Chunk 1 (first ~90s for instant first subtitles!) + Chunk 2 (rest of episode)
        let total_dur: f64 = hls.segments.iter().map(|s| s.duration).sum();
        let split_idx = if !silent && total_dur > 160.0 && hls.segments.len() > 16 {
            let mut acc = 0.0;
            let mut idx = 0;
            for (i, seg) in hls.segments.iter().enumerate() {
                acc += seg.duration;
                idx = i + 1;
                if acc >= 90.0 {
                    break;
                }
            }
            if idx < hls.segments.len() - 4 {
                Some(idx)
            } else {
                None
            }
        } else {
            None
        };

        let (chunk1_segs, chunk2_segs): (Vec<HlsSegment>, Vec<HlsSegment>) =
            if let Some(si) = split_idx {
                (hls.segments[..si].to_vec(), hls.segments[si..].to_vec())
            } else {
                (hls.segments, Vec::new())
            };

        // Download & decode Chunk 1 immediately (~0.5s for 90s audio-only!)
        let pcm1_path = scratch.join(format!("aniplayer_asr_{pid}_{job_id}_c1.pcm"));
        let pcm1_len = match download_and_decode_chunk(
            &client,
            init_bytes.as_deref(),
            &chunk1_segs,
            source.referer.as_deref(),
            &scratch,
            &format!("{pid}_{job_id}_c1"),
            &pcm1_path,
            &cancel_flag,
        ) {
            Ok(len) => len,
            Err(e) => {
                let _ = warm_handle.join();
                if e != "cancelled" {
                    send_ui(AsrEvent::Error {
                        job_id,
                        message: format!("Ошибка загрузки аудио: {e}"),
                    });
                }
                return;
            }
        };

        // Start downloading & decoding Chunk 2 IN PARALLEL while GPU transcribes Chunk 1!
        let pcm2_path = scratch.join(format!("aniplayer_asr_{pid}_{job_id}_c2.pcm"));
        let chunk2_handle = if !chunk2_segs.is_empty() {
            let c2_cancel = Arc::clone(&cancel_flag);
            let c2_ref = source.referer.clone();
            let c2_init = init_bytes.clone();
            let c2_pcm = pcm2_path.clone();
            let c2_scratch = scratch.clone();
            let c2_tag = format!("{pid}_{job_id}_c2");
            Some(thread::spawn(move || -> Result<u64, String> {
                let c2_client = asr_http_client()?;
                let len = download_and_decode_chunk(
                    &c2_client,
                    c2_init.as_deref(),
                    &chunk2_segs,
                    c2_ref.as_deref(),
                    &c2_scratch,
                    &c2_tag,
                    &c2_pcm,
                    &c2_cancel,
                )?;
                if c2_cancel.load(Ordering::Relaxed) {
                    let _ = fs::remove_file(&c2_pcm);
                    return Err("cancelled".to_string());
                }
                Ok(len)
            }))
        } else {
            None
        };

        // Ensure model warmup finished before transcribing Chunk 1
        let _ = warm_handle.join();

        let pct1_end = if chunk2_handle.is_some() { 22.0 } else { 99.0 };
        let res1 = run_daemon_chunk(
            &slot,
            job_id,
            model,
            &pcm1_path,
            &lang,
            0.0,
            &source.skip_ranges,
            8.0,
            pct1_end,
            silent,
            &cancel_flag,
            |ev| send_ui(ev),
        );
        let _ = fs::remove_file(&pcm1_path);

        match res1 {
            Ok((cues1, dev)) => {
                all_cues.extend(cues1);
                used_device = dev;
            }
            Err(e) => {
                let _ = fs::remove_file(&pcm2_path);
                if e != "cancelled" {
                    send_ui(AsrEvent::Error {
                        job_id,
                        message: e,
                    });
                }
                return;
            }
        }

        // Now transcribe Chunk 2 (usually already downloaded & decoded in /dev/shm!)
        if let Some(h2) = chunk2_handle {
            match h2.join() {
                Ok(Ok(_pcm2_len)) => {
                    // Sample-exact offset from decoded PCM1 bytes (16000 Hz * 2 bytes/sample)
                    let offset_sec = (pcm1_len as f64) / 32000.0;
                    let res2 = run_daemon_chunk(
                        &slot,
                        job_id,
                        model,
                        &pcm2_path,
                        &lang,
                        offset_sec,
                        &source.skip_ranges,
                        23.0,
                        99.0,
                        silent,
                        &cancel_flag,
                        |ev| send_ui(ev),
                    );
                    let _ = fs::remove_file(&pcm2_path);
                    match res2 {
                        Ok((cues2, dev)) => {
                            all_cues.extend(cues2);
                            used_device = dev;
                        }
                        Err(e) => {
                            if e != "cancelled" {
                                send_ui(AsrEvent::Error {
                                    job_id,
                                    message: e,
                                });
                            }
                            return;
                        }
                    }
                }
                Ok(Err(e)) => {
                    let _ = fs::remove_file(&pcm2_path);
                    if e != "cancelled" {
                        send_ui(AsrEvent::Error {
                            job_id,
                            message: format!("Ошибка загрузки 2-й части аудио: {e}"),
                        });
                    }
                    return;
                }
                Err(_) => {
                    let _ = fs::remove_file(&pcm2_path);
                    return;
                }
            }
        }
    } else {
        // Fallback path (local offline file or non-standard HLS — still uses resolved audio-only URL!)
        let pcm_path = scratch.join(format!("aniplayer_asr_{pid}_{job_id}.pcm"));
        if let Err(e) =
            extract_via_ffmpeg_fallback(&source, resolved_url.as_deref(), &pcm_path, &cancel_flag)
        {
            let _ = warm_handle.join();
            if e != "cancelled" {
                send_ui(AsrEvent::Error {
                    job_id,
                    message: e,
                });
            }
            return;
        }
        let _ = warm_handle.join();
        let res = run_daemon_chunk(
            &slot,
            job_id,
            model,
            &pcm_path,
            &lang,
            0.0,
            &source.skip_ranges,
            10.0,
            99.0,
            silent,
            &cancel_flag,
            |ev| send_ui(ev),
        );
        let _ = fs::remove_file(&pcm_path);
        match res {
            Ok((cues, dev)) => {
                all_cues = cues;
                used_device = dev;
            }
            Err(e) => {
                if e != "cancelled" {
                    send_ui(AsrEvent::Error {
                        job_id,
                        message: e,
                    });
                }
                return;
            }
        }
    }

    if cancel_flag.load(Ordering::Relaxed) {
        return;
    }

    all_cues.sort_by_key(|c| c.start_ms);
    if !all_cues.is_empty() {
        let _ = write_srt_atomic(&cache_srt, &all_cues);
    }
    if !silent {
        send_ui(AsrEvent::Done {
            job_id,
            count: all_cues.len(),
            device: used_device,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_worker_ndjson_lines() {
        let cue_line = r#"{"type":"cue","start_ms":1250,"end_ms":4100,"text":"Hello world"}"#;
        match parse_worker_line(7, cue_line) {
            Some(AsrEvent::Cue { job_id, cue }) => {
                assert_eq!(job_id, 7);
                assert_eq!(cue.start_ms, 1250);
                assert_eq!(cue.end_ms, 4100);
                assert_eq!(cue.text, "Hello world");
            }
            other => panic!("unexpected event: {other:?}"),
        }

        let prog = parse_worker_line(7, r#"{"type":"progress","pct":42.5}"#);
        assert!(matches!(prog, Some(AsrEvent::Status { job_id: 7, pct, .. }) if (pct - 42.5).abs() < 0.01));

        let done = parse_worker_line(7, r#"{"type":"done","count":88,"device":"cuda"}"#);
        assert!(matches!(done, Some(AsrEvent::Done { job_id: 7, count: 88, ref device }) if device == "cuda"));

        assert!(parse_worker_line(7, r#"{"type":"cue","start_ms":500,"end_ms":500,"text":"x"}"#).is_none());
    }

    #[test]
    fn picks_audio_only_uri_and_lowest_bandwidth_variant() {
        let master = "\
#EXTM3U
#EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID=\"a\",NAME=\"Japanese\",DEFAULT=YES,LANGUAGE=\"ja\",URI=\"audio/0_ja/playlist.m3u8\"
#EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID=\"a\",NAME=\"English\",DEFAULT=NO,LANGUAGE=\"en\",URI=\"audio/1_en/playlist.m3u8\"
#EXT-X-STREAM-INF:BANDWIDTH=3476000,RESOLUTION=1920x1080,AUDIO=\"a\"
video/1080/playlist.m3u8
#EXT-X-STREAM-INF:BANDWIDTH=946000,RESOLUTION=640x360,AUDIO=\"a\"
video/360/playlist.m3u8
";
        assert_eq!(
            pick_audio_only_uri(master, Some(1)).as_deref(),
            Some("audio/1_en/playlist.m3u8")
        );
        assert_eq!(
            pick_audio_only_uri(master, None).as_deref(),
            Some("audio/0_ja/playlist.m3u8")
        );
        assert_eq!(
            pick_lowest_bandwidth_uri(master).as_deref(),
            Some("video/360/playlist.m3u8")
        );
    }

    #[test]
    fn formats_srt_timestamps_accurately() {
        assert_eq!(format_srt_ts(0), "00:00:00,000");
        assert_eq!(format_srt_ts(3_723_456), "01:02:03,456");
    }

    #[test]
    fn parses_aes128_rotating_keys_and_builds_local_playlist() {
        let playlist = "\
#EXTM3U
#EXT-X-VERSION:3
#EXT-X-TARGETDURATION:6
#EXT-X-MEDIA-SEQUENCE:0
#EXT-X-KEY:METHOD=AES-128,URI=\"../../keys/kA.key\",IV=0x1111
#EXTINF:6.0,
00000.ts
#EXT-X-KEY:METHOD=AES-128,URI=\"../../keys/kB.key\",IV=0x2222
#EXTINF:5.5,
00001.ts
";
        let list = parse_media_playlist("https://cdn.test/ep/audio/1_en/playlist.m3u8", playlist)
            .expect("ok")
            .expect("some");
        assert_eq!(list.segments.len(), 2);
        assert_eq!(
            list.segments[0].key.as_ref().unwrap().uri,
            "https://cdn.test/ep/keys/kA.key"
        );
        assert_eq!(
            list.segments[1].key.as_ref().unwrap().uri,
            "https://cdn.test/ep/keys/kB.key"
        );
        let mut kmap = std::collections::HashMap::new();
        kmap.insert("https://cdn.test/ep/keys/kA.key".to_string(), 0);
        kmap.insert("https://cdn.test/ep/keys/kB.key".to_string(), 1);
        let local = build_local_aes_playlist(&list.segments, &kmap, false);
        assert!(local.contains("#EXT-X-KEY:METHOD=AES-128,URI=\"k0.key\",IV=0x1111"));
        assert!(local.contains("#EXT-X-KEY:METHOD=AES-128,URI=\"k1.key\",IV=0x2222"));
        assert!(local.contains("s00000.ts"));
        assert!(local.contains("s00001.ts"));
    }
}
