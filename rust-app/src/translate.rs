use crate::api::http_client;
use crate::cache;
use crate::subtitles::SubCue;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::time::Instant;
use tokio::sync::mpsc;

const SENTENCE_CACHE_NAME: &str = "sentence_translations_v3";
const DICT_CACHE_NAME: &str = "word_dict_v3";
const LOOKAHEAD_CUES: usize = 5;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AlignSpan {
    pub src_start: usize,
    pub src_len: usize,
    pub dst_start: usize,
    pub dst_len: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SentenceTranslation {
    pub translated: String,
    #[serde(default)]
    pub spans: Vec<AlignSpan>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DictEntry {
    pub base_main: String,
    #[serde(default)]
    pub alts: Vec<String>,
    #[serde(default)]
    pub reading: Option<String>,
    #[serde(default)]
    pub pos: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TranslationResult {
    pub word: String,
    pub main: String,
    #[serde(default)]
    pub sentence: Option<String>,
    #[serde(default)]
    pub alts: Vec<String>,
    #[serde(default)]
    pub reading: Option<String>,
    #[serde(default)]
    pub pos: Option<String>,
    #[serde(default)]
    pub phrase_hint: Option<String>,
}

pub fn clean_word(raw: &str) -> String {
    raw.trim_matches(|c: char| !c.is_alphanumeric() && c != '\'' && c != '’' && c != '-')
        .trim_matches('-')
        .trim_matches('\'')
        .trim_matches('’')
        .to_string()
}

pub fn is_japanese_char(c: char) -> bool {
    matches!(
        c as u32,
        0x3040..=0x309F | 0x30A0..=0x30FF | 0x4E00..=0x9FFF | 0x3400..=0x4DBF
    )
}

pub fn is_japanese_text(s: &str) -> bool {
    s.chars().any(is_japanese_char)
}

pub fn is_translatable(word: &str) -> bool {
    let cleaned = clean_word(word);
    if cleaned.is_empty() || cleaned.chars().count() > 48 {
        return false;
    }
    let mut has_alpha = false;
    let mut has_non_cyrillic_alpha = false;
    for c in cleaned.chars() {
        if c.is_alphabetic() {
            has_alpha = true;
            if !('\u{0400}'..='\u{04FF}').contains(&c) {
                has_non_cyrillic_alpha = true;
            }
        }
    }
    has_alpha && has_non_cyrillic_alpha
}

pub fn normalize_sentence(s: &str) -> String {
    s.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

fn has_translatable_sentence(norm_sent: &str) -> bool {
    if norm_sent.is_empty() || norm_sent.chars().count() > 380 {
        return false;
    }
    let mut latin_or_jp = 0usize;
    let mut cyrillic = 0usize;
    for c in norm_sent.chars() {
        if ('\u{0400}'..='\u{04FF}').contains(&c) {
            cyrillic += 1;
        } else if c.is_alphabetic() {
            latin_or_jp += 1;
        }
    }
    latin_or_jp >= 2 && latin_or_jp >= cyrillic
}

/// Finds the `(char_start, char_end)` of the `occurrence`-th match of `target_word` in `sentence`.
pub fn find_word_char_span(
    sentence: &str,
    target_word: &str,
    occurrence: usize,
) -> Option<(usize, usize)> {
    let target_lower = clean_word(target_word).to_lowercase();
    if sentence.is_empty() || target_lower.is_empty() {
        return None;
    }

    let chars: Vec<char> = sentence.chars().collect();
    let is_jp = is_japanese_text(&target_lower);

    if is_jp {
        let needle: Vec<char> = target_lower.chars().collect();
        if needle.is_empty() || needle.len() > chars.len() {
            return None;
        }
        let mut seen = 0usize;
        let mut first_match = None;
        for i in 0..=chars.len() - needle.len() {
            if chars[i..i + needle.len()] == needle[..] {
                if first_match.is_none() {
                    first_match = Some((i, i + needle.len()));
                }
                if seen == occurrence {
                    return Some((i, i + needle.len()));
                }
                seen += 1;
            }
        }
        return first_match;
    }

    let mut i = 0usize;
    let mut seen = 0usize;
    let mut first_match = None;
    while i < chars.len() {
        if !chars[i].is_alphanumeric() && chars[i] != '\'' && chars[i] != '’' {
            i += 1;
            continue;
        }
        let start = i;
        while i < chars.len()
            && (chars[i].is_alphanumeric()
                || chars[i] == '\''
                || chars[i] == '’'
                || chars[i] == '-')
        {
            i += 1;
        }
        let token: String = chars[start..i].iter().collect();
        if clean_word(&token).to_lowercase() == target_lower {
            if first_match.is_none() {
                first_match = Some((start, i));
            }
            if seen == occurrence {
                return Some((start, i));
            }
            seen += 1;
        }
    }
    first_match
}

/// Parses Yandex `options=4` alignment string into fine-grained word/phrase spans.
/// Format: `clause_src0:len-clause_dst0:len,w1_s:l-w1_d:l,...;clause2_...`
pub fn parse_yandex_align(raw: &str) -> Vec<AlignSpan> {
    let mut out = Vec::new();
    for clause in raw.split(';') {
        let pairs: Vec<&str> = clause
            .split(',')
            .map(str::trim)
            .filter(|p| !p.is_empty())
            .collect();
        // When a clause has more than 1 pair, index 0 is the whole-clause header span.
        let start_idx = if pairs.len() > 1 { 1 } else { 0 };
        for pair in &pairs[start_idx..] {
            let Some((lhs, rhs)) = pair.split_once('-') else {
                continue;
            };
            let (Some((s0, sl)), Some((d0, dl))) = (lhs.split_once(':'), rhs.split_once(':')) else {
                continue;
            };
            let (Ok(src_start), Ok(src_len), Ok(dst_start), Ok(dst_len)) = (
                s0.parse::<usize>(),
                sl.parse::<usize>(),
                d0.parse::<usize>(),
                dl.parse::<usize>(),
            ) else {
                continue;
            };
            if src_len > 0 && dst_len > 0 {
                out.push(AlignSpan {
                    src_start,
                    src_len,
                    dst_start,
                    dst_len,
                });
            }
        }
    }
    out
}

/// Extracts the exact aligned Russian substring for the hovered word from Yandex `align`.
pub fn extract_aligned_word(
    norm_sentence: &str,
    sent_tr: &SentenceTranslation,
    target_word: &str,
    occurrence: usize,
) -> Option<String> {
    if sent_tr.spans.is_empty() || sent_tr.translated.is_empty() {
        return None;
    }
    let (w_start, w_end) = find_word_char_span(norm_sentence, target_word, occurrence)?;
    let w_len = w_end.saturating_sub(w_start).max(1);
    let dst_chars: Vec<char> = sent_tr.translated.chars().collect();
    let dst_total = dst_chars.len();

    let mut best: Option<(&AlignSpan, usize, usize)> = None;
    for sp in &sent_tr.spans {
        let sp_end = sp.src_start + sp.src_len;
        let ov_start = w_start.max(sp.src_start);
        let ov_end = w_end.min(sp_end);
        if ov_end <= ov_start {
            continue;
        }
        let overlap = ov_end - ov_start;
        // Skip overly broad clause spans if the translated sentence is multi-word
        if dst_total > 28 && sp.dst_len * 100 > dst_total * 65 && sp.src_len > w_len * 3 + 10 {
            continue;
        }
        let better = match best {
            None => true,
            Some((b_sp, b_ov, _)) => {
                // Prefer tighter source span covering more of the word
                if overlap > b_ov && sp.src_len <= b_sp.src_len + 4 {
                    true
                } else if overlap == b_ov {
                    sp.src_len < b_sp.src_len
                } else {
                    sp.src_len < b_sp.src_len && overlap * 2 >= w_len
                }
            }
        };
        if better {
            best = Some((sp, overlap, sp.src_len));
        }
    }

    let (sp, _, _) = best?;
    if sp.dst_start >= dst_total {
        return None;
    }
    let end = (sp.dst_start + sp.dst_len).min(dst_total);
    let raw: String = dst_chars[sp.dst_start..end].iter().collect();
    let trimmed = raw
        .trim()
        .trim_matches(|c: char| !c.is_alphanumeric() && c != '-' && c != ' ')
        .trim();
    if trimmed.is_empty() {
        return None;
    }
    // Reject pure punctuation or suspiciously huge aligned fragments
    if !trimmed.chars().any(|c| c.is_alphabetic()) || trimmed.chars().count() > 42 {
        return None;
    }
    Some(trimmed.to_string())
}

/// Checks if two Russian words share the same lexical stem (ignoring case & `ё`/`е` endings),
/// e.g. `"угрюмого"` and `"угрюмый"` -> `true`, `"руководить"` and `"бежать"` -> `false`.
pub fn shares_russian_stem(a: &str, b: &str) -> bool {
    let norm = |s: &str| -> Vec<char> {
        s.trim()
            .to_lowercase()
            .replace('ё', "е")
            .chars()
            .filter(|c| c.is_alphabetic())
            .collect()
    };
    let ca = norm(a);
    let cb = norm(b);
    if ca.is_empty() || cb.is_empty() {
        return false;
    }
    if ca == cb {
        return true;
    }
    let common = ca.iter().zip(cb.iter()).take_while(|(x, y)| x == y).count();
    let min_len = ca.len().min(cb.len());
    if min_len <= 3 {
        common == min_len
    } else if min_len <= 5 {
        common >= 3 && (ca.len().abs_diff(cb.len()) <= 3)
    } else {
        common >= 4 && common * 10 >= min_len * 6
    }
}

/// Normalizes common English verb/noun inflections to base form for idiom & Skyeng matching.
fn english_lemma_candidates(word_lower: &str) -> Vec<String> {
    let mut out = vec![word_lower.to_string()];
    let irregular: &[(&str, &str)] = &[
        ("making", "make"), ("made", "make"), ("makes", "make"),
        ("giving", "give"), ("gave", "give"), ("given", "give"), ("gives", "give"),
        ("taking", "take"), ("took", "take"), ("taken", "take"), ("takes", "take"),
        ("getting", "get"), ("got", "get"), ("gotten", "get"), ("gets", "get"),
        ("running", "run"), ("ran", "run"), ("runs", "run"),
        ("breaking", "break"), ("broke", "break"), ("broken", "break"), ("breaks", "break"),
        ("coming", "come"), ("came", "come"), ("comes", "come"),
        ("going", "go"), ("went", "go"), ("gone", "go"), ("goes", "go"),
        ("bringing", "bring"), ("brought", "bring"), ("brings", "bring"),
        ("holding", "hold"), ("held", "hold"), ("holds", "hold"),
        ("catching", "catch"), ("caught", "catch"), ("catches", "catch"),
        ("hanging", "hang"), ("hung", "hang"), ("hangs", "hang"),
        ("finding", "find"), ("found", "find"), ("finds", "find"),
        ("waking", "wake"), ("woke", "wake"), ("woken", "wake"), ("wakes", "wake"),
        ("growing", "grow"), ("grew", "grow"), ("grown", "grow"), ("grows", "grow"),
        ("keeping", "keep"), ("kept", "keep"), ("keeps", "keep"),
        ("standing", "stand"), ("stood", "stand"), ("stands", "stand"),
        ("falling", "fall"), ("fell", "fall"), ("fallen", "fall"), ("falls", "fall"),
        ("paying", "pay"), ("paid", "pay"), ("pays", "pay"),
        ("dealing", "deal"), ("dealt", "deal"), ("deals", "deal"),
        ("speaking", "speak"), ("spoke", "speak"), ("spoken", "speak"), ("speaks", "speak"),
        ("putting", "put"), ("puts", "put"),
        ("letting", "let"), ("lets", "let"),
        ("setting", "set"), ("sets", "set"),
        ("cutting", "cut"), ("cuts", "cut"),
        ("shutting", "shut"), ("shuts", "shut"),
        ("laying", "lay"), ("laid", "lay"), ("lays", "lay"),
        ("losing", "lose"), ("lost", "lose"), ("loses", "lose"),
        ("feeling", "feel"), ("felt", "feel"), ("feels", "feel"),
        ("leaving", "leave"), ("left", "leave"), ("leaves", "leave"),
        ("telling", "tell"), ("told", "tell"), ("tells", "tell"),
        ("saying", "say"), ("said", "say"), ("says", "say"),
        ("thinking", "think"), ("thought", "think"), ("thinks", "think"),
        ("knowing", "know"), ("knew", "know"), ("known", "know"), ("knows", "know"),
        ("seeing", "see"), ("saw", "see"), ("seen", "see"), ("sees", "see"),
        ("having", "have"), ("had", "have"), ("has", "have"),
        ("doing", "do"), ("did", "do"), ("done", "do"), ("does", "do"),
        ("being", "be"), ("was", "be"), ("were", "be"), ("been", "be"),
        ("worried", "worry"), ("worries", "worry"), ("worrying", "worry"),
        ("tried", "try"), ("tries", "try"), ("trying", "try"),
        ("carried", "carry"), ("carries", "carry"), ("carrying", "carry"),
    ];
    for &(infl, base) in irregular {
        if word_lower == infl {
            out.push(base.to_string());
            return out;
        }
    }
    if word_lower.is_ascii() && word_lower.len() > 4 {
        if let Some(stem) = word_lower.strip_suffix("ing") {
            out.push(stem.to_string());
            out.push(format!("{stem}e"));
            if stem.len() >= 3 && stem.as_bytes()[stem.len() - 1] == stem.as_bytes()[stem.len() - 2]
            {
                out.push(stem[..stem.len() - 1].to_string());
            }
        } else if let Some(stem) = word_lower.strip_suffix("ied") {
            out.push(format!("{stem}y"));
        } else if let Some(stem) = word_lower.strip_suffix("ed") {
            out.push(stem.to_string());
            out.push(format!("{stem}e"));
            if stem.len() >= 3 && stem.as_bytes()[stem.len() - 1] == stem.as_bytes()[stem.len() - 2]
            {
                out.push(stem[..stem.len() - 1].to_string());
            }
        } else if let Some(stem) = word_lower.strip_suffix("ies") {
            out.push(format!("{stem}y"));
        } else if let Some(stem) = word_lower.strip_suffix("es") {
            out.push(stem.to_string());
            out.push(format!("{stem}e"));
        } else if let Some(stem) = word_lower.strip_suffix('s') {
            if !word_lower.ends_with("ss") {
                out.push(stem.to_string());
            }
        }
    }
    out
}

/// Curated high-frequency conversational & anime English idioms / phrasal verbs.
/// Each entry: `(pattern_words, display_en, russian_gloss, separable_gap_max)`.
const IDIOMS: &[(&[&str], &str, &str, usize)] = &[
    (&["cold", "shoulder"], "cold shoulder", "игнор / холодный приём", 0),
    (&["make", "a", "move"], "make a move", "подкатывать / заигрывать", 0),
    (&["make", "sure"], "make sure", "убедиться / проверить", 0),
    (&["make", "sense"], "make sense", "иметь смысл", 1),
    (&["no", "matter", "what"], "no matter what", "несмотря ни на что", 0),
    (&["no", "matter"], "no matter", "независимо от / не важно", 0),
    (&["can't", "stand"], "can't stand", "терпеть не могу", 0),
    (&["cannot", "stand"], "cannot stand", "терпеть не могу", 0),
    (&["give", "up"], "give up", "сдаваться / бросать", 2),
    (&["give", "in"], "give in", "уступить / сдаться", 0),
    (&["piss", "off"], "piss off", "выбесить / отвали", 2),
    (&["figure", "out"], "figure out", "разобраться / понять", 2),
    (&["find", "out"], "find out", "узнать / выяснить", 2),
    (&["work", "out"], "work out", "получиться / разобраться / тренироваться", 2),
    (&["turn", "out"], "turn out", "оказаться", 0),
    (&["turn", "down"], "turn down", "отказать / отвергнуть", 2),
    (&["turn", "up"], "turn up", "появиться / прибавить", 2),
    (&["end", "up"], "end up", "в итоге оказаться", 0),
    (&["come", "up", "with"], "come up with", "придумать", 0),
    (&["put", "up", "with"], "put up with", "мириться с / терпеть", 0),
    (&["get", "along"], "get along", "ладить", 0),
    (&["get", "over"], "get over", "пережить / преодолеть", 0),
    (&["get", "rid", "of"], "get rid of", "избавиться от", 0),
    (&["get", "used", "to"], "get used to", "привыкнуть к", 0),
    (&["hang", "out"], "hang out", "тусоваться / проводить время", 0),
    (&["calm", "down"], "calm down", "успокоиться", 1),
    (&["freak", "out"], "freak out", "паниковать / сходить с ума", 1),
    (&["pass", "out"], "pass out", "потерять сознание / вырубиться", 0),
    (&["break", "down"], "break down", "сломаться / сорваться", 1),
    (&["show", "up"], "show up", "появиться / прийти", 0),
    (&["catch", "up"], "catch up", "догнать / наверстать", 0),
    (&["run", "out"], "run out", "закончиться / иссякнуть", 0),
    (&["run", "into"], "run into", "случайно встретить / столкнуться", 0),
    (&["mess", "up"], "mess up", "облажаться / испортить", 2),
    (&["screw", "up"], "screw up", "накосячить / провалить", 2),
    (&["take", "off"], "take off", "снять / взлететь / уйти", 2),
    (&["take", "on"], "take on", "взяться за / сразиться с", 2),
    (&["take", "a", "dig"], "take a dig", "подколоть / съязвить", 1),
    (&["hold", "on"], "hold on", "подожди / держись", 0),
    (&["go", "on"], "go on", "продолжай / происходить", 0),
    (&["go", "through"], "go through", "пережить / пройти через", 0),
    (&["carry", "on"], "carry on", "продолжать", 0),
    (&["bring", "up"], "bring up", "поднять тему / воспитать", 2),
    (&["bring", "down"], "bring down", "унизить / свалить", 2),
    (&["look", "forward"], "look forward to", "ждать с нетерпением", 0),
    (&["look", "out"], "look out", "осторожно / присматривать", 0),
    (&["look", "after"], "look after", "присматривать / заботиться", 0),
    (&["look", "up"], "look up", "искать / уважать", 2),
    (&["check", "out"], "check out", "заценить / проверить", 2),
    (&["point", "out"], "point out", "указать / отметить", 2),
    (&["set", "up"], "set up", "устроить / подставить", 2),
    (&["pick", "up"], "pick up", "поднять / забрать / подцепить", 2),
    (&["wake", "up"], "wake up", "проснуться / разбудить", 2),
    (&["grow", "up"], "grow up", "повзрослеть / вырасти", 0),
    (&["cheer", "up"], "cheer up", "взбодриться / подбодрить", 2),
    (&["shut", "up"], "shut up", "заткнуться", 0),
    (&["back", "off"], "back off", "отстать / отступить", 0),
    (&["keep", "up"], "keep up", "не отставать / продолжать", 0),
    (&["let", "down"], "let down", "подвести / разочаровать", 2),
    (&["pull", "off"], "pull off", "провернуть / справиться", 2),
    (&["stand", "out"], "stand out", "выделяться", 0),
    (&["fall", "for"], "fall for", "влюбиться / повестись на", 0),
    (&["pay", "off"], "pay off", "окупиться / дать плоды", 0),
    (&["watch", "out"], "watch out", "берегись / осторожно", 0),
    (&["deal", "with"], "deal with", "разобраться с / иметь дело", 0),
    (&["fed", "up"], "fed up", "сыт по горло / достало", 0),
    (&["cut", "it", "out"], "cut it out", "прекрати / хватит", 0),
    (&["knock", "it", "off"], "knock it off", "перестань / завязывай", 0),
    (&["never", "mind"], "never mind", "не важно / забей", 0),
    (&["right", "away"], "right away", "прямо сейчас / немедленно", 0),
    (&["on", "purpose"], "on purpose", "нарочно / специально", 0),
    (&["by", "the", "way"], "by the way", "кстати", 0),
    (&["for", "real"], "for real", "серьёзно / реально", 0),
    (&["no", "way"], "no way", "да ладно / ни за что", 0),
    (&["at", "least"], "at least", "по крайней мере", 0),
    (&["as", "well"], "as well", "тоже / также", 0),
    (&["even", "though"], "even though", "хотя / даже несмотря на", 0),
    (&["in", "fact"], "in fact", "на самом деле", 0),
    (&["after", "all"], "after all", "в конце концов / ведь", 0),
    (&["so", "far"], "so far", "пока что / до сих пор", 0),
    (&["instead", "of"], "instead of", "вместо", 0),
    (&["kind", "of"], "kind of", "вроде как / немного", 0),
    (&["sort", "of"], "sort of", "типа / вроде того", 0),
    (&["used", "to"], "used to", "раньше (привычно)", 0),
    (&["all", "of", "a", "sudden"], "all of a sudden", "внезапно / вдруг", 0),
    (&["out", "of", "nowhere"], "out of nowhere", "из ниоткуда / внезапно", 0),
    (&["face", "the", "facts"], "face the facts", "смотреть правде в глаза", 0),
    (&["lay", "a", "finger"], "lay a finger on", "тронуть хоть пальцем", 0),
    (&["lighten", "the", "load"], "lighten the load", "облегчить нагрузку", 0),
    (&["slack", "off"], "slack off", "халтурить / лениться", 0),
    (&["put", "on"], "put on", "надеть / поставить (спектакль)", 2),
    (&["come", "across"], "come across", "наткнуться / производить впечатление", 0),
    (&["speak", "of"], "speaking of", "кстати о / говоря о", 0),
    (&["out", "of", "his", "depth"], "out of depth", "не по зубам / не в своей тарелке", 0),
];

/// Detects if the hovered word at `(char_start, char_end)` belongs to a known English idiom or phrasal verb.
pub fn detect_idiom_around_word(
    norm_sentence: &str,
    target_word: &str,
    occurrence: usize,
) -> Option<(&'static str, &'static str)> {
    if is_japanese_text(norm_sentence) {
        return None;
    }
    let (target_c_start, target_c_end) = find_word_char_span(norm_sentence, target_word, occurrence)?;

    // Tokenize sentence into `(word_lower, char_start, char_end)`
    let chars: Vec<char> = norm_sentence.chars().collect();
    let mut tokens: Vec<(String, usize, usize)> = Vec::new();
    let mut i = 0usize;
    while i < chars.len() {
        if !chars[i].is_alphanumeric() && chars[i] != '\'' && chars[i] != '’' {
            i += 1;
            continue;
        }
        let s = i;
        while i < chars.len()
            && (chars[i].is_alphanumeric()
                || chars[i] == '\''
                || chars[i] == '’'
                || chars[i] == '-')
        {
            i += 1;
        }
        let raw: String = chars[s..i].iter().collect();
        let cleaned = clean_word(&raw).replace('’', "'").to_lowercase();
        if !cleaned.is_empty() {
            tokens.push((cleaned, s, i));
        }
    }

    let hovered_idx = tokens
        .iter()
        .position(|(_, s, e)| *s <= target_c_start && target_c_end <= *e)?;

    let token_matches = |tok: &str, pat: &str| -> bool {
        if tok == pat {
            return true;
        }
        english_lemma_candidates(tok).iter().any(|c| c == pat)
    };

    for &(pat, disp, gloss, sep_gap) in IDIOMS {
        if pat.len() < 2 || tokens.len() < pat.len() {
            continue;
        }
        // Contiguous window search around hovered_idx
        let min_start = hovered_idx.saturating_sub(pat.len() + sep_gap);
        let max_start = hovered_idx.min(tokens.len() - pat.len());
        for start in min_start..=max_start {
            if sep_gap == 0 {
                let end = start + pat.len() - 1;
                if end >= tokens.len() || hovered_idx < start || hovered_idx > end {
                    continue;
                }
                if pat.iter().enumerate().all(|(k, &p)| {
                    tokens
                        .get(start + k)
                        .map(|(tok, _, _)| token_matches(tok, p))
                        .unwrap_or(false)
                }) {
                    return Some((disp, gloss));
                }
            } else if pat.len() == 2 {
                // Separable 2-word phrasal verb: verb + 0..=sep_gap tokens + particle
                if !token_matches(&tokens[start].0, pat[0]) {
                    continue;
                }
                for gap in 0..=sep_gap {
                    let p_idx = start + 1 + gap;
                    if p_idx >= tokens.len() {
                        break;
                    }
                    if token_matches(&tokens[p_idx].0, pat[1])
                        && (hovered_idx == start || hovered_idx == p_idx)
                    {
                        return Some((disp, gloss));
                    }
                }
            } else {
                // 3-word pattern with optional 1-token gap before last word (e.g. "take another dig")
                if !token_matches(&tokens[start].0, pat[0]) {
                    continue;
                }
                for gap in 0..=sep_gap {
                    let mid = start + 1;
                    let last = start + 2 + gap;
                    if last >= tokens.len() {
                        break;
                    }
                    if (token_matches(&tokens[mid].0, pat[1]) || gap > 0)
                        && token_matches(&tokens[last].0, pat[2])
                        && hovered_idx >= start
                        && hovered_idx <= last
                    {
                        return Some((disp, gloss));
                    }
                }
            }
        }
    }
    None
}

/// Wraps the matching occurrence of `target_word` in `<b>...</b>` inside `sentence`
/// (fallback helper kept for Google `dict-chrome-ex` if Yandex is unavailable).
pub fn mark_word_in_sentence(sentence: &str, target_word: &str) -> Option<String> {
    let sent = normalize_sentence(sentence);
    let (c_start, c_end) = find_word_char_span(&sent, target_word, 0)?;
    let chars: Vec<char> = sent.chars().collect();
    let before: String = chars[..c_start].iter().collect();
    let mid: String = chars[c_start..c_end].iter().collect();
    let after: String = chars[c_end..].iter().collect();
    Some(format!("{before}<b>{mid}</b>{after}"))
}

/// Extracts the translated text inside `<b>...</b>` and returns `(word_ru, clean_sentence)`.
pub fn extract_marked_word(translated: &str) -> Option<(String, String)> {
    let lower = translated.to_lowercase();
    let open_idx = lower.find("<b>")?;
    let after_open = open_idx + 3;
    let close_rel = lower[after_open..].find("</b>")?;
    let raw_word = lower
        .get(after_open..after_open + close_rel)
        .unwrap_or("")
        .trim();
    let word = clean_word(raw_word);
    if word.is_empty() {
        return None;
    }
    let clean_sent = translated
        .replace("<b>", "")
        .replace("</b>", "")
        .replace("<B>", "")
        .replace("</B>", "")
        .replace("  ", " ")
        .trim()
        .to_string();
    Some((word, clean_sent))
}

fn skyeng_pos_label(code: &str) -> Option<&'static str> {
    match code {
        "n" => Some("сущ."),
        "v" => Some("гл."),
        "j" => Some("прил."),
        "r" => Some("нареч."),
        "prp" => Some("предл."),
        "prn" => Some("мест."),
        "crd" => Some("числ."),
        "cjc" => Some("союз"),
        "exc" => Some("межд."),
        "ph" => Some("фраза"),
        _ => None,
    }
}

fn google_pos_label(pos: &str) -> Option<&'static str> {
    match pos.to_lowercase().as_str() {
        "noun" => Some("сущ."),
        "verb" => Some("гл."),
        "adjective" => Some("прил."),
        "adverb" => Some("нареч."),
        "preposition" => Some("предл."),
        "pronoun" => Some("мест."),
        "conjunction" => Some("союз"),
        "interjection" => Some("межд."),
        _ => None,
    }
}

/// Parses Skyeng Public Dictionary JSON (`https://dictionary.skyeng.ru/api/public/v1/words/search`).
pub fn parse_skyeng_response(word: &str, body: &str) -> Option<DictEntry> {
    let arr = serde_json::from_str::<Value>(body).ok()?.as_array()?.clone();
    let candidates = english_lemma_candidates(&clean_word(word).replace('’', "'").to_lowercase());

    // Pick exact match first, then lemma match (never grab unrelated compound entries!)
    let chosen = arr.iter().find(|entry| {
        entry
            .get("text")
            .and_then(Value::as_str)
            .map(|t| t.trim().eq_ignore_ascii_case(&candidates[0]))
            .unwrap_or(false)
    }).or_else(|| {
        arr.iter().find(|entry| {
            entry
                .get("text")
                .and_then(Value::as_str)
                .map(|t| {
                    let tl = t.trim().to_lowercase();
                    candidates.iter().any(|c| c == &tl)
                })
                .unwrap_or(false)
        })
    })?;

    let meanings = chosen.get("meanings")?.as_array()?;
    let mut base_main = String::new();
    let mut alts = Vec::new();
    let mut reading = None;
    let mut pos = None;

    for m in meanings {
        if reading.is_none() {
            if let Some(tr) = m.get("transcription").and_then(Value::as_str) {
                let tr = tr.trim();
                if !tr.is_empty() {
                    reading = Some(tr.to_string());
                }
            }
        }
        if pos.is_none() {
            if let Some(code) = m.get("partOfSpeechCode").and_then(Value::as_str) {
                pos = skyeng_pos_label(code).map(str::to_string);
            }
        }
        if let Some(txt) = m
            .get("translation")
            .and_then(|t| t.get("text"))
            .and_then(Value::as_str)
        {
            let cleaned = txt.trim().to_string();
            if cleaned.is_empty() {
                continue;
            }
            if base_main.is_empty() {
                base_main = cleaned;
            } else if !cleaned.eq_ignore_ascii_case(&base_main)
                && !alts
                    .iter()
                    .any(|x: &String| x.to_lowercase() == cleaned.to_lowercase())
            {
                alts.push(cleaned);
                if alts.len() >= 5 {
                    break;
                }
            }
        }
    }

    if base_main.is_empty() {
        return None;
    }
    Some(DictEntry {
        base_main,
        alts,
        reading,
        pos,
    })
}

/// Parses Jisho.org API response for Japanese reading (hiragana) and part of speech.
pub fn parse_jisho_reading(word: &str, body: &str) -> Option<(Option<String>, Option<String>)> {
    let root: Value = serde_json::from_str(body).ok()?;
    let first = root.get("data")?.as_array()?.first()?;
    let reading = first
        .get("japanese")
        .and_then(Value::as_array)
        .and_then(|arr| arr.first())
        .and_then(|j| j.get("reading"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|r| !r.is_empty() && *r != word)
        .map(str::to_string);
    let pos = first
        .get("senses")
        .and_then(Value::as_array)
        .and_then(|arr| arr.first())
        .and_then(|s| s.get("parts_of_speech"))
        .and_then(Value::as_array)
        .and_then(|p| p.first())
        .and_then(Value::as_str)
        .and_then(|p| {
            let pl = p.to_lowercase();
            if pl.contains("verb") {
                Some("гл.".to_string())
            } else if pl.contains("adjective") {
                Some("прил.".to_string())
            } else if pl.contains("noun") {
                Some("сущ.".to_string())
            } else if pl.contains("adverb") {
                Some("нареч.".to_string())
            } else if pl.contains("expression") {
                Some("выраж.".to_string())
            } else {
                None
            }
        });
    Some((reading, pos))
}

pub fn parse_google_response(word: &str, body: &str) -> Option<TranslationResult> {
    let root: Value = serde_json::from_str(body).ok()?;
    let main = root
        .get(0)?
        .as_array()?
        .iter()
        .filter_map(|seg| seg.get(0)?.as_str())
        .collect::<Vec<_>>()
        .join("")
        .trim()
        .to_string();
    if main.is_empty() {
        return None;
    }

    let mut alts = Vec::new();
    let mut pos = None;
    let main_lower = main.to_lowercase();
    if let Some(dict_arr) = root.get(1).and_then(Value::as_array) {
        for pos_entry in dict_arr {
            if pos.is_none() {
                if let Some(p) = pos_entry.get(0).and_then(Value::as_str) {
                    pos = google_pos_label(p).map(str::to_string);
                }
            }
            if let Some(terms) = pos_entry.get(1).and_then(Value::as_array) {
                for term in terms {
                    if let Some(t) = term.as_str() {
                        let tl = t.trim().to_string();
                        if !tl.is_empty()
                            && tl.to_lowercase() != main_lower
                            && !alts
                                .iter()
                                .any(|x: &String| x.to_lowercase() == tl.to_lowercase())
                        {
                            alts.push(tl);
                            if alts.len() >= 5 {
                                break;
                            }
                        }
                    }
                }
            }
            if alts.len() >= 5 {
                break;
            }
        }
    }

    Some(TranslationResult {
        word: word.to_string(),
        main,
        sentence: None,
        alts,
        reading: None,
        pos,
        phrase_hint: None,
    })
}

pub fn parse_chrome_ex_raw(body: &str) -> Option<String> {
    let root: Value = serde_json::from_str(body).ok()?;
    let text = root
        .as_array()?
        .first()
        .and_then(|v| {
            if let Some(s) = v.as_str() {
                Some(s.to_string())
            } else {
                v.as_array()?.first()?.as_str().map(|s| s.to_string())
            }
        })?
        .trim()
        .to_string();
    if text.is_empty() {
        None
    } else {
        Some(text)
    }
}

#[cfg(test)]
pub fn parse_chrome_ex_response(word: &str, body: &str) -> Option<TranslationResult> {
    let main = parse_chrome_ex_raw(body)?;
    Some(TranslationResult {
        word: word.to_string(),
        main,
        sentence: None,
        alts: Vec::new(),
        reading: None,
        pos: None,
        phrase_hint: None,
    })
}

pub fn parse_mymemory_response(word: &str, body: &str) -> Option<TranslationResult> {
    let root: Value = serde_json::from_str(body).ok()?;
    let main = root
        .get("responseData")?
        .get("translatedText")?
        .as_str()?
        .trim()
        .to_string();
    if main.is_empty() {
        return None;
    }
    Some(TranslationResult {
        word: word.to_string(),
        main,
        sentence: None,
        alts: Vec::new(),
        reading: None,
        pos: None,
        phrase_hint: None,
    })
}

/// Composes the final `TranslationResult` from optional sentence alignment, dictionary entry, and idiom hint.
pub fn compose_result(
    word: &str,
    norm_sent: &str,
    occurrence: usize,
    sent_tr: Option<&SentenceTranslation>,
    dict: Option<&DictEntry>,
) -> Option<TranslationResult> {
    let ctx_word = sent_tr.and_then(|s| extract_aligned_word(norm_sent, s, word, occurrence));
    let idiom = detect_idiom_around_word(norm_sent, word, occurrence);
    let phrase_hint = idiom.map(|(en, ru)| format!("{en} — {ru}"));
    let sentence = sent_tr
        .map(|s| s.translated.trim().to_string())
        .filter(|s| !s.is_empty() && s.to_lowercase() != word.to_lowercase());

    let (main, mut alts) = match (ctx_word, dict) {
        (Some(ctx), Some(d)) => {
            if shares_russian_stem(&ctx, &d.base_main) {
                // Same meaning, just inflected in sentence -> show clean lemma!
                (d.base_main.clone(), d.alts.clone())
            } else {
                // Different contextual meaning -> keep accurate context word, list base + alts below!
                let mut a = Vec::with_capacity(d.alts.len() + 1);
                if !d.base_main.is_empty()
                    && d.base_main.to_lowercase() != ctx.to_lowercase()
                {
                    a.push(d.base_main.clone());
                }
                for item in &d.alts {
                    if item.to_lowercase() != ctx.to_lowercase()
                        && !a.iter().any(|x| x.to_lowercase() == item.to_lowercase())
                    {
                        a.push(item.clone());
                    }
                    if a.len() >= 5 {
                        break;
                    }
                }
                (ctx, a)
            }
        }
        (Some(ctx), None) => (ctx, Vec::new()),
        (None, Some(d)) => (d.base_main.clone(), d.alts.clone()),
        (None, None) => {
            if let Some((_, gloss)) = idiom {
                (gloss.to_string(), Vec::new())
            } else {
                return None;
            }
        }
    };

    // Deduplicate alts against main
    let main_low = main.to_lowercase();
    alts.retain(|a| !a.is_empty() && a.to_lowercase() != main_low);
    alts.truncate(5);

    Some(TranslationResult {
        word: word.to_string(),
        main,
        sentence,
        alts,
        reading: dict.and_then(|d| d.reading.clone()),
        pos: dict.and_then(|d| d.pos.clone()),
        phrase_hint,
    })
}

pub enum LookupState<'a> {
    Ready(&'a TranslationResult),
    Loading,
    Unavailable,
}

enum TranslatorMsg {
    Sentences(Vec<(String, Option<SentenceTranslation>)>),
    Dict(String, Option<DictEntry>),
    Fallback(String, Option<TranslationResult>),
}

pub struct WordTranslator {
    sentence_cache: HashMap<String, SentenceTranslation>,
    dict_cache: HashMap<String, DictEntry>,
    fallback_cache: HashMap<String, TranslationResult>,
    view_cache: HashMap<String, TranslationResult>,

    sent_in_flight: HashSet<String>,
    dict_in_flight: HashSet<String>,
    fallback_in_flight: HashSet<String>,

    sent_failed_at: HashMap<String, Instant>,
    dict_failed_at: HashMap<String, Instant>,

    tx: mpsc::UnboundedSender<TranslatorMsg>,
    rx: mpsc::UnboundedReceiver<TranslatorMsg>,
    rt: tokio::runtime::Handle,
    ctx: egui::Context,
    pending_hover: Option<(String, Instant)>,
    last_prefetch_at: Instant,
}

impl WordTranslator {
    pub fn new(rt: tokio::runtime::Handle, ctx: egui::Context) -> Self {
        let (tx, rx) = mpsc::unbounded_channel();
        let sentence_cache: HashMap<String, SentenceTranslation> =
            cache::load_json_cache(SENTENCE_CACHE_NAME, 0).unwrap_or_default();
        let dict_cache: HashMap<String, DictEntry> =
            cache::load_json_cache(DICT_CACHE_NAME, 0).unwrap_or_default();
        Self {
            sentence_cache,
            dict_cache,
            fallback_cache: HashMap::new(),
            view_cache: HashMap::new(),
            sent_in_flight: HashSet::new(),
            dict_in_flight: HashSet::new(),
            fallback_in_flight: HashSet::new(),
            sent_failed_at: HashMap::new(),
            dict_failed_at: HashMap::new(),
            tx,
            rx,
            rt,
            ctx,
            pending_hover: None,
            last_prefetch_at: Instant::now() - std::time::Duration::from_secs(10),
        }
    }

    pub fn poll(&mut self) {
        let mut sent_dirty = false;
        let mut dict_dirty = false;
        let mut any_update = false;

        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                TranslatorMsg::Sentences(items) => {
                    for (sent, res) in items {
                        self.sent_in_flight.remove(&sent);
                        if let Some(val) = res {
                            self.sent_failed_at.remove(&sent);
                            self.sentence_cache.insert(sent, val);
                            sent_dirty = true;
                            any_update = true;
                        } else {
                            self.sent_failed_at.insert(sent, Instant::now());
                        }
                    }
                }
                TranslatorMsg::Dict(wkey, res) => {
                    self.dict_in_flight.remove(&wkey);
                    if let Some(val) = res {
                        self.dict_failed_at.remove(&wkey);
                        self.dict_cache.insert(wkey, val);
                        dict_dirty = true;
                        any_update = true;
                    } else {
                        self.dict_failed_at.insert(wkey, Instant::now());
                    }
                }
                TranslatorMsg::Fallback(key, res) => {
                    self.fallback_in_flight.remove(&key);
                    if let Some(val) = res {
                        self.fallback_cache.insert(key, val);
                        any_update = true;
                    }
                }
            }
        }

        if any_update {
            // Invalidate composed view cache so enriched dict/sentence data reflects immediately
            self.view_cache.clear();
            if sent_dirty {
                if self.sentence_cache.len() > 6000 {
                    self.sentence_cache.clear();
                }
                cache::save_json_cache(SENTENCE_CACHE_NAME, &self.sentence_cache);
            }
            if dict_dirty {
                cache::save_json_cache(DICT_CACHE_NAME, &self.dict_cache);
            }
            self.ctx.request_repaint();
        }
    }

    /// Background batch-translates the active cue + next ~5 cues via Yandex NMT (`options=4`)
    /// so hovering any word on screen appears in 0ms!
    pub fn prefetch_upcoming(&mut self, cues: &[SubCue], pos_ms: i64, sub_offset_ms: i64) {
        if cues.is_empty() || self.last_prefetch_at.elapsed().as_millis() < 900 {
            return;
        }
        let shifted = pos_ms - sub_offset_ms;
        // Find first cue whose end_ms >= shifted (active or immediately upcoming)
        let start_idx = cues.partition_point(|c| c.end_ms < shifted);
        if start_idx >= cues.len() {
            return;
        }

        let mut en_batch: Vec<String> = Vec::new();
        let mut ja_batch: Vec<String> = Vec::new();
        let mut total_chars = 0usize;

        for cue in cues.iter().skip(start_idx).take(LOOKAHEAD_CUES + 1) {
            let norm = normalize_sentence(&cue.text);
            if !has_translatable_sentence(&norm) {
                continue;
            }
            if self.sentence_cache.contains_key(&norm) || self.sent_in_flight.contains(&norm) {
                continue;
            }
            if let Some(t) = self.sent_failed_at.get(&norm) {
                if t.elapsed().as_secs() < 20 {
                    continue;
                }
            }
            total_chars += norm.len();
            if total_chars > 1400 && (!en_batch.is_empty() || !ja_batch.is_empty()) {
                break;
            }
            if is_japanese_text(&norm) {
                if !ja_batch.contains(&norm) {
                    ja_batch.push(norm);
                }
            } else if !en_batch.contains(&norm) {
                en_batch.push(norm);
            }
        }

        if en_batch.is_empty() && ja_batch.is_empty() {
            return;
        }
        self.last_prefetch_at = Instant::now();

        if !en_batch.is_empty() {
            for s in &en_batch {
                self.sent_in_flight.insert(s.clone());
            }
            let tx = self.tx.clone();
            let ctx = self.ctx.clone();
            self.rt.spawn(async move {
                let res = fetch_yandex_batch(&en_batch, "en").await;
                let _ = tx.send(TranslatorMsg::Sentences(res));
                ctx.request_repaint();
            });
        }
        if !ja_batch.is_empty() {
            for s in &ja_batch {
                self.sent_in_flight.insert(s.clone());
            }
            let tx = self.tx.clone();
            let ctx = self.ctx.clone();
            self.rt.spawn(async move {
                let res = fetch_yandex_batch(&ja_batch, "ja").await;
                let _ = tx.send(TranslatorMsg::Sentences(res));
                ctx.request_repaint();
            });
        }
    }

    pub fn lookup(&mut self, raw_word: &str, context_sentence: &str) -> LookupState<'_> {
        self.lookup_at(raw_word, context_sentence, 0)
    }

    pub fn lookup_at(
        &mut self,
        raw_word: &str,
        context_sentence: &str,
        occurrence: usize,
    ) -> LookupState<'_> {
        let cleaned = clean_word(raw_word);
        if cleaned.is_empty() {
            return LookupState::Unavailable;
        }
        let norm_sent = normalize_sentence(context_sentence);
        let wkey = cleaned.to_lowercase();
        let view_key = format!("{wkey}#{occurrence}||{norm_sent}");

        // Trigger async dictionary enrichment if not yet cached (even when sentence align is ready!)
        let dict_ready = self.dict_cache.contains_key(&wkey);
        let dict_recently_failed = self
            .dict_failed_at
            .get(&wkey)
            .map(|t| t.elapsed().as_secs() < 15)
            .unwrap_or(false);
        let sent_ready = !norm_sent.is_empty() && self.sentence_cache.contains_key(&norm_sent);
        let sent_recently_failed = self
            .sent_failed_at
            .get(&norm_sent)
            .map(|t| t.elapsed().as_secs() < 15)
            .unwrap_or(false);

        // Brief 55ms debounce only before initiating network requests (0ms when already cached!)
        let need_network = (!dict_ready && !dict_recently_failed && !self.dict_in_flight.contains(&wkey))
            || (!norm_sent.is_empty()
                && !sent_ready
                && !sent_recently_failed
                && !self.sent_in_flight.contains(&norm_sent));

        if need_network {
            let ready_to_fetch = match &self.pending_hover {
                Some((pk, at)) if pk == &view_key => at.elapsed().as_millis() >= 55,
                _ => {
                    self.pending_hover = Some((view_key.clone(), Instant::now()));
                    self.ctx
                        .request_repaint_after(std::time::Duration::from_millis(65));
                    false
                }
            };
            if ready_to_fetch {
                if !norm_sent.is_empty()
                    && !sent_ready
                    && !sent_recently_failed
                    && !self.sent_in_flight.contains(&norm_sent)
                {
                    self.sent_in_flight.insert(norm_sent.clone());
                    let s_clone = norm_sent.clone();
                    let lang = if is_japanese_text(&s_clone) { "ja" } else { "en" };
                    let tx = self.tx.clone();
                    let ctx = self.ctx.clone();
                    self.rt.spawn(async move {
                        let res = fetch_yandex_batch(&[s_clone], lang).await;
                        let _ = tx.send(TranslatorMsg::Sentences(res));
                        ctx.request_repaint();
                    });
                }
                if !dict_ready && !dict_recently_failed && !self.dict_in_flight.contains(&wkey) {
                    self.dict_in_flight.insert(wkey.clone());
                    let req_word = cleaned.clone();
                    let wk = wkey.clone();
                    let tx = self.tx.clone();
                    let ctx = self.ctx.clone();
                    self.rt.spawn(async move {
                        let res = fetch_dict_entry(&req_word).await;
                        let _ = tx.send(TranslatorMsg::Dict(wk, res));
                        ctx.request_repaint();
                    });
                }
            }
        }

        // Fast path: already composed in view_cache
        if self.view_cache.contains_key(&view_key) {
            return LookupState::Ready(self.view_cache.get(&view_key).unwrap());
        }

        // Compose immediately if sentence align OR dictionary entry is available (0ms!)
        let sent_ref = if norm_sent.is_empty() {
            None
        } else {
            self.sentence_cache.get(&norm_sent)
        };
        let dict_ref = self.dict_cache.get(&wkey);

        if let Some(composed) = compose_result(&cleaned, &norm_sent, occurrence, sent_ref, dict_ref) {
            self.view_cache.insert(view_key.clone(), composed);
            return LookupState::Ready(self.view_cache.get(&view_key).unwrap());
        }

        // Fallback cache (if Yandex + dict both failed)
        if self.fallback_cache.contains_key(&view_key) {
            return LookupState::Ready(self.fallback_cache.get(&view_key).unwrap());
        }

        let still_loading = self.sent_in_flight.contains(&norm_sent)
            || self.dict_in_flight.contains(&wkey)
            || self.fallback_in_flight.contains(&view_key)
            || need_network;
        if still_loading {
            return LookupState::Loading;
        }

        // Last-resort Google/MyMemory fallback if both primary layers failed
        if !self.fallback_in_flight.contains(&view_key) {
            self.fallback_in_flight.insert(view_key.clone());
            let req_word = cleaned;
            let req_sent = norm_sent;
            let vk = view_key;
            let tx = self.tx.clone();
            let ctx = self.ctx.clone();
            self.rt.spawn(async move {
                let res = fetch_fallback_translation(&req_word, &req_sent).await;
                let _ = tx.send(TranslatorMsg::Fallback(vk, res));
                ctx.request_repaint();
            });
            return LookupState::Loading;
        }

        LookupState::Unavailable
    }
}

/// Batch translates 1..=6 sentences via Yandex NMT (`browser_video_translation`) with native word `align`.
async fn fetch_yandex_batch(
    sentences: &[String],
    lang: &str,
) -> Vec<(String, Option<SentenceTranslation>)> {
    if sentences.is_empty() {
        return Vec::new();
    }
    let mut url = format!(
        "https://translate.yandex.net/api/v1/tr.json/translate?srv=browser_video_translation&lang={lang}-ru&options=4"
    );
    for s in sentences {
        url.push_str("&text=");
        url.push_str(&urlencoding::encode(s));
    }

    if let Ok(resp) = http_client().get(&url).send().await {
        if resp.status().is_success() {
            if let Ok(body) = resp.text().await {
                if let Ok(root) = serde_json::from_str::<Value>(&body) {
                    if let Some(texts) = root.get("text").and_then(Value::as_array) {
                        let aligns = root.get("align").and_then(Value::as_array);
                        let mut out = Vec::with_capacity(sentences.len());
                        for (idx, src) in sentences.iter().enumerate() {
                            let tr = texts
                                .get(idx)
                                .and_then(Value::as_str)
                                .map(str::trim)
                                .filter(|s| !s.is_empty())
                                .map(|translated| {
                                    let spans = aligns
                                        .and_then(|a| a.get(idx))
                                        .and_then(Value::as_str)
                                        .map(parse_yandex_align)
                                        .unwrap_or_default();
                                    SentenceTranslation {
                                        translated: translated.to_string(),
                                        spans,
                                    }
                                });
                            out.push((src.clone(), tr));
                        }
                        return out;
                    }
                }
            }
        }
    }

    // Fallback: clean sentence translation via clients5 (no <b> tags!)
    let mut out = Vec::with_capacity(sentences.len());
    for s in sentences {
        let tr = fetch_chrome_ex(s).await.map(|translated| SentenceTranslation {
            translated,
            spans: Vec::new(),
        });
        out.push((s.clone(), tr));
    }
    out
}

async fn fetch_skyeng_dict(word: &str) -> Option<DictEntry> {
    let q = clean_word(word).replace('’', "'");
    if q.is_empty() || is_japanese_text(&q) {
        return None;
    }
    let url = format!(
        "https://dictionary.skyeng.ru/api/public/v1/words/search?search={}",
        urlencoding::encode(&q)
    );
    let resp = http_client().get(&url).send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let body = resp.text().await.ok()?;
    parse_skyeng_response(&q, &body)
}

async fn fetch_clients5_dict(word: &str) -> Option<DictEntry> {
    let encoded = urlencoding::encode(word);
    let sl = if is_japanese_text(word) { "ja" } else { "auto" };
    let url = format!(
        "https://clients5.google.com/translate_a/single?client=dict-chrome-ex&sl={sl}&tl=ru&dt=t&dt=bd&q={encoded}"
    );
    let resp = http_client().get(&url).send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let body = resp.text().await.ok()?;
    let tr = parse_google_response(word, &body)?;
    Some(DictEntry {
        base_main: tr.main,
        alts: tr.alts,
        reading: None,
        pos: tr.pos,
    })
}

async fn fetch_jisho_info(word: &str) -> Option<(Option<String>, Option<String>)> {
    let url = format!(
        "https://jisho.org/api/v1/search/words?keyword={}",
        urlencoding::encode(word)
    );
    let resp = http_client().get(&url).send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let body = resp.text().await.ok()?;
    parse_jisho_reading(word, &body)
}

/// Fetches rich dictionary entry (lemma, alts, reading/transcription, POS) in parallel.
async fn fetch_dict_entry(word: &str) -> Option<DictEntry> {
    if is_japanese_text(word) {
        let w1 = word.to_string();
        let w2 = word.to_string();
        let w3 = word.to_string();
        let h_jisho = tokio::spawn(async move { fetch_jisho_info(&w1).await });
        let h_gdict = tokio::spawn(async move { fetch_clients5_dict(&w2).await });
        let h_yandex = tokio::spawn(async move { fetch_yandex_batch(&[w3], "ja").await });
        let jisho = h_jisho.await.ok().flatten();
        let gdict = h_gdict.await.ok().flatten();
        let yandex = h_yandex.await.unwrap_or_default();
        let (reading, jpos) = jisho.unwrap_or((None, None));
        let y_main = yandex
            .into_iter()
            .next()
            .and_then(|(_, st)| st.map(|x| x.translated));

        if let Some(mut d) = gdict {
            d.reading = reading;
            if d.pos.is_none() {
                d.pos = jpos;
            }
            if let Some(ym) = y_main {
                if !ym.is_empty() && ym.to_lowercase() != d.base_main.to_lowercase() {
                    if !d.alts.iter().any(|x| x.to_lowercase() == ym.to_lowercase()) {
                        d.alts.insert(0, d.base_main.clone());
                        d.base_main = ym;
                        d.alts.truncate(5);
                    }
                }
            }
            return Some(d);
        }
        return y_main.map(|m| DictEntry {
            base_main: m,
            alts: Vec::new(),
            reading,
            pos: jpos,
        });
    }

    // English / Latin: run Skyeng (clean Russian lemmas + IPA + POS) + clients5 dt=bd in parallel!
    let w1 = word.to_string();
    let w2 = word.to_string();
    let h_sky = tokio::spawn(async move { fetch_skyeng_dict(&w1).await });
    let h_gdict = tokio::spawn(async move { fetch_clients5_dict(&w2).await });
    let sky = h_sky.await.ok().flatten();
    let gdict = h_gdict.await.ok().flatten();
    match (sky, gdict) {
        (Some(mut s), Some(g)) => {
            // Merge extra dictionary meanings from clients5 into Skyeng's clean lemma entry
            let mut seen: Vec<String> = vec![s.base_main.to_lowercase()];
            for a in &s.alts {
                seen.push(a.to_lowercase());
            }
            for cand in std::iter::once(g.base_main).chain(g.alts.into_iter()) {
                let low = cand.to_lowercase();
                if !low.is_empty() && !seen.contains(&low) && s.alts.len() < 5 {
                    seen.push(low);
                    s.alts.push(cand);
                }
            }
            if s.pos.is_none() {
                s.pos = g.pos;
            }
            Some(s)
        }
        (Some(s), None) => Some(s),
        (None, Some(g)) => Some(g),
        (None, None) => {
            // Quick Yandex single-word fallback
            let y = fetch_yandex_batch(&[word.to_string()], "en").await;
            y.into_iter()
                .next()
                .and_then(|(_, st)| st)
                .map(|st| DictEntry {
                    base_main: st.translated,
                    alts: Vec::new(),
                    reading: None,
                    pos: None,
                })
        }
    }
}

async fn fetch_chrome_ex(query: &str) -> Option<String> {
    let url = format!(
        "https://clients5.google.com/translate_a/t?client=dict-chrome-ex&sl=auto&tl=ru&q={}",
        urlencoding::encode(query)
    );
    let resp = http_client().get(&url).send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let body = resp.text().await.ok()?;
    parse_chrome_ex_raw(&body)
}

async fn fetch_fallback_translation(word: &str, sentence: &str) -> Option<TranslationResult> {
    if let Some(marked) = mark_word_in_sentence(sentence, word) {
        if let Some(translated_sent) = fetch_chrome_ex(&marked).await {
            if let Some((ctx_word, clean_sent)) = extract_marked_word(&translated_sent) {
                return Some(TranslationResult {
                    word: word.to_string(),
                    main: ctx_word,
                    sentence: if clean_sent.to_lowercase() != word.to_lowercase() {
                        Some(clean_sent)
                    } else {
                        None
                    },
                    alts: Vec::new(),
                    reading: None,
                    pos: None,
                    phrase_hint: detect_idiom_around_word(sentence, word, 0)
                        .map(|(en, ru)| format!("{en} — {ru}")),
                });
            }
        }
    }

    if let Some(main) = fetch_chrome_ex(word).await {
        return Some(TranslationResult {
            word: word.to_string(),
            main,
            sentence: None,
            alts: Vec::new(),
            reading: None,
            pos: None,
            phrase_hint: None,
        });
    }

    let encoded = urlencoding::encode(word);
    let url_mm = format!("https://api.mymemory.translated.net/get?q={encoded}&langpair=en|ru");
    if let Ok(resp) = http_client().get(&url_mm).send().await {
        if resp.status().is_success() {
            if let Ok(body) = resp.text().await {
                if let Some(res) = parse_mymemory_response(word, &body) {
                    return Some(res);
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleans_and_filters_words() {
        assert_eq!(clean_word("\"determined!\""), "determined");
        assert_eq!(clean_word("don't,"), "don't");
        assert_eq!(clean_word("(hello)"), "hello");
        assert!(is_translatable("determined"));
        assert!(is_translatable("魔法"));
        assert!(!is_translatable("привет"));
        assert!(!is_translatable("1234"));
        assert!(!is_translatable("..."));
    }

    #[test]
    fn marks_and_extracts_contextual_word() {
        let marked = mark_word_in_sentence("I have to run this company.", "run")
            .expect("should mark word");
        assert_eq!(marked, "I have to <b>run</b> this company.");

        let (w, s) = extract_marked_word("Я должен <b>управлять</b> этой компанией.")
            .expect("should extract marked word");
        assert_eq!(w, "управлять");
        assert_eq!(s, "Я должен управлять этой компанией.");
    }

    #[test]
    fn parses_yandex_unicode_alignment_and_occurrences() {
        let src = "She’s—making a move on him… I can’t stand it!";
        let dst = "Она... заигрывает с ним… Я этого не вынесу!";
        let aln = "0:27-0:24,0:3-0:3,5:1-3:3,6:6-7:10,15:4-7:10,20:2-18:1,23:3-20:3;28:17-25:18,28:1-25:1,30:3-27:5,33:2-33:2,36:5-36:6,44:1-42:1";
        let st = SentenceTranslation {
            translated: dst.to_string(),
            spans: parse_yandex_align(aln),
        };
        assert_eq!(
            extract_aligned_word(src, &st, "making", 0).as_deref(),
            Some("заигрывает")
        );
        assert_eq!(
            extract_aligned_word(src, &st, "move", 0).as_deref(),
            Some("заигрывает")
        );
        assert_eq!(
            extract_aligned_word(src, &st, "stand", 0).as_deref(),
            Some("вынесу")
        );

        // Repeated word occurrence targeting
        let rep = "run fast, run this company";
        assert_eq!(find_word_char_span(rep, "run", 0), Some((0, 3)));
        assert_eq!(find_word_char_span(rep, "run", 1), Some((10, 13)));
    }

    #[test]
    fn normalizes_russian_inflections_and_preserves_context_shifts() {
        assert!(shares_russian_stem("угрюмого", "угрюмый"));
        assert!(shares_russian_stem("очаровательной", "очаровательный"));
        assert!(shares_russian_stem("теплыми", "тёплый"));
        assert!(!shares_russian_stem("руководить", "бежать"));
        assert!(!shares_russian_stem("терпеть", "стоять"));

        let st_sulky = SentenceTranslation {
            translated: "Кто является фактором угрюмого?".to_string(),
            spans: parse_yandex_align("0:24-0:31,18:5-22:8"),
        };
        let d_sulky = DictEntry {
            base_main: "угрюмый".to_string(),
            alts: vec!["надутый".to_string(), "хмурый".to_string()],
            reading: Some("ˈsʌlki".to_string()),
            pos: Some("прил.".to_string()),
        };
        let res = compose_result("sulky", "Who's part of the sulky?", 0, Some(&st_sulky), Some(&d_sulky))
            .expect("should compose sulky");
        assert_eq!(res.main, "угрюмый");
        assert_eq!(res.alts, vec!["надутый", "хмурый"]);

        let st_run = SentenceTranslation {
            translated: "Я должен руководить этой компанией.".to_string(),
            spans: parse_yandex_align("0:27-0:35,10:3-9:10"),
        };
        let d_run = DictEntry {
            base_main: "бежать".to_string(),
            alts: vec!["управлять".to_string(), "работать".to_string()],
            reading: Some("rʌn".to_string()),
            pos: Some("гл.".to_string()),
        };
        let res2 = compose_result("run", "I have to run this company.", 0, Some(&st_run), Some(&d_run))
            .expect("should compose run");
        assert_eq!(res2.main, "руководить");
        assert!(res2.alts.contains(&"бежать".to_string()));
        assert!(res2.alts.contains(&"управлять".to_string()));
    }

    #[test]
    fn detects_idioms_and_separable_phrasal_verbs() {
        assert_eq!(
            detect_idiom_around_word("But she'll just give me the cold shoulder.", "shoulder", 0),
            Some(("cold shoulder", "игнор / холодный приём"))
        );
        assert_eq!(
            detect_idiom_around_word("That really pisses me off!", "pisses", 0),
            Some(("piss off", "выбесить / отвали"))
        );
        assert_eq!(
            detect_idiom_around_word("The prince is making a move on her.", "move", 0),
            Some(("make a move", "подкатывать / заигрывать"))
        );
        assert_eq!(
            detect_idiom_around_word("I'm going to make sure I do everything.", "sure", 0),
            Some(("make sure", "убедиться / проверить"))
        );
        // Regression test: single-word and 2-word sentences must never panic!
        assert_eq!(detect_idiom_around_word("Okay.", "Okay", 0), None);
        assert_eq!(detect_idiom_around_word("Hello?", "Hello", 0), None);
        assert_eq!(detect_idiom_around_word("Caféing", "Caféing", 0), None);
        assert_eq!(
            detect_idiom_around_word("No way!", "way", 0),
            Some(("no way", "да ладно / ни за что"))
        );
    }

    #[test]
    fn parses_all_translator_payloads() {
        let gtx = r#"[[["определенный","determined",null,null,10]],[["adjective",["определенный","решительный","полный решимости"],[]]]]"#;
        let res = parse_google_response("determined", gtx).expect("should parse gtx");
        assert_eq!(res.main, "определенный");
        assert_eq!(res.alts, vec!["решительный", "полный решимости"]);
        assert_eq!(res.pos.as_deref(), Some("прил."));

        let chrome = r#"[["привет","en"]]"#;
        let res2 = parse_chrome_ex_response("hello", chrome).expect("should parse chrome_ex");
        assert_eq!(res2.main, "привет");

        let mm = r#"{"responseData":{"translatedText":"решительный"}}"#;
        let res3 = parse_mymemory_response("determined", mm).expect("should parse mymemory");
        assert_eq!(res3.main, "решительный");

        let sky = r#"[{"text":"sulky","meanings":[{"partOfSpeechCode":"j","transcription":"ˈsʌlki","translation":{"text":"угрюмый"}},{"partOfSpeechCode":"j","translation":{"text":"надутый"}}]}]"#;
        let d = parse_skyeng_response("sulky", sky).expect("should parse skyeng");
        assert_eq!(d.base_main, "угрюмый");
        assert_eq!(d.alts, vec!["надутый"]);
        assert_eq!(d.reading.as_deref(), Some("ˈsʌlki"));
        assert_eq!(d.pos.as_deref(), Some("прил."));

        let jisho = r#"{"data":[{"japanese":[{"word":"仕方ない","reading":"しかたない"}],"senses":[{"parts_of_speech":["I-adjective (keiyoushi)"]}]}]}"#;
        let (rd, jp) = parse_jisho_reading("仕方ない", jisho).expect("should parse jisho");
        assert_eq!(rd.as_deref(), Some("しかたない"));
        assert_eq!(jp.as_deref(), Some("прил."));
    }
}
