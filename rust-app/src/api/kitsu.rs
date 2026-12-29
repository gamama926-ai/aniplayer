use crate::api::{http_client, title_similarity};
use serde::Deserialize;

const KITSU_BASE: &str = "https://kitsu.io/api/edge";

#[derive(Deserialize)]
struct KitsuResp {
    data: Option<Vec<KitsuItem>>,
}

#[derive(Deserialize)]
struct KitsuItem {
    attributes: KitsuAttrs,
}

#[derive(Deserialize)]
struct KitsuTitles {
    en: Option<String>,
    en_jp: Option<String>,
    ja_jp: Option<String>,
}

#[derive(Deserialize)]
struct KitsuAttrs {
    #[serde(rename = "canonicalTitle")]
    canonical_title: Option<String>,
    titles: Option<KitsuTitles>,
    #[serde(rename = "abbreviatedTitles")]
    abbreviated_titles: Option<Vec<String>>,
    #[serde(rename = "startDate")]
    start_date: Option<String>,
    #[serde(rename = "episodeCount")]
    episode_count: Option<u32>,
    subtype: Option<String>,
}

#[derive(Debug, Clone)]
pub struct KitsuMatch {
    pub title_en: Option<String>,
    pub title_romaji: Option<String>,
    pub title_native: Option<String>,
    pub synonyms: Vec<String>,
    pub episodes: Option<u32>,
}

fn parse_year(date: Option<&str>) -> Option<u32> {
    date?.get(0..4)?.parse::<u32>().ok()
}

pub async fn search_best(
    query: &str,
    expected_year: Option<u32>,
    expected_type: Option<&str>,
) -> Result<Option<KitsuMatch>, String> {
    let q = query.trim();
    if q.is_empty() {
        return Ok(None);
    }
    let url = format!(
        "{KITSU_BASE}/anime?filter%5Btext%5D={}&page%5Blimit%5D=6",
        urlencoding::encode(q)
    );
    let resp: KitsuResp = http_client()
        .get(&url)
        .header("Accept", "application/vnd.api+json")
        .send()
        .await
        .map_err(|e| e.to_string())?
        .json()
        .await
        .map_err(|e| e.to_string())?;

    let items = resp.data.unwrap_or_default();
    let exp_is_tv = expected_type
        .map(|t| t.eq_ignore_ascii_case("tv"))
        .unwrap_or(false);

    let mut best: Option<(f32, KitsuMatch)> = None;
    for item in items {
        let a = item.attributes;
        let yr = parse_year(a.start_date.as_deref());
        let t_en = a.titles.as_ref().and_then(|t| t.en.clone()).filter(|s| !s.trim().is_empty());
        let t_rom = a
            .titles
            .as_ref()
            .and_then(|t| t.en_jp.clone())
            .or(a.canonical_title.clone())
            .filter(|s| !s.trim().is_empty());
        let t_nat = a.titles.as_ref().and_then(|t| t.ja_jp.clone()).filter(|s| !s.trim().is_empty());
        let syns: Vec<String> = a
            .abbreviated_titles
            .unwrap_or_default()
            .into_iter()
            .filter(|s| !s.trim().is_empty())
            .collect();

        let mut score = 0.0f32;
        for cand in [t_en.as_deref(), t_rom.as_deref(), a.canonical_title.as_deref()]
            .into_iter()
            .flatten()
            .chain(syns.iter().map(|s| s.as_str()))
        {
            score = score.max(title_similarity(q, cand));
        }
        if let (Some(ey), Some(cy)) = (expected_year, yr) {
            if ey == cy {
                score += 0.16;
            } else if ey.abs_diff(cy) == 1 {
                score += 0.06;
            } else {
                score -= 0.20;
            }
        }
        if exp_is_tv {
            if let Some(ref st) = a.subtype {
                if st.eq_ignore_ascii_case("tv") {
                    score += 0.06;
                } else if st.eq_ignore_ascii_case("ova") || st.eq_ignore_ascii_case("special") {
                    score -= 0.18;
                }
            }
        }

        let km = KitsuMatch {
            title_en: t_en,
            title_romaji: t_rom,
            title_native: t_nat,
            synonyms: syns,
            episodes: a.episode_count,
        };
        if best.as_ref().map(|(s, _)| score > *s).unwrap_or(true) {
            best = Some((score, km));
        }
    }

    Ok(best.and_then(|(s, m)| if s >= 0.55 { Some(m) } else { None }))
}

pub async fn check_health() -> bool {
    let url = format!("{KITSU_BASE}/anime?page%5Blimit%5D=1");
    http_client()
        .get(&url)
        .header("Accept", "application/vnd.api+json")
        .send()
        .await
        .map(|r| r.status().is_success())
        .unwrap_or(false)
}
