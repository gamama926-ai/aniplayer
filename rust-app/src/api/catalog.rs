use crate::api::{aniliberty, anilist, anizone, is_cyrillic, kitsu, normalize_title, shikimori, title_similarity};
use crate::models::{
    AnimeMeta, BookmarkItem, BookmarkStatus, CatalogCard, HomeFeed, ProviderHealth, RelatedItem,
    ResolvedAnime,
};
use std::collections::{HashMap, HashSet};

fn merge_card(mut a: CatalogCard, b: CatalogCard) -> CatalogCard {
    a.mal_id = a.mal_id.or(b.mal_id);
    a.aniliberty_id = a.aniliberty_id.or(b.aniliberty_id);
    a.anilist_id = a.anilist_id.or(b.anilist_id);
    a.anizone_slug = a.anizone_slug.or(b.anizone_slug);
    if a.title_ru.is_none() {
        a.title_ru = b.title_ru;
    }
    if a.title_en.is_none() {
        a.title_en = b.title_en;
    }
    if a.title_romaji.is_none() {
        a.title_romaji = b.title_romaji;
    }
    if a.poster.is_none() {
        a.poster = b.poster;
    }
    if a.year.is_none() {
        a.year = b.year;
    }
    if a.anime_type.is_none() {
        a.anime_type = b.anime_type;
    }
    if a.rating.is_none() {
        a.rating = b.rating;
    }
    a.episodes_count = a.episodes_count.max(b.episodes_count);
    a.has_aniliberty |= b.has_aniliberty;
    a.has_anizone |= b.has_anizone;
    a
}

fn is_ova_or_special(kind: Option<&str>) -> bool {
    kind.map(|k| {
        let low = k.to_lowercase();
        low.contains("ova") || low.contains("special") || low.contains("ona") || low.contains("music")
    })
    .unwrap_or(false)
}

fn is_tv_kind(kind: Option<&str>) -> bool {
    kind.map(|k| {
        let low = k.to_lowercase();
        low == "tv" || low.contains("tv series") || low.contains("tv_short")
    })
    .unwrap_or(false)
}

fn score_anizone_candidate(
    cand: &anizone::AniZoneSearchItem,
    titles: &[&str],
    year: Option<u32>,
    expected_eps: Option<u32>,
    expected_type: Option<&str>,
) -> f32 {
    // Hard season-number guard: never match Season 1 to Season 2 (e.g. Spice and Wolf 2008 -> Spice and Wolf II 2009)
    let target_season = extract_season_from_slice(titles);
    let cand_titles: Vec<&str> = cand.all_titles.iter().map(|s| s.as_str()).collect();
    let cand_season = extract_season_from_slice(&cand_titles);
    if target_season != cand_season {
        return -1.0;
    }
    if let (Some(y), Some(cy)) = (year, cand.year) {
        if y.abs_diff(cy) > 1 {
            return -1.0;
        }
    }
    let mut best_sim = 0.0f32;
    for q in titles {
        if q.trim().is_empty() {
            continue;
        }
        for ct in &cand.all_titles {
            best_sim = best_sim.max(title_similarity(q, ct));
        }
    }
    let mut score = best_sim;
    if let (Some(y), Some(cy)) = (year, cand.year) {
        if y == cy {
            score += 0.16;
        } else if y.abs_diff(cy) == 1 {
            score += 0.05;
        } else {
            score -= 0.22;
        }
    }
    if let (Some(ep), Some(cep)) = (expected_eps, cand.episode_count) {
        if ep > 1 && cep > 0 {
            if ep.abs_diff(cep) <= 1 {
                score += 0.08;
            } else if cep <= 2 && ep >= 6 {
                // Strong guard against matching a 1-episode OVA instead of a full season
                score -= 0.22;
            }
        }
    }
    if is_tv_kind(expected_type) {
        if is_tv_kind(cand.anime_type.as_deref()) {
            score += 0.05;
        } else if is_ova_or_special(cand.anime_type.as_deref()) {
            score -= 0.22;
        }
    } else if is_ova_or_special(expected_type) && is_ova_or_special(cand.anime_type.as_deref()) {
        score += 0.06;
    }
    score
}

fn best_anizone_match<'a>(
    candidates: &'a [anizone::AniZoneSearchItem],
    titles: &[&str],
    year: Option<u32>,
    expected_eps: Option<u32>,
    expected_type: Option<&str>,
) -> Option<(&'a anizone::AniZoneSearchItem, f32)> {
    let mut best: Option<&anizone::AniZoneSearchItem> = None;
    let mut best_score = 0.0f32;
    for cand in candidates {
        let score = score_anizone_candidate(cand, titles, year, expected_eps, expected_type);
        if score > best_score {
            best_score = score;
            best = Some(cand);
        }
    }
    if best_score >= 0.62 {
        best.map(|b| (b, best_score))
    } else {
        None
    }
}

fn push_unique_query(out: &mut Vec<String>, s: &str) {
    let t = s.trim();
    if t.chars().count() < 3 {
        return;
    }
    let key = t.to_lowercase();
    if !out.iter().any(|x| x.to_lowercase() == key) {
        out.push(t.to_string());
    }
}

fn build_anizone_queries(
    title_en: Option<&str>,
    title_romaji: Option<&str>,
    title_native: Option<&str>,
    title_ru: Option<&str>,
    synonyms: &[String],
) -> Vec<String> {
    let mut queries = Vec::new();
    // 1. Exact English & Romaji titles
    if let Some(t) = title_en {
        push_unique_query(&mut queries, t);
    }
    if let Some(t) = title_romaji {
        push_unique_query(&mut queries, t);
    }
    // 2. Smart short prefixes (3-4 words) — AniZone does strict substring search so
    // colons ("Comedy: SNAFU") or romaji spacing ("Love Come" vs "Lovecome") miss full titles
    for raw in [title_en, title_romaji].into_iter().flatten() {
        let before_colon = raw.split(&[':', '—', '–', '('][..]).next().unwrap_or(raw).trim();
        push_unique_query(&mut queries, before_colon);
        let words: Vec<&str> = before_colon
            .split(|c: char| !c.is_alphanumeric() && c != '\'')
            .filter(|w| !w.is_empty())
            .collect();
        if words.len() >= 4 {
            push_unique_query(&mut queries, &words[..4].join(" "));
        }
        if words.len() >= 3 {
            push_unique_query(&mut queries, &words[..3].join(" "));
        }
    }
    // 3. Japanese native title prefix (AniZone indexes native JP titles cleanly!)
    if let Some(nat) = title_native {
        let clean = nat.trim();
        if !clean.is_empty() {
            let prefix: String = clean.chars().take(8).collect();
            push_unique_query(&mut queries, &prefix);
        }
    }
    // 4. Clean Latin/ASCII synonyms (e.g. "Oregairu Zoku")
    for syn in synonyms.iter().take(4) {
        let s = syn.trim();
        if s.chars().count() >= 4 && s.chars().all(|c| c.is_ascii()) {
            push_unique_query(&mut queries, s);
        }
    }
    if queries.is_empty() {
        if let Some(t) = title_ru {
            push_unique_query(&mut queries, t);
        }
    }
    queries.truncate(7);
    queries
}

pub async fn get_home_feed() -> HomeFeed {
    let ru_t = tokio::spawn(aniliberty::get_latest(16));
    let tr_t = tokio::spawn(anilist::get_trending(16));
    let ru = ru_t.await.ok().and_then(|r| r.ok()).unwrap_or_default();
    let tr = tr_t.await.ok().and_then(|r| r.ok()).unwrap_or_default();
    HomeFeed {
        latest_ru: ru,
        trending: tr,
    }
}

pub async fn unified_search(query: &str) -> Vec<CatalogCard> {
    let q = query.trim();
    if q.is_empty() {
        return Vec::new();
    }

    let q1 = q.to_string();
    let q2 = q.to_string();
    let q3 = q.to_string();
    let q4 = q.to_string();
    let ru_t = tokio::spawn(async move { aniliberty::search(&q1).await });
    let sh_t = tokio::spawn(async move { shikimori::search(&q2, 12).await });
    let al_t = tokio::spawn(async move { anilist::search(&q3, 12).await });
    let az_t = tokio::spawn(async move { anizone::search(&q4).await });

    let ru_items = ru_t.await.ok().and_then(|r| r.ok()).unwrap_or_default();
    let shiki_items = sh_t.await.ok().and_then(|r| r.ok()).unwrap_or_default();
    let mut al_items = al_t.await.ok().and_then(|r| r.ok()).unwrap_or_default();
    let mut az_items = az_t.await.ok().and_then(|r| r.ok()).unwrap_or_default();

    if is_cyrillic(q) {
        let seed = shiki_items
            .first()
            .and_then(|s| s.title_en.clone())
            .or_else(|| ru_items.first().and_then(|r| r.title_en.clone()));
        if let Some(en_seed) = seed {
            let need_al = al_items.is_empty();
            let need_az = az_items.len() < 3;
            let s1 = en_seed.clone();
            let s2 = en_seed;
            let al2_t = tokio::spawn(async move {
                if need_al {
                    anilist::search(&s1, 8).await.unwrap_or_default()
                } else {
                    Vec::new()
                }
            });
            let az2_t = tokio::spawn(async move {
                if need_az {
                    let mut found = anizone::search(&s2).await.unwrap_or_default();
                    if found.is_empty() {
                        let words: Vec<&str> = s2
                            .split(|c: char| !c.is_alphanumeric() && c != '\'')
                            .filter(|w| !w.is_empty())
                            .collect();
                        if words.len() >= 3 {
                            found = anizone::search(&words[..3].join(" ")).await.unwrap_or_default();
                        }
                    }
                    found
                } else {
                    Vec::new()
                }
            });
            let al2 = al2_t.await.unwrap_or_default();
            let az2 = az2_t.await.unwrap_or_default();
            if !al2.is_empty() {
                al_items = al2;
            }
            if !az2.is_empty() {
                let seen: HashSet<String> = az_items.iter().map(|x| x.slug.clone()).collect();
                for item in az2 {
                    if !seen.contains(&item.slug) {
                        az_items.push(item);
                    }
                }
            }
        }
    }

    let mut by_mal: HashMap<u64, CatalogCard> = HashMap::new();
    let mut others: Vec<CatalogCard> = Vec::new();

    let mut insert = |card: CatalogCard| {
        if let Some(mal) = card.mal_id {
            if let Some(existing) = by_mal.remove(&mal) {
                by_mal.insert(mal, merge_card(existing, card));
            } else {
                by_mal.insert(mal, card);
            }
            return;
        }
        let found = others.iter().position(|o| {
            if let (Some(y1), Some(y2)) = (o.year, card.year) {
                if y1.abs_diff(y2) > 1 {
                    return false;
                }
            }
            if extract_season_number(o.title_ru.as_deref(), o.title_en.as_deref())
                != extract_season_number(card.title_ru.as_deref(), card.title_en.as_deref())
            {
                return false;
            }
            let s1 = match (&o.title_en, &card.title_en) {
                (Some(a), Some(b)) => title_similarity(a, b),
                _ => 0.0,
            };
            let s2 = match (&o.title_ru, &card.title_ru) {
                (Some(a), Some(b)) => title_similarity(a, b),
                _ => 0.0,
            };
            s1.max(s2) >= 0.9
        });
        if let Some(idx) = found {
            let prev = others.remove(idx);
            others.push(merge_card(prev, card));
        } else {
            others.push(card);
        }
    };

    for c in ru_items {
        insert(c);
    }
    for c in shiki_items {
        insert(c);
    }
    for c in al_items {
        insert(c);
    }

    let mut merged: Vec<CatalogCard> = by_mal.into_values().chain(others).collect();
    let mut used_az = HashSet::new();

    for card in &mut merged {
        if card.anizone_slug.is_some() {
            continue;
        }
        let mut titles: Vec<&str> = Vec::new();
        if let Some(ref t) = card.title_en {
            titles.push(t.as_str());
        }
        if let Some(ref t) = card.title_romaji {
            titles.push(t.as_str());
        }
        if let Some(ref t) = card.title_ru {
            titles.push(t.as_str());
        }
        if let Some((m, _)) = best_anizone_match(
            &az_items,
            &titles,
            card.year,
            card.episodes_count,
            card.anime_type.as_deref(),
        ) {
            card.anizone_slug = Some(m.slug.clone());
            card.has_anizone = true;
            used_az.insert(m.slug.clone());
        }
    }

    for az in az_items {
        if used_az.contains(&az.slug) {
            continue;
        }
        let exists = merged.iter().any(|c| {
            if c.anizone_slug.as_deref() == Some(&az.slug) {
                return true;
            }
            if let (Some(y1), Some(y2)) = (c.year, az.year) {
                if y1.abs_diff(y2) > 1 {
                    return false;
                }
            }
            if extract_season_number(c.title_ru.as_deref(), c.title_en.as_deref())
                != extract_season_number(az.title_ru.as_deref(), Some(az.title_en.as_str()))
            {
                return false;
            }
            let s1 = c.title_en.as_deref().map(|t| title_similarity(t, &az.title_en)).unwrap_or(0.0);
            let s2 = match (&c.title_ru, &az.title_ru) {
                (Some(a), Some(b)) => title_similarity(a, b),
                _ => 0.0,
            };
            s1.max(s2) >= 0.88
        });
        if !exists {
            merged.push(CatalogCard {
                anizone_slug: Some(az.slug),
                title_ru: az.title_ru,
                title_en: Some(az.title_en.clone()),
                title_romaji: Some(az.title_en),
                poster: az.poster,
                year: az.year,
                anime_type: az.anime_type,
                episodes_count: az.episode_count,
                has_anizone: true,
                ..Default::default()
            });
        }
    }

    merged.sort_by(|a, b| {
        let score = |c: &CatalogCard| -> f32 {
            let sim = c
                .title_ru
                .as_deref()
                .map(|t| title_similarity(q, t))
                .unwrap_or(0.0)
                .max(c.title_en.as_deref().map(|t| title_similarity(q, t)).unwrap_or(0.0))
                .max(c.title_romaji.as_deref().map(|t| title_similarity(q, t)).unwrap_or(0.0));
            let bonus = (if c.has_aniliberty { 0.14 } else { 0.0 })
                + (if c.has_anizone { 0.12 } else { 0.0 })
                + c.rating.unwrap_or(0.0) / 100.0;
            sim + bonus
        };
        score(b).partial_cmp(&score(a)).unwrap_or(std::cmp::Ordering::Equal)
    });

    merged.truncate(32);
    merged
}

pub(crate) fn extract_season_from_slice(titles: &[&str]) -> u32 {
    for &raw in titles {
        let s = raw.trim();
        if s.is_empty() {
            continue;
        }
        let n = extract_season_single(s);
        if n > 1 {
            return n;
        }
    }
    1
}

pub(crate) fn extract_season_number(title_ru: Option<&str>, title_en: Option<&str>) -> u32 {
    let mut best = 1u32;
    for raw in [title_ru, title_en].into_iter().flatten() {
        let n = extract_season_single(raw);
        if n > 1 {
            best = n;
            break;
        }
    }
    best
}

fn extract_season_single(raw: &str) -> u32 {
    let s = raw.trim();
    if s.is_empty() {
        return 1;
    }
    let lower = s.to_lowercase();
    let tokens: Vec<&str> = lower
        .split(|c: char| !c.is_alphanumeric())
        .filter(|t| !t.is_empty())
        .collect();
    for w in tokens.windows(2) {
        if matches!(w[0], "season" | "сезон" | "part" | "часть") {
            if let Ok(n) = w[1].parse::<u32>() {
                if (1..=20).contains(&n) {
                    return n;
                }
            }
        }
        if matches!(w[1], "season" | "сезон" | "part" | "часть") {
            let digits: String = w[0].chars().take_while(|c| c.is_ascii_digit()).collect();
            if let Ok(n) = digits.parse::<u32>() {
                if (1..=20).contains(&n) {
                    return n;
                }
            }
        }
    }
    for &tok in &tokens {
        if let Some(rest) = tok.strip_prefix('s') {
            if let Ok(n) = rest.parse::<u32>() {
                if (2..=20).contains(&n) {
                    return n;
                }
            }
        }
    }
    let raw_tokens: Vec<&str> = s
        .split(|c: char| !c.is_alphanumeric())
        .filter(|t| !t.is_empty())
        .collect();
    for &rt in &raw_tokens {
        match rt {
            "II" => return 2,
            "III" => return 3,
            "IV" => return 4,
            "V" => return 5,
            "VI" => return 6,
            _ => {}
        }
    }
    if let Some(&last) = tokens.last() {
        if let Ok(n) = last.parse::<u32>() {
            if (2..=9).contains(&n) {
                return n;
            }
        }
    }
    1
}

fn is_strict_anilibria_match(
    target_ru: Option<&str>,
    target_en: Option<&str>,
    target_year: Option<u32>,
    cand_ru: Option<&str>,
    cand_en: Option<&str>,
    cand_year: Option<u32>,
) -> bool {
    if let (Some(y1), Some(y2)) = (target_year, cand_year) {
        if y1.abs_diff(y2) > 1 {
            return false;
        }
    }
    if extract_season_number(target_ru, target_en) != extract_season_number(cand_ru, cand_en) {
        return false;
    }
    let s1 = match (target_en, cand_en) {
        (Some(a), Some(b)) => title_similarity(a, b),
        _ => 0.0,
    };
    let s2 = match (target_ru, cand_ru) {
        (Some(a), Some(b)) => title_similarity(a, b),
        _ => 0.0,
    };
    s1.max(s2) >= 0.85
}

pub async fn resolve_anime(card: CatalogCard) -> ResolvedAnime {
    let card_al_id = card.aniliberty_id;
    let card_anilist_id = card.anilist_id;
    let card_mal_id = card.mal_id;

    let ru_t = tokio::spawn(async move {
        if let Some(id) = card_al_id {
            aniliberty::get_release(id).await.ok()
        } else {
            None
        }
    });
    let al_t = tokio::spawn(async move {
        if let Some(id) = card_anilist_id {
            anilist::get_by_id(id).await.ok().flatten()
        } else if let Some(mal) = card_mal_id {
            anilist::get_by_mal_id(mal).await.ok().flatten()
        } else {
            None
        }
    });
    let sh_t = tokio::spawn(async move {
        if let Some(mal) = card_mal_id {
            shikimori::get_by_id(mal).await.ok().flatten()
        } else {
            None
        }
    });

    let mut ru_release = ru_t.await.ok().flatten();
    let mut al_detail = al_t.await.ok().flatten();
    let mut shiki_detail = sh_t.await.ok().flatten();

    let mal_id = card
        .mal_id
        .or_else(|| ru_release.as_ref().and_then(|r| r.mal_id))
        .or_else(|| al_detail.as_ref().and_then(|a| a.id_mal))
        .or_else(|| shiki_detail.as_ref().map(|s| s.id));

    if let Some(mal) = mal_id {
        let need_al = al_detail.is_none();
        let need_sh = shiki_detail.is_none();
        let al2_t = tokio::spawn(async move {
            if need_al {
                anilist::get_by_mal_id(mal).await.ok().flatten()
            } else {
                None
            }
        });
        let sh2_t = tokio::spawn(async move {
            if need_sh {
                shikimori::get_by_id(mal).await.ok().flatten()
            } else {
                None
            }
        });
        let al2 = al2_t.await.ok().flatten();
        let sh2 = sh2_t.await.ok().flatten();
        if al_detail.is_none() {
            al_detail = al2;
        }
        if shiki_detail.is_none() {
            shiki_detail = sh2;
        }
    }

    // If opened from AniLibria without MAL/AniList ID (e.g. "OreGairu 2"), resolve AniList by title
    if al_detail.is_none() {
        let probe_title = ru_release
            .as_ref()
            .and_then(|r| r.title_en.clone())
            .or_else(|| shiki_detail.as_ref().map(|s| s.title_en.clone()))
            .or_else(|| card.title_en.clone())
            .or_else(|| card.title_romaji.clone());
        let probe_year = ru_release
            .as_ref()
            .and_then(|r| r.year)
            .or_else(|| shiki_detail.as_ref().and_then(|s| s.year))
            .or(card.year);
        let probe_type = ru_release
            .as_ref()
            .and_then(|r| r.anime_type.as_deref())
            .or_else(|| shiki_detail.as_ref().and_then(|s| s.anime_type.as_deref()))
            .or(card.anime_type.as_deref());
        if let Some(pt) = probe_title {
            if let Ok(Some(found_al)) = anilist::search_best(&pt, probe_year, probe_type).await {
                if shiki_detail.is_none() {
                    if let Some(mid) = found_al.id_mal {
                        shiki_detail = shikimori::get_by_id(mid).await.ok().flatten();
                    }
                }
                al_detail = Some(found_al);
            }
        }
    }

    let mal_id = mal_id
        .or_else(|| al_detail.as_ref().and_then(|a| a.id_mal))
        .or_else(|| shiki_detail.as_ref().map(|s| s.id));

    let title_en = al_detail
        .as_ref()
        .and_then(|a| a.title_en.clone())
        .or_else(|| ru_release.as_ref().and_then(|r| r.title_en.clone()))
        .or_else(|| shiki_detail.as_ref().map(|s| s.title_en.clone()))
        .or(card.title_en)
        .or_else(|| al_detail.as_ref().and_then(|a| a.title_romaji.clone()));
    let title_romaji = al_detail
        .as_ref()
        .and_then(|a| a.title_romaji.clone())
        .or_else(|| title_en.clone());
    let title_native = al_detail.as_ref().and_then(|a| a.title_native.clone());
    let mut synonyms: Vec<String> = al_detail
        .as_ref()
        .map(|a| a.synonyms.clone())
        .unwrap_or_default();
    if let Some(ref r_en) = ru_release.as_ref().and_then(|r| r.title_en.clone()) {
        if !synonyms.contains(r_en) {
            synonyms.push(r_en.clone());
        }
    }
    let title_ru = ru_release
        .as_ref()
        .map(|r| r.title_ru.clone())
        .or_else(|| shiki_detail.as_ref().and_then(|s| s.title_ru.clone()))
        .or(card.title_ru);
    let year = al_detail
        .as_ref()
        .and_then(|a| a.year)
        .or_else(|| ru_release.as_ref().and_then(|r| r.year))
        .or_else(|| shiki_detail.as_ref().and_then(|s| s.year))
        .or(card.year);
    let expected_type = al_detail
        .as_ref()
        .and_then(|a| a.format.clone())
        .or_else(|| ru_release.as_ref().and_then(|r| r.anime_type.clone()))
        .or_else(|| shiki_detail.as_ref().and_then(|s| s.anime_type.clone()))
        .or(card.anime_type.clone());

    if ru_release.is_none() {
        let q = title_ru.clone().or_else(|| title_en.clone()).unwrap_or_default();
        if !q.is_empty() {
            let mut cands = aniliberty::search(&q).await.unwrap_or_default();
            if cands.is_empty() {
                if let Some(ref te) = title_en {
                    if te != &q {
                        cands = aniliberty::search(te).await.unwrap_or_default();
                    }
                }
            }
            let matched = cands.iter().find(|c| mal_id.is_some() && c.mal_id == mal_id).or_else(|| {
                cands.iter().find(|c| {
                    is_strict_anilibria_match(
                        title_ru.as_deref(),
                        title_en.as_deref(),
                        year,
                        c.title_ru.as_deref(),
                        c.title_en.as_deref(),
                        c.year,
                    )
                })
            });
            if let Some(m) = matched {
                if let Some(id) = m.aniliberty_id {
                    ru_release = aniliberty::get_release(id).await.ok();
                }
            }
        }
    }

    let mut anizone_slug = card.anizone_slug;
    let mut expected_count = al_detail
        .as_ref()
        .and_then(|a| a.episodes)
        .or_else(|| ru_release.as_ref().map(|r| r.episodes.len() as u32).filter(|&n| n > 0))
        .or(card.episodes_count);
    if anizone_slug.is_none() {
        let mut all_titles_owned: Vec<String> = Vec::new();
        for t in [
            title_en.as_deref(),
            title_romaji.as_deref(),
            title_native.as_deref(),
            title_ru.as_deref(),
        ]
        .into_iter()
        .flatten()
        {
            all_titles_owned.push(t.to_string());
        }
        all_titles_owned.extend(synonyms.iter().cloned());

        let queries = build_anizone_queries(
            title_en.as_deref(),
            title_romaji.as_deref(),
            title_native.as_deref(),
            title_ru.as_deref(),
            &synonyms,
        );

        let mut pool: Vec<anizone::AniZoneSearchItem> = Vec::new();
        let mut seen_slugs: HashSet<String> = HashSet::new();

        for q in queries {
            if let Ok(cands) = anizone::search(&q).await {
                for c in cands {
                    if seen_slugs.insert(c.slug.clone()) {
                        pool.push(c);
                    }
                }
                let title_refs: Vec<&str> = all_titles_owned.iter().map(|s| s.as_str()).collect();
                if let Some((m, score)) = best_anizone_match(
                    &pool,
                    &title_refs,
                    year,
                    expected_count,
                    expected_type.as_deref(),
                ) {
                    if score >= 0.96 {
                        anizone_slug = Some(m.slug.clone());
                        expected_count = expected_count.or(m.episode_count);
                        break;
                    }
                }
            }
        }

        // If still no high-confidence AniZone hit, query Kitsu API (public-apis) for extra canonical/JP titles
        if anizone_slug.is_none() {
            let title_refs: Vec<&str> = all_titles_owned.iter().map(|s| s.as_str()).collect();
            let current_best = best_anizone_match(
                &pool,
                &title_refs,
                year,
                expected_count,
                expected_type.as_deref(),
            );
            if current_best.map(|(_, s)| s).unwrap_or(0.0) < 0.85 {
                let kq = title_en
                    .as_deref()
                    .or(title_romaji.as_deref())
                    .or(title_ru.as_deref())
                    .unwrap_or("");
                if let Ok(Some(km)) =
                    kitsu::search_best(kq, year, expected_type.as_deref()).await
                {
                    let mut extra_q = Vec::new();
                    for t in [
                        km.title_en.as_deref(),
                        km.title_romaji.as_deref(),
                        km.title_native.as_deref(),
                    ]
                    .into_iter()
                    .flatten()
                    {
                        all_titles_owned.push(t.to_string());
                    }
                    all_titles_owned.extend(km.synonyms.iter().cloned());
                    expected_count = expected_count.or(km.episodes);
                    for q in build_anizone_queries(
                        km.title_en.as_deref(),
                        km.title_romaji.as_deref(),
                        km.title_native.as_deref(),
                        None,
                        &km.synonyms,
                    )
                    .into_iter()
                    .take(3)
                    {
                        extra_q.push(q);
                    }
                    for q in extra_q {
                        if let Ok(cands) = anizone::search(&q).await {
                            for c in cands {
                                if seen_slugs.insert(c.slug.clone()) {
                                    pool.push(c);
                                }
                            }
                        }
                    }
                }
            }

            let title_refs: Vec<&str> = all_titles_owned.iter().map(|s| s.as_str()).collect();
            if let Some((m, _)) = best_anizone_match(
                &pool,
                &title_refs,
                year,
                expected_count,
                expected_type.as_deref(),
            ) {
                anizone_slug = Some(m.slug.clone());
                expected_count = expected_count.or(m.episode_count);
            }
        }
    }

    let eng_episodes = if let Some(ref slug) = anizone_slug {
        anizone::get_episodes(slug, expected_count).await.unwrap_or_default()
    } else {
        Vec::new()
    };

    let mut genres = Vec::new();
    if let Some(ref s) = shiki_detail {
        for g in &s.genres {
            if !genres.contains(g) {
                genres.push(g.clone());
            }
        }
    }
    if let Some(ref r) = ru_release {
        for g in &r.genres {
            if !genres.contains(g) {
                genres.push(g.clone());
            }
        }
    }
    if let Some(ref a) = al_detail {
        for g in &a.genres {
            if !genres.contains(g) {
                genres.push(g.clone());
            }
        }
    }
    genres.truncate(10);

    let display_title = title_ru
        .clone()
        .or_else(|| title_en.clone())
        .or_else(|| title_romaji.clone())
        .unwrap_or_else(|| "Аниме".to_string());

    let meta = AnimeMeta {
        mal_id,
        aniliberty_id: ru_release.as_ref().map(|r| r.id).or(card.aniliberty_id),
        anilist_id: al_detail.as_ref().map(|a| a.id).or(card.anilist_id),
        anizone_slug: anizone_slug.clone(),
        title_ru,
        title_en,
        title_romaji,
        display_title,
        poster: al_detail
            .as_ref()
            .and_then(|a| a.poster.clone())
            .or_else(|| ru_release.as_ref().and_then(|r| r.poster.clone()))
            .or_else(|| shiki_detail.as_ref().and_then(|s| s.poster.clone()))
            .or(card.poster),
        year,
        anime_type: al_detail
            .as_ref()
            .and_then(|a| a.format.clone())
            .or_else(|| ru_release.as_ref().and_then(|r| r.anime_type.clone()))
            .or_else(|| shiki_detail.as_ref().and_then(|s| s.anime_type.clone()))
            .or(card.anime_type),
        rating: shiki_detail
            .as_ref()
            .and_then(|s| s.rating)
            .or_else(|| ru_release.as_ref().and_then(|r| r.rating))
            .or_else(|| al_detail.as_ref().and_then(|a| a.rating))
            .or(card.rating),
        genres,
        description_ru: ru_release
            .as_ref()
            .and_then(|r| r.description.clone())
            .or_else(|| shiki_detail.as_ref().and_then(|s| s.description.clone())),
        description_en: al_detail.as_ref().and_then(|a| a.description.clone()),
    };

    ResolvedAnime {
        meta,
        ru_episodes: ru_release.map(|r| r.episodes).unwrap_or_default(),
        anizone_slug,
        eng_episodes,
    }
}

pub async fn get_related_anime(
    aniliberty_id: Option<u64>,
    anilist_id: Option<u64>,
    mal_id: Option<u64>,
) -> Vec<RelatedItem> {
    let fr_t = tokio::spawn(async move {
        if let Some(id) = aniliberty_id {
            aniliberty::get_franchise_by_release(id).await.unwrap_or_default()
        } else {
            Vec::new()
        }
    });
    let al_t = tokio::spawn(async move {
        anilist::get_related(anilist_id, mal_id).await.unwrap_or_default()
    });
    let fr = fr_t.await.unwrap_or_default();
    let al = al_t.await.unwrap_or_default();

    let mut out = Vec::new();
    let mut seen_mal = HashSet::new();
    let mut seen_al = HashSet::new();
    let mut seen_titles = HashSet::new();

    for item in fr.into_iter().chain(al.into_iter()) {
        if let Some(mid) = item.card.mal_id {
            if !seen_mal.insert(mid) {
                continue;
            }
        }
        if let Some(lid) = item.card.aniliberty_id {
            if !seen_al.insert(lid) {
                continue;
            }
        }
        let tnorm = normalize_title(&item.card.display_title());
        if !tnorm.is_empty() && !seen_titles.insert(tnorm) {
            continue;
        }
        out.push(item);
        if out.len() >= 12 {
            break;
        }
    }
    out
}

pub async fn check_bookmarks_updates(bookmarks: Vec<BookmarkItem>) -> Vec<(String, u32)> {
    let targets: Vec<(String, u64)> = bookmarks
        .into_iter()
        .filter(|b| b.status == BookmarkStatus::Watching && b.aniliberty_id.is_some())
        .take(15)
        .filter_map(|b| b.aniliberty_id.map(|id| (b.key, id)))
        .collect();

    let mut handles = Vec::new();
    for (key, lid) in targets {
        handles.push(tokio::spawn(async move {
            let count = aniliberty::get_release_episode_count(lid).await.ok()?;
            Some((key, count))
        }));
    }
    let mut out = Vec::new();
    for h in handles {
        if let Ok(Some(pair)) = h.await {
            out.push(pair);
        }
    }
    out
}

pub async fn check_all_health() -> Vec<ProviderHealth> {
    let ru_t = tokio::spawn(aniliberty::check_health());
    let az_t = tokio::spawn(anizone::check_health());
    let al_t = tokio::spawn(anilist::check_health());
    let sh_t = tokio::spawn(shikimori::check_health());
    let kt_t = tokio::spawn(kitsu::check_health());
    let ru = ru_t.await.unwrap_or(false);
    let az = az_t.await.unwrap_or(false);
    let al = al_t.await.unwrap_or(false);
    let sh = sh_t.await.unwrap_or(false);
    let kt = kt_t.await.unwrap_or(false);
    vec![
        ProviderHealth {
            name: "AniLiberty (RU Дубляж HLS)".to_string(),
            ok: ru,
        },
        ProviderHealth {
            name: "AniZone (ENG Dub / Multi-Audio / Сабы)".to_string(),
            ok: az,
        },
        ProviderHealth {
            name: "AniList (Каталог и метаданные)".to_string(),
            ok: al,
        },
        ProviderHealth {
            name: "Shikimori (RU названия и описания)".to_string(),
            ok: sh,
        },
        ProviderHealth {
            name: "Kitsu (Альт. названия и синонимы)".to_string(),
            ok: kt,
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_az(slug: &str, year: u32, kind: &str, eps: u32, titles: &[&str]) -> anizone::AniZoneSearchItem {
        anizone::AniZoneSearchItem {
            slug: slug.to_string(),
            title_en: titles[0].to_string(),
            title_ru: None,
            all_titles: titles.iter().map(|s| s.to_string()).collect(),
            poster: None,
            year: Some(year),
            anime_type: Some(kind.to_string()),
            episode_count: Some(eps),
        }
    }

    #[test]
    fn strict_anilibria_match_rejects_wrong_season_or_year() {
        // Spice and Wolf (2008) must NOT match Spice and Wolf II (2009)
        assert!(!is_strict_anilibria_match(
            Some("Волчица и пряности"),
            Some("Spice and Wolf"),
            Some(2008),
            Some("Волчица и пряности (2 сезон)"),
            Some("Spice and Wolf II"),
            Some(2009),
        ));
        // Spice and Wolf (2008) must NOT match 2024 remake
        assert!(!is_strict_anilibria_match(
            Some("Волчица и пряности"),
            Some("Spice and Wolf"),
            Some(2008),
            Some("Волчица и пряности"),
            Some("Spice and Wolf"),
            Some(2024),
        ));
        // Exact match with ±1 year tolerance succeeds
        assert!(is_strict_anilibria_match(
            Some("Волчица и пряности"),
            Some("Spice and Wolf"),
            Some(2008),
            Some("Волчица и пряности"),
            Some("Spice and Wolf"),
            Some(2008),
        ));
    }

    #[test]
    fn matches_oregairu_season2_not_s1_s3_or_ova() {
        let pool = vec![
            mk_az("hq0elufc", 2013, "TV Series", 13, &[
                "My Teen Romantic Comedy: SNAFU",
                "Yahari Ore no Seishun Lovecome wa Machigatte Iru.",
            ]),
            mk_az("7rh1swmx", 2015, "TV Series", 13, &[
                "My Teen Romantic Comedy: SNAFU Too!",
                "Yahari Ore no Seishun Lovecome wa Machigatte Iru. Zoku",
            ]),
            mk_az("oachmno2", 2016, "OVA", 1, &[
                "My Teen Romantic Comedy: SNAFU Too! - Undoubtedly, Girls Are Made of Sugar",
                "Yahari Ore no Seishun Lovecome wa Machigatte Iru. Zoku: Kitto",
            ]),
            mk_az("sqgv4m76", 2020, "TV Series", 12, &[
                "My Teen Romantic Comedy: SNAFU Climax",
                "Yahari Ore no Seishun Lovecome wa Machigatte Iru. Kan",
            ]),
        ];
        let titles = [
            "My Teen Romantic Comedy SNAFU TOO!",
            "Yahari Ore no Seishun Love Come wa Machigatteiru. Zoku",
            "Oregairu 2",
        ];
        let (matched, score) = best_anizone_match(&pool, &titles, Some(2015), Some(13), Some("TV"))
            .expect("should match season 2");
        assert_eq!(matched.slug, "7rh1swmx");
        assert!(score > 1.0, "expected strong match score, got {score}");
    }

    #[test]
    #[ignore]
    fn live_resolves_oregairu_s2_eng_dub_from_both_anilibria_and_mal() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(async {
            let from_mal = resolve_anime(CatalogCard {
                mal_id: Some(23847),
                title_ru: Some(
                    "Как и ожидалось, моя школьная романтическая жизнь не удалась. Дважды".into(),
                ),
                ..Default::default()
            })
            .await;
            println!(
                "FROM_MAL: slug={:?} ru_eps={} eng_eps={}",
                from_mal.anizone_slug,
                from_mal.ru_episodes.len(),
                from_mal.eng_episodes.len()
            );
            assert_eq!(from_mal.anizone_slug.as_deref(), Some("7rh1swmx"));
            assert!(from_mal.eng_episodes.len() >= 13);

            let from_al = resolve_anime(CatalogCard {
                aniliberty_id: Some(575),
                title_ru: Some(
                    "Как и ожидалось, моя школьная романтическая жизнь не удалась. Дважды".into(),
                ),
                title_en: Some("OreGairu 2".into()),
                year: Some(2015),
                ..Default::default()
            })
            .await;
            println!(
                "FROM_ANILIBRIA: slug={:?} mal={:?} ru_eps={} eng_eps={}",
                from_al.anizone_slug,
                from_al.meta.mal_id,
                from_al.ru_episodes.len(),
                from_al.eng_episodes.len()
            );
            assert_eq!(from_al.anizone_slug.as_deref(), Some("7rh1swmx"));
            assert!(from_al.eng_episodes.len() >= 13);

            let stream = anizone::get_stream("7rh1swmx", "1").await.expect("ep1 stream");
            println!(
                "EP1_STREAM: tracks={:?} qualities={:?} subs={}",
                stream.audio_tracks,
                stream.qualities,
                stream.subtitles.len()
            );
            assert!(
                stream
                    .audio_tracks
                    .iter()
                    .any(|t| t.language.starts_with("en") || t.name.to_lowercase().contains("eng")),
                "expected English dub audio track!"
            );
        });
    }
}
