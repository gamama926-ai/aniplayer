use crate::api::{anizone, http_client, kaa, normalize_title};
use crate::models::{EngStream, SubtitleItem};
use serde_json::Value;
use std::time::Duration;

const DEFAULT_ENG_PROXY_URL: &str = "https://anivexa-api-s4dt.onrender.com";

const ANIVEXA_PROVIDERS: &[&str] = &[
    "anikoto",
    "kaa",
    "animegg",
    "animenosub",
    "animeheaven",
    "anizone",
    "anihq",
    "animesalt",
    "pahenime",
    "reanime",
];
const HIANIME_SERVERS: &[&str] = &["hd-1", "hd-2", "megacloud", "vidstreaming", "vidcloud"];
const COMMON_LOCAL_PORTS: &[u16] = &[4044, 3030, 3000, 4000, 8000];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProxyKind {
    Anivexa,
    HiAnime,
    Kuhi,
    AllAnime,
}

/// Returns all configured ENG proxy URLs (from comma/space-separated ANIPLAYER_ENG_PROXY)
/// plus common local proxy ports (4044 Anivexa, 3030/3000/4000 HiAnime, 8000 Kuhi/AllAnime).
pub fn configured_proxy_urls() -> Vec<String> {
    let mut urls = Vec::new();
    if let Ok(v) = std::env::var("ANIPLAYER_ENG_PROXY") {
        for part in v.split(|c: char| c == ',' || c == ';' || c.is_whitespace()) {
            let trimmed = part.trim().trim_end_matches('/');
            if (trimmed.starts_with("http://") || trimmed.starts_with("https://"))
                && !urls.iter().any(|u| u == trimmed)
            {
                urls.push(trimmed.to_string());
            }
        }
    }
    if !urls.iter().any(|u| u == DEFAULT_ENG_PROXY_URL) {
        urls.push(DEFAULT_ENG_PROXY_URL.to_string());
    }
    for &port in COMMON_LOCAL_PORTS {
        let local = format!("http://127.0.0.1:{port}");
        if !urls.iter().any(|u| u == &local) {
            urls.push(local);
        }
    }
    urls
}

async fn get_json_fast(url: &str, timeout_secs: u64) -> Option<Value> {
    let resp = http_client()
        .get(url)
        .timeout(Duration::from_secs(timeout_secs))
        .header("Accept", "application/json")
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    resp.json::<Value>().await.ok()
}

async fn detect_proxy_kind(base: &str) -> Option<ProxyKind> {
    let probe_timeout = if base.contains("127.0.0.1") || base.contains("localhost") {
        2
    } else {
        15
    };
    if let Some(v) = get_json_fast(&format!("{base}/health"), probe_timeout).await {
        if v.get("providers").is_some() {
            return Some(ProxyKind::Anivexa);
        }
        return Some(ProxyKind::Kuhi);
    }
    if get_json_fast(&format!("{base}/api/v2/hianime/home"), probe_timeout)
        .await
        .is_some()
        || get_json_fast(&format!("{base}/home"), probe_timeout).await.is_some()
    {
        return Some(ProxyKind::HiAnime);
    }
    if get_json_fast(&format!("{base}/search?q=frieren"), probe_timeout)
        .await
        .is_some()
    {
        return Some(ProxyKind::AllAnime);
    }
    None
}

async fn fetch_playable_m3u8(url: &str, referer: &str) -> Option<String> {
    let mut req = http_client().get(url);
    if !referer.is_empty() {
        req = req.header("Referer", referer);
        if let Ok(parsed) = reqwest::Url::parse(referer) {
            let origin = parsed.origin().ascii_serialization();
            if origin != "null" {
                req = req.header("Origin", origin);
            }
        }
    }
    let resp = req.send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let body = resp.text().await.ok()?;
    if body.trim_start().starts_with("#EXTM3U") {
        Some(body)
    } else {
        None
    }
}

fn parse_subtitles(arr: Option<&Vec<Value>>) -> Vec<SubtitleItem> {
    arr.map(|list| {
        list.iter()
            .filter_map(|s| {
                let kind = s.get("kind").and_then(|v| v.as_str()).unwrap_or("");
                if kind.eq_ignore_ascii_case("thumbnails") {
                    return None;
                }
                let s_url = s
                    .get("url")
                    .or_else(|| s.get("file"))
                    .and_then(|v| v.as_str())?
                    .to_string();
                let url_lower = s_url.to_lowercase();
                if s_url.is_empty()
                    || url_lower.contains("thumbnail")
                    || url_lower.contains("sprite")
                    || url_lower.contains("/preview/")
                {
                    return None;
                }
                let title = s
                    .get("label")
                    .or_else(|| s.get("language"))
                    .or_else(|| s.get("lang"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("English")
                    .to_string();
                let lang = s
                    .get("srclang")
                    .or_else(|| s.get("lang"))
                    .or_else(|| s.get("language"))
                    .or_else(|| s.get("label"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("en")
                    .to_lowercase();
                let is_default = s.get("default").and_then(|v| v.as_bool()).unwrap_or(false);
                Some(SubtitleItem {
                    title,
                    language: lang,
                    is_default,
                    is_forced: false,
                    url: s_url,
                })
            })
            .collect()
    })
    .unwrap_or_default()
}

async fn try_anivexa(
    base: &str,
    anilist_id: u64,
    episode: u32,
    want_dub: bool,
) -> Option<EngStream> {
    let audio = if want_dub { "dub" } else { "sub" };
    for &provider in ANIVEXA_PROVIDERS {
        let url = format!("{base}/watch/{provider}/{anilist_id}/{audio}/{provider}-{episode}");
        let Some(root) = get_json_fast(&url, 10).await else {
            continue;
        };
        let Some(streams) = root.get("streams").and_then(|v| v.as_array()) else {
            continue;
        };
        for st in streams {
            if st
                .get("playlist_key")
                .and_then(|v| v.as_str())
                .map(|s| !s.is_empty())
                .unwrap_or(false)
            {
                continue;
            }
            let Some(m3u8_url) = st
                .get("url")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
            else {
                continue;
            };
            let referer = st
                .get("referer")
                .and_then(|v| v.as_str())
                .or_else(|| {
                    st.get("headers")
                        .and_then(|h| h.get("Referer"))
                        .and_then(|v| v.as_str())
                })
                .unwrap_or("")
                .to_string();
            let Some(m3u8_text) = fetch_playable_m3u8(m3u8_url, &referer).await else {
                continue;
            };
            let (audio_tracks, qualities) = anizone::parse_master_audio_and_qualities(&m3u8_text);
            let subtitles = parse_subtitles(st.get("subtitles").and_then(|v| v.as_array()));
            return Some(EngStream {
                slug: format!("anivexa:{provider}:{anilist_id}"),
                ep_slug: episode.to_string(),
                master_url: m3u8_url.to_string(),
                referer,
                audio_tracks,
                qualities,
                subtitles,
                opening: None,
                ending: None,
            });
        }
    }
    None
}

async fn try_hianime(
    base: &str,
    title_en: &str,
    title_ru: &str,
    episode: u32,
    want_dub: bool,
    strict_audio: bool,
) -> Option<EngStream> {
    let q = if !title_en.trim().is_empty() {
        title_en.trim()
    } else {
        title_ru.trim()
    };
    if q.is_empty() {
        return None;
    }
    let enc = urlencoding::encode(q);
    let root = get_json_fast(&format!("{base}/api/v2/hianime/search?q={enc}&page=1"), 8).await?;
    let animes = root
        .get("data")
        .and_then(|d| d.get("animes"))
        .or_else(|| root.get("animes"))
        .and_then(|v| v.as_array())?;

    let target = normalize_title(q);
    let mut ranked: Vec<(&Value, i32)> = animes
        .iter()
        .map(|o| {
            let n = normalize_title(o.get("name").and_then(|v| v.as_str()).unwrap_or(""));
            let dub_eps = o
                .get("episodes")
                .and_then(|e| e.get("dub"))
                .and_then(|v| v.as_u64())
                .unwrap_or(0);
            let mut sc = if n == target {
                100
            } else if !n.is_empty() && (n.contains(&target) || target.contains(&n)) {
                70
            } else {
                10
            };
            if want_dub && dub_eps >= episode as u64 {
                sc += 30;
            }
            (o, sc)
        })
        .collect();
    ranked.sort_by(|a, b| b.1.cmp(&a.1));

    let categories: Vec<&str> = match (strict_audio, want_dub) {
        (true, true) => vec!["dub"],
        (true, false) => vec!["sub"],
        (false, true) => vec!["dub", "sub"],
        (false, false) => vec!["sub", "dub"],
    };

    for (cand, _) in ranked.into_iter().take(2) {
        let Some(anime_id) = cand.get("id").and_then(|v| v.as_str()) else {
            continue;
        };
        let Some(ep_root) =
            get_json_fast(&format!("{base}/api/v2/hianime/anime/{anime_id}/episodes"), 8).await
        else {
            continue;
        };
        let Some(eps) = ep_root
            .get("data")
            .and_then(|d| d.get("episodes"))
            .or_else(|| ep_root.get("episodes"))
            .and_then(|v| v.as_array())
        else {
            continue;
        };
        let Some(ep_obj) = eps
            .iter()
            .find(|e| e.get("number").and_then(|v| v.as_u64()) == Some(episode as u64))
        else {
            continue;
        };
        let Some(ep_id) = ep_obj.get("episodeId").and_then(|v| v.as_str()) else {
            continue;
        };
        let enc_ep = urlencoding::encode(ep_id);
        for &cat in &categories {
            for &srv in HIANIME_SERVERS {
                let url = format!(
                    "{base}/api/v2/hianime/episode/sources?animeEpisodeId={enc_ep}&server={srv}&category={cat}"
                );
                let Some(src_root) = get_json_fast(&url, 8).await else {
                    continue;
                };
                let data = src_root.get("data").unwrap_or(&src_root);
                let referer = data
                    .get("headers")
                    .and_then(|h| h.get("Referer"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("https://megacloud.blog/")
                    .to_string();
                let subtitles = parse_subtitles(
                    data.get("tracks")
                        .or_else(|| data.get("subtitles"))
                        .and_then(|v| v.as_array()),
                );
                let Some(sources) = data.get("sources").and_then(|v| v.as_array()) else {
                    continue;
                };
                for s in sources {
                    let Some(m3u8_url) = s.get("url").and_then(|v| v.as_str()) else {
                        continue;
                    };
                    let Some(m3u8_text) = fetch_playable_m3u8(m3u8_url, &referer).await else {
                        continue;
                    };
                    let (audio_tracks, qualities) =
                        anizone::parse_master_audio_and_qualities(&m3u8_text);
                    return Some(EngStream {
                        slug: format!("hianime:{anime_id}"),
                        ep_slug: ep_id.to_string(),
                        master_url: m3u8_url.to_string(),
                        referer,
                        audio_tracks,
                        qualities,
                        subtitles,
                        opening: None,
                        ending: None,
                    });
                }
            }
        }
    }
    None
}

async fn try_kuhi_or_allanime(
    base: &str,
    anilist_id: Option<u64>,
    title_en: &str,
    title_ru: &str,
    episode: u32,
    want_dub: bool,
) -> Option<EngStream> {
    let audio = if want_dub { "dub" } else { "sub" };
    if let Some(al_id) = anilist_id {
        if let Some(k) = get_json_fast(&format!("{base}/watch/{al_id}/{episode}?type={audio}"), 8)
            .await
        {
            let arr = k
                .get("streams")
                .or_else(|| k.get("sources"))
                .and_then(|v| v.as_array());
            if let Some(list) = arr {
                for st in list {
                    let Some(u) = st.get("url").and_then(|v| v.as_str()) else {
                        continue;
                    };
                    let referer = st
                        .get("referer")
                        .and_then(|v| v.as_str())
                        .or_else(|| {
                            st.get("headers")
                                .and_then(|h| h.get("Referer"))
                                .and_then(|v| v.as_str())
                        })
                        .unwrap_or("")
                        .to_string();
                    if let Some(m3u8) = fetch_playable_m3u8(u, &referer).await {
                        let (audio_tracks, qualities) =
                            anizone::parse_master_audio_and_qualities(&m3u8);
                        let subtitles = parse_subtitles(
                            k.get("subtitles")
                                .or_else(|| st.get("subtitles"))
                                .and_then(|v| v.as_array()),
                        );
                        return Some(EngStream {
                            slug: format!("kuhi:{al_id}"),
                            ep_slug: episode.to_string(),
                            master_url: u.to_string(),
                            referer,
                            audio_tracks,
                            qualities,
                            subtitles,
                            opening: None,
                            ending: None,
                        });
                    }
                }
            }
        }
    }

    let q = if !title_en.trim().is_empty() {
        title_en.trim()
    } else {
        title_ru.trim()
    };
    if q.is_empty() {
        return None;
    }
    let enc = urlencoding::encode(q);
    let s_root = get_json_fast(&format!("{base}/search?q={enc}"), 8).await?;
    let list = s_root
        .as_array()
        .or_else(|| s_root.get("results").and_then(|v| v.as_array()))
        .or_else(|| s_root.get("data").and_then(|v| v.as_array()))
        .or_else(|| s_root.get("shows").and_then(|v| v.as_array()))?;
    let first_id = list.first()?.get("id").or_else(|| list.first()?.get("_id"))?.as_str()?;
    let enc_id = urlencoding::encode(first_id);
    for path in [
        format!("{base}/play?id={enc_id}&ep={episode}&mode={audio}"),
        format!("{base}/stream?id={enc_id}&ep={episode}&type={audio}"),
    ] {
        let Some(p) = get_json_fast(&path, 8).await else {
            continue;
        };
        let referer = p
            .get("referer")
            .and_then(|v| v.as_str())
            .or_else(|| {
                p.get("headers")
                    .and_then(|h| h.get("Referer"))
                    .and_then(|v| v.as_str())
            })
            .unwrap_or("")
            .to_string();
        if let Some(u) = p.get("url").and_then(|v| v.as_str()) {
            if let Some(m3u8) = fetch_playable_m3u8(u, &referer).await {
                let (audio_tracks, qualities) = anizone::parse_master_audio_and_qualities(&m3u8);
                return Some(EngStream {
                    slug: format!("allanime:{first_id}"),
                    ep_slug: episode.to_string(),
                    master_url: u.to_string(),
                    referer,
                    audio_tracks,
                    qualities,
                    subtitles: parse_subtitles(p.get("subtitles").and_then(|v| v.as_array())),
                    opening: None,
                    ending: None,
                });
            }
        }
    }
    None
}

async fn enrich_subtitles_if_empty(
    mut st: EngStream,
    anilist_id: Option<u64>,
    episode: u32,
) -> EngStream {
    if !st.subtitles.is_empty() {
        return st;
    }
    let Some(al) = anilist_id else {
        return st;
    };
    for base in configured_proxy_urls() {
        if let Some(ProxyKind::Anivexa) = detect_proxy_kind(&base).await {
            if let Some(sub_st) = try_anivexa(&base, al, episode, false).await {
                if !sub_st.subtitles.is_empty() {
                    st.subtitles = sub_st.subtitles;
                    break;
                }
            }
        }
    }
    st
}

/// Full multi-source ENG Dub / Original stream resolver for Desktop:
/// Pass 1 (strictly requested audio): Direct KAA (if it actually has ENG audio when want_dub) -> ALL configured & local proxies (strictly dub/sub)
/// Pass 2 (fallback only if Pass 1 found nothing across all sources): KAA Original -> proxies non-strict
pub async fn resolve_eng_stream(
    anilist_id: Option<u64>,
    title_en: &str,
    title_ru: &str,
    year: Option<u32>,
    episode: u32,
    want_dub: bool,
) -> Result<EngStream, String> {
    let kaa_fallback: Option<EngStream> =
        match kaa::get_stream(title_en, title_ru, year, episode, want_dub).await {
            Ok(st) => {
                let has_eng = st.audio_tracks.iter().any(|t| {
                    let l = t.language.to_lowercase();
                    let n = t.name.to_lowercase();
                    l.starts_with("en") || n.contains("eng") || n.contains("dub")
                });
                if !want_dub || has_eng {
                    return Ok(enrich_subtitles_if_empty(st, anilist_id, episode).await);
                }
                // KAA only has Japanese original — keep as fallback, check ALL proxies for ENG Dub first!
                Some(st)
            }
            Err(_) => None,
        };

    // Probe all configured proxies concurrently (avoids sequential timeout stalls!)
    let mut probe_handles = Vec::new();
    for base in configured_proxy_urls() {
        probe_handles.push(tokio::spawn(async move {
            detect_proxy_kind(&base).await.map(|kind| (base, kind))
        }));
    }
    let mut alive_proxies = Vec::new();
    for h in probe_handles {
        if let Ok(Some(item)) = h.await {
            alive_proxies.push(item);
        }
    }

    // Pass 1: strictly search ALL proxies for the selected audio mode (ENG Dub or Original)
    for (base, kind) in &alive_proxies {
        let hit = match kind {
            ProxyKind::Anivexa => {
                if let Some(al) = anilist_id {
                    match try_anivexa(base, al, episode, want_dub).await {
                        Some(st) => Some(st),
                        None => try_hianime(base, title_en, title_ru, episode, want_dub, true).await,
                    }
                } else {
                    try_hianime(base, title_en, title_ru, episode, want_dub, true).await
                }
            }
            ProxyKind::HiAnime => {
                match try_hianime(base, title_en, title_ru, episode, want_dub, true).await {
                    Some(st) => Some(st),
                    None => match anilist_id {
                        Some(al) => try_anivexa(base, al, episode, want_dub).await,
                        None => None,
                    },
                }
            }
            ProxyKind::Kuhi | ProxyKind::AllAnime => {
                match try_kuhi_or_allanime(base, anilist_id, title_en, title_ru, episode, want_dub)
                    .await
                {
                    Some(st) => Some(st),
                    None => try_hianime(base, title_en, title_ru, episode, want_dub, true).await,
                }
            }
        };
        if let Some(st) = hit {
            return Ok(enrich_subtitles_if_empty(st, anilist_id, episode).await);
        }
    }

    // Pass 2: only after ALL proxies failed to provide the requested audio, fall back to KAA Original or non-strict proxy
    if let Some(st) = kaa_fallback {
        return Ok(enrich_subtitles_if_empty(st, anilist_id, episode).await);
    }
    for (base, kind) in &alive_proxies {
        let alt = match kind {
            ProxyKind::HiAnime => {
                try_hianime(base, title_en, title_ru, episode, want_dub, false).await
            }
            ProxyKind::Anivexa => match anilist_id {
                Some(al) => try_anivexa(base, al, episode, !want_dub).await,
                None => None,
            },
            _ => try_kuhi_or_allanime(base, anilist_id, title_en, title_ru, episode, !want_dub).await,
        };
        if let Some(st) = alt {
            return Ok(st);
        }
    }

    Err(format!(
        "Не удалось найти {} для серии {episode} (проверены KAA и все прокси)",
        if want_dub { "ENG Dub" } else { "Оригинал" }
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_kaa_multi_audio_manifest() {
        let sample = "#EXTM3U\n\
#EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID=\"stereo\",NAME=\"Japanese\",DEFAULT=YES,LANGUAGE=\"jpn\",URI=\"jp/playlist.m3u8\"\n\
#EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID=\"stereo\",NAME=\"English\",LANGUAGE=\"eng\",URI=\"en/playlist.m3u8\"\n\
#EXT-X-STREAM-INF:BANDWIDTH=3302481,RESOLUTION=960x720,AUDIO=\"stereo\"\n\
720/playlist.m3u8\n";
        let (tracks, quals) = anizone::parse_master_audio_and_qualities(sample);
        assert_eq!(tracks.len(), 2);
        assert!(tracks.iter().any(|t| t.language == "eng"));
        assert!(tracks.iter().any(|t| t.language == "jpn"));
        assert_eq!(quals, vec![720]);
    }
}
