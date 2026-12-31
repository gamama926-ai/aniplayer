use crate::api::http_client;
use crate::cache;
use crate::models::{
    CatalogCard, CatalogFilter, CatalogPage, GenreItem, RelatedItem, RuEpisode, TimeRange,
};
use serde::Deserialize;

const BASE_URL: &str = "https://anilibria.top/api/v1";
const ASSET_HOST: &str = "https://anilibria.top";

#[derive(Deserialize)]
struct RawPoster {
    src: Option<String>,
    preview: Option<String>,
    thumbnail: Option<String>,
    optimized: Option<RawPosterOpt>,
}

#[derive(Deserialize)]
struct RawPosterOpt {
    src: Option<String>,
    preview: Option<String>,
    thumbnail: Option<String>,
}

#[derive(Deserialize)]
struct RawName {
    main: Option<String>,
    english: Option<String>,
}

#[derive(Deserialize)]
struct RawType {
    value: Option<String>,
    description: Option<String>,
}

#[derive(Deserialize)]
struct RawExternal {
    id: Option<u64>,
    rating: Option<f32>,
}

#[derive(Deserialize)]
struct RawRating {
    average: Option<f32>,
}

#[derive(Deserialize)]
struct RawGenre {
    name: Option<String>,
}

#[derive(Deserialize)]
struct RawTimeRange {
    start: Option<f64>,
    stop: Option<f64>,
}

#[derive(Deserialize)]
struct RawEpisode {
    ordinal: Option<f64>,
    sort_order: Option<f64>,
    name: Option<String>,
    preview: Option<RawPoster>,
    opening: Option<RawTimeRange>,
    ending: Option<RawTimeRange>,
    hls_1080: Option<String>,
    hls_720: Option<String>,
    hls_480: Option<String>,
}

#[derive(Deserialize)]
struct RawRelease {
    id: u64,
    #[serde(rename = "type")]
    kind: Option<RawType>,
    year: Option<u32>,
    name: Option<RawName>,
    shikimori: Option<RawExternal>,
    mal: Option<RawExternal>,
    rating: Option<RawRating>,
    poster: Option<RawPoster>,
    description: Option<String>,
    episodes_total: Option<u32>,
    genres: Option<Vec<RawGenre>>,
    episodes: Option<Vec<RawEpisode>>,
}

#[derive(Deserialize)]
struct RawPagination {
    current_page: Option<u32>,
    total_pages: Option<u32>,
}

#[derive(Deserialize)]
struct RawCatalogMeta {
    pagination: Option<RawPagination>,
}

#[derive(Deserialize)]
struct RawCatalogResp {
    data: Vec<RawRelease>,
    meta: Option<RawCatalogMeta>,
}

#[derive(Deserialize)]
struct RawFranchiseRelease {
    release_id: Option<u64>,
    release: Option<RawRelease>,
}

#[derive(Deserialize)]
struct RawFranchise {
    franchise_releases: Option<Vec<RawFranchiseRelease>>,
}

pub struct AniLibertyFull {
    pub id: u64,
    pub mal_id: Option<u64>,
    pub title_ru: String,
    pub title_en: Option<String>,
    pub poster: Option<String>,
    pub year: Option<u32>,
    pub anime_type: Option<String>,
    pub rating: Option<f32>,
    pub description: Option<String>,
    pub genres: Vec<String>,
    pub episodes: Vec<RuEpisode>,
}

fn abs_asset(p: Option<&str>) -> Option<String> {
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

fn map_time_range(raw: Option<RawTimeRange>) -> Option<TimeRange> {
    let r = raw?;
    let start = r.start?;
    let stop = r.stop?;
    if stop > start {
        Some(TimeRange { start, stop })
    } else {
        None
    }
}

fn map_card(r: &RawRelease) -> CatalogCard {
    let poster_path = r.poster.as_ref().and_then(|p| {
        p.optimized
            .as_ref()
            .and_then(|o| o.src.as_deref().or(o.preview.as_deref()))
            .or(p.src.as_deref())
            .or(p.preview.as_deref())
    });
    let rating = r
        .shikimori
        .as_ref()
        .and_then(|s| s.rating)
        .or_else(|| r.mal.as_ref().and_then(|m| m.rating))
        .or_else(|| r.rating.as_ref().and_then(|a| a.average))
        .filter(|&x| x > 0.0)
        .map(|x| (x * 10.0).round() / 10.0);

    let mal_id = r
        .mal
        .as_ref()
        .and_then(|m| m.id)
        .or_else(|| r.shikimori.as_ref().and_then(|s| s.id));

    CatalogCard {
        mal_id,
        aniliberty_id: Some(r.id),
        title_ru: r
            .name
            .as_ref()
            .and_then(|n| n.main.clone().or_else(|| n.english.clone())),
        title_en: r.name.as_ref().and_then(|n| n.english.clone()),
        title_romaji: r.name.as_ref().and_then(|n| n.english.clone()),
        poster: abs_asset(poster_path),
        year: r.year,
        anime_type: r
            .kind
            .as_ref()
            .and_then(|k| k.value.clone().or_else(|| k.description.clone())),
        rating,
        episodes_count: r
            .episodes
            .as_ref()
            .map(|e| e.len() as u32)
            .filter(|&n| n > 0)
            .or(r.episodes_total),
        has_aniliberty: true,
        ..Default::default()
    }
}

pub async fn get_latest(limit: usize) -> Result<Vec<CatalogCard>, String> {
    let url = format!("{BASE_URL}/anime/releases/latest?limit={limit}");
    let list: Vec<RawRelease> = http_client()
        .get(&url)
        .send()
        .await
        .map_err(|e| e.to_string())?
        .json()
        .await
        .map_err(|e| e.to_string())?;
    Ok(list.iter().map(map_card).collect())
}

pub async fn search(query: &str) -> Result<Vec<CatalogCard>, String> {
    let q = query.trim();
    if q.is_empty() {
        return Ok(Vec::new());
    }
    let url = format!("{BASE_URL}/app/search/releases?query={}", urlencoding::encode(q));
    let list: Vec<RawRelease> = http_client()
        .get(&url)
        .send()
        .await
        .map_err(|e| e.to_string())?
        .json()
        .await
        .map_err(|e| e.to_string())?;
    Ok(list.iter().map(map_card).collect())
}

pub async fn get_release(id: u64) -> Result<AniLibertyFull, String> {
    let url = format!("{BASE_URL}/anime/releases/{id}");
    let raw: RawRelease = http_client()
        .get(&url)
        .send()
        .await
        .map_err(|e| e.to_string())?
        .json()
        .await
        .map_err(|e| e.to_string())?;

    let card = map_card(&raw);
    let mut episodes: Vec<RuEpisode> = raw
        .episodes
        .unwrap_or_default()
        .into_iter()
        .filter(|e| e.hls_1080.is_some() || e.hls_720.is_some() || e.hls_480.is_some())
        .map(|e| {
            let preview_path = e.preview.as_ref().and_then(|p| {
                p.optimized
                    .as_ref()
                    .and_then(|o| {
                        o.thumbnail
                            .as_deref()
                            .or(o.preview.as_deref())
                            .or(o.src.as_deref())
                    })
                    .or(p.thumbnail.as_deref())
                    .or(p.preview.as_deref())
                    .or(p.src.as_deref())
            });
            let ord_raw = e.ordinal.or(e.sort_order).unwrap_or(1.0);
            let ord = ord_raw.round().max(1.0) as u32;
            RuEpisode {
                ordinal: ord,
                name: e.name,
                preview: abs_asset(preview_path),
                opening: map_time_range(e.opening),
                ending: map_time_range(e.ending),
                hls_1080: e.hls_1080,
                hls_720: e.hls_720,
                hls_480: e.hls_480,
            }
        })
        .collect();
    episodes.sort_by_key(|e| e.ordinal);

    Ok(AniLibertyFull {
        id: raw.id,
        mal_id: card.mal_id,
        title_ru: card.title_ru.unwrap_or_else(|| "Без названия".to_string()),
        title_en: card.title_en,
        poster: card.poster,
        year: card.year,
        anime_type: card.anime_type,
        rating: card.rating,
        description: raw.description,
        genres: raw
            .genres
            .unwrap_or_default()
            .into_iter()
            .filter_map(|g| g.name)
            .collect(),
        episodes,
    })
}

pub async fn get_genres() -> Result<Vec<GenreItem>, String> {
    if let Some(cached) = cache::load_json_cache::<Vec<GenreItem>>("genres", 86400) {
        if !cached.is_empty() {
            return Ok(cached);
        }
    }
    let url = format!("{BASE_URL}/anime/catalog/references/genres");
    let mut list: Vec<GenreItem> = http_client()
        .get(&url)
        .send()
        .await
        .map_err(|e| e.to_string())?
        .json()
        .await
        .map_err(|e| e.to_string())?;
    list.sort_by(|a, b| a.name.cmp(&b.name));
    cache::save_json_cache("genres", &list);
    Ok(list)
}

pub async fn get_catalog(filter: &CatalogFilter) -> Result<CatalogPage, String> {
    let mut url = format!(
        "{BASE_URL}/anime/catalog/releases?limit=24&page={}",
        filter.page.max(1)
    );
    if !filter.sorting.is_empty() {
        url.push_str(&format!("&f[sorting]={}", urlencoding::encode(&filter.sorting)));
    }
    if let Some(gid) = filter.genre_id {
        url.push_str(&format!("&f[genres]={gid}"));
    }
    if let Some(ref kind) = filter.anime_type {
        if !kind.is_empty() {
            url.push_str(&format!("&f[types]={}", urlencoding::encode(kind)));
        }
    }
    if let Some(year) = filter.year {
        url.push_str(&format!(
            "&f[years][from_year]={year}&f[years][to_year]={year}"
        ));
    }
    let resp: RawCatalogResp = http_client()
        .get(&url)
        .send()
        .await
        .map_err(|e| e.to_string())?
        .json()
        .await
        .map_err(|e| e.to_string())?;
    let page = resp
        .meta
        .as_ref()
        .and_then(|m| m.pagination.as_ref())
        .and_then(|p| p.current_page)
        .unwrap_or(filter.page.max(1));
    let total_pages = resp
        .meta
        .as_ref()
        .and_then(|m| m.pagination.as_ref())
        .and_then(|p| p.total_pages)
        .unwrap_or(1)
        .max(1);
    Ok(CatalogPage {
        items: resp.data.iter().map(map_card).collect(),
        page,
        total_pages,
    })
}

pub async fn get_franchise_by_release(release_id: u64) -> Result<Vec<RelatedItem>, String> {
    let url = format!("{BASE_URL}/anime/franchises/release/{release_id}");
    let list: Vec<RawFranchise> = http_client()
        .get(&url)
        .send()
        .await
        .map_err(|e| e.to_string())?
        .json()
        .await
        .map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for fr in list {
        for entry in fr.franchise_releases.unwrap_or_default() {
            let Some(rel) = entry.release else {
                continue;
            };
            if entry.release_id == Some(release_id) || rel.id == release_id {
                continue;
            }
            out.push(RelatedItem {
                relation: "Франшиза".to_string(),
                card: map_card(&rel),
            });
        }
    }
    Ok(out)
}

pub async fn get_random() -> Result<CatalogCard, String> {
    let url = format!("{BASE_URL}/anime/releases/random?limit=1");
    let list: Vec<RawRelease> = http_client()
        .get(&url)
        .send()
        .await
        .map_err(|e| e.to_string())?
        .json()
        .await
        .map_err(|e| e.to_string())?;
    list.first()
        .map(map_card)
        .ok_or_else(|| "Не удалось получить случайное аниме".to_string())
}

pub async fn get_release_episode_count(id: u64) -> Result<u32, String> {
    let full = get_release(id).await?;
    Ok(full.episodes.len() as u32)
}

pub async fn check_health() -> bool {
    get_latest(1).await.map(|v| !v.is_empty()).unwrap_or(false)
}
