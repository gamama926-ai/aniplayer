use crate::models::TimeRange;
use regex::Regex;
use std::sync::OnceLock;

#[derive(Debug, Clone)]
pub struct SubCue {
    pub start_ms: i64,
    pub end_ms: i64,
    pub text: String,
}

fn parse_ts_ms(raw: &str) -> Option<i64> {
    let cleaned = raw.trim().replace(',', ".");
    let token = cleaned.split_whitespace().next()?;
    let parts: Vec<&str> = token.split(':').collect();
    let (h, m, s_str) = match parts.len() {
        3 => (parts[0].parse::<i64>().ok()?, parts[1].parse::<i64>().ok()?, parts[2]),
        2 => (0i64, parts[0].parse::<i64>().ok()?, parts[1]),
        _ => return None,
    };
    let (sec_str, frac_str) = match s_str.split_once('.') {
        Some((a, b)) => (a, b),
        None => (s_str, "0"),
    };
    let sec = sec_str.parse::<i64>().ok()?;
    let frac_padded = format!("{:0<3}", frac_str);
    let ms: i64 = frac_padded.chars().take(3).collect::<String>().parse().ok()?;
    Some((h * 3600 + m * 60 + sec) * 1000 + ms)
}

fn decode_entities(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&nbsp;", " ")
}

fn clean_html_tags(s: &str) -> String {
    static RE_TAG: OnceLock<Regex> = OnceLock::new();
    let re = RE_TAG.get_or_init(|| Regex::new(r"<[^>]+>").unwrap());
    let without = re.replace_all(s, "");
    decode_entities(&without).trim().to_string()
}

fn clean_ass_text(s: &str) -> String {
    static RE_ASS_TAG: OnceLock<Regex> = OnceLock::new();
    let re = RE_ASS_TAG.get_or_init(|| Regex::new(r"\{[^}]*\}").unwrap());
    let no_tags = re.replace_all(s, "");
    no_tags
        .replace("\\N", "\n")
        .replace("\\n", "\n")
        .replace("\\h", " ")
        .lines()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

fn parse_ass(raw: &str) -> Vec<SubCue> {
    let mut in_events = false;
    let mut start_idx = 1usize;
    let mut end_idx = 2usize;
    let mut text_idx = 9usize;
    let mut col_count = 10usize;
    let mut cues = Vec::new();
    static RE_DRAW: OnceLock<Regex> = OnceLock::new();
    let re_draw = RE_DRAW.get_or_init(|| Regex::new(r"\\p[1-9]").unwrap());

    for line in raw.trim_start_matches('\u{feff}').lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            in_events = trimmed.eq_ignore_ascii_case("[events]");
            continue;
        }
        if !in_events {
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("Format:") {
            let cols: Vec<String> = rest.split(',').map(|c| c.trim().to_lowercase()).collect();
            col_count = cols.len();
            if let Some(i) = cols.iter().position(|c| c == "start") {
                start_idx = i;
            }
            if let Some(i) = cols.iter().position(|c| c == "end") {
                end_idx = i;
            }
            if let Some(i) = cols.iter().position(|c| c == "text") {
                text_idx = i;
            }
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("Dialogue:") {
            let max_splits = text_idx.max(col_count.saturating_sub(1));
            let parts: Vec<&str> = rest.trim_start().splitn(max_splits + 1, ',').collect();
            if parts.len() <= text_idx || parts.len() <= end_idx || parts.len() <= start_idx {
                continue;
            }
            let text_raw = parts[text_idx];
            if re_draw.is_match(text_raw) {
                continue;
            }
            let text = clean_ass_text(text_raw);
            if text.is_empty() {
                continue;
            }
            let (Some(start_ms), Some(end_ms)) = (parse_ts_ms(parts[start_idx]), parse_ts_ms(parts[end_idx])) else {
                continue;
            };
            if end_ms > start_ms {
                cues.push(SubCue { start_ms, end_ms, text });
            }
        }
    }
    cues.sort_by_key(|c| c.start_ms);
    cues
}

fn parse_srt_or_vtt(raw: &str) -> Vec<SubCue> {
    let normalized = raw.trim_start_matches('\u{feff}').replace("\r\n", "\n").replace('\r', "\n");
    let mut cues = Vec::new();
    for block in normalized.split("\n\n") {
        let lines: Vec<&str> = block.lines().map(|l| l.trim()).filter(|l| !l.is_empty()).collect();
        let Some(arrow_idx) = lines.iter().position(|l| l.contains("-->")) else {
            continue;
        };
        let Some((s_raw, e_raw)) = lines[arrow_idx].split_once("-->") else {
            continue;
        };
        let (Some(start_ms), Some(end_ms)) = (parse_ts_ms(s_raw), parse_ts_ms(e_raw)) else {
            continue;
        };
        if end_ms <= start_ms {
            continue;
        }
        let body = lines[arrow_idx + 1..]
            .iter()
            .map(|l| clean_html_tags(l))
            .filter(|l| !l.is_empty())
            .collect::<Vec<_>>()
            .join("\n");
        if !body.is_empty() {
            cues.push(SubCue { start_ms, end_ms, text: body });
        }
    }
    cues.sort_by_key(|c| c.start_ms);
    cues
}

pub fn parse_subtitles(raw: &str) -> Vec<SubCue> {
    if raw.contains("[Events]") || raw.contains("Dialogue:") {
        parse_ass(raw)
    } else {
        parse_srt_or_vtt(raw)
    }
}

pub fn active_subtitle_text(cues: &[SubCue], pos_ms: i64) -> Option<String> {
    let mut lines = Vec::new();
    for cue in cues {
        if cue.start_ms > pos_ms {
            break;
        }
        if pos_ms <= cue.end_ms {
            lines.push(cue.text.as_str());
        }
    }
    if lines.is_empty() {
        None
    } else {
        Some(lines.join("\n"))
    }
}

pub fn active_subtitle_text_with_offset(
    cues: &[SubCue],
    pos_ms: i64,
    offset_ms: i64,
) -> Option<String> {
    active_subtitle_text(cues, pos_ms - offset_ms)
}

pub fn parse_chapters_vtt(raw: &str) -> (Option<TimeRange>, Option<TimeRange>) {
    static RE_OP: OnceLock<Regex> = OnceLock::new();
    static RE_ED: OnceLock<Regex> = OnceLock::new();
    let re_op = RE_OP.get_or_init(|| Regex::new(r"(?i)\b(opening|op|intro)\b").unwrap());
    let re_ed = RE_ED.get_or_init(|| Regex::new(r"(?i)\b(ending|ed|outro)\b").unwrap());

    let mut opening = None;
    let mut ending = None;
    for cue in parse_srt_or_vtt(raw) {
        let range = TimeRange {
            start: cue.start_ms as f64 / 1000.0,
            stop: cue.end_ms as f64 / 1000.0,
        };
        if opening.is_none() && re_op.is_match(&cue.text) {
            opening = Some(range);
        } else if ending.is_none() && re_ed.is_match(&cue.text) {
            ending = Some(range);
        }
    }
    (opening, ending)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_srt_with_commas_cyrillic() {
        let srt = "1\r\n00:00:12,971 --> 00:00:16,933\r\nНОЧЬ ДУРАКА\r\n\r\n2\r\n00:00:24,441 --> 00:00:27,986\r\nРешено. <i>Я стану музыкантом.</i>\r\n";
        let cues = parse_subtitles(srt);
        assert_eq!(cues.len(), 2);
        assert_eq!(cues[0].start_ms, 12971);
        assert_eq!(cues[0].end_ms, 16933);
        assert_eq!(cues[0].text, "НОЧЬ ДУРАКА");
        assert_eq!(cues[1].text, "Решено. Я стану музыкантом.");
        assert_eq!(active_subtitle_text(&cues, 14000).as_deref(), Some("НОЧЬ ДУРАКА"));
        assert!(active_subtitle_text(&cues, 20000).is_none());
    }

    #[test]
    fn parses_ass_dialogues() {
        let ass = "[Script Info]\nTitle: Test\n\n[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\nDialogue: 0,0:00:03.10,0:00:05.56,Default,,0,0,0,,{\\i1}Hello\\Nworld{\\i0}\n";
        let cues = parse_subtitles(ass);
        assert_eq!(cues.len(), 1);
        assert_eq!(cues[0].start_ms, 3100);
        assert_eq!(cues[0].end_ms, 5560);
        assert_eq!(cues[0].text, "Hello\nworld");
    }

    #[test]
    fn parses_chapters() {
        let vtt = "WEBVTT\n\n00:00:00.000 --> 00:01:26.002\nOpening\n\n00:21:26.201 --> 00:22:36.146\nEnding\n";
        let (op, ed) = parse_chapters_vtt(vtt);
        assert!(op.is_some());
        assert!(ed.is_some());
        assert_eq!(op.unwrap().stop as i64, 86);
        assert_eq!(ed.unwrap().start as i64, 1286);
    }

    #[test]
    fn subtitle_timing_offset_shifts_cue() {
        let srt = "1\n00:00:10,000 --> 00:00:12,000\nПривет\n";
        let cues = parse_subtitles(srt);
        assert!(active_subtitle_text_with_offset(&cues, 9500, 0).is_none());
        // Delay subtitles by +500ms -> appear at 10500..12500
        assert!(active_subtitle_text_with_offset(&cues, 10200, 500).is_none());
        assert_eq!(
            active_subtitle_text_with_offset(&cues, 12300, 500).as_deref(),
            Some("Привет")
        );
        // Advance subtitles by -500ms -> appear at 9500..11500
        assert_eq!(
            active_subtitle_text_with_offset(&cues, 9600, -500).as_deref(),
            Some("Привет")
        );
    }
}
