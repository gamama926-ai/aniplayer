use crate::models::{AppState, BookmarkItem, HistoryItem, VocabWord};
use crate::vocab;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;
use tokio::sync::mpsc;

pub const DISCOVERY_PORT: u16 = 47777;
pub const SYNC_PORT_START: u16 = 47778;
pub const SYNC_PORT_END: u16 = 47788;
const DISCOVER_MAGIC: &[u8] = b"ANIPLAYER_DISCOVER_V1";

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct SyncPayload {
    #[serde(default)]
    pub vocab: Vec<VocabWord>,
    #[serde(default)]
    pub history: Vec<HistoryItem>,
    #[serde(default)]
    pub bookmarks: Vec<BookmarkItem>,
    #[serde(default)]
    pub vocab_activity: HashMap<String, u32>,
}

impl SyncPayload {
    pub fn from_state(state: &AppState) -> Self {
        Self {
            vocab: state.vocab.clone(),
            history: state.history.clone(),
            bookmarks: state.bookmarks.clone(),
            vocab_activity: state.vocab_activity.clone(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PeerInfo {
    pub device_id: String,
    pub device_name: String,
    pub ip: String,
    pub port: u16,
    pub platform: String,
    pub vocab_count: usize,
    pub history_count: usize,
    pub bookmarks_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DiscoveryReply {
    device_id: String,
    device_name: String,
    port: u16,
    platform: String,
    vocab_count: usize,
    history_count: usize,
    bookmarks_count: usize,
}

/// CRDT-style timestamp & progress merge so syncing PC <-> Android never loses newer data.
pub fn merge_payload(local: &mut SyncPayload, remote: SyncPayload) -> (usize, usize, usize) {
    let mut vocab_added = 0usize;
    let mut history_updated = 0usize;
    let mut bookmarks_updated = 0usize;

    // 1. Merge vocab by canonical vocab_key
    for rw in remote.vocab {
        let rkey = if rw.key.is_empty() {
            vocab::vocab_key(&rw.word)
        } else {
            rw.key.clone()
        };
        if rkey.is_empty() {
            continue;
        }
        if let Some(lw) = local.vocab.iter_mut().find(|w| {
            let lk = if w.key.is_empty() {
                vocab::vocab_key(&w.word)
            } else {
                w.key.clone()
            };
            lk == rkey
        }) {
            let l_reviews = lw.correct + lw.wrong;
            let r_reviews = rw.correct + rw.wrong;
            let take_remote_srs = (r_reviews > l_reviews)
                || (r_reviews == l_reviews && rw.last_seen_at > lw.last_seen_at);
            if take_remote_srs {
                lw.correct = rw.correct;
                lw.wrong = rw.wrong;
                lw.level = rw.level;
                lw.due_at = rw.due_at;
                lw.ease = rw.ease;
                lw.last_seen_at = rw.last_seen_at;
                lw.streak = rw.streak;
                lw.interval_ms = rw.interval_ms;
                lw.stability = rw.stability;
                lw.difficulty = rw.difficulty;
                lw.lapses = rw.lapses;
            }
            if lw.translation.trim().is_empty() && !rw.translation.trim().is_empty() {
                lw.translation = rw.translation;
            }
            if lw.note.trim().is_empty() && !rw.note.trim().is_empty() {
                lw.note = rw.note;
            }
            if lw.context.trim().is_empty() && !rw.context.trim().is_empty() {
                lw.context = rw.context;
            }
            if lw.context_translation.trim().is_empty() && !rw.context_translation.trim().is_empty() {
                lw.context_translation = rw.context_translation;
            }
            if lw.anime_key.is_empty() && !rw.anime_key.is_empty() {
                lw.anime_key = rw.anime_key;
                lw.timestamp_ms = rw.timestamp_ms;
            }
            for f in rw.forms {
                if !lw.forms.iter().any(|x| x.eq_ignore_ascii_case(&f)) {
                    lw.forms.push(f);
                }
            }
            for ex in rw.extra_contexts {
                if !lw.extra_contexts.iter().any(|x| x.eq_ignore_ascii_case(&ex))
                    && lw.extra_contexts.len() < 4
                {
                    lw.extra_contexts.push(ex);
                }
            }
            for alt in rw.alt_translations {
                if !lw.alt_translations.iter().any(|x| x.eq_ignore_ascii_case(&alt)) {
                    lw.alt_translations.push(alt);
                }
            }
        } else {
            let mut nw = rw;
            nw.key = rkey;
            local.vocab.push(nw);
            vocab_added += 1;
        }
    }

    // 2. Merge watch history by key (keep newest updated_at)
    for rh in remote.history {
        if let Some(lh) = local.history.iter_mut().find(|h| h.key == rh.key) {
            if rh.updated_at > lh.updated_at {
                *lh = rh;
                history_updated += 1;
            }
        } else {
            local.history.push(rh);
            history_updated += 1;
        }
    }
    local.history.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
    local.history.truncate(200);

    // 3. Merge bookmarks by key (keep newest updated_at)
    for rb in remote.bookmarks {
        if let Some(lb) = local.bookmarks.iter_mut().find(|b| b.key == rb.key) {
            if rb.updated_at > lb.updated_at {
                *lb = rb;
                bookmarks_updated += 1;
            }
        } else {
            local.bookmarks.push(rb);
            bookmarks_updated += 1;
        }
    }
    local.bookmarks.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));

    // 4. Merge daily vocab activity (keep max per day)
    for (day, cnt) in remote.vocab_activity {
        let e = local.vocab_activity.entry(day).or_insert(0);
        if cnt > *e {
            *e = cnt;
        }
    }

    (vocab_added, history_updated, bookmarks_updated)
}

pub fn apply_payload_to_state(state: &mut AppState, merged: SyncPayload) {
    state.vocab = merged.vocab;
    state.history = merged.history;
    state.bookmarks = merged.bookmarks;
    state.vocab_activity = merged.vocab_activity;
}

pub fn local_lan_ip() -> String {
    if let Ok(sock) = UdpSocket::bind("0.0.0.0:0") {
        if sock.connect("8.8.8.8:80").is_ok() {
            if let Ok(SocketAddr::V4(addr)) = sock.local_addr() {
                return addr.ip().to_string();
            }
        }
    }
    "127.0.0.1".to_string()
}

fn hostname_label() -> String {
    std::env::var("HOSTNAME")
        .or_else(|_| std::fs::read_to_string("/etc/hostname").map(|s| s.trim().to_string()))
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "AniPlayer PC".to_string())
}

pub struct LanSyncServer {
    pub device_id: String,
    pub device_name: String,
    pub local_ip: String,
    pub port: u16,
    shared_payload: Arc<Mutex<SyncPayload>>,
    pub incoming_rx: mpsc::UnboundedReceiver<SyncPayload>,
}

impl LanSyncServer {
    pub fn start(initial: SyncPayload, ctx: egui::Context) -> Option<Self> {
        let mut bound_server = None;
        let mut bound_port = 0u16;
        for p in SYNC_PORT_START..=SYNC_PORT_END {
            if let Ok(srv) = tiny_http::Server::http(("0.0.0.0", p)) {
                bound_server = Some(srv);
                bound_port = p;
                break;
            }
        }
        let server = bound_server?;
        let local_ip = local_lan_ip();
        let device_name = hostname_label();
        let device_id = format!("pc-{}-{bound_port}", device_name.to_lowercase());
        let shared_payload = Arc::new(Mutex::new(initial));
        let (tx, rx) = mpsc::unbounded_channel();

        // Spawn UDP discovery responder on DISCOVERY_PORT (47777)
        {
            let sp = Arc::clone(&shared_payload);
            let did = device_id.clone();
            let dname = device_name.clone();
            thread::spawn(move || {
                let Ok(sock) = UdpSocket::bind(("0.0.0.0", DISCOVERY_PORT)) else {
                    return;
                };
                let _ = sock.set_broadcast(true);
                let mut buf = [0u8; 512];
                loop {
                    if let Ok((n, src)) = sock.recv_from(&mut buf) {
                        if &buf[..n] == DISCOVER_MAGIC {
                            let (vc, hc, bc) = sp
                                .lock()
                                .map(|p| (p.vocab.len(), p.history.len(), p.bookmarks.len()))
                                .unwrap_or((0, 0, 0));
                            let reply = DiscoveryReply {
                                device_id: did.clone(),
                                device_name: dname.clone(),
                                port: bound_port,
                                platform: "pc".to_string(),
                                vocab_count: vc,
                                history_count: hc,
                                bookmarks_count: bc,
                            };
                            if let Ok(bytes) = serde_json::to_vec(&reply) {
                                let _ = sock.send_to(&bytes, src);
                            }
                        }
                    }
                }
            });
        }

        // Spawn HTTP sync + mobile web companion server
        {
            let sp = Arc::clone(&shared_payload);
            let did = device_id.clone();
            let dname = device_name.clone();
            let lip = local_ip.clone();
            thread::spawn(move || {
                for mut req in server.incoming_requests() {
                    let url = req.url().to_string();
                    let method = req.method().as_str().to_string();
                    let cors = tiny_http::Header::from_bytes(
                        &b"Access-Control-Allow-Origin"[..],
                        &b"*"[..],
                    )
                    .unwrap();

                    if method == "OPTIONS" {
                        let resp = tiny_http::Response::empty(204)
                            .with_header(cors)
                            .with_header(
                                tiny_http::Header::from_bytes(
                                    &b"Access-Control-Allow-Methods"[..],
                                    &b"GET, POST, OPTIONS"[..],
                                )
                                .unwrap(),
                            )
                            .with_header(
                                tiny_http::Header::from_bytes(
                                    &b"Access-Control-Allow-Headers"[..],
                                    &b"Content-Type"[..],
                                )
                                .unwrap(),
                            );
                        let _ = req.respond(resp);
                        continue;
                    }

                    if method == "GET" && url == "/api/ping" {
                        let (vc, hc, bc) = sp
                            .lock()
                            .map(|p| (p.vocab.len(), p.history.len(), p.bookmarks.len()))
                            .unwrap_or((0, 0, 0));
                        let info = PeerInfo {
                            device_id: did.clone(),
                            device_name: dname.clone(),
                            ip: lip.clone(),
                            port: bound_port,
                            platform: "pc".to_string(),
                            vocab_count: vc,
                            history_count: hc,
                            bookmarks_count: bc,
                        };
                        let body = serde_json::to_string(&info).unwrap_or_default();
                        let resp = tiny_http::Response::from_string(body)
                            .with_header(cors)
                            .with_header(
                                tiny_http::Header::from_bytes(
                                    &b"Content-Type"[..],
                                    &b"application/json; charset=utf-8"[..],
                                )
                                .unwrap(),
                            );
                        let _ = req.respond(resp);
                    } else if method == "GET" && url == "/api/state" {
                        let body = sp
                            .lock()
                            .ok()
                            .and_then(|p| serde_json::to_string(&*p).ok())
                            .unwrap_or_else(|| "{}".to_string());
                        let resp = tiny_http::Response::from_string(body)
                            .with_header(cors)
                            .with_header(
                                tiny_http::Header::from_bytes(
                                    &b"Content-Type"[..],
                                    &b"application/json; charset=utf-8"[..],
                                )
                                .unwrap(),
                            );
                        let _ = req.respond(resp);
                    } else if method == "POST" && url == "/api/sync" {
                        let mut body = String::new();
                        let _ = req.as_reader().read_to_string(&mut body);
                        match serde_json::from_str::<SyncPayload>(&body) {
                            Ok(remote) => {
                                let merged = {
                                    let mut guard = sp.lock().unwrap();
                                    merge_payload(&mut guard, remote);
                                    guard.clone()
                                };
                                let _ = tx.send(merged.clone());
                                ctx.request_repaint();
                                let out = serde_json::to_string(&merged).unwrap_or_default();
                                let resp = tiny_http::Response::from_string(out)
                                    .with_header(cors)
                                    .with_header(
                                        tiny_http::Header::from_bytes(
                                            &b"Content-Type"[..],
                                            &b"application/json; charset=utf-8"[..],
                                        )
                                        .unwrap(),
                                    );
                                let _ = req.respond(resp);
                            }
                            Err(e) => {
                                let resp = tiny_http::Response::from_string(format!("{{\"error\":\"{e}\"}}"))
                                    .with_status_code(400)
                                    .with_header(cors);
                                let _ = req.respond(resp);
                            }
                        }
                    } else if method == "GET" && (url == "/" || url == "/index.html") {
                        let resp = tiny_http::Response::from_string(MOBILE_COMPANION_HTML)
                            .with_header(cors)
                            .with_header(
                                tiny_http::Header::from_bytes(
                                    &b"Content-Type"[..],
                                    &b"text/html; charset=utf-8"[..],
                                )
                                .unwrap(),
                            );
                        let _ = req.respond(resp);
                    } else {
                        let resp = tiny_http::Response::from_string("Not Found")
                            .with_status_code(404)
                            .with_header(cors);
                        let _ = req.respond(resp);
                    }
                }
            });
        }

        Some(Self {
            device_id,
            device_name,
            local_ip,
            port: bound_port,
            shared_payload,
            incoming_rx: rx,
        })
    }

    pub fn update_snapshot(&self, state: &AppState) {
        if let Ok(mut guard) = self.shared_payload.lock() {
            *guard = SyncPayload::from_state(state);
        }
    }
}

/// Discovers other AniPlayer instances on the same Wi-Fi / LAN router via UDP broadcast.
pub fn discover_peers(own_device_id: &str) -> Vec<PeerInfo> {
    let mut found: Vec<PeerInfo> = Vec::new();
    let Ok(sock) = UdpSocket::bind("0.0.0.0:0") else {
        return found;
    };
    let _ = sock.set_broadcast(true);
    let _ = sock.set_read_timeout(Some(Duration::from_millis(650)));
    let _ = sock.send_to(DISCOVER_MAGIC, (Ipv4Addr::BROADCAST, DISCOVERY_PORT));

    let mut buf = [0u8; 1024];
    while let Ok((n, src)) = sock.recv_from(&mut buf) {
        if let Ok(rep) = serde_json::from_slice::<DiscoveryReply>(&buf[..n]) {
            if rep.device_id == own_device_id {
                continue;
            }
            let ip = match src.ip() {
                IpAddr::V4(v4) => v4.to_string(),
                IpAddr::V6(v6) => v6.to_string(),
            };
            if !found.iter().any(|p| p.device_id == rep.device_id) {
                found.push(PeerInfo {
                    device_id: rep.device_id,
                    device_name: rep.device_name,
                    ip,
                    port: rep.port,
                    platform: rep.platform,
                    vocab_count: rep.vocab_count,
                    history_count: rep.history_count,
                    bookmarks_count: rep.bookmarks_count,
                });
            }
        }
    }
    found
}

/// Syncs with a peer at `http://<ip>:<port>/api/sync` and returns the merged payload.
pub fn sync_with_peer(base_url: &str, local: &SyncPayload) -> Result<SyncPayload, String> {
    let url = format!("{}/api/sync", base_url.trim_end_matches('/'));
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(8))
        .build()
        .map_err(|e| e.to_string())?;
    let resp = client
        .post(&url)
        .json(local)
        .send()
        .map_err(|e| format!("Нет связи с устройством: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Ошибка синхронизации: HTTP {}", resp.status()));
    }
    resp.json::<SyncPayload>().map_err(|e| e.to_string())
}

const MOBILE_COMPANION_HTML: &str = r#"<!doctype html>
<html lang="ru"><head>
<meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1,maximum-scale=1">
<title>AniPlayer Mobile</title>
<style>
:root{--bg:#0f1115;--s:#161920;--s2:#1f242e;--b:#2a303d;--t:#eef1f7;--m:#929bab;--a:#e5484d;--g:#30a46c}
*{box-sizing:border-box;margin:0;padding:0;font-family:-apple-system,BlinkMacSystemFont,Inter,Roboto,sans-serif}
body{background:var(--bg);color:var(--t);padding:16px 16px 76px;max-width:640px;margin:0 auto}
header{display:flex;justify-content:space-between;align-items:center;margin-bottom:16px}
h1{font-size:20px;font-weight:700}.tabs{display:flex;gap:8px;margin-bottom:16px}
button{background:var(--s2);color:var(--t);border:1px solid var(--b);border-radius:4px;padding:10px 14px;font-size:14px;font-weight:500;cursor:pointer}
button.primary{background:var(--a);border-color:var(--a);color:#fff}
button.active{background:var(--a);border-color:var(--a);color:#fff}
.card{background:var(--s);border:1px solid var(--b);border-radius:4px;padding:16px;margin-bottom:12px}
.row{display:flex;justify-content:space-between;align-items:center;gap:12px;padding:10px 0;border-bottom:1px solid var(--b)}
.row:last-child{border-bottom:none}.muted{color:var(--m);font-size:13px}.word{font-size:18px;font-weight:700}
.big{font-size:28px;font-weight:700;margin:12px 0}.grid4{display:grid;grid-template-columns:1fr 1fr;gap:8px;margin-top:16px}
</style></head><body>
<header><h1>AniPlayer</h1><button onclick="load()">Обновить</button></header>
<div class="tabs">
  <button id="t-train" class="active" onclick="tab('train')">Обучение</button>
  <button id="t-dict" onclick="tab('dict')">Словарь</button>
  <button id="t-hist" onclick="tab('hist')">История</button>
</div>
<div id="app"></div>
<script>
let S={vocab:[],history:[],bookmarks:[],vocabActivity:{}},CUR='train',LANG='en',IDX=0,REV=false;
async function load(){const r=await fetch('/api/state');S=await r.json();render();}
async function push(){const r=await fetch('/api/sync',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify(S)});S=await r.json();render();}
function tab(t){CUR=t;['train','dict','hist'].forEach(k=>document.getElementById('t-'+k).className=k===t?'active':'');render();}
function scoped(){return S.vocab.filter(w=>LANG==='ja'?w.lang==='ja':w.lang!=='ja');}
function rate(ok){const list=scoped();const w=list[IDX%list.length];if(!w)return;if(ok){w.correct=(w.correct||0)+1;w.level=Math.min(5,(w.level||0)+1);}else{w.wrong=(w.wrong||0)+1;w.level=Math.max(0,(w.level||0)-1);}w.lastSeenAt=Date.now();IDX++;REV=false;push();}
function render(){
  const el=document.getElementById('app');
  if(CUR==='train'){
    const en=S.vocab.filter(w=>w.lang!=='ja').length, ja=S.vocab.filter(w=>w.lang==='ja').length;
    const list=scoped(); const w=list[IDX%Math.max(1,list.length)];
    let h=`<div class="tabs"><button class="${LANG==='en'?'active':''}" onclick="LANG='en';IDX=0;REV=false;render()">Английский (${en})</button><button class="${LANG==='ja'?'active':''}" onclick="LANG='ja';IDX=0;REV=false;render()">Японский (${ja})</button></div>`;
    if(!w){el.innerHTML=h+'<div class="card muted">Нет слов для этого языка.</div>';return;}
    h+=`<div class="card"><div class="muted">${w.animeTitle||''} ${w.episode?'серия '+w.episode:''}</div><div class="big">${w.word}</div><div class="muted">${w.context||''}</div>`;
    if(!REV){h+=`<div style="margin-top:16px"><button class="primary" style="width:100%" onclick="REV=true;render()">Показать перевод</button></div>`;}
    else{h+=`<hr style="border-color:var(--b);margin:14px 0"><div class="word">${w.translation||'—'}</div><div class="muted" style="margin-top:6px">${w.contextTranslation||''}</div><div class="grid4"><button onclick="rate(false)">Снова</button><button class="primary" onclick="rate(true)">Знаю</button></div>`;}
    el.innerHTML=h+'</div>';
  } else if(CUR==='dict'){
    el.innerHTML='<div class="card">'+(S.vocab.slice(0,100).map(w=>`<div class="row"><div><div class="word">${w.word}</div><div class="muted">${w.translation||''}</div></div><div class="muted">${(w.lang||'en').toUpperCase()}</div></div>`).join('')||'<div class="muted">Пусто</div>')+'</div>';
  } else {
    el.innerHTML='<div class="card">'+(S.history.slice(0,50).map(h=>`<div class="row"><div><div>${h.title}</div><div class="muted">Серия ${h.episode}</div></div></div>`).join('')||'<div class="muted">История пуста</div>')+'</div>';
  }
}
load();
</script></body></html>"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merge_combines_vocab_and_keeps_newer_history() {
        let mut local = SyncPayload {
            vocab: vec![VocabWord {
                word: "run".into(),
                key: "run".into(),
                lang: "en".into(),
                translation: "бежать".into(),
                correct: 2,
                wrong: 0,
                ..Default::default()
            }],
            history: vec![HistoryItem {
                key: "a1".into(),
                mal_id: None,
                aniliberty_id: None,
                anilist_id: None,
                anizone_slug: None,
                title_ru: None,
                title_en: None,
                title: "Anime 1".into(),
                poster: None,
                episode: 3,
                mode: "ru_dub".into(),
                time: 120.0,
                duration: 1400.0,
                updated_at: 1000,
            }],
            bookmarks: vec![],
            vocab_activity: HashMap::from([("2026-12-29".into(), 5)]),
        };
        let remote = SyncPayload {
            vocab: vec![
                VocabWord {
                    word: "run".into(),
                    key: "run".into(),
                    lang: "en".into(),
                    translation: "бежать".into(),
                    correct: 5,
                    wrong: 1,
                    forms: vec!["running".into()],
                    ..Default::default()
                },
                VocabWord {
                    word: "promise".into(),
                    key: "promise".into(),
                    lang: "en".into(),
                    translation: "обещание".into(),
                    ..Default::default()
                },
            ],
            history: vec![HistoryItem {
                key: "a1".into(),
                mal_id: None,
                aniliberty_id: None,
                anilist_id: None,
                anizone_slug: None,
                title_ru: None,
                title_en: None,
                title: "Anime 1".into(),
                poster: None,
                episode: 4,
                mode: "ru_dub".into(),
                time: 300.0,
                duration: 1400.0,
                updated_at: 2000,
            }],
            bookmarks: vec![],
            vocab_activity: HashMap::from([("2026-12-29".into(), 12)]),
        };
        let (va, hu, _) = merge_payload(&mut local, remote);
        assert_eq!(va, 1);
        assert_eq!(hu, 1);
        assert_eq!(local.vocab.len(), 2);
        assert_eq!(local.vocab[0].correct, 5);
        assert_eq!(local.vocab[0].forms, vec!["running".to_string()]);
        assert_eq!(local.history[0].episode, 4);
        assert_eq!(local.vocab_activity["2026-12-29"], 12);
    }
}
