use crate::api::DEFAULT_UA;
use crate::models::{DownloadItem, DownloadStatus};
use std::collections::HashMap;
use std::fs;
use std::io::{BufRead, BufReader, Read};
use std::net::{IpAddr, Ipv4Addr};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::Duration;
use tokio::sync::mpsc;

#[derive(Debug, Clone)]
pub struct DownloadProgress {
    pub id: String,
    pub status: DownloadStatus,
    pub progress_pct: f32,
    pub downloaded_bytes: u64,
    pub error: Option<String>,
    pub subtitle_path: Option<String>,
}

pub fn downloads_dir() -> PathBuf {
    let base = std::env::var_os("XDG_DATA_HOME")
        .or_else(|| std::env::var_os("APPDATA"))
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
        .or_else(|| std::env::var_os("USERPROFILE").map(|h| PathBuf::from(h).join("AppData/Roaming")))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("aniplayer").join("downloads")
}

pub fn sanitize_slug(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for c in name.chars() {
        if c.is_alphanumeric() || c == '-' || c == '_' {
            out.push(c);
        } else if c == ' ' {
            out.push('_');
        }
    }
    let trimmed = out.trim_matches('_');
    if trimmed.is_empty() {
        "episode".to_string()
    } else {
        trimmed.chars().take(48).collect()
    }
}

const MAX_CONCURRENT_DOWNLOADS: usize = 2;

struct SlotGuard {
    sem: Arc<(Mutex<usize>, Condvar)>,
}

impl Drop for SlotGuard {
    fn drop(&mut self) {
        let (lock, cv) = &*self.sem;
        if let Ok(mut active) = lock.lock() {
            *active = active.saturating_sub(1);
            cv.notify_one();
        }
    }
}

pub struct DownloadManager {
    cancels: Arc<Mutex<HashMap<String, Arc<AtomicBool>>>>,
    sem: Arc<(Mutex<usize>, Condvar)>,
    tx: mpsc::UnboundedSender<DownloadProgress>,
    pub rx: mpsc::UnboundedReceiver<DownloadProgress>,
}

impl DownloadManager {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::unbounded_channel();
        Self {
            cancels: Arc::new(Mutex::new(HashMap::new())),
            sem: Arc::new((Mutex::new(0), Condvar::new())),
            tx,
            rx,
        }
    }

    pub fn start_download(
        &self,
        item: DownloadItem,
        hls_url: String,
        subtitle_url: Option<String>,
        subtitle_referer: Option<String>,
        ctx: egui::Context,
    ) {
        let cancel_flag = Arc::new(AtomicBool::new(false));
        if let Ok(mut map) = self.cancels.lock() {
            map.insert(item.id.clone(), Arc::clone(&cancel_flag));
        }

        let tx = self.tx.clone();
        let cancels = Arc::clone(&self.cancels);
        let sem = Arc::clone(&self.sem);

        thread::spawn(move || {
            // Wait for one of the 2 concurrent download slots (respecting cancel while queued)
            let _slot = {
                let (lock, cv) = &*sem;
                let Ok(mut active) = lock.lock() else {
                    return;
                };
                while *active >= MAX_CONCURRENT_DOWNLOADS {
                    if cancel_flag.load(Ordering::Relaxed) {
                        let _ = tx.send(DownloadProgress {
                            id: item.id.clone(),
                            status: DownloadStatus::Failed,
                            progress_pct: 0.0,
                            downloaded_bytes: 0,
                            error: Some("Отменено".to_string()),
                            subtitle_path: None,
                        });
                        ctx.request_repaint();
                        return;
                    }
                    let (g, _) = cv.wait_timeout(active, Duration::from_millis(250)).unwrap_or_else(|e| e.into_inner());
                    active = g;
                }
                if cancel_flag.load(Ordering::Relaxed) {
                    let _ = tx.send(DownloadProgress {
                        id: item.id.clone(),
                        status: DownloadStatus::Failed,
                        progress_pct: 0.0,
                        downloaded_bytes: 0,
                        error: Some("Отменено".to_string()),
                        subtitle_path: None,
                    });
                    ctx.request_repaint();
                    return;
                }
                *active += 1;
                SlotGuard { sem: Arc::clone(&sem) }
            };
            let dir = downloads_dir();
            if let Err(e) = fs::create_dir_all(&dir) {
                let _ = tx.send(DownloadProgress {
                    id: item.id.clone(),
                    status: DownloadStatus::Failed,
                    progress_pct: 0.0,
                    downloaded_bytes: 0,
                    error: Some(format!("Ошибка папки загрузок: {e}")),
                    subtitle_path: None,
                });
                ctx.request_repaint();
                return;
            }

            let out_path = PathBuf::from(&item.file_path);
            let mut saved_sub_path: Option<String> = None;

            if let Some(sub_url) = subtitle_url {
                let sub_path = out_path.with_extension("srt");
                if let Ok(client) = reqwest::blocking::Client::builder()
                    .local_address(IpAddr::V4(Ipv4Addr::UNSPECIFIED))
                    .user_agent(DEFAULT_UA)
                    .timeout(Duration::from_secs(15))
                    .build()
                {
                    let mut req = client.get(&sub_url);
                    if let Some(ref r) = subtitle_referer {
                        if !r.is_empty() {
                            req = req.header("Referer", r);
                        }
                    }
                    if let Ok(resp) = req.send() {
                        if resp.status().is_success() {
                            if let Ok(text) = resp.text() {
                                if fs::write(&sub_path, text).is_ok() {
                                    saved_sub_path = Some(sub_path.to_string_lossy().into_owned());
                                }
                            }
                        }
                    }
                }
            }

            let _ = tx.send(DownloadProgress {
                id: item.id.clone(),
                status: DownloadStatus::Downloading,
                progress_pct: 0.5,
                downloaded_bytes: 0,
                error: None,
                subtitle_path: saved_sub_path.clone(),
            });
            ctx.request_repaint();

            let ffmpeg_bin = if std::path::Path::new("/usr/bin/ffmpeg").exists() {
                "/usr/bin/ffmpeg"
            } else {
                "ffmpeg"
            };
            let mut cmd = Command::new(ffmpeg_bin);
            cmd.args([
                "-y",
                "-allowed_extensions",
                "ALL",
                "-extension_picky",
                "0",
                "-i",
                &hls_url,
                "-c",
                "copy",
                "-progress",
                "pipe:1",
                "-nostats",
                "-loglevel",
                "error",
            ])
            .arg(&out_path)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

            let mut child = match cmd.spawn() {
                Ok(c) => c,
                Err(e) => {
                    let _ = tx.send(DownloadProgress {
                        id: item.id.clone(),
                        status: DownloadStatus::Failed,
                        progress_pct: 0.0,
                        downloaded_bytes: 0,
                        error: Some(format!("Не удалось запустить ffmpeg: {e}")),
                        subtitle_path: saved_sub_path,
                    });
                    if let Ok(mut map) = cancels.lock() {
                        map.remove(&item.id);
                    }
                    ctx.request_repaint();
                    return;
                }
            };

            let stdout = child.stdout.take();
            let mut stderr = child.stderr.take();
            let total_dur = if item.duration_sec > 30.0 {
                item.duration_sec
            } else {
                1440.0
            };

            let mut last_bytes = 0u64;
            let mut last_pct = 0.5_f32;
            let mut cancelled = false;

            if let Some(out) = stdout {
                let reader = BufReader::new(out);
                for line in reader.lines().map_while(Result::ok) {
                    if cancel_flag.load(Ordering::Relaxed) {
                        cancelled = true;
                        let _ = child.kill();
                        break;
                    }
                    if let Some(v) = line.strip_prefix("out_time_us=") {
                        if let Ok(us) = v.trim().parse::<i64>() {
                            if us > 0 {
                                let sec = us as f64 / 1_000_000.0;
                                last_pct = ((sec / total_dur) * 100.0).clamp(0.5, 99.0) as f32;
                                let _ = tx.send(DownloadProgress {
                                    id: item.id.clone(),
                                    status: DownloadStatus::Downloading,
                                    progress_pct: last_pct,
                                    downloaded_bytes: last_bytes,
                                    error: None,
                                    subtitle_path: saved_sub_path.clone(),
                                });
                                ctx.request_repaint();
                            }
                        }
                    } else if let Some(v) = line.strip_prefix("total_size=") {
                        if let Ok(b) = v.trim().parse::<u64>() {
                            last_bytes = b;
                        }
                    }
                }
            }

            let status = child.wait();
            if let Ok(mut map) = cancels.lock() {
                map.remove(&item.id);
            }

            if cancelled {
                let _ = fs::remove_file(&out_path);
                if let Some(ref sp) = saved_sub_path {
                    let _ = fs::remove_file(sp);
                }
                let _ = tx.send(DownloadProgress {
                    id: item.id,
                    status: DownloadStatus::Failed,
                    progress_pct: 0.0,
                    downloaded_bytes: 0,
                    error: Some("Отменено".to_string()),
                    subtitle_path: None,
                });
                ctx.request_repaint();
                return;
            }

            match status {
                Ok(exit) if exit.success() && out_path.exists() => {
                    let fsize = fs::metadata(&out_path).map(|m| m.len()).unwrap_or(last_bytes);
                    let _ = tx.send(DownloadProgress {
                        id: item.id,
                        status: DownloadStatus::Completed,
                        progress_pct: 100.0,
                        downloaded_bytes: fsize,
                        error: None,
                        subtitle_path: saved_sub_path,
                    });
                }
                _ => {
                    let mut err_txt = String::new();
                    if let Some(ref mut se) = stderr {
                        let _ = se.read_to_string(&mut err_txt);
                    }
                    let msg = err_txt.trim();
                    let final_err = if msg.is_empty() {
                        "ffmpeg завершился с ошибкой".to_string()
                    } else {
                        msg.chars().take(180).collect()
                    };
                    let _ = fs::remove_file(&out_path);
                    let _ = tx.send(DownloadProgress {
                        id: item.id,
                        status: DownloadStatus::Failed,
                        progress_pct: last_pct,
                        downloaded_bytes: last_bytes,
                        error: Some(final_err),
                        subtitle_path: saved_sub_path,
                    });
                }
            }
            ctx.request_repaint();
        });
    }

    pub fn cancel(&self, id: &str) {
        if let Ok(map) = self.cancels.lock() {
            if let Some(flag) = map.get(id) {
                flag.store(true, Ordering::Relaxed);
            }
        }
    }

    pub fn cancel_all(&self) {
        if let Ok(map) = self.cancels.lock() {
            for flag in map.values() {
                flag.store(true, Ordering::Relaxed);
            }
        }
    }
}

pub fn delete_download_files(item: &DownloadItem) {
    if !item.file_path.is_empty() {
        let _ = fs::remove_file(&item.file_path);
    }
    if let Some(ref sp) = item.subtitle_path {
        let _ = fs::remove_file(sp);
    }
}
