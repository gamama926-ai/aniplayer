use crate::api::http_client;
use crate::models::{CatalogCard, RelatedItem};
use regex::Regex;
use serde::Deserialize;
use serde_json::json;
use std::sync::OnceLock;

const ENDPOINT: &str = "https://graphql.anilist.co";

const MEDIA_FIELDS: &str = "
  id
  idMal
  title { romaji english native }
  synonyms
  coverImage { extraLarge large }
  seasonYear
  format
  episodes
  averageScore
  genres
  description(asHtml: false)
";

#[derive(Deserialize)]
struct Title {
    romaji: Option<String>,
    english: Option<String>,
    native: Option<String>,
}

#[derive(Deserialize)]
struct Cover {
    #[serde(rename = "extraLarge")]
    extra_large: Option<String>,
    large: Option<String>,
}

#[derive(Deserialize)]
struct RawMedia {
    id: u64,
    #[serde(rename = "idMal")]
    id_mal: Option<u64>,
    #[serde(rename = "type")]
    media_type: Option<String>,
    title: Option<Title>,
    synonyms: Option<Vec<String>>,
    #[serde(rename = "coverImage")]
    cover_image: Option<Cover>,
    #[serde(rename = "seasonYear")]
    season_year: Option<u32>,
    format: Option<String>,
    episodes: Option<u32>,
    #[serde(rename = "averageScore")]
    average_score: Option<f32>,
    genres: Option<Vec<String>>,
    description: Option<String>,
}

#[derive(Deserialize)]
struct RawRelEdge {
    #[serde(rename = "relationType")]
    relation_type: Option<String>,
    node: Option<RawMedia>,
}

#[derive(Deserialize)]
struct RawRelations {
    edges: Option<Vec<RawRelEdge>>,
}

#[derive(Deserialize)]
struct RawRecNode {
    #[serde(rename = "mediaRecommendation")]
    media_recommendation: Option<RawMedia>,
}

#[derive(Deserialize)]
struct RawRecommendations {
    nodes: Option<Vec<RawRecNode>>,
}

#[derive(Deserialize)]
struct RawRelatedMedia {
    relations: Option<RawRelations>,
    recommendations: Option<RawRecommendations>,
}

#[derive(Deserialize)]
struct RelatedWrap {
    #[serde(rename = "Media")]
    media: Option<RawRelatedMedia>,
}

#[derive(Deserialize)]
struct PageWrap {
    #[serde(rename = "Page")]
    page: MediaList,
}

#[derive(Deserialize)]
struct MediaList {
    media: Vec<RawMedia>,
}

#[derive(Deserialize)]
struct SingleWrap {
    #[serde(rename = "Media")]
    media: Option<RawMedia>,
}

#[derive(Deserialize)]
struct GqlResp<T> {
    data: T,
}

pub struct AniListDetail {
    pub id: u64,
    pub id_mal: Option<u64>,
    pub title_romaji: Option<String>,
    pub title_en: Option<String>,
    pub title_native: Option<String>,
    pub synonyms: Vec<String>,
    pub poster: Option<String>,
    pub year: Option<u32>,
    pub format: Option<String>,
    pub episodes: Option<u32>,
    pub rating: Option<f32>,
    pub genres: Vec<String>,
    pub description: Option<String>,
}

fn clean_desc(s: Option<String>) -> Option<String> {
    static RE_HTML: OnceLock<Regex> = OnceLock::new();
    let re = RE_HTML.get_or_init(|| Regex::new(r"<[^>]+>").unwrap());
    s.map(|t| re.replace_all(&t, "").trim().to_string()).filter(|t| !t.is_empty())
}

fn map_card(m: &RawMedia) -> CatalogCard {
    CatalogCard {
        mal_id: m.id_mal,
        anilist_id: Some(m.id),
        title_en: m.title.as_ref().and_then(|t| t.english.clone().or_else(|| t.romaji.clone())),
        title_romaji: m.title.as_ref().and_then(|t| t.romaji.clone()),
        poster: m.cover_image.as_ref().and_then(|c| c.extra_large.clone().or_else(|| c.large.clone())),
        year: m.season_year,
        anime_type: m.format.clone(),
        rating: m.average_score.filter(|&x| x > 0.0).map(|x| (x).round() / 10.0),
        episodes_count: m.episodes,
        ..Default::default()
    }
}

fn map_detail(m: RawMedia) -> AniListDetail {
    AniListDetail {
        id: m.id,
        id_mal: m.id_mal,
        title_romaji: m.title.as_ref().and_then(|t| t.romaji.clone()),
        title_en: m.title.as_ref().and_then(|t| t.english.clone()),
        title_native: m.title.as_ref().and_then(|t| t.native.clone()),
        synonyms: m.synonyms.unwrap_or_default(),
        poster: m.cover_image.as_ref().and_then(|c| c.extra_large.clone().or_else(|| c.large.clone())),
        year: m.season_year,
        format: m.format,
        episodes: m.episodes,
        rating: m.average_score.filter(|&x| x > 0.0).map(|x| (x).round() / 10.0),
        genres: m.genres.unwrap_or_default(),
        description: clean_desc(m.description),
    }
}

async fn query<T: serde::de::DeserializeOwned>(q: &str, vars: serde_json::Value) -> Result<T, String> {
    let body = json!({ "query": q, "variables": vars });
    let resp: GqlResp<T> = http_client()
        .post(ENDPOINT)
        .json(&body)
        .send()
        .await
        .map_err(|e| e.to_string())?
        .json()
        .await
        .map_err(|e| e.to_string())?;
    Ok(resp.data)
}

pub async fn get_trending(per_page: usize) -> Result<Vec<CatalogCard>, String> {
    let q = format!("query ($perPage: Int) {{ Page(page: 1, perPage: $perPage) {{ media(type: ANIME, sort: TRENDING_DESC) {{ {MEDIA_FIELDS} }} }} }}");
    let data: PageWrap = query(&q, json!({ "perPage": per_page })).await?;
    Ok(data.page.media.iter().map(map_card).collect())
}

pub async fn search(term: &str, per_page: usize) -> Result<Vec<CatalogCard>, String> {
    let q = format!("query ($search: String, $perPage: Int) {{ Page(page: 1, perPage: $perPage) {{ media(search: $search, type: ANIME, sort: POPULARITY_DESC) {{ {MEDIA_FIELDS} }} }} }}");
    let data: PageWrap = query(&q, json!({ "search": term, "perPage": per_page })).await?;
    Ok(data.page.media.iter().map(map_card).collect())
}

pub async fn get_by_mal_id(mal_id: u64) -> Result<Option<AniListDetail>, String> {
    let q = format!("query ($idMal: Int) {{ Media(idMal: $idMal, type: ANIME) {{ {MEDIA_FIELDS} }} }}");
    let data: SingleWrap = query(&q, json!({ "idMal": mal_id })).await?;
    Ok(data.media.map(map_detail))
}

pub async fn get_by_id(id: u64) -> Result<Option<AniListDetail>, String> {
    let q = format!("query ($id: Int) {{ Media(id: $id, type: ANIME) {{ {MEDIA_FIELDS} }} }}");
    let data: SingleWrap = query(&q, json!({ "id": id })).await?;
    Ok(data.media.map(map_detail))
}

pub async fn search_best(
    term: &str,
    expected_year: Option<u32>,
    expected_format: Option<&str>,
) -> Result<Option<AniListDetail>, String> {
    let t = term.trim();
    if t.is_empty() {
        return Ok(None);
    }
    let q = format!(
        "query ($search: String) {{ Page(page: 1, perPage: 6) {{ media(search: $search, type: ANIME) {{ {MEDIA_FIELDS} }} }} }}"
    );
    let data: PageWrap = query(&q, json!({ "search": t })).await?;
    let exp_is_tv = expected_format
        .map(|f| f.eq_ignore_ascii_case("tv"))
        .unwrap_or(false);
    let target_season = crate::api::catalog::extract_season_number(Some(t), Some(t));
    let mut best: Option<(f32, AniListDetail)> = None;
    for raw in data.page.media {
        let d = map_detail(raw);
        let cand_season = crate::api::catalog::extract_season_number(
            d.title_romaji.as_deref(),
            d.title_en.as_deref(),
        );
        if target_season != cand_season {
            continue;
        }
        let mut score = 0.0f32;
        for cand in [
            d.title_en.as_deref(),
            d.title_romaji.as_deref(),
            d.title_native.as_deref(),
        ]
        .into_iter()
        .flatten()
        .chain(d.synonyms.iter().map(|s| s.as_str()))
        {
            score = score.max(crate::api::title_similarity(t, cand));
        }
        if let (Some(ey), Some(cy)) = (expected_year, d.year) {
            if ey == cy {
                score += 0.16;
            } else if ey.abs_diff(cy) == 1 {
                score += 0.06;
            } else {
                score -= 0.20;
            }
        }
        if exp_is_tv {
            if let Some(ref fmt) = d.format {
                if fmt.eq_ignore_ascii_case("tv") {
                    score += 0.06;
                } else if fmt.eq_ignore_ascii_case("ova") || fmt.eq_ignore_ascii_case("special") {
                    score -= 0.18;
                }
            }
        }
        if best.as_ref().map(|(s, _)| score > *s).unwrap_or(true) {
            best = Some((score, d));
        }
    }
    Ok(best.and_then(|(s, d)| if s >= 0.55 { Some(d) } else { None }))
}

fn map_relation_label(rel: &str) -> Option<&'static str> {
    match rel {
        "SEQUEL" => Some("Сиквел"),
        "PREQUEL" => Some("Приквел"),
        "SIDE_STORY" => Some("Ответвление"),
        "SPIN_OFF" => Some("Спин-офф"),
        "ALTERNATIVE" => Some("Альтернатива"),
        "SUMMARY" => Some("Пересказ"),
        "PARENT" => Some("Основная история"),
        "CHARACTER" => Some("Спин-офф"),
        _ => None,
    }
}

pub async fn get_related(
    anilist_id: Option<u64>,
    mal_id: Option<u64>,
) -> Result<Vec<RelatedItem>, String> {
    let (var_decl, arg_expr, vars) = if let Some(id) = anilist_id {
        ("$id: Int", "id: $id", json!({ "id": id }))
    } else if let Some(mid) = mal_id {
        ("$idMal: Int", "idMal: $idMal", json!({ "idMal": mid }))
    } else {
        return Ok(Vec::new());
    };
    let node_fields = "id idMal type title { romaji english } coverImage { large } seasonYear format episodes averageScore";
    let q = format!(
        "query ({var_decl}) {{ Media({arg_expr}, type: ANIME) {{ relations {{ edges {{ relationType node {{ {node_fields} }} }} }} recommendations(perPage: 8, sort: RATING_DESC) {{ nodes {{ mediaRecommendation {{ {node_fields} }} }} }} }} }}"
    );
    let data: RelatedWrap = query(&q, vars).await?;
    let Some(m) = data.media else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    if let Some(rels) = m.relations.and_then(|r| r.edges) {
        for edge in rels {
            let Some(node) = edge.node else {
                continue;
            };
            if node.media_type.as_deref() != Some("ANIME") {
                continue;
            }
            let Some(label) = edge.relation_type.as_deref().and_then(map_relation_label) else {
                continue;
            };
            out.push(RelatedItem {
                relation: label.to_string(),
                card: map_card(&node),
            });
        }
    }
    if let Some(recs) = m.recommendations.and_then(|r| r.nodes) {
        for rn in recs {
            let Some(node) = rn.media_recommendation else {
                continue;
            };
            if node.media_type.as_deref().unwrap_or("ANIME") != "ANIME" {
                continue;
            }
            out.push(RelatedItem {
                relation: "Похожее".to_string(),
                card: map_card(&node),
            });
        }
    }
    Ok(out)
}

pub async fn check_health() -> bool {
    get_trending(1).await.map(|v| !v.is_empty()).unwrap_or(false)
}
