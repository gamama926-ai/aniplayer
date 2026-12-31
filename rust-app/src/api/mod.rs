pub mod aniliberty;
pub mod anilist;
pub mod anizone;
pub mod catalog;
pub mod eng_proxy;
pub mod kaa;
pub mod kitsu;
pub mod shikimori;
pub mod sync;

use reqwest::Client;
use std::collections::HashSet;
use std::net::{IpAddr, Ipv4Addr};
use std::sync::OnceLock;
use std::time::Duration;

pub const DEFAULT_UA: &str = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

pub fn http_client() -> &'static Client {
    static CLIENT: OnceLock<Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        Client::builder()
            .local_address(IpAddr::V4(Ipv4Addr::UNSPECIFIED))
            .user_agent(DEFAULT_UA)
            .timeout(Duration::from_secs(12))
            .build()
            .expect("Failed to build reqwest client")
    })
}

pub fn normalize_title(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut last_space = true;
    for ch in s.to_lowercase().chars() {
        if ch.is_alphanumeric() {
            out.push(ch);
            last_space = false;
        } else if !last_space {
            out.push(' ');
            last_space = true;
        }
    }
    out.trim().to_string()
}

pub fn is_cyrillic(s: &str) -> bool {
    s.chars().any(|c| ('\u{0400}'..='\u{04FF}').contains(&c))
}

fn compact_alnum(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric())
        .collect()
}

fn bigram_dice(a: &str, b: &str) -> f32 {
    let ca: Vec<char> = a.chars().collect();
    let cb: Vec<char> = b.chars().collect();
    if ca.len() < 2 || cb.len() < 2 {
        return 0.0;
    }
    let sa: HashSet<(char, char)> = ca.windows(2).map(|w| (w[0], w[1])).collect();
    let sb: HashSet<(char, char)> = cb.windows(2).map(|w| (w[0], w[1])).collect();
    let inter = sa.intersection(&sb).count() as f32;
    (2.0 * inter) / (sa.len() + sb.len()) as f32
}

pub fn title_similarity(a: &str, b: &str) -> f32 {
    let na = normalize_title(a);
    let nb = normalize_title(b);
    if na.is_empty() || nb.is_empty() {
        return 0.0;
    }
    if na == nb {
        return 1.0;
    }
    let ca = compact_alnum(a);
    let cb = compact_alnum(b);
    if !ca.is_empty() && ca == cb {
        return 0.99;
    }
    let mut best = 0.0f32;
    if na.contains(&nb) || nb.contains(&na) {
        let min_l = na.len().min(nb.len()) as f32;
        let max_l = na.len().max(nb.len()) as f32;
        best = best.max((min_l / max_l) * 0.95);
    }
    if !ca.is_empty() && !cb.is_empty() && (ca.contains(&cb) || cb.contains(&ca)) {
        let min_l = ca.len().min(cb.len()) as f32;
        let max_l = ca.len().max(cb.len()) as f32;
        best = best.max((min_l / max_l) * 0.94);
    }
    let ta: HashSet<&str> = na.split_whitespace().collect();
    let tb: HashSet<&str> = nb.split_whitespace().collect();
    if !ta.is_empty() && !tb.is_empty() {
        let overlap = ta.intersection(&tb).count() as f32;
        best = best.max(overlap / ta.len().max(tb.len()) as f32);
    }
    // Handles romaji spacing variants like "Love Come" vs "Lovecome", "Machigatteiru" vs "Machigatte Iru"
    best = best.max(bigram_dice(&ca, &cb) * 0.96);
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn similarity_matches_oregairu_romaji_and_colon_variants() {
        let en_sim = title_similarity(
            "My Teen Romantic Comedy SNAFU TOO!",
            "My Teen Romantic Comedy: SNAFU Too!",
        );
        assert!(en_sim >= 0.98, "en_sim was {en_sim}");

        let rom_sim = title_similarity(
            "Yahari Ore no Seishun Love Come wa Machigatteiru. Zoku",
            "Yahari Ore no Seishun Lovecome wa Machigatte Iru. Zoku",
        );
        assert!(rom_sim >= 0.88, "rom_sim was {rom_sim}");
    }
}
