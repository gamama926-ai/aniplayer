#[cfg(unix)]
use serde_json::json;
#[cfg(unix)]
use std::io::{Read, Write};
#[cfg(unix)]
use std::os::unix::net::UnixStream;
#[cfg(unix)]
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
#[cfg(unix)]
use std::thread;
#[cfg(unix)]
use std::time::{Duration, Instant};

const DEFAULT_CLIENT_ID: &str = "1318236186818347049";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscordPresence {
    pub details: String,
    pub state: String,
    pub start_epoch: Option<u64>,
    pub end_epoch: Option<u64>,
}

struct SharedState {
    enabled: bool,
    client_id: String,
    presence: Option<DiscordPresence>,
    dirty: bool,
    status: String,
}

#[derive(Clone)]
pub struct DiscordClient {
    shared: Arc<Mutex<SharedState>>,
}

pub fn encode_frame(opcode: u32, payload: &str) -> Vec<u8> {
    let bytes = payload.as_bytes();
    let mut out = Vec::with_capacity(8 + bytes.len());
    out.extend_from_slice(&opcode.to_le_bytes());
    out.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
    out.extend_from_slice(bytes);
    out
}

#[cfg(unix)]
fn candidate_sockets() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Ok(xdg) = std::env::var("XDG_RUNTIME_DIR") {
        roots.push(PathBuf::from(&xdg));
        roots.push(PathBuf::from(&xdg).join("app/com.discordapp.Discord"));
        roots.push(PathBuf::from(&xdg).join("snap.discord"));
    }
    roots.push(PathBuf::from("/tmp"));
    let mut out = Vec::new();
    for root in roots {
        for i in 0..10 {
            out.push(root.join(format!("discord-ipc-{i}")));
        }
    }
    out
}

#[cfg(unix)]
fn try_connect(client_id: &str) -> Result<UnixStream, String> {
    let mut last_err = "Discord IPC сокет не найден".to_string();
    for path in candidate_sockets() {
        if !path.exists() {
            continue;
        }
        match UnixStream::connect(&path) {
            Ok(mut stream) => {
                let _ = stream.set_read_timeout(Some(Duration::from_millis(800)));
                let _ = stream.set_write_timeout(Some(Duration::from_millis(800)));
                let hs = json!({ "v": 1, "client_id": client_id }).to_string();
                if stream.write_all(&encode_frame(0, &hs)).is_err() {
                    last_err = "Ошибка handshake".to_string();
                    continue;
                }
                let mut hdr = [0u8; 8];
                if stream.read_exact(&mut hdr).is_err() {
                    last_err = "Нет ответа Discord".to_string();
                    continue;
                }
                let len = u32::from_le_bytes([hdr[4], hdr[5], hdr[6], hdr[7]]) as usize;
                if len > 0 && len < 65536 {
                    let mut body = vec![0u8; len];
                    let _ = stream.read_exact(&mut body);
                }
                return Ok(stream);
            }
            Err(e) => {
                last_err = e.to_string();
            }
        }
    }
    Err(last_err)
}

#[cfg(unix)]
fn send_activity(stream: &mut UnixStream, presence: Option<&DiscordPresence>) -> Result<(), ()> {
    let pid = std::process::id();
    let nonce = format!("aniplayer-{pid}-{}", std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0));

    let activity = if let Some(p) = presence {
        let mut act = json!({
            "details": p.details,
            "state": p.state,
            "type": 3
        });
        if p.start_epoch.is_some() || p.end_epoch.is_some() {
            let mut ts = serde_json::Map::new();
            if let Some(s) = p.start_epoch {
                ts.insert("start".to_string(), json!(s));
            }
            if let Some(e) = p.end_epoch {
                ts.insert("end".to_string(), json!(e));
            }
            act["timestamps"] = serde_json::Value::Object(ts);
        }
        act
    } else {
        serde_json::Value::Null
    };

    let payload = json!({
        "cmd": "SET_ACTIVITY",
        "args": {
            "pid": pid,
            "activity": activity
        },
        "nonce": nonce
    })
    .to_string();

    stream.write_all(&encode_frame(1, &payload)).map_err(|_| ())?;
    let mut hdr = [0u8; 8];
    if stream.read_exact(&mut hdr).is_ok() {
        let len = u32::from_le_bytes([hdr[4], hdr[5], hdr[6], hdr[7]]) as usize;
        if len > 0 && len < 65536 {
            let mut body = vec![0u8; len];
            let _ = stream.read_exact(&mut body);
        }
    }
    Ok(())
}

impl DiscordClient {
    pub fn start(enabled: bool, client_id: String) -> Self {
        let effective_id = if client_id.trim().is_empty() {
            DEFAULT_CLIENT_ID.to_string()
        } else {
            client_id.trim().to_string()
        };
        let shared = Arc::new(Mutex::new(SharedState {
            enabled,
            client_id: effective_id,
            presence: None,
            dirty: false,
            status: if enabled {
                "Подключение...".to_string()
            } else {
                "Выключено".to_string()
            },
        }));
        #[cfg(unix)]
        {
            let sc = Arc::clone(&shared);
            thread::spawn(move || {
            let mut stream: Option<UnixStream> = None;
            let mut connected_id = String::new();
            let mut last_attempt = Instant::now() - Duration::from_secs(60);

            loop {
                thread::sleep(Duration::from_millis(500));
                let (enabled, cid, presence, dirty) = match sc.lock() {
                    Ok(s) => (s.enabled, s.client_id.clone(), s.presence.clone(), s.dirty),
                    Err(_) => return,
                };

                if !enabled {
                    if stream.is_some() {
                        stream = None;
                        if let Ok(mut s) = sc.lock() {
                            s.status = "Выключено".to_string();
                        }
                    }
                    continue;
                }

                if stream.is_some() && connected_id != cid {
                    stream = None;
                }

                if stream.is_none() && last_attempt.elapsed() >= Duration::from_secs(15) {
                    last_attempt = Instant::now();
                    match try_connect(&cid) {
                        Ok(st) => {
                            stream = Some(st);
                            connected_id = cid.clone();
                            if let Ok(mut s) = sc.lock() {
                                s.status = "Подключено к Discord".to_string();
                                s.dirty = true;
                            }
                        }
                        Err(_) => {
                            if let Ok(mut s) = sc.lock() {
                                s.status = "Discord не запущен".to_string();
                            }
                        }
                    }
                    continue;
                }

                if dirty {
                    if let Some(ref mut st) = stream {
                        if send_activity(st, presence.as_ref()).is_ok() {
                            if let Ok(mut s) = sc.lock() {
                                s.dirty = false;
                            }
                        } else {
                            stream = None;
                            if let Ok(mut s) = sc.lock() {
                                s.status = "Переподключение...".to_string();
                            }
                        }
                    } else if let Ok(mut s) = sc.lock() {
                        s.dirty = false;
                    }
                }
            }
            });
        }

        Self { shared }
    }

    pub fn set_enabled(&self, enabled: bool, client_id: &str) {
        if let Ok(mut s) = self.shared.lock() {
            let eff = if client_id.trim().is_empty() {
                DEFAULT_CLIENT_ID.to_string()
            } else {
                client_id.trim().to_string()
            };
            if s.enabled != enabled || s.client_id != eff {
                s.enabled = enabled;
                s.client_id = eff;
                s.dirty = true;
                s.status = if enabled {
                    "Подключение...".to_string()
                } else {
                    "Выключено".to_string()
                };
            }
        }
    }

    pub fn set_presence(&self, presence: Option<DiscordPresence>) {
        if let Ok(mut s) = self.shared.lock() {
            if s.presence != presence {
                s.presence = presence;
                s.dirty = true;
            }
        }
    }

    pub fn status_text(&self) -> String {
        self.shared
            .lock()
            .map(|s| s.status.clone())
            .unwrap_or_else(|_| "—".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_ipc_frame_little_endian() {
        let payload = r#"{"v":1}"#;
        let frame = encode_frame(0, payload);
        assert_eq!(&frame[0..4], &0u32.to_le_bytes());
        assert_eq!(&frame[4..8], &(payload.len() as u32).to_le_bytes());
        assert_eq!(&frame[8..], payload.as_bytes());
    }
}
