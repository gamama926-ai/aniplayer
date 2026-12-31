use crate::api::{anizone, http_client, normalize_title};
use crate::models::EngStream;
use serde_json::{json, Value};
use std::collections::HashMap;

const BASE: &str = "https://kaa.al";
const HLS_BASE: &str = "https://hls.krussdomi.com/manifest";
pub const REFERER: &str = "https://krussdomi.com/";

#[derive(Debug, Clone)]
pub struct KaaCandidate {
    pub slug: String,
    pub title: String,
    pub title_en: String,
    pub year: Option<u32>,
    pub kind: String,
    pub locales: Vec<String>,
}

pub async fn fsearch(query: &str) -> Vec<KaaCandidate> {
    let q = query.trim();
    if q.len() < 2 {
        return Vec::new();
    }
    let body = json!({ "page": 1, "query": q });
    let Ok(resp) = http_client()
        .post(format!("{BASE}/api/fsearch"))
        .header("Accept", "application/json")
        .json(&body)
        .send()
        .await
    else {
        return Vec::new();
    };
    if !resp.status().is_success() {
        return Vec::new();
    }
    let Ok(root) = resp.json::<Value>().await else {
        return Vec::new();
    };
    let Some(arr) = root.get("result").and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|o| {
            let slug = o.get("slug")?.as_str()?.trim();
            if slug.is_empty() {
                return None;
            }
            let title = o
                .get("title")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let title_en = o
                .get("title_en")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
                .map(|s| s.to_string())
                .unwrap_or_else(|| title.clone());
            let year = o.get("year").and_then(|v| v.as_u64()).map(|n| n as u32);
            let kind = o
                .get("type")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let locales = o
                .get("locales")
                .and_then(|v| v.as_array())
                .map(|a| {
                    a.iter()
                        .filter_map(|x| x.as_str().map(|s| s.to_string()))
                        .collect()
                })
                .unwrap_or_default();
            Some(KaaCandidate {
                slug: slug.to_string(),
                title,
                title_en,
                year,
                kind,
                locales,
            })
        })
        .collect()
}

fn expand_variants(raw: &str) -> Vec<String> {
    let mut out = Vec::new();
    let clean = normalize_title(raw);
    if clean.len() >= 3 {
        out.push(clean.clone());
    }
    if let Some((before, _)) = raw.split_once(':') {
        let bc = normalize_title(before);
        if bc.len() >= 3 && !out.contains(&bc) {
            out.push(bc);
        }
    }
    let words: Vec<&str> = clean.split_whitespace().collect();
    for take_n in [4, 3, 2] {
        if words.len() > take_n {
            let sub = words[..take_n].join(" ");
            if !out.contains(&sub) {
                out.push(sub);
            }
        }
    }
    out
}

fn rank_candidates(
    all: &[KaaCandidate],
    targets: &[String],
    title_ru: &str,
    year: Option<u32>,
    want_dub: bool,
) -> Vec<(KaaCandidate, i32)> {
    let norm_targets: Vec<String> = targets
        .iter()
        .map(|t| normalize_title(t))
        .filter(|s| !s.is_empty())
        .collect();
    let want_ova = norm_targets
        .iter()
        .any(|t| t.contains("ova") || t.contains("special"))
        || title_ru.to_lowercase().contains("ova");

    let mut scored: Vec<(KaaCandidate, i32)> = all
        .iter()
        .map(|c| {
            let n_en = normalize_title(&c.title_en);
            let n_jp = normalize_title(&c.title);
            let mut best_text = 0i32;
            for t in &norm_targets {
                let s = if n_en == *t || n_jp == *t {
                    120
                } else if !n_en.is_empty() && (n_en.contains(t) || t.contains(&n_en)) {
                    80
                } else if !n_jp.is_empty() && (n_jp.contains(t) || t.contains(&n_jp)) {
                    75
                } else {
                    let tw: std::collections::HashSet<&str> =
                        t.split_whitespace().filter(|w| w.len() > 2).collect();
                    let combined = format!("{n_en} {n_jp}");
                    let cw: std::collections::HashSet<&str> =
                        combined.split_whitespace().filter(|w| w.len() > 2).collect();
                    (tw.intersection(&cw).count() as i32) * 15
                };
                if s > best_text {
                    best_text = s;
                }
            }
            let mut score = best_text;
            let mut t_refs: Vec<&str> = targets.iter().map(|s| s.as_str()).collect();
            if !title_ru.is_empty() {
                t_refs.push(title_ru);
            }
            let target_season = crate::api::catalog::extract_season_from_slice(&t_refs);
            let cand_season = crate::api::catalog::extract_season_number(Some(&c.title), Some(&c.title_en));
            if target_season != cand_season {
                score -= 500;
            }
            if let (Some(y1), Some(y2)) = (year, c.year) {
                let diff = y1.abs_diff(y2);
                score += match diff {
                    0 => 45,
                    1 => 10,
                    _ => -25,
                };
            }
            let c_is_ova = c.kind.eq_ignore_ascii_case("ova")
                || c.kind.eq_ignore_ascii_case("special")
                || n_en.contains("ova");
            if c_is_ova != want_ova {
                score -= 40;
            }
            if want_dub && c.locales.iter().any(|l| l.to_lowercase().starts_with("en")) {
                score += 20;
            }
            (c.clone(), score)
        })
        .collect();
    scored.sort_by(|a, b| b.1.cmp(&a.1));
    scored
}

async fn get_json(url: &str) -> Option<Value> {
    let resp = http_client()
        .get(url)
        .header("Accept", "application/json")
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    resp.json::<Value>().await.ok()
}

async fn fetch_m3u8(url: &str) -> Option<String> {
    let resp = http_client()
        .get(url)
        .header("Referer", REFERER)
        .header("Origin", REFERER.trim_end_matches('/'))
        .send()
        .await
        .ok()?;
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

async fn find_episode_slug(slug: &str, episode: u32, want_dub: bool) -> Option<String> {
    if let Some(info) = get_json(&format!("{BASE}/api/show/{slug}")).await {
        if info.get("type").and_then(|v| v.as_str()) == Some("movie") {
            let watch_uri = info.get("watch_uri").and_then(|v| v.as_str()).unwrap_or("");
            if let Some(pos) = watch_uri.find("ep-") {
                let tail = &watch_uri[pos..];
                let end = tail
                    .find(|c: char| !c.is_ascii_alphanumeric() && c != '-')
                    .unwrap_or(tail.len());
                return Some(tail[..end].to_string());
            }
        }
    }
    let langs = if want_dub {
        ["en-US", "ja-JP"]
    } else {
        ["ja-JP", "en-US"]
    };
    for lang in langs {
        let Some(page) =
            get_json(&format!("{BASE}/api/show/{slug}/episodes?ep={episode}&lang={lang}")).await
        else {
            continue;
        };
        let Some(arr) = page.get("result").and_then(|v| v.as_array()) else {
            continue;
        };
        for el in arr {
            if el.get("episode_number").and_then(|v| v.as_u64()) == Some(episode as u64) {
                if let Some(ep_slug) = el.get("slug").and_then(|v| v.as_str()) {
                    if !ep_slug.is_empty() {
                        return Some(format!("ep-{episode}-{ep_slug}"));
                    }
                }
            }
        }
    }
    None
}

/// Direct KickAssAnime (kaa.al) stream lookup — zero proxy, zero Cloudflare, multi-audio ENG + JP HLS.
pub async fn get_stream(
    title_en: &str,
    title_ru: &str,
    year: Option<u32>,
    episode: u32,
    want_dub: bool,
) -> Result<EngStream, String> {
    let mut targets = Vec::new();
    if !title_en.trim().is_empty() {
        targets.push(title_en.trim().to_string());
    }
    let mut pool: HashMap<String, KaaCandidate> = HashMap::new();
    for q in expand_variants(title_en).into_iter().take(4) {
        for cand in fsearch(&q).await {
            pool.entry(cand.slug.clone()).or_insert(cand);
        }
        if pool.len() >= 10 {
            break;
        }
    }

    let cands: Vec<KaaCandidate> = pool.into_values().collect();
    let ranked = rank_candidates(&cands, &targets, title_ru, year, want_dub);
    let slugs: Vec<String> = ranked
        .into_iter()
        .filter(|(_, s)| *s >= 25)
        .take(2)
        .map(|(c, _)| c.slug)
        .collect();

    if slugs.is_empty() {
        return Err("Аниме не найдено на KickAssAnime (KAA)".to_string());
    }

    let mut last_err = format!("Серия {episode} не найдена на KAA");
    for slug in slugs {
        let Some(full_ep_slug) = find_episode_slug(&slug, episode, want_dub).await else {
            last_err = format!("Серия {episode} не найдена на KAA");
            continue;
        };
        let Some(ep_data) =
            get_json(&format!("{BASE}/api/show/{slug}/episode/{full_ep_slug}")).await
        else {
            last_err = format!("Серверы KAA для серии {episode} не найдены");
            continue;
        };
        let Some(servers) = ep_data.get("servers").and_then(|v| v.as_array()) else {
            continue;
        };
        for el in servers {
            let Some(src) = el.get("src").and_then(|v| v.as_str()) else {
                continue;
            };
            let id = src
                .split(['?', '&'])
                .find_map(|p| p.strip_prefix("id="))
                .unwrap_or("");
            if id.is_empty() {
                continue;
            }
            let m3u8_url = format!("{HLS_BASE}/{id}/master.m3u8");
            let Some(m3u8_text) = fetch_m3u8(&m3u8_url).await else {
                continue;
            };
            let (audio_tracks, qualities) = anizone::parse_master_audio_and_qualities(&m3u8_text);
            return Ok(EngStream {
                slug: format!("kaa:{slug}"),
                ep_slug: full_ep_slug,
                master_url: m3u8_url,
                referer: REFERER.to_string(),
                audio_tracks,
                qualities,
                subtitles: Vec::new(),
                opening: None,
                ending: None,
            });
        }
        last_err = format!("Не удалось получить рабочий HLS с KAA для серии {episode}");
    }
    Err(last_err)
}
