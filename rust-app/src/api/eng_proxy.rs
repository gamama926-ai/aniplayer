use crate::api::{anizone, http_client};
use crate::models::{EngStream, SubtitleItem};
use serde_json::Value;

const PROVIDERS: &[&str] = &["kaa", "anizone", "anihq", "anikoto", "animesalt"];

pub fn configured_proxy_url() -> Option<String> {
    if let Ok(v) = std::env::var("ANIPLAYER_ENG_PROXY") {
        let trimmed = v.trim().trim_end_matches('/').to_string();
        if !trimmed.is_empty() {
            return Some(trimmed);
        }
    }
    // Auto-detect local Anivexa proxy running on default port 4044
    Some("http://127.0.0.1:4044".to_string())
}

async fn fetch_playable_m3u8(url: &str, referer: &str) -> Option<String> {
    let mut req = http_client().get(url);
    if !referer.is_empty() {
        req = req.header("Referer", referer);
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

/// Fetches a playable ENG Dub / Sub HLS stream via an Anivexa-API proxy instance,
/// validating that the returned master.m3u8 is plaintext #EXTM3U (skipping Cloudflare/XOR hosts).
pub async fn get_stream(
    proxy_base: &str,
    anilist_id: u64,
    episode: u32,
    want_dub: bool,
) -> Result<EngStream, String> {
    let base = proxy_base.trim().trim_end_matches('/');
    if base.is_empty() {
        return Err("URL ENG-прокси не задан".to_string());
    }
    let audio = if want_dub { "dub" } else { "sub" };
    let mut last_err = String::new();

    for &provider in PROVIDERS {
        let url = format!("{base}/watch/{provider}/{anilist_id}/{audio}/{provider}-{episode}");
        let resp = match http_client().get(&url).send().await {
            Ok(r) if r.status().is_success() => r,
            Ok(r) => {
                last_err = format!("{provider}: HTTP {}", r.status());
                continue;
            }
            Err(e) => {
                last_err = format!("{provider}: {e}");
                continue;
            }
        };
        let Ok(root) = resp.json::<Value>().await else {
            continue;
        };
        let Some(streams) = root.get("streams").and_then(|v| v.as_array()) else {
            continue;
        };
        for st in streams {
            // Skip FlixCloud XOR-encrypted manifests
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
            let subtitles = st
                .get("subtitles")
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|s| {
                            let s_url = s.get("url")?.as_str()?.to_string();
                            let lang = s
                                .get("language")
                                .or_else(|| s.get("lang"))
                                .and_then(|v| v.as_str())
                                .unwrap_or("en")
                                .to_string();
                            let is_default =
                                s.get("default").and_then(|v| v.as_bool()).unwrap_or(false);
                            Some(SubtitleItem {
                                title: lang.clone(),
                                language: lang,
                                is_default,
                                is_forced: false,
                                url: s_url,
                            })
                        })
                        .collect()
                })
                .unwrap_or_default();

            return Ok(EngStream {
                slug: format!("proxy:{provider}:{anilist_id}"),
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

    Err(if last_err.is_empty() {
        format!("ENG-прокси не нашёл рабочий HLS для серии {episode}")
    } else {
        format!("ENG-прокси: {last_err}")
    })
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
