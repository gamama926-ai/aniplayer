use regex::Regex;
use reqwest::blocking::Client;
use std::collections::HashMap;
use std::io::Cursor;
use std::net::{IpAddr, Ipv4Addr};
use std::sync::{Arc, OnceLock};
use std::thread;
use std::time::Duration;
use tiny_http::{Header, Response, Server, StatusCode};
use url::Url;

const UA: &str = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

#[derive(Clone)]
pub struct LocalProxy {
    pub port: u16,
}

impl LocalProxy {
    pub fn start() -> Result<Self, String> {
        let server = Server::http("127.0.0.1:0").map_err(|e| format!("proxy bind failed: {e}"))?;
        let port = server
            .server_addr()
            .to_ip()
            .map(|a| a.port())
            .ok_or_else(|| "proxy missing IP port".to_string())?;

        let client = Client::builder()
            .local_address(IpAddr::V4(Ipv4Addr::UNSPECIFIED))
            .user_agent(UA)
            .timeout(Duration::from_secs(15))
            .build()
            .map_err(|e| format!("proxy client failed: {e}"))?;
        let client = Arc::new(client);

        thread::spawn(move || {
            for req in server.incoming_requests() {
                let c = Arc::clone(&client);
                thread::spawn(move || handle_request(req, port, &c));
            }
        });

        Ok(Self { port })
    }

    pub fn hls_url(
        &self,
        upstream_url: &str,
        referer: Option<&str>,
        audio_index: Option<usize>,
        quality: Option<u32>,
    ) -> String {
        let mut s = format!(
            "http://127.0.0.1:{}/hls/playlist.m3u8?url={}",
            self.port,
            urlencoding::encode(upstream_url)
        );
        if let Some(r) = referer {
            if !r.is_empty() {
                s.push_str("&referer=");
                s.push_str(&urlencoding::encode(r));
            }
        }
        if let Some(idx) = audio_index {
            s.push_str(&format!("&audioIndex={idx}"));
        }
        if let Some(q) = quality {
            s.push_str(&format!("&quality={q}"));
        }
        s
    }
}

fn is_disallowed_host(host: &str) -> bool {
    let h = host.to_lowercase();
    let h = h.trim_matches(|c| c == '[' || c == ']');
    if h == "localhost"
        || h == "::1"
        || h == "0.0.0.0"
        || h.ends_with(".local")
        || h.ends_with(".internal")
    {
        return true;
    }
    if let Ok(ip) = h.parse::<Ipv4Addr>() {
        let o = ip.octets();
        return o[0] == 127
            || o[0] == 10
            || o[0] == 0
            || (o[0] == 169 && o[1] == 254)
            || (o[0] == 192 && o[1] == 168)
            || (o[0] == 172 && (16..=31).contains(&o[1]));
    }
    false
}

fn parse_query(raw_url: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    let Some((_, qs)) = raw_url.split_once('?') else {
        return map;
    };
    for pair in qs.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            let dk = urlencoding::decode(k).map(|s| s.into_owned()).unwrap_or_else(|_| k.to_string());
            let dv = urlencoding::decode(v).map(|s| s.into_owned()).unwrap_or_else(|_| v.to_string());
            map.insert(dk, dv);
        }
    }
    map
}

pub fn filter_master_playlist(
    playlist: &str,
    wanted_audio: Option<usize>,
    wanted_quality: Option<u32>,
) -> String {
    if !playlist.contains("#EXT-X-STREAM-INF") {
        return playlist.to_string();
    }

    let lines: Vec<&str> = playlist.lines().collect();
    let total_audio = lines
        .iter()
        .filter(|l| {
            let t = l.trim();
            t.starts_with("#EXT-X-MEDIA:") && t.contains("TYPE=AUDIO")
        })
        .count();
    let filter_audio = wanted_audio.filter(|&idx| idx < total_audio);

    let filter_quality = wanted_quality.filter(|&q| {
        let re = Regex::new(&format!(r"(?i)RESOLUTION=\d+x{q}\b")).unwrap();
        lines
            .iter()
            .any(|l| l.trim().starts_with("#EXT-X-STREAM-INF") && re.is_match(l.trim()))
    });

    static RE_DEFAULT: OnceLock<Regex> = OnceLock::new();
    static RE_AUTOSELECT: OnceLock<Regex> = OnceLock::new();
    let re_default = RE_DEFAULT.get_or_init(|| Regex::new(r"(?i)DEFAULT=(YES|NO)").unwrap());
    let re_autoselect = RE_AUTOSELECT.get_or_init(|| Regex::new(r"(?i)AUTOSELECT=(YES|NO)").unwrap());

    let mut out = Vec::new();
    let mut cur_audio = 0usize;
    let mut i = 0usize;

    while i < lines.len() {
        let line = lines[i];
        let trimmed = line.trim();

        if let Some(target_idx) = filter_audio {
            if trimmed.starts_with("#EXT-X-MEDIA:") && trimmed.contains("TYPE=AUDIO") {
                if cur_audio == target_idx {
                    let mut updated = if re_default.is_match(line) {
                        re_default.replace(line, "DEFAULT=YES").into_owned()
                    } else {
                        format!("{line},DEFAULT=YES")
                    };
                    if re_autoselect.is_match(&updated) {
                        updated = re_autoselect.replace(&updated, "AUTOSELECT=YES").into_owned();
                    } else {
                        updated.push_str(",AUTOSELECT=YES");
                    }
                    out.push(updated);
                }
                cur_audio += 1;
                i += 1;
                continue;
            }
        }

        if let Some(q) = filter_quality {
            if trimmed.starts_with("#EXT-X-STREAM-INF") {
                let re = Regex::new(&format!(r"(?i)RESOLUTION=\d+x{q}\b")).unwrap();
                let mut uri_idx = i + 1;
                while uri_idx < lines.len() && lines[uri_idx].trim().is_empty() {
                    uri_idx += 1;
                }
                if re.is_match(trimmed) {
                    out.push(line.to_string());
                    if uri_idx < lines.len() {
                        out.push(lines[uri_idx].to_string());
                    }
                }
                i = uri_idx + 1;
                continue;
            }
        }

        out.push(line.to_string());
        i += 1;
    }

    out.join("\n")
}

fn rewrite_playlist(
    playlist: &str,
    base_url: &Url,
    port: u16,
    referer: Option<&str>,
    wanted_audio: Option<usize>,
    wanted_quality: Option<u32>,
) -> String {
    let filtered = filter_master_playlist(playlist, wanted_audio, wanted_quality);
    static RE_URI: OnceLock<Regex> = OnceLock::new();
    let re_uri = RE_URI.get_or_init(|| Regex::new(r#"URI="([^"]+)""#).unwrap());

    let wrap = |raw_uri: &str| -> String {
        let t = raw_uri.trim();
        if t.is_empty() || t.starts_with("data:") {
            return t.to_string();
        }
        let abs_url = base_url.join(t).ok();
        let abs = abs_url
            .as_ref()
            .map(|u| u.to_string())
            .unwrap_or_else(|| t.to_string());
        let is_m3u8 = abs_url
            .as_ref()
            .map(|u| u.path().to_lowercase().ends_with(".m3u8"))
            .unwrap_or_else(|| t.to_lowercase().contains(".m3u8"));
        let route = if is_m3u8 {
            "/hls/playlist.m3u8"
        } else {
            "/hls/seg.ts"
        };
        let mut s = format!(
            "http://127.0.0.1:{port}{route}?url={}",
            urlencoding::encode(&abs)
        );
        if let Some(r) = referer {
            if !r.is_empty() {
                s.push_str("&referer=");
                s.push_str(&urlencoding::encode(r));
            }
        }
        s
    };

    filtered
        .lines()
        .map(|line| {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                return String::new();
            }
            if trimmed.starts_with('#') {
                re_uri
                    .replace_all(line, |caps: &regex::Captures| format!("URI=\"{}\"", wrap(&caps[1])))
                    .into_owned()
            } else {
                wrap(trimmed)
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn handle_request(req: tiny_http::Request, port: u16, client: &Client) {
    let params = parse_query(req.url());
    let Some(raw_target) = params.get("url") else {
        let _ = req.respond(Response::from_string("Missing url").with_status_code(400));
        return;
    };
    let Ok(target) = Url::parse(raw_target) else {
        let _ = req.respond(Response::from_string("Invalid url").with_status_code(400));
        return;
    };
    if target.scheme() != "http" && target.scheme() != "https" {
        let _ = req.respond(Response::from_string("Bad scheme").with_status_code(400));
        return;
    }
    if target.host_str().map(is_disallowed_host).unwrap_or(true) {
        let _ = req.respond(Response::from_string("Disallowed host").with_status_code(400));
        return;
    }

    let referer = params.get("referer").map(String::as_str).filter(|s| !s.is_empty());
    let wanted_audio = params.get("audioIndex").and_then(|s| s.parse::<usize>().ok());
    let wanted_quality = params.get("quality").and_then(|s| s.parse::<u32>().ok());

    let mut builder = client.get(target.clone());
    if let Some(r) = referer {
        builder = builder.header("Referer", r);
        if let Ok(ru) = Url::parse(r) {
            let origin_s = ru.origin().ascii_serialization();
            if origin_s != "null" {
                builder = builder.header("Origin", origin_s);
            }
        }
    }

    let Ok(upstream) = builder.send() else {
        let _ = req.respond(Response::from_string("Upstream error").with_status_code(502));
        return;
    };

    let status = upstream.status().as_u16();
    let final_url = upstream.url().clone();
    let content_type = upstream
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("application/octet-stream")
        .to_string();

    if status >= 400 {
        let _ = req.respond(Response::from_string("Upstream HTTP error").with_status_code(StatusCode(status)));
        return;
    }

    let looks_m3u8 = final_url.path().to_lowercase().ends_with(".m3u8")
        || content_type.to_lowercase().contains("mpegurl");

    if looks_m3u8 {
        let Ok(text) = upstream.text() else {
            let _ = req.respond(Response::from_string("Read error").with_status_code(502));
            return;
        };
        if text.trim_start().starts_with("#EXTM3U") {
            let rewritten = rewrite_playlist(&text, &final_url, port, referer, wanted_audio, wanted_quality);
            let bytes = rewritten.into_bytes();
            let len = bytes.len();
            let ct = Header::from_bytes("Content-Type", "application/vnd.apple.mpegurl; charset=utf-8").unwrap();
            let resp = Response::new(StatusCode(200), vec![ct], Cursor::new(bytes), Some(len), None);
            let _ = req.respond(resp);
            return;
        }
        let bytes = text.into_bytes();
        let len = bytes.len();
        let ct = Header::from_bytes("Content-Type", content_type.as_str()).unwrap();
        let _ = req.respond(Response::new(StatusCode(status), vec![ct], Cursor::new(bytes), Some(len), None));
        return;
    }

    let Ok(bytes) = upstream.bytes() else {
        let _ = req.respond(Response::from_string("Segment read error").with_status_code(502));
        return;
    };
    let len = bytes.len();
    let ct = Header::from_bytes("Content-Type", content_type.as_str())
        .unwrap_or_else(|_| Header::from_bytes("Content-Type", "application/octet-stream").unwrap());
    let _ = req.respond(Response::new(StatusCode(status), vec![ct], Cursor::new(bytes), Some(len), None));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_master_audio_and_quality() {
        let m3u8 = "#EXTM3U\n#EXT-X-VERSION:3\n#EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID=\"g\",NAME=\"Japanese\",DEFAULT=YES,LANGUAGE=\"ja\",URI=\"audio/0/p.m3u8\"\n#EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID=\"g\",NAME=\"English\",DEFAULT=NO,LANGUAGE=\"en\",URI=\"audio/1/p.m3u8\"\n#EXT-X-STREAM-INF:BANDWIDTH=900000,RESOLUTION=640x360,AUDIO=\"g\"\nvideo/360/p.m3u8\n#EXT-X-STREAM-INF:BANDWIDTH=2300000,RESOLUTION=1280x720,AUDIO=\"g\"\nvideo/720/p.m3u8\n";
        let out = filter_master_playlist(m3u8, Some(1), Some(720));
        assert!(!out.contains("Japanese"));
        assert!(out.contains("English"));
        assert!(out.contains("DEFAULT=YES"));
        assert!(!out.contains("640x360"));
        assert!(out.contains("1280x720"));
    }

    #[test]
    fn rewrites_with_ffmpeg_friendly_extensions() {
        let base = Url::parse("https://cdn.example.com/v1/master.m3u8").unwrap();
        let pl = "#EXTM3U\n#EXT-X-KEY:METHOD=AES-128,URI=\"key.bin\"\n#EXTINF:6.0,\nseg001.bin?token=abc\nsub/index.m3u8\n";
        let out = rewrite_playlist(pl, &base, 4321, Some("https://anizone.to/"), None, None);
        assert!(out.contains("http://127.0.0.1:4321/hls/seg.ts?url="));
        assert!(out.contains("http://127.0.0.1:4321/hls/playlist.m3u8?url="));
    }
}
