use crate::api::http_client;
use crate::models::{AudioTrack, EngEpisode, EngStream, SubtitleItem};
use crate::subtitles::{parse_chapters_vtt, parse_subtitles, SubCue};
use regex::Regex;
use serde::de::DeserializeOwned;
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::OnceLock;

pub const ANIZONE_BASE: &str = "https://anizone.to";
pub const ANIZONE_REFERER: &str = "https://anizone.to/";

#[derive(Debug, Clone)]
pub struct AniZoneSearchItem {
    pub slug: String,
    pub title_en: String,
    pub title_ru: Option<String>,
    pub all_titles: Vec<String>,
    pub poster: Option<String>,
    pub year: Option<u32>,
    pub anime_type: Option<String>,
    pub episode_count: Option<u32>,
}

#[derive(Deserialize)]
struct RawSearchItem {
    slug: String,
    cover: Option<String>,
    main_title: Option<String>,
    title_list: Option<HashMap<String, String>>,
    #[serde(rename = "type")]
    kind: Option<String>,
    start_year: Option<u32>,
    episode_count: Option<u32>,
}

#[derive(Deserialize)]
struct RawEpisodeItem {
    slug: String,
    title_list: Option<HashMap<String, String>>,
    #[serde(rename = "type")]
    kind: Option<String>,
    snapshot: Option<String>,
    thumbnail: Option<String>,
    image: Option<String>,
}

#[derive(Deserialize)]
struct RawSub {
    title: Option<String>,
    language: Option<String>,
    default: Option<bool>,
    forced: Option<serde_json::Value>,
    file: Option<String>,
}

#[derive(Deserialize)]
struct RawVidstack {
    src: Option<String>,
    chapter: Option<String>,
    subtitles: Option<Vec<RawSub>>,
}

fn decode_js_single_quoted_json<T: DeserializeOwned>(literal: &str) -> Option<T> {
    let mut out = String::with_capacity(literal.len() + 2);
    out.push('"');
    let mut chars = literal.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            if let Some(next) = chars.next() {
                if next == '\'' {
                    out.push('\'');
                } else {
                    out.push('\\');
                    out.push(next);
                }
            }
        } else if c == '"' {
            out.push('\\');
            out.push('"');
        } else {
            out.push(c);
        }
    }
    out.push('"');
    let decoded: String = serde_json::from_str(&out).ok()?;
    serde_json::from_str(&decoded).ok()
}

fn extract_json_call<T: DeserializeOwned>(html: &str, re: &Regex) -> Option<T> {
    let caps = re.captures(html)?;
    decode_js_single_quoted_json(caps.get(1)?.as_str())
}

pub(crate) fn parse_master_audio_and_qualities(m3u8: &str) -> (Vec<AudioTrack>, Vec<u32>) {
    static RE_NAME: OnceLock<Regex> = OnceLock::new();
    static RE_LANG: OnceLock<Regex> = OnceLock::new();
    static RE_DEF: OnceLock<Regex> = OnceLock::new();
    static RE_RES: OnceLock<Regex> = OnceLock::new();

    let re_name = RE_NAME.get_or_init(|| Regex::new(r#"NAME="([^"]*)""#).unwrap());
    let re_lang = RE_LANG.get_or_init(|| Regex::new(r#"LANGUAGE="([^"]*)""#).unwrap());
    let re_def = RE_DEF.get_or_init(|| Regex::new(r"(?i)DEFAULT=(YES|NO)").unwrap());
    let re_res = RE_RES.get_or_init(|| Regex::new(r"(?i)RESOLUTION=\d+x(\d+)").unwrap());

    let mut tracks = Vec::new();
    let mut heights = BTreeSet::new();

    for line in m3u8.lines() {
        let t = line.trim();
        if t.starts_with("#EXT-X-MEDIA:") && t.contains("TYPE=AUDIO") {
            let lang = re_lang
                .captures(t)
                .and_then(|c| c.get(1))
                .map(|m| m.as_str().to_lowercase())
                .unwrap_or_default();
            let name = re_name
                .captures(t)
                .and_then(|c| c.get(1))
                .map(|m| m.as_str().to_string())
                .unwrap_or_else(|| if lang.is_empty() { "Audio".to_string() } else { lang.clone() });
            let is_default = re_def
                .captures(t)
                .and_then(|c| c.get(1))
                .map(|m| m.as_str().eq_ignore_ascii_case("YES"))
                .unwrap_or(false);
            tracks.push(AudioTrack { name, language: lang, is_default });
        } else if t.starts_with("#EXT-X-STREAM-INF") {
            if let Some(h) = re_res.captures(t).and_then(|c| c.get(1)).and_then(|m| m.as_str().parse::<u32>().ok()) {
                heights.insert(h);
            }
        }
    }

    let mut qualities: Vec<u32> = heights.into_iter().collect();
    qualities.sort_by(|a, b| b.cmp(a));
    (tracks, qualities)
}

pub async fn search(query: &str) -> Result<Vec<AniZoneSearchItem>, String> {
    let q = query.trim();
    if q.is_empty() {
        return Ok(Vec::new());
    }
    let url = format!("{ANIZONE_BASE}/anime?search={}", urlencoding::encode(q));
    let html = http_client()
        .get(&url)
        .send()
        .await
        .map_err(|e| e.to_string())?
        .text()
        .await
        .map_err(|e| e.to_string())?;

    static RE_ITEMS: OnceLock<Regex> = OnceLock::new();
    let re = RE_ITEMS.get_or_init(|| Regex::new(r"items:\s*JSON\.parse\('((?:\\.|[^'\\])*)'\)").unwrap());
    let items: Vec<RawSearchItem> = extract_json_call(&html, re).unwrap_or_default();

    Ok(items
        .into_iter()
        .map(|item| {
            let map = item.title_list.unwrap_or_default();
            let title_en = map
                .get("1")
                .or(item.main_title.as_ref())
                .or_else(|| map.get("5"))
                .cloned()
                .unwrap_or_else(|| item.slug.clone());
            let title_ru = map.get("6").cloned();
            let mut all_titles = Vec::new();
            if let Some(mt) = item.main_title {
                all_titles.push(mt);
            }
            for v in map.values() {
                if !v.trim().is_empty() && !all_titles.contains(v) {
                    all_titles.push(v.clone());
                }
            }
            AniZoneSearchItem {
                slug: item.slug,
                title_en,
                title_ru,
                all_titles,
                poster: item.cover,
                year: item.start_year,
                anime_type: item.kind,
                episode_count: item.episode_count,
            }
        })
        .collect())
}

pub async fn get_episodes(slug: &str, expected_count: Option<u32>) -> Result<Vec<EngEpisode>, String> {
    let url = format!("{ANIZONE_BASE}/anime/{}", urlencoding::encode(slug));
    let html = http_client()
        .get(&url)
        .send()
        .await
        .map_err(|e| e.to_string())?
        .text()
        .await
        .map_err(|e| e.to_string())?;

    static RE_ITEMS: OnceLock<Regex> = OnceLock::new();
    static RE_COUNT: OnceLock<Regex> = OnceLock::new();
    let re = RE_ITEMS.get_or_init(|| Regex::new(r"items:\s*JSON\.parse\('((?:\\.|[^'\\])*)'\)").unwrap());
    let re_count = RE_COUNT.get_or_init(|| Regex::new(r"(?i)(\d+)\s+Episodes?").unwrap());

    let raw_items: Vec<RawEpisodeItem> = extract_json_call(&html, re).unwrap_or_default();
    let html_count = re_count
        .captures(&html)
        .and_then(|c| c.get(1))
        .and_then(|m| m.as_str().parse::<u32>().ok())
        .unwrap_or(0);

    let regular: Vec<RawEpisodeItem> = raw_items
        .iter()
        .filter(|i| i.kind.as_deref().map(|k| k == "Regular Episode").unwrap_or(true))
        .map(|i| RawEpisodeItem {
            slug: i.slug.clone(),
            title_list: i.title_list.clone(),
            kind: i.kind.clone(),
            snapshot: i.snapshot.clone(),
            thumbnail: i.thumbnail.clone(),
            image: i.image.clone(),
        })
        .collect();
    let chosen = if regular.is_empty() { raw_items } else { regular };

    let mut ep_map: BTreeMap<u32, EngEpisode> = BTreeMap::new();
    for item in chosen {
        let Ok(num) = item.slug.parse::<u32>() else {
            continue;
        };
        if num == 0 {
            continue;
        }
        let tl = item.title_list.unwrap_or_default();
        let title = tl
            .get("1")
            .or_else(|| tl.get("5"))
            .or_else(|| tl.get("6"))
            .cloned()
            .unwrap_or_else(|| format!("Episode {num}"));
        let snapshot = item
            .snapshot
            .or(item.thumbnail)
            .or(item.image)
            .filter(|s| !s.trim().is_empty())
            .map(|s| {
                if s.starts_with("http://") || s.starts_with("https://") {
                    s
                } else if s.starts_with('/') {
                    format!("{ANIZONE_BASE}{s}")
                } else {
                    format!("{ANIZONE_BASE}/{s}")
                }
            });
        ep_map.insert(
            num,
            EngEpisode {
                number: num,
                slug: item.slug,
                title,
                snapshot,
            },
        );
    }

    let max_parsed = ep_map.keys().next_back().copied().unwrap_or(0);
    let total = html_count.max(expected_count.unwrap_or(0)).max(max_parsed);
    if total > 0 && total <= 2000 {
        for i in 1..=total {
            ep_map.entry(i).or_insert_with(|| EngEpisode {
                number: i,
                slug: i.to_string(),
                title: format!("Episode {i}"),
                snapshot: None,
            });
        }
    }

    Ok(ep_map.into_values().collect())
}

pub async fn get_stream(slug: &str, ep_slug: &str) -> Result<EngStream, String> {
    let url = format!(
        "{ANIZONE_BASE}/anime/{}/{}",
        urlencoding::encode(slug),
        urlencoding::encode(ep_slug)
    );
    let html = http_client()
        .get(&url)
        .send()
        .await
        .map_err(|e| e.to_string())?
        .text()
        .await
        .map_err(|e| e.to_string())?;

    static RE_PLAYER: OnceLock<Regex> = OnceLock::new();
    let re = RE_PLAYER.get_or_init(|| {
        Regex::new(r"vidstackPlayer\(JSON\.parse\('((?:\\.|[^'\\])*)'\)\)").unwrap()
    });
    let cfg: RawVidstack = extract_json_call(&html, re)
        .ok_or_else(|| format!("Поток на AniZone не найден ({slug}/{ep_slug})"))?;
    let master_url = cfg.src.ok_or_else(|| "Пустой master.m3u8 URL".to_string())?;
    let master_url_clone = master_url.clone();
    let chapter_url = cfg.chapter.filter(|s| !s.trim().is_empty());

    let m3u8_task = tokio::spawn(async move {
        http_client()
            .get(&master_url_clone)
            .header("Referer", ANIZONE_REFERER)
            .send()
            .await
            .ok()
    });
    let chap_task = tokio::spawn(async move {
        if let Some(cu) = chapter_url {
            if let Ok(resp) = http_client().get(&cu).header("Referer", ANIZONE_REFERER).send().await {
                if let Ok(txt) = resp.text().await {
                    return parse_chapters_vtt(&txt);
                }
            }
        }
        (None, None)
    });

    let m3u8_resp = m3u8_task.await.ok().flatten();
    let (opening, ending) = chap_task.await.unwrap_or((None, None));
    let (audio_tracks, qualities) = match m3u8_resp {
        Some(resp) => match resp.text().await {
            Ok(txt) => parse_master_audio_and_qualities(&txt),
            Err(_) => (Vec::new(), Vec::new()),
        },
        None => (Vec::new(), Vec::new()),
    };

    let subtitles = cfg
        .subtitles
        .unwrap_or_default()
        .into_iter()
        .filter_map(|s| {
            let file = s.file?;
            let language = s.language.unwrap_or_else(|| "und".to_string()).to_lowercase();
            let title = s.title.unwrap_or_else(|| language.clone());
            let is_forced = match s.forced {
                Some(serde_json::Value::Bool(b)) => b,
                Some(serde_json::Value::String(ref st)) => st.eq_ignore_ascii_case("yes") || st.eq_ignore_ascii_case("true"),
                _ => false,
            };
            Some(SubtitleItem {
                title,
                language,
                is_default: s.default.unwrap_or(false),
                is_forced,
                url: file,
            })
        })
        .collect();

    Ok(EngStream {
        slug: slug.to_string(),
        ep_slug: ep_slug.to_string(),
        master_url,
        referer: ANIZONE_REFERER.to_string(),
        audio_tracks,
        qualities,
        subtitles,
        opening,
        ending,
    })
}

pub async fn fetch_subtitle_cues(url: &str, referer: &str) -> Result<Vec<SubCue>, String> {
    let mut req = http_client().get(url);
    if !referer.trim().is_empty() {
        req = req.header("Referer", referer);
    }
    if let Ok(resp) = req.send().await {
        if resp.status().is_success() {
            if let Ok(text) = resp.text().await {
                let cues = parse_subtitles(&text);
                if !cues.is_empty() {
                    return Ok(cues);
                }
            }
        }
    }
    // Fallback without Referer if CDN rejected cross-origin Referer
    let text = http_client()
        .get(url)
        .send()
        .await
        .map_err(|e| e.to_string())?
        .text()
        .await
        .map_err(|e| e.to_string())?;
    Ok(parse_subtitles(&text))
}

pub async fn check_health() -> bool {
    search("frieren").await.map(|v| !v.is_empty()).unwrap_or(false)
}
