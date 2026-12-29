use crate::api::http_client;
use crate::models::CatalogCard;
use regex::Regex;
use serde::Deserialize;
use std::sync::OnceLock;

const BASE_URL: &str = "https://shikimori.io/api";
const ASSET_HOST: &str = "https://shikimori.io";
const SHIKI_UA: &str = "AnimePlayerLocal/1.0";

#[derive(Deserialize)]
struct RawImage {
    original: Option<String>,
    preview: Option<String>,
}

#[derive(Deserialize)]
struct RawGenre {
    russian: Option<String>,
    name: Option<String>,
}

#[derive(Deserialize)]
struct RawShiki {
    id: u64,
    name: String,
    russian: Option<String>,
    image: Option<RawImage>,
    kind: Option<String>,
    score: Option<serde_json::Value>,
    episodes: Option<u32>,
    episodes_aired: Option<u32>,
    aired_on: Option<String>,
    description: Option<String>,
    genres: Option<Vec<RawGenre>>,
}

pub struct ShikimoriDetail {
    pub id: u64,
    pub title_en: String,
    pub title_ru: Option<String>,
    pub poster: Option<String>,
    pub year: Option<u32>,
    pub anime_type: Option<String>,
    pub rating: Option<f32>,
    pub description: Option<String>,
    pub genres: Vec<String>,
}

fn abs_img(p: Option<&str>) -> Option<String> {
    let s = p?.trim();
    if s.is_empty() {
        return None;
    }
    if s.starts_with("http://") || s.starts_with("https://") {
        Some(s.to_string())
    } else if s.starts_with('/') {
        Some(format!("{ASSET_HOST}{s}"))
    } else {
        Some(format!("{ASSET_HOST}/{s}"))
    }
}

fn clean_bbcode(s: Option<String>) -> Option<String> {
    static RE_INNER: OnceLock<Regex> = OnceLock::new();
    static RE_TAG: OnceLock<Regex> = OnceLock::new();
    let re_inner = RE_INNER.get_or_init(|| {
        Regex::new(r"\[(?:character|anime|url)[^\]]*\](.*?)\[/(?:character|anime|url)\]").unwrap()
    });
    let re_tag = RE_TAG.get_or_init(|| Regex::new(r"\[/?[a-z]+(?:=[^\]]*)?\]").unwrap());

    s.map(|t| {
        let a = re_inner.replace_all(&t, "$1");
        re_tag.replace_all(&a, "").trim().to_string()
    })
    .filter(|t| !t.is_empty())
}

fn parse_score(v: &Option<serde_json::Value>) -> Option<f32> {
    let num = match v {
        Some(serde_json::Value::String(s)) => s.parse::<f32>().ok()?,
        Some(serde_json::Value::Number(n)) => n.as_f64()? as f32,
        _ => return None,
    };
    if num > 0.0 {
        Some((num * 10.0).round() / 10.0)
    } else {
        None
    }
}

fn parse_year(s: Option<&str>) -> Option<u32> {
    s?.get(0..4)?.parse::<u32>().ok()
}

fn map_card(r: &RawShiki) -> CatalogCard {
    let poster = abs_img(
        r.image
            .as_ref()
            .and_then(|i| i.original.as_deref().or(i.preview.as_deref())),
    );
    CatalogCard {
        mal_id: Some(r.id),
        title_ru: r.russian.clone().filter(|s| !s.is_empty()),
        title_en: Some(r.name.clone()),
        title_romaji: Some(r.name.clone()),
        poster,
        year: parse_year(r.aired_on.as_deref()),
        anime_type: r.kind.as_deref().map(|k| k.to_uppercase()),
        rating: parse_score(&r.score),
        episodes_count: r.episodes.filter(|&n| n > 0).or(r.episodes_aired.filter(|&n| n > 0)),
        ..Default::default()
    }
}

pub async fn search(query: &str, limit: usize) -> Result<Vec<CatalogCard>, String> {
    let q = query.trim();
    if q.is_empty() {
        return Ok(Vec::new());
    }
    let url = format!(
        "{BASE_URL}/animes?search={}&limit={limit}&order=popularity",
        urlencoding::encode(q)
    );
    let list: Vec<RawShiki> = http_client()
        .get(&url)
        .header("User-Agent", SHIKI_UA)
        .send()
        .await
        .map_err(|e| e.to_string())?
        .json()
        .await
        .map_err(|e| e.to_string())?;
    Ok(list.iter().map(map_card).collect())
}

pub async fn get_by_id(id: u64) -> Result<Option<ShikimoriDetail>, String> {
    let url = format!("{BASE_URL}/animes/{id}");
    let raw: RawShiki = http_client()
        .get(&url)
        .header("User-Agent", SHIKI_UA)
        .send()
        .await
        .map_err(|e| e.to_string())?
        .json()
        .await
        .map_err(|e| e.to_string())?;

    Ok(Some(ShikimoriDetail {
        id: raw.id,
        title_en: raw.name,
        title_ru: raw.russian.filter(|s| !s.is_empty()),
        poster: abs_img(
            raw.image
                .as_ref()
                .and_then(|i| i.original.as_deref().or(i.preview.as_deref())),
        ),
        year: parse_year(raw.aired_on.as_deref()),
        anime_type: raw.kind.map(|k| k.to_uppercase()),
        rating: parse_score(&raw.score),
        description: clean_bbcode(raw.description),
        genres: raw
            .genres
            .unwrap_or_default()
            .into_iter()
            .filter_map(|g| g.russian.or(g.name))
            .collect(),
    }))
}

pub async fn check_health() -> bool {
    search("naruto", 1).await.map(|v| !v.is_empty()).unwrap_or(false)
}
