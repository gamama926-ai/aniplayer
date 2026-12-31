use crate::models::VocabWord;
use crate::translate;
use std::collections::{HashMap, HashSet};

const MIN_MS: u64 = 60 * 1000;
const HOUR_MS: u64 = 60 * MIN_MS;
const DAY_MS: u64 = 24 * HOUR_MS;

/// Character classes for mixed EN/JP subtitle tokenization:
/// - `0`: latin / digit / other letters (including `'`, `’`, `-` inside words)
/// - `1`: kanji (`U+4E00..=U+9FFF`, `U+3400..=U+4DBF`, `々`)
/// - `2`: hiragana (`U+3040..=U+309F`)
/// - `3`: katakana (`U+30A0..=U+30FF`, `ー`, `U+FF66..=U+FF9F`)
/// - `4`: whitespace or punctuation (including CJK punctuation)
pub fn char_class(c: char) -> u8 {
    if c.is_whitespace() {
        return 4;
    }
    let u = c as u32;
    if (0x3000..=0x303F).contains(&u)
        || (0xFF01..=0xFF0F).contains(&u)
        || (0xFF1A..=0xFF20).contains(&u)
        || (0xFF3B..=0xFF40).contains(&u)
        || (0xFF5B..=0xFF65).contains(&u)
        || matches!(
            c,
            '「' | '」' | '『' | '』' | '、' | '。' | '！' | '？' | '・' | '…' | '（' | '）'
        )
    {
        return 4;
    }
    if matches!(c, '\'' | '’' | '-') {
        return 0;
    }
    if (0x4E00..=0x9FFF).contains(&u) || (0x3400..=0x4DBF).contains(&u) || c == '々' {
        return 1;
    }
    if (0x3040..=0x309F).contains(&u) {
        return 2;
    }
    if (0x30A0..=0x30FF).contains(&u) || c == 'ー' || (0xFF66..=0xFF9F).contains(&u) {
        return 3;
    }
    if c.is_alphanumeric() {
        return 0;
    }
    4
}

/// Returns true if a token boundary should occur between `prev` and `cur`.
/// Kanji followed by up to 2 hiragana characters stays merged as one word (okurigana).
pub fn is_boundary(prev: u8, cur: u8, hira_after_kanji: usize) -> bool {
    if prev == 4 || cur == 4 {
        return true;
    }
    if prev == cur {
        return false;
    }
    if prev == 1 && cur == 2 && hira_after_kanji < 2 {
        return false;
    }
    if prev == 2 && cur == 2 {
        return false;
    }
    true
}

pub fn detect_lang(word: &str) -> &'static str {
    if word.chars().any(|c| matches!(char_class(c), 1 | 2 | 3)) {
        "ja"
    } else {
        "en"
    }
}

/// Normalizes an English or Japanese word to its canonical dictionary lemma
/// so inflected forms ("running", "runs", "ran", "friend's", "friends") map
/// to the same card and never create duplicates across episodes.
pub fn canonical_lemma(word: &str) -> String {
    let cleaned = translate::clean_word(word)
        .replace('’', "'")
        .trim()
        .to_lowercase();
    if cleaned.is_empty() {
        return cleaned;
    }
    if detect_lang(&cleaned) == "ja" {
        return cleaned;
    }
    // Strip English possessive 's
    let base = cleaned
        .strip_suffix("'s")
        .or_else(|| cleaned.strip_suffix("s'"))
        .unwrap_or(&cleaned);
    if base.len() <= 2 {
        return base.to_string();
    }

    // High-frequency English irregular verbs, nouns & comparatives
    const IRREGULARS: &[(&str, &str)] = &[
        ("am", "be"), ("is", "be"), ("are", "be"), ("was", "be"), ("were", "be"), ("been", "be"),
        ("has", "have"), ("had", "have"), ("having", "have"),
        ("does", "do"), ("did", "do"), ("done", "do"),
        ("went", "go"), ("gone", "go"), ("goes", "go"),
        ("ran", "run"), ("running", "run"),
        ("saw", "see"), ("seen", "see"),
        ("came", "come"), ("coming", "come"),
        ("became", "become"), ("becoming", "become"),
        ("made", "make"), ("making", "make"),
        ("took", "take"), ("taken", "take"), ("taking", "take"),
        ("gave", "give"), ("given", "give"), ("giving", "give"),
        ("forgave", "forgive"), ("forgiven", "forgive"),
        ("got", "get"), ("gotten", "get"), ("getting", "get"),
        ("forgot", "forget"), ("forgotten", "forget"), ("forgetting", "forget"),
        ("knew", "know"), ("known", "know"),
        ("thought", "think"), ("brought", "bring"), ("bought", "buy"),
        ("caught", "catch"), ("taught", "teach"), ("fought", "fight"), ("sought", "seek"),
        ("found", "find"), ("bound", "bind"), ("wound", "wind"),
        ("told", "tell"), ("sold", "sell"), ("held", "hold"),
        ("said", "say"), ("paid", "pay"), ("laid", "lay"),
        ("heard", "hear"), ("felt", "feel"), ("kept", "keep"), ("slept", "sleep"),
        ("wept", "weep"), ("swept", "sweep"), ("crept", "creep"),
        ("left", "leave"), ("leaving", "leave"), ("lost", "lose"), ("losing", "lose"),
        ("meant", "mean"), ("dealt", "deal"), ("dreamt", "dream"), ("learnt", "learn"),
        ("built", "build"), ("sent", "send"), ("spent", "spend"), ("lent", "lend"), ("bent", "bend"),
        ("met", "meet"), ("fed", "feed"), ("led", "lead"), ("bled", "bleed"),
        ("stood", "stand"), ("understood", "understand"),
        ("sat", "sit"), ("sitting", "sit"), ("spat", "spit"),
        ("won", "win"), ("winning", "win"), ("begun", "begin"), ("began", "begin"), ("beginning", "begin"),
        ("drank", "drink"), ("drunk", "drink"), ("sang", "sing"), ("sung", "sing"),
        ("sank", "sink"), ("sunk", "sink"), ("swam", "swim"), ("swum", "swim"), ("swimming", "swim"),
        ("rang", "ring"), ("rung", "ring"), ("sprang", "spring"), ("sprung", "spring"),
        ("broke", "break"), ("broken", "break"), ("spoke", "speak"), ("spoken", "speak"),
        ("chose", "choose"), ("chosen", "choose"), ("stole", "steal"), ("stolen", "steal"),
        ("woke", "wake"), ("woken", "wake"), ("froze", "freeze"), ("frozen", "freeze"),
        ("drove", "drive"), ("driven", "drive"), ("driving", "drive"),
        ("wrote", "write"), ("written", "write"), ("writing", "write"),
        ("rode", "ride"), ("ridden", "ride"), ("riding", "ride"),
        ("rose", "rise"), ("risen", "rise"), ("rising", "rise"),
        ("shook", "shake"), ("shaken", "shake"), ("fell", "fall"), ("fallen", "fall"),
        ("ate", "eat"), ("eaten", "eat"), ("hid", "hide"), ("hidden", "hide"), ("hiding", "hide"),
        ("bit", "bite"), ("bitten", "bite"), ("biting", "bite"),
        ("grew", "grow"), ("grown", "grow"), ("threw", "throw"), ("thrown", "throw"),
        ("flew", "fly"), ("flown", "fly"), ("drew", "draw"), ("drawn", "draw"),
        ("blew", "blow"), ("blown", "blow"), ("shown", "show"),
        ("wore", "wear"), ("worn", "wear"), ("tore", "tear"), ("torn", "tear"),
        ("swore", "swear"), ("sworn", "swear"), ("bore", "bear"), ("born", "bear"),
        ("died", "die"), ("dying", "die"), ("lying", "lie"), ("tying", "tie"),
        ("children", "child"), ("men", "man"), ("women", "woman"), ("people", "person"),
        ("teeth", "tooth"), ("feet", "foot"), ("mice", "mouse"),
        ("leaves", "leaf"), ("knives", "knife"), ("lives", "life"), ("wolves", "wolf"), ("thieves", "thief"),
        ("better", "good"), ("best", "good"), ("worse", "bad"), ("worst", "bad"),
    ];
    for &(inflected, lemma) in IRREGULARS {
        if base == inflected {
            return lemma.to_string();
        }
    }

    // Regular English inflection rules (ASCII-only to prevent UTF-8 char-boundary panics)
    if base.is_ascii() && base.len() >= 5 {
        if let Some(stem) = base.strip_suffix("ies") {
            return format!("{stem}y");
        }
        if let Some(stem) = base.strip_suffix("ied") {
            return format!("{stem}y");
        }
        if let Some(stem) = base.strip_suffix("ing") {
            if stem.len() >= 3 {
                let bytes = stem.as_bytes();
                let n = bytes.len();
                // Doubled final consonant (stopping -> stop, planning -> plan)
                if n >= 3 && bytes[n - 1] == bytes[n - 2] && !matches!(bytes[n - 1], b'l' | b's' | b'z') {
                    return stem[..n - 1].to_string();
                }
                // Silent-e restoration heuristics (believing -> believe, hoping -> hope, making -> make)
                if matches!(bytes[n - 1], b'v' | b'c' | b'g' | b'z')
                    || stem.ends_with("ak")
                    || stem.ends_with("at")
                    || stem.ends_with("ic")
                    || stem.ends_with("us")
                    || stem.ends_with("op")
                {
                    return format!("{stem}e");
                }
                return stem.to_string();
            }
        }
    }
    if base.is_ascii() && base.len() >= 5 {
        if let Some(stem) = base.strip_suffix("ed") {
            if stem.len() >= 3 {
                let bytes = stem.as_bytes();
                let n = bytes.len();
                if n >= 3 && bytes[n - 1] == bytes[n - 2] && !matches!(bytes[n - 1], b'l' | b's' | b'z') {
                    return stem[..n - 1].to_string();
                }
                if matches!(bytes[n - 1], b'v' | b'c' | b'g' | b'z')
                    || stem.ends_with("at")
                    || stem.ends_with("us")
                    || stem.ends_with("lik")
                    || stem.ends_with("hop")
                    || stem.ends_with("lov")
                {
                    return format!("{stem}e");
                }
                return stem.to_string();
            }
        }
    }
    if base.len() >= 4 {
        if let Some(stem) = base.strip_suffix("es") {
            if stem.ends_with("ch")
                || stem.ends_with("sh")
                || stem.ends_with('x')
                || stem.ends_with('z')
                || stem.ends_with('s')
                || stem.ends_with('o')
            {
                return stem.to_string();
            }
        }
        if let Some(stem) = base.strip_suffix('s') {
            if !stem.ends_with('s')
                && !stem.ends_with('u')
                && !stem.ends_with('i')
                && !base.ends_with("is")
            {
                return stem.to_string();
            }
        }
    }
    base.to_string()
}

pub fn vocab_key(word: &str) -> String {
    canonical_lemma(word)
}

/// Merges duplicate / inflected entries sharing the same canonical lemma.
/// Preserves the strongest SRS progress, combines translations, surface forms, and anime contexts.
/// Returns the number of merged duplicates removed.
pub fn deduplicate_vocab(words: &mut Vec<VocabWord>) -> usize {
    let mut index_by_key: HashMap<String, usize> = HashMap::new();
    let mut out: Vec<VocabWord> = Vec::with_capacity(words.len());
    let mut removed = 0usize;

    for mut w in words.drain(..) {
        let key = vocab_key(&w.word);
        if key.is_empty() {
            removed += 1;
            continue;
        }
        w.key = key.clone();
        if let Some(&idx) = index_by_key.get(&key) {
            let dst = &mut out[idx];
            // Prefer shorter/base word form for display (e.g. "run" over "running")
            if w.word.chars().count() < dst.word.chars().count() {
                let old = dst.word.clone();
                if !old.is_empty() && !dst.forms.iter().any(|f| f.eq_ignore_ascii_case(&old)) {
                    dst.forms.push(old);
                }
                dst.word = w.word.clone();
            } else if !w.word.eq_ignore_ascii_case(&dst.word)
                && !dst.forms.iter().any(|f| f.eq_ignore_ascii_case(&w.word))
            {
                dst.forms.push(w.word.clone());
            }
            for f in w.forms {
                if !f.eq_ignore_ascii_case(&dst.word)
                    && !dst.forms.iter().any(|x| x.eq_ignore_ascii_case(&f))
                {
                    dst.forms.push(f);
                }
            }
            if dst.translation.trim().is_empty() && !w.translation.trim().is_empty() {
                dst.translation = w.translation.clone();
            } else if !w.translation.trim().is_empty()
                && !matches_any_meaning(dst, &w.translation)
            {
                dst.alt_translations.push(w.translation.clone());
            }
            for alt in w.alt_translations {
                if !alt.trim().is_empty() && !matches_any_meaning(dst, &alt) {
                    dst.alt_translations.push(alt);
                }
            }
            if dst.context.trim().is_empty() && !w.context.trim().is_empty() {
                dst.context = w.context;
                if dst.context_translation.trim().is_empty() {
                    dst.context_translation = w.context_translation;
                }
            } else if !w.context.trim().is_empty()
                && !w.context.eq_ignore_ascii_case(&dst.context)
                && !dst.extra_contexts.iter().any(|c| c.eq_ignore_ascii_case(&w.context))
                && dst.extra_contexts.len() < 4
            {
                dst.extra_contexts.push(w.context);
            }
            if dst.note.trim().is_empty() && !w.note.trim().is_empty() {
                dst.note = w.note;
            }
            // Merge SRS stats cleanly (preserve progress)
            dst.level = dst.level.max(w.level);
            dst.correct = dst.correct.max(w.correct);
            dst.wrong = dst.wrong.max(w.wrong);
            dst.streak = dst.streak.max(w.streak);
            dst.stability = dst.stability.max(w.stability);
            dst.interval_ms = dst.interval_ms.max(w.interval_ms);
            dst.last_seen_at = dst.last_seen_at.max(w.last_seen_at);
            if dst.added_at == 0 || (w.added_at > 0 && w.added_at < dst.added_at) {
                dst.added_at = w.added_at;
            }
            dst.due_at = dst.due_at.max(w.due_at);
            removed += 1;
        } else {
            index_by_key.insert(key, out.len());
            out.push(w);
        }
    }
    *words = out;
    removed
}

/// Returns all normalized meanings of a word (primary translation + alt translations,
/// split on `,`, `;`, `/`) without duplicates.
pub fn all_meanings(w: &VocabWord) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let mut push_parts = |raw: &str| {
        for part in raw.split(|c| matches!(c, ',' | ';' | '/')) {
            let trimmed = part.trim();
            if trimmed.is_empty() {
                continue;
            }
            let key = trimmed.to_lowercase();
            if seen.insert(key) {
                out.push(trimmed.to_string());
            }
        }
    };
    push_parts(&w.translation);
    for alt in &w.alt_translations {
        push_parts(alt);
    }
    out
}

/// Returns true if `candidate` matches any meaning of `w` (case-insensitive).
pub fn matches_any_meaning(w: &VocabWord, candidate: &str) -> bool {
    let c = candidate.trim().to_lowercase();
    if c.is_empty() {
        return false;
    }
    if w.translation.trim().to_lowercase() == c {
        return true;
    }
    all_meanings(w).iter().any(|m| m.to_lowercase() == c)
}

/// Returns true if two words share any meaning (so they must not be used as
/// false distractors against each other or paired ambiguously).
pub fn shares_meaning(a: &VocabWord, b: &VocabWord) -> bool {
    let ma: HashSet<String> = all_meanings(a)
        .into_iter()
        .map(|s| s.to_lowercase())
        .collect();
    if ma.is_empty() {
        return false;
    }
    all_meanings(b)
        .into_iter()
        .any(|s| ma.contains(&s.to_lowercase()))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnswerQuality {
    Again,
    Hard,
    Good,
    Easy,
}

fn effective_ease(w: &VocabWord) -> f32 {
    if w.ease < 1.0 {
        2.3
    } else {
        w.ease.clamp(1.3, 3.2)
    }
}

fn effective_stability_days(w: &VocabWord) -> f32 {
    if w.stability > 0.01 {
        w.stability
    } else if w.interval_ms > 0 {
        (w.interval_ms as f64 / DAY_MS as f64) as f32
    } else {
        0.0
    }
}

fn effective_difficulty(w: &VocabWord) -> f32 {
    if w.difficulty < 1.0 {
        5.0
    } else {
        w.difficulty.clamp(1.0, 10.0)
    }
}

/// FSRS-4.5 power-law memory retrievability R(t) in [0.0, 1.0].
/// Represents the estimated probability of recalling the word right now.
pub fn retrievability(w: &VocabWord, now_ms: u64) -> f32 {
    if w.correct == 0 && w.wrong == 0 {
        return 1.0;
    }
    let s = effective_stability_days(w);
    if s <= 0.001 {
        return 0.0;
    }
    let elapsed_days = now_ms.saturating_sub(w.last_seen_at) as f64 / DAY_MS as f64;
    if elapsed_days <= 0.0 {
        return 1.0;
    }
    (1.0 + (elapsed_days as f32) / (9.0 * s)).powf(-1.0).clamp(0.0, 1.0)
}

/// Formats a human-readable predicted interval for Anki-style rating buttons.
pub fn preview_next_interval(w: &VocabWord, quality: AnswerQuality, now_ms: u64) -> String {
    let mut sim = w.clone();
    apply_review(&mut sim, quality, now_ms);
    if sim.interval_ms == 0 {
        "<1 мин".to_string()
    } else if sim.interval_ms < HOUR_MS {
        format!("{} мин", (sim.interval_ms / MIN_MS).max(1))
    } else if sim.interval_ms < DAY_MS {
        format!("{} ч", (sim.interval_ms / HOUR_MS).max(1))
    } else {
        let days = (sim.interval_ms as f64 / DAY_MS as f64).round().max(1.0) as u64;
        if days >= 30 {
            format!("{} мес", (days / 30).max(1))
        } else {
            format!("{days} д")
        }
    }
}

/// FSRS-inspired spaced repetition scheduler (Anki FSRS-4.5 model).
/// - Tracks Memory Stability (`stability`, days) and Difficulty (`difficulty`, 1..=10).
/// - Uses actual elapsed Retrievability `R(t)` to scale stability gain (desirable difficulty:
///   recalling a word right before forgetting strengthens memory more than immediate re-clicking).
/// - Keeps `level` (0..=5) and `ease` cleanly updated for UI compatibility.
pub fn apply_review(w: &mut VocabWord, quality: AnswerQuality, now_ms: u64) {
    let ease = effective_ease(w);
    let prev_s = effective_stability_days(w);
    let prev_d = effective_difficulty(w);
    let r = retrievability(w, now_ms);
    w.last_seen_at = now_ms;

    match quality {
        AnswerQuality::Again => {
            w.level = 0;
            w.streak = 0;
            w.wrong = w.wrong.saturating_add(1);
            w.lapses = w.lapses.saturating_add(1);
            w.ease = (ease - 0.25).max(1.3);
            w.difficulty = (prev_d + 1.2).clamp(1.0, 10.0);
            w.stability = if prev_s > 0.5 { (prev_s * 0.25).max(0.1) } else { 0.0 };
            w.interval_ms = 0;
            w.due_at = now_ms;
        }
        AnswerQuality::Hard => {
            w.level = w.level.max(1).min(5);
            w.correct = w.correct.saturating_add(1);
            w.streak = w.streak.saturating_add(1);
            w.ease = (ease - 0.12).max(1.3);
            w.difficulty = (prev_d + 0.45).clamp(1.0, 10.0);
            let next_s = if prev_s < 0.05 {
                0.25 // ~6 hours initial hard step
            } else {
                (prev_s * 1.25).clamp(0.25, 30.0)
            };
            w.stability = next_s;
            let next_iv = ((next_s as f64) * DAY_MS as f64) as u64;
            w.interval_ms = next_iv.clamp(5 * MIN_MS, 30 * DAY_MS);
            w.due_at = now_ms.saturating_add(w.interval_ms);
        }
        AnswerQuality::Good => {
            w.level = w.level.saturating_add(1).min(5);
            w.correct = w.correct.saturating_add(1);
            w.streak = w.streak.saturating_add(1);
            w.ease = (ease + 0.05).min(3.2);
            w.difficulty = (prev_d - 0.15).clamp(1.0, 10.0);
            let next_s = if prev_s < 0.05 {
                match w.level {
                    1 => 0.007, // 10 min learning step
                    2 => 0.5,   // 12 hours
                    _ => 1.0,   // 1 day
                }
            } else {
                // FSRS desirable-difficulty stability gain: harder retrieval (lower R) yields bigger boost
                let d_factor = (11.0 - w.difficulty) * 0.24;
                let r_bonus = 1.0 + (1.0 - r) * 1.4;
                let mult = (1.0 + d_factor * r_bonus).clamp(1.35, 3.2);
                (prev_s * mult).clamp(0.5, 120.0)
            };
            w.stability = next_s;
            let next_iv = if w.level == 1 && prev_s < 0.05 {
                10 * MIN_MS
            } else {
                ((next_s as f64) * DAY_MS as f64) as u64
            };
            w.interval_ms = next_iv.clamp(10 * MIN_MS, 120 * DAY_MS);
            w.due_at = now_ms.saturating_add(w.interval_ms);
        }
        AnswerQuality::Easy => {
            w.level = w.level.saturating_add(2).min(5);
            w.correct = w.correct.saturating_add(1);
            w.streak = w.streak.saturating_add(1);
            w.ease = (ease + 0.15).min(3.2);
            w.difficulty = (prev_d - 0.6).clamp(1.0, 10.0);
            let next_s = if prev_s < 0.05 {
                3.0 // 3 days immediate graduation
            } else {
                let d_factor = (11.0 - w.difficulty) * 0.30;
                let mult = (1.5 + d_factor).clamp(2.0, 4.0);
                (prev_s * mult).clamp(3.0, 180.0)
            };
            w.stability = next_s;
            let next_iv = ((next_s as f64) * DAY_MS as f64) as u64;
            w.interval_ms = next_iv.clamp(2 * DAY_MS, 180 * DAY_MS);
            w.due_at = now_ms.saturating_add(w.interval_ms);
        }
    }
}

/// A word is considered "weak" ONLY after actual mistakes (freshly added words start equal).
pub fn is_weak_word(w: &VocabWord) -> bool {
    w.wrong > 0 && (w.level == 0 || w.wrong >= w.correct || effective_ease(w) < 2.0)
}

pub fn weakness_score(w: &VocabWord) -> i32 {
    if w.correct == 0 && w.wrong == 0 {
        return 0;
    }
    let err_bias = (w.wrong as i32 * 3) - (w.correct as i32);
    let lvl_bias = (5 - w.level.min(5) as i32) * 2;
    let ease_bias = if effective_ease(w) < 1.9 { 3 } else { 0 };
    err_bias + lvl_bias + ease_bias
}

pub fn memory_status_label(w: &VocabWord) -> &'static str {
    if w.correct == 0 && w.wrong == 0 {
        "Новое"
    } else if is_weak_word(w) {
        "Сложное"
    } else if w.level <= 2 {
        "Учу"
    } else if w.level <= 4 {
        "Закрепляю"
    } else {
        "Выучено"
    }
}

pub fn format_due_label(w: &VocabWord, now_ms: u64) -> String {
    if w.due_at <= now_ms {
        return "Сейчас".to_string();
    }
    let rem = w.due_at - now_ms;
    if rem < HOUR_MS {
        let mins = (rem / MIN_MS).max(1);
        format!("через {mins} мин")
    } else if rem < DAY_MS {
        let hrs = (rem / HOUR_MS).max(1);
        format!("через {hrs} ч")
    } else {
        let days = (rem / DAY_MS).max(1);
        format!("через {days} д")
    }
}

#[derive(Debug, Clone)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed | 1)
    }

    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    pub fn below(&mut self, n: usize) -> usize {
        if n == 0 {
            0
        } else {
            (self.next_u64() as usize) % n
        }
    }

    pub fn shuffle<T>(&mut self, slice: &mut [T]) {
        if slice.len() <= 1 {
            return;
        }
        for i in (1..slice.len()).rev() {
            let j = self.below(i + 1);
            slice.swap(i, j);
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionPick {
    pub key: String,
    pub is_refresher: bool,
}

/// Smart adaptive session builder using ONLY the user's own dictionary:
/// 1. Due words come first, ordered by difficulty (actual mistakes first; all untested words equal).
/// 2. Reserves 1–2 "refresher" slots (when `n >= 4`) for known words with the oldest `last_seen_at`,
///    so long-unseen known words occasionally pop up to prevent forgetting.
/// 3. Fills remaining slots with least-mastered / oldest-seen words.
pub fn pick_smart_session(
    words: &[VocabWord],
    n: usize,
    now_ms: u64,
    rng: &mut Rng,
) -> Vec<SessionPick> {
    if words.is_empty() || n == 0 {
        return Vec::new();
    }

    let mut due: Vec<&VocabWord> = Vec::new();
    let mut known_not_due: Vec<&VocabWord> = Vec::new();
    let mut other_not_due: Vec<&VocabWord> = Vec::new();

    for w in words {
        if w.due_at <= now_ms {
            due.push(w);
        } else if w.level >= 2 {
            known_not_due.push(w);
        } else {
            other_not_due.push(w);
        }
    }

    // Shuffle due first so all equal-hierarchy untested words get fair random order
    rng.shuffle(&mut due);
    due.sort_by(|a, b| {
        weakness_score(b)
            .cmp(&weakness_score(a))
            .then_with(|| a.level.cmp(&b.level))
    });

    known_not_due.sort_by(|a, b| {
        a.last_seen_at
            .cmp(&b.last_seen_at)
            .then_with(|| a.due_at.cmp(&b.due_at))
    });

    other_not_due.sort_by(|a, b| {
        a.level
            .cmp(&b.level)
            .then_with(|| a.last_seen_at.cmp(&b.last_seen_at))
    });

    let target = n.min(words.len());
    let refresher_slots = if target >= 4 && !known_not_due.is_empty() {
        (target / 5).max(1).min(2).min(known_not_due.len())
    } else {
        0
    };
    let main_slots = target.saturating_sub(refresher_slots);

    let mut picked: Vec<SessionPick> = Vec::with_capacity(target);
    let mut used: HashSet<&str> = HashSet::new();

    for w in due.into_iter().chain(other_not_due.into_iter()) {
        if picked.len() >= main_slots {
            break;
        }
        if used.insert(w.key.as_str()) {
            picked.push(SessionPick {
                key: w.key.clone(),
                is_refresher: false,
            });
        }
    }

    let mut added_refreshers = 0usize;
    for w in &known_not_due {
        if picked.len() >= target || added_refreshers >= refresher_slots {
            break;
        }
        if used.insert(w.key.as_str()) {
            picked.push(SessionPick {
                key: w.key.clone(),
                is_refresher: true,
            });
            added_refreshers += 1;
        }
    }

    for w in &known_not_due {
        if picked.len() >= target {
            break;
        }
        if used.insert(w.key.as_str()) {
            picked.push(SessionPick {
                key: w.key.clone(),
                is_refresher: true,
            });
        }
    }

    rng.shuffle(&mut picked);
    picked
}

/// Builds up to 4 translation choices strictly from the user's own dictionary
/// (ZERO invented/hardcoded fallback words), excluding any word that shares a meaning with `target`.
pub fn make_translation_choices(
    target: &VocabWord,
    words: &[VocabWord],
    rng: &mut Rng,
) -> Vec<String> {
    let mut seen: HashSet<String> = HashSet::new();
    let mut out: Vec<String> = Vec::with_capacity(4);
    let c_trim = target.translation.trim();
    if !c_trim.is_empty() {
        seen.insert(c_trim.to_lowercase());
        out.push(c_trim.to_string());
    }

    let mut cands: Vec<&VocabWord> = words
        .iter()
        .filter(|w| {
            w.key != target.key
                && !w.translation.trim().is_empty()
                && !shares_meaning(target, w)
        })
        .collect();
    rng.shuffle(&mut cands);

    for w in cands {
        if out.len() >= 4 {
            break;
        }
        let tr = w.translation.trim();
        let k = tr.to_lowercase();
        if !matches_any_meaning(target, tr) && seen.insert(k) {
            out.push(tr.to_string());
        }
    }

    rng.shuffle(&mut out);
    out
}

/// Builds up to 4 word choices strictly from the user's own dictionary
/// (preferring same language, then any other dictionary word), excluding synonyms of `target`.
pub fn make_word_choices(
    target: &VocabWord,
    words: &[VocabWord],
    rng: &mut Rng,
) -> Vec<String> {
    let mut seen: HashSet<String> = HashSet::new();
    let mut out: Vec<String> = Vec::with_capacity(4);
    let c_trim = target.word.trim();
    if !c_trim.is_empty() {
        seen.insert(c_trim.to_lowercase());
        out.push(c_trim.to_string());
    }

    let mut same_lang: Vec<&VocabWord> = words
        .iter()
        .filter(|w| w.key != target.key && w.lang == target.lang && !shares_meaning(target, w))
        .collect();
    rng.shuffle(&mut same_lang);

    let mut other_lang: Vec<&VocabWord> = words
        .iter()
        .filter(|w| w.key != target.key && w.lang != target.lang && !shares_meaning(target, w))
        .collect();
    rng.shuffle(&mut other_lang);

    for w in same_lang.into_iter().chain(other_lang.into_iter()) {
        if out.len() >= 4 {
            break;
        }
        let wd = w.word.trim();
        let k = wd.to_lowercase();
        if !wd.is_empty() && seen.insert(k) {
            out.push(wd.to_string());
        }
    }

    rng.shuffle(&mut out);
    out
}

/// Replaces the first occurrence of `word` in `context` with `"____"`.
pub fn cloze(context: &str, word: &str) -> Option<String> {
    let target = translate::clean_word(word);
    let ctx = translate::normalize_sentence(context);
    if ctx.is_empty() || target.is_empty() {
        return None;
    }

    if detect_lang(&target) == "ja" {
        let pos = ctx.find(&target)?;
        let mut out = String::with_capacity(ctx.len() + 4);
        out.push_str(&ctx[..pos]);
        out.push_str("____");
        out.push_str(&ctx[pos + target.len()..]);
        return Some(out);
    }

    let target_lower = target.to_lowercase();
    let chars: Vec<(usize, char)> = ctx.char_indices().collect();
    let mut i = 0usize;
    while i < chars.len() {
        let c = chars[i].1;
        if !c.is_alphanumeric() && c != '\'' && c != '’' {
            i += 1;
            continue;
        }
        let start = i;
        while i < chars.len() {
            let ch = chars[i].1;
            if ch.is_alphanumeric() || ch == '\'' || ch == '’' || ch == '-' {
                i += 1;
            } else {
                break;
            }
        }
        let b_start = chars[start].0;
        let b_end = if i < chars.len() {
            chars[i].0
        } else {
            ctx.len()
        };
        if translate::clean_word(&ctx[b_start..b_end]).to_lowercase() == target_lower {
            let mut out = String::with_capacity(ctx.len() + 4);
            out.push_str(&ctx[..b_start]);
            out.push_str("____");
            out.push_str(&ctx[b_end..]);
            return Some(out);
        }
    }
    None
}

/// Splits a sequence of characters from a subtitle row into token index spans
/// using `char_class` / `is_boundary` (handles both EN and JP okurigana).
pub fn tokenize_chars(chars: &[char]) -> Vec<(usize, usize)> {
    let mut spans = Vec::new();
    let mut i = 0usize;
    while i < chars.len() {
        let cls = char_class(chars[i]);
        if cls == 4 {
            i += 1;
            continue;
        }
        let start = i;
        let mut prev = cls;
        let mut saw_kanji = cls == 1;
        let mut hira_after_kanji = 0usize;
        i += 1;
        while i < chars.len() {
            let cur = char_class(chars[i]);
            if cur == 4 {
                break;
            }
            if is_boundary(prev, cur, hira_after_kanji) {
                if !(saw_kanji && prev == 2 && cur == 2 && hira_after_kanji < 2) {
                    break;
                }
            }
            if cur == 1 {
                saw_kanji = true;
                hira_after_kanji = 0;
            } else if saw_kanji && cur == 2 {
                hira_after_kanji += 1;
            } else {
                saw_kanji = false;
                hira_after_kanji = 0;
            }
            prev = cur;
            i += 1;
        }
        spans.push((start, i));
    }
    spans
}

/// Formats UTC-adjusted day key `"YYYY-MM-DD"` from Unix epoch milliseconds
/// using civil-from-days arithmetic (zero external date crates).
pub fn day_key_from_ms(epoch_ms: u64) -> String {
    // Shift by +3h so Moscow local midnight aligns naturally for the user
    let local_sec = (epoch_ms / 1000).saturating_add(3 * 3600);
    let days = (local_sec / 86_400) as i64;
    let (y, m, d) = civil_from_days(days);
    format!("{y:04}-{m:02}-{d:02}")
}

fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    (y, m as u32, d as u32)
}

pub fn record_activity(activity: &mut HashMap<String, u32>, now_ms: u64, count: u32) {
    if count == 0 {
        return;
    }
    let key = day_key_from_ms(now_ms);
    let entry = activity.entry(key).or_insert(0);
    *entry = entry.saturating_add(count);
}

/// Returns `(day_key, count)` for the last `days` calendar days (oldest -> today).
pub fn recent_activity(
    activity: &HashMap<String, u32>,
    now_ms: u64,
    days: usize,
) -> Vec<(String, u32)> {
    let mut out = Vec::with_capacity(days);
    for back in (0..days).rev() {
        let ts = now_ms.saturating_sub((back as u64) * DAY_MS);
        let k = day_key_from_ms(ts);
        let c = activity.get(&k).copied().unwrap_or(0);
        out.push((k, c));
    }
    out
}

/// Current consecutive-day study streak (counting today, or yesterday if today is 0 so far).
pub fn activity_streak(activity: &HashMap<String, u32>, now_ms: u64) -> u32 {
    let today_k = day_key_from_ms(now_ms);
    let start_back = if activity.get(&today_k).copied().unwrap_or(0) > 0 {
        0u64
    } else {
        1u64
    };
    let mut streak = 0u32;
    for offset in 0..365u64 {
        let ts = now_ms.saturating_sub((start_back + offset) * DAY_MS);
        let k = day_key_from_ms(ts);
        if activity.get(&k).copied().unwrap_or(0) > 0 {
            streak += 1;
        } else {
            break;
        }
    }
    streak
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TypedMatch {
    Exact,
    Typo,
    Wrong,
}

/// Unicode-safe Damerau-Levenshtein edit distance (treats adjacent transpositions like
/// "beleive" -> "believe" as 1 typo, just like WaniKani / Memrise).
pub fn levenshtein_distance(a: &str, b: &str) -> usize {
    let ac: Vec<char> = a.chars().collect();
    let bc: Vec<char> = b.chars().collect();
    let m = ac.len();
    let n = bc.len();
    if m == 0 {
        return n;
    }
    if n == 0 {
        return m;
    }
    let mut d = vec![vec![0usize; n + 1]; m + 1];
    for i in 0..=m {
        d[i][0] = i;
    }
    for j in 0..=n {
        d[0][j] = j;
    }
    for i in 1..=m {
        for j in 1..=n {
            let cost = if ac[i - 1] == bc[j - 1] { 0 } else { 1 };
            let mut val = (d[i - 1][j] + 1)
                .min(d[i][j - 1] + 1)
                .min(d[i - 1][j - 1] + cost);
            if i > 1 && j > 1 && ac[i - 1] == bc[j - 2] && ac[i - 2] == bc[j - 1] {
                val = val.min(d[i - 2][j - 2] + 1);
            }
            d[i][j] = val;
        }
    }
    d[m][n]
}

/// Evaluates a typed answer against `target` (including its lemma, saved inflected forms,
/// and synonyms in the user's dictionary) with 1-char typo tolerance for words >= 5 chars.
pub fn check_typed_answer(typed: &str, target: &VocabWord, all_words: &[VocabWord]) -> TypedMatch {
    let raw_typed = translate::clean_word(typed).to_lowercase();
    if raw_typed.is_empty() {
        return TypedMatch::Wrong;
    }
    let typed_lemma = vocab_key(&raw_typed);
    let target_raw = translate::clean_word(&target.word).to_lowercase();
    if raw_typed == target_raw
        || typed_lemma == target.key
        || target.forms.iter().any(|f| translate::clean_word(f).to_lowercase() == raw_typed)
        || all_words.iter().any(|o| o.key == typed_lemma && shares_meaning(target, o))
    {
        return TypedMatch::Exact;
    }
    let min_len = target_raw.chars().count().min(raw_typed.chars().count());
    if min_len >= 5 && levenshtein_distance(&raw_typed, &target_raw) <= 1 {
        return TypedMatch::Typo;
    }
    if min_len >= 5 && levenshtein_distance(&typed_lemma, &target.key) <= 1 {
        return TypedMatch::Typo;
    }
    TypedMatch::Wrong
}

/// Splits a mined anime sentence into 3..=10 clean tiles for the Sentence Builder exercise.
/// Works for both English (words) and Japanese (tokenized chunks).
pub fn sentence_tiles(sentence: &str, lang: &str) -> Option<Vec<String>> {
    let s = sentence.trim();
    if s.is_empty() {
        return None;
    }
    let tokens: Vec<String> = if lang == "ja" {
        let chars: Vec<char> = s.chars().collect();
        tokenize_chars(&chars)
            .into_iter()
            .map(|(a, b)| chars[a..b].iter().collect::<String>())
            .filter(|t| !t.trim().is_empty())
            .collect()
    } else {
        s.split_whitespace()
            .map(|w| w.trim_matches(|c: char| matches!(c, '"' | '«' | '»' | '(' | ')')))
            .filter(|w| !w.is_empty())
            .map(|w| w.to_string())
            .collect()
    };
    if tokens.len() < 3 || tokens.len() > 10 {
        return None;
    }
    Some(tokens)
}

/// Splits `sentence` into `(before, match, after)` around `target` (or any of `forms`)
/// so the UI can highlight the target word inside its real anime context.
pub fn split_for_highlight<'a>(sentence: &'a str, word: &str, forms: &[String]) -> Option<(&'a str, &'a str, &'a str)> {
    let candidates = std::iter::once(word).chain(forms.iter().map(|s| s.as_str()));
    let lower_sent = sentence.to_lowercase();
    for cand in candidates {
        let c = translate::clean_word(cand).to_lowercase();
        if c.is_empty() {
            continue;
        }
        if let Some(pos) = lower_sent.find(&c) {
            let end = pos + c.len();
            if sentence.is_char_boundary(pos) && sentence.is_char_boundary(end) {
                return Some((&sentence[..pos], &sentence[pos..end], &sentence[end..]));
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn split_tokens(s: &str) -> Vec<String> {
        let chars: Vec<char> = s.chars().collect();
        tokenize_chars(&chars)
            .into_iter()
            .map(|(a, b)| chars[a..b].iter().collect())
            .collect()
    }

    #[test]
    fn tokenization_en_and_jp() {
        assert_eq!(split_tokens("don't give up!"), vec!["don't", "give", "up"]);
        assert_eq!(split_tokens("食べる"), vec!["食べる"]);
        assert_eq!(split_tokens("私は学校"), vec!["私は", "学校"]);
        assert_eq!(split_tokens("「おはよう！」"), vec!["おはよう"]);
        assert_eq!(detect_lang("食べる"), "ja");
        assert_eq!(detect_lang("friend"), "en");
    }

    #[test]
    fn fresh_words_start_equal_and_multi_meanings_prevent_bad_distractors() {
        let a = VocabWord {
            key: "run".into(),
            word: "run".into(),
            lang: "en".into(),
            translation: "бежать".into(),
            alt_translations: vec!["управлять".into(), "работать".into()],
            ..Default::default()
        };
        let b = VocabWord {
            key: "work".into(),
            word: "work".into(),
            lang: "en".into(),
            translation: "работать".into(),
            ..Default::default()
        };
        let c = VocabWord {
            key: "sky".into(),
            word: "sky".into(),
            lang: "en".into(),
            translation: "небо".into(),
            ..Default::default()
        };

        // Untested words are equal and NOT marked weak
        assert!(!is_weak_word(&a));
        assert_eq!(weakness_score(&a), 0);
        assert_eq!(memory_status_label(&a), "Новое");

        // Multi-meaning detection
        assert!(matches_any_meaning(&a, "управлять"));
        assert!(shares_meaning(&a, &b));
        assert!(!shares_meaning(&a, &c));

        // Choices come ONLY from user's words and exclude synonyms (`work`)
        let mut rng = Rng::new(7);
        let choices = make_translation_choices(&a, &[a.clone(), b.clone(), c.clone()], &mut rng);
        assert_eq!(choices.len(), 2);
        assert!(choices.contains(&"бежать".to_string()));
        assert!(choices.contains(&"небо".to_string()));
        assert!(!choices.contains(&"работать".to_string()));
    }

    #[test]
    fn adaptive_srs_and_stale_refreshers() {
        let now = 100 * DAY_MS;
        let mut w = VocabWord {
            word: "dream".into(),
            key: "dream".into(),
            ..Default::default()
        };
        apply_review(&mut w, AnswerQuality::Good, now);
        assert_eq!(w.level, 1);
        apply_review(&mut w, AnswerQuality::Easy, now + 1000);
        assert_eq!(w.level, 3);
        apply_review(&mut w, AnswerQuality::Again, now + 2000);
        assert!(is_weak_word(&w));

        let words = vec![
            VocabWord { key: "weak".into(), level: 0, wrong: 3, due_at: now - 10, ..Default::default() },
            VocabWord { key: "due1".into(), level: 0, due_at: now - 10, ..Default::default() },
            VocabWord { key: "due2".into(), level: 0, due_at: now - 10, ..Default::default() },
            VocabWord { key: "due3".into(), level: 0, due_at: now - 10, ..Default::default() },
            VocabWord {
                key: "stale_known".into(),
                level: 5,
                due_at: now + 10 * DAY_MS,
                last_seen_at: now - 20 * DAY_MS,
                ..Default::default()
            },
        ];
        let mut rng = Rng::new(13);
        let picked = pick_smart_session(&words, 5, now, &mut rng);
        assert!(picked.iter().any(|p| p.key == "stale_known" && p.is_refresher));
    }

    #[test]
    fn cloze_en_jp_and_missing() {
        assert_eq!(
            cloze("Never lose your Dream again.", "dream"),
            Some("Never lose your ____ again.".to_string())
        );
        assert_eq!(
            cloze("私はりんごを食べる", "食べる"),
            Some("私はりんごを____".to_string())
        );
        assert_eq!(cloze("Hello world", "missing"), None);
    }

    #[test]
    fn activity_heatmap_and_streak() {
        let mut act = HashMap::new();
        let day0 = 1_700_000_000_000u64;
        record_activity(&mut act, day0 - 2 * DAY_MS, 5);
        record_activity(&mut act, day0 - DAY_MS, 12);
        record_activity(&mut act, day0, 3);
        let hist = recent_activity(&act, day0, 14);
        assert_eq!(hist.len(), 14);
        assert_eq!(hist[13].1, 3);
        assert_eq!(hist[12].1, 12);
        assert_eq!(activity_streak(&act, day0), 3);
    }

    #[test]
    fn lemmatization_and_deduplication_prevent_inflected_duplicates() {
        assert_eq!(vocab_key("running"), "run");
        assert_eq!(vocab_key("ran"), "run");
        assert_eq!(vocab_key("runs"), "run");
        assert_eq!(vocab_key("friends"), "friend");
        assert_eq!(vocab_key("friend's"), "friend");
        assert_eq!(vocab_key("believed"), "believe");
        assert_eq!(vocab_key("believing"), "believe");

        let mut list = vec![
            VocabWord {
                word: "running".into(),
                key: "running".into(),
                translation: "бежать".into(),
                context: "He was running fast.".into(),
                level: 2,
                ..Default::default()
            },
            VocabWord {
                word: "ran".into(),
                key: "ran".into(),
                translation: "бежать".into(),
                context: "She ran away.".into(),
                level: 1,
                ..Default::default()
            },
        ];
        let removed = deduplicate_vocab(&mut list);
        assert_eq!(removed, 1);
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].key, "run");
        assert_eq!(list[0].level, 2);
        assert_eq!(list[0].extra_contexts.len(), 1);
    }

    #[test]
    fn typo_tolerance_and_sentence_tiles() {
        let w = VocabWord {
            word: "believe".into(),
            key: "believe".into(),
            lang: "en".into(),
            translation: "верить".into(),
            ..Default::default()
        };
        assert_eq!(check_typed_answer("believe", &w, &[]), TypedMatch::Exact);
        assert_eq!(check_typed_answer("beleive", &w, &[]), TypedMatch::Typo);
        assert_eq!(check_typed_answer("banana", &w, &[]), TypedMatch::Wrong);

        let tiles = sentence_tiles("I never want to give up", "en").unwrap();
        assert_eq!(tiles.len(), 6);
        assert!(sentence_tiles("Hi there", "en").is_none());
    }
}
