use crate::api::http_client;
use serde::Deserialize;
use serde_json::json;

const ANILIST_ENDPOINT: &str = "https://graphql.anilist.co";
const SHIKIMORI_BASE: &str = "https://shikimori.io/api";
const SHIKI_UA: &str = "AnimePlayerLocal/1.0";

#[derive(Deserialize)]
struct AniListViewer {
    name: String,
}

#[derive(Deserialize)]
struct AniListViewerData {
    #[serde(rename = "Viewer")]
    viewer: Option<AniListViewer>,
}

#[derive(Deserialize)]
struct GqlResp<T> {
    data: Option<T>,
}

pub async fn verify_anilist_token(token: &str) -> Result<String, String> {
    let tok = token.trim();
    if tok.is_empty() {
        return Err("Токен пуст".to_string());
    }
    let body = json!({ "query": "query { Viewer { name } }" });
    let resp = http_client()
        .post(ANILIST_ENDPOINT)
        .bearer_auth(tok)
        .json(&body)
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {}", resp.status().as_u16()));
    }
    let parsed: GqlResp<AniListViewerData> = resp.json().await.map_err(|e| e.to_string())?;
    parsed
        .data
        .and_then(|d| d.viewer)
        .map(|v| v.name)
        .ok_or_else(|| "Неверный токен AniList".to_string())
}

pub async fn sync_anilist(
    token: &str,
    anilist_id: u64,
    episode: u32,
    completed: bool,
) -> Result<(), String> {
    let tok = token.trim();
    if tok.is_empty() {
        return Ok(());
    }
    let status = if completed { "COMPLETED" } else { "CURRENT" };
    let body = json!({
        "query": "mutation ($mediaId: Int, $progress: Int, $status: MediaListStatus) { SaveMediaListEntry(mediaId: $mediaId, progress: $progress, status: $status) { id progress status } }",
        "variables": {
            "mediaId": anilist_id,
            "progress": episode,
            "status": status
        }
    });
    let resp = http_client()
        .post(ANILIST_ENDPOINT)
        .bearer_auth(tok)
        .json(&body)
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("AniList sync HTTP {}", resp.status().as_u16()));
    }
    Ok(())
}

#[derive(Deserialize)]
struct ShikiWhoami {
    id: u64,
    nickname: String,
}

async fn shiki_whoami(token: &str) -> Result<ShikiWhoami, String> {
    let resp = http_client()
        .get(format!("{SHIKIMORI_BASE}/users/whoami"))
        .header("User-Agent", SHIKI_UA)
        .bearer_auth(token)
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {}", resp.status().as_u16()));
    }
    resp.json().await.map_err(|e| e.to_string())
}

pub async fn verify_shikimori_token(token: &str) -> Result<String, String> {
    let tok = token.trim();
    if tok.is_empty() {
        return Err("Токен пуст".to_string());
    }
    let me = shiki_whoami(tok).await?;
    Ok(me.nickname)
}

pub async fn sync_shikimori(
    token: &str,
    mal_id: u64,
    episode: u32,
    completed: bool,
) -> Result<(), String> {
    let tok = token.trim();
    if tok.is_empty() {
        return Ok(());
    }
    let me = shiki_whoami(tok).await?;
    let status = if completed { "completed" } else { "watching" };
    let body = json!({
        "user_rate": {
            "user_id": me.id,
            "target_id": mal_id,
            "target_type": "Anime",
            "status": status,
            "episodes": episode
        }
    });
    let resp = http_client()
        .post(format!("{SHIKIMORI_BASE}/v2/user_rates"))
        .header("User-Agent", SHIKI_UA)
        .bearer_auth(tok)
        .json(&body)
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("Shikimori sync HTTP {}", resp.status().as_u16()));
    }
    Ok(())
}
