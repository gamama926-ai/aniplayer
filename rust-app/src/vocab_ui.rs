use crate::icons;
use crate::models::{AppState, VocabWord};
use crate::state::{now_millis, save_state};
use crate::theme::Palette;
use crate::translate::{LookupState, WordTranslator};
use crate::tts;
use crate::vocab::{self, AnswerQuality, SessionPick, TypedMatch};
use egui::text::LayoutJob;
use egui::{
    Align, Align2, Color32, CornerRadius, FontFamily, FontId, Key, Layout, Margin, Pos2, Rect,
    RichText, Sense, Stroke, StrokeKind, TextFormat, Ui, Vec2,
};
use std::collections::{HashMap, HashSet};
use std::time::Instant;

fn font_bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}

fn font_medium(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("medium".into()))
}

fn chip(ui: &mut Ui, label: &str, active: bool, pal: Palette) -> bool {
    let galley = ui.painter().layout_no_wrap(
        label.to_string(),
        font_medium(12.0),
        if active { pal.accent_fg } else { pal.text },
    );
    let size = Vec2::new(galley.size().x + 20.0, 28.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let hov = resp.hovered();
    if hov {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let h_t = ui.ctx().animate_bool_with_time(resp.id, hov, 0.12_f32);
    let fill = if active {
        crate::theme::blend_color(pal.accent, pal.accent_hover, h_t)
    } else {
        crate::theme::blend_color(pal.surface_2, pal.surface_3, h_t)
    };
    let border = if active {
        pal.accent
    } else {
        crate::theme::blend_color(pal.border, pal.border_strong, h_t)
    };
    ui.painter().rect(
        rect,
        CornerRadius::same(4),
        fill,
        Stroke::new(1.0_f32, border),
        StrokeKind::Inside,
    );
    ui.painter().galley(
        Pos2::new(
            rect.center().x - galley.size().x * 0.5,
            rect.center().y - galley.size().y * 0.5,
        ),
        galley,
        if active { pal.accent_fg } else { pal.text },
    );
    resp.clicked()
}

fn badge_pill(ui: &mut Ui, text: &str, fill: Color32, fg: Color32, stroke: Color32) {
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_string(), font_medium(10.5), fg);
    let size = Vec2::new(galley.size().x + 12.0, (galley.size().y + 6.0).max(20.0));
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().rect(
        rect,
        CornerRadius::same(2),
        fill,
        Stroke::new(1.0_f32, stroke),
        StrokeKind::Inside,
    );
    let text_pos = Pos2::new(
        rect.left() + (rect.width() - galley.size().x) * 0.5,
        rect.top() + (rect.height() - galley.size().y) * 0.5,
    );
    ui.painter().galley(text_pos, galley, fg);
}

fn primary_button(ui: &mut Ui, label: &str, min_size: Vec2, pal: Palette) -> egui::Response {
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font_medium(13.5), pal.accent_fg);
    let size = Vec2::new(min_size.x.max(galley.size().x + 24.0), min_size.y.max(34.0));
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let hov = resp.hovered();
    if hov {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let h_t = ui.ctx().animate_bool_with_time(resp.id, hov, 0.12_f32);
    ui.painter().rect_filled(
        rect,
        CornerRadius::same(4),
        crate::theme::blend_color(pal.accent, pal.accent_hover, h_t),
    );
    ui.painter().galley(
        Pos2::new(
            rect.center().x - galley.size().x * 0.5,
            rect.center().y - galley.size().y * 0.5,
        ),
        galley,
        pal.accent_fg,
    );
    resp
}

fn hero_start_button(ui: &mut Ui, label: &str, min_size: Vec2, pal: Palette) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(min_size, Sense::click());
    let hovered = resp.hovered();
    if hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let h_t = ui.ctx().animate_bool_with_time(resp.id, hovered, 0.12_f32);
    let fill = crate::theme::blend_color(pal.accent, pal.accent_hover, h_t);
    ui.painter().rect_filled(rect, CornerRadius::same(4), fill);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font_medium(13.5), pal.accent_fg);
    let content_w = 16.0 + 8.0 + galley.size().x;
    let start_x = rect.center().x - content_w * 0.5;
    let icon_rect = Rect::from_min_size(
        Pos2::new(start_x, rect.center().y - 8.0),
        Vec2::new(16.0, 16.0),
    );
    icons::draw_play(ui.painter(), icon_rect, pal.accent_fg);
    ui.painter().galley(
        Pos2::new(icon_rect.right() + 8.0, rect.center().y - galley.size().y * 0.5),
        galley,
        pal.accent_fg,
    );
    resp
}

fn secondary_button(
    ui: &mut Ui,
    label: &str,
    active: bool,
    min_size: Vec2,
    pal: Palette,
) -> egui::Response {
    let fg = if active { pal.accent_fg } else { pal.text };
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font_medium(13.0), fg);
    let size = Vec2::new(min_size.x.max(galley.size().x + 22.0), min_size.y.max(32.0));
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let hov = resp.hovered();
    if hov {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let h_t = ui.ctx().animate_bool_with_time(resp.id, hov, 0.12_f32);
    let fill = if active {
        crate::theme::blend_color(pal.accent, pal.accent_hover, h_t)
    } else {
        crate::theme::blend_color(pal.surface_2, pal.surface_3, h_t)
    };
    let border = if active {
        pal.accent
    } else {
        crate::theme::blend_color(pal.border, pal.border_strong, h_t)
    };
    ui.painter().rect(
        rect,
        CornerRadius::same(4),
        fill,
        Stroke::new(1.0_f32, border),
        StrokeKind::Inside,
    );
    ui.painter().galley(
        Pos2::new(
            rect.center().x - galley.size().x * 0.5,
            rect.center().y - galley.size().y * 0.5,
        ),
        galley,
        fg,
    );
    resp
}

/// Centers content horizontally within `ui` up to `max_w` (prevents left-pinned layouts on wide displays).
fn centered_column(ui: &mut Ui, max_w: f32, add_contents: impl FnOnce(&mut Ui)) {
    let avail = ui.available_width();
    let w = avail.min(max_w);
    let side = ((avail - w) * 0.5).max(0.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        if side > 0.0 {
            ui.add_space(side);
        }
        ui.allocate_ui_with_layout(Vec2::new(w, 0.0), Layout::top_down(Align::LEFT), |ui| {
            ui.set_width(w);
            add_contents(ui);
        });
    });
}

fn draw_speaker_btn(ui: &mut Ui, clip_path: &str, text: &str, lang: &str, tooltip: &str, pal: Palette) {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(28.0, 28.0), Sense::click());
    let hov = resp.hovered();
    if hov {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let h_t = ui.ctx().animate_bool_with_time(resp.id, hov, 0.12_f32);
    ui.painter().rect(
        rect,
        CornerRadius::same(4),
        crate::theme::blend_color(pal.surface_2, pal.surface_3, h_t),
        Stroke::new(1.0_f32, crate::theme::blend_color(pal.border, pal.border_strong, h_t)),
        StrokeKind::Inside,
    );
    let has_clip = !clip_path.is_empty() && std::path::Path::new(clip_path).exists();
    let icon_col = if has_clip {
        pal.accent
    } else {
        crate::theme::blend_color(pal.muted, pal.text, h_t)
    };
    icons::draw_volume(ui.painter(), rect, icon_col, false);
    let tip = if has_clip {
        format!("{tooltip} (голос из аниме)")
    } else {
        tooltip.to_string()
    };
    if resp.on_hover_text(tip).clicked() {
        tts::speak_or_clip(clip_path, text, lang);
    }
}

fn draw_highlighted_context(ui: &mut Ui, sentence: &str, word: &str, forms: &[String], pal: Palette) {
    if sentence.trim().is_empty() {
        return;
    }
    if let Some((before, hit, after)) = vocab::split_for_highlight(sentence, word, forms) {
        let mut job = LayoutJob::default();
        let normal = TextFormat {
            font_id: FontId::proportional(14.0),
            color: pal.muted,
            ..Default::default()
        };
        let highlight = TextFormat {
            font_id: font_bold(14.5),
            color: pal.accent,
            ..Default::default()
        };
        if !before.is_empty() {
            job.append(before, 0.0, normal.clone());
        }
        job.append(hit, 0.0, highlight);
        if !after.is_empty() {
            job.append(after, 0.0, normal);
        }
        ui.add(egui::Label::new(job).wrap());
    } else {
        ui.add(egui::Label::new(RichText::new(sentence).size(14.0).color(pal.muted)).wrap());
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VocabTab {
    Train,
    Dictionary,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VocabMode {
    SmartMix,
    Flashcards,
    ClozeMode,
    Listening,
    SentenceBuild,
    Typing,
    ChoiceQuiz,
    MatchPairs,
    Sprint60,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ItemFormat {
    Flashcards,
    ChooseTranslation,
    ChooseWord,
    Cloze,
    Listening,
    SentenceBuild,
    Typing,
}

impl ItemFormat {
    fn badge(self) -> &'static str {
        match self {
            ItemFormat::Flashcards => "Карточка",
            ItemFormat::ChooseTranslation => "Выбор перевода",
            ItemFormat::ChooseWord => "Выбор слова",
            ItemFormat::Cloze => "В контексте",
            ItemFormat::Listening => "Аудирование",
            ItemFormat::SentenceBuild => "Сборка фразы",
            ItemFormat::Typing => "Правописание",
        }
    }
}

impl VocabMode {
    pub fn label(self) -> &'static str {
        match self {
            VocabMode::SmartMix => "Умная сессия",
            VocabMode::Flashcards => "Карточки",
            VocabMode::ClozeMode => "В контексте",
            VocabMode::Listening => "Аудирование",
            VocabMode::SentenceBuild => "Сборка фразы",
            VocabMode::Typing => "Правописание",
            VocabMode::ChoiceQuiz => "Выбор",
            VocabMode::MatchPairs => "Пары",
            VocabMode::Sprint60 => "Спринт 60с",
        }
    }

    pub fn subtitle(self) -> &'static str {
        match self {
            VocabMode::SmartMix => "Интервальный повтор по памяти",
            VocabMode::Flashcards => "Вспоминание и 4 оценки",
            VocabMode::ClozeMode => "Пропуск во фразе из аниме",
            VocabMode::Listening => "Узнай и напиши на слух",
            VocabMode::SentenceBuild => "Собери фразу из слов",
            VocabMode::Typing => "Ввод с допуском опечаток",
            VocabMode::ChoiceQuiz => "Выбор перевода или слова",
            VocabMode::MatchPairs => "Соедини пары на доске",
            VocabMode::Sprint60 => "60 секунд на скорость",
        }
    }

    pub fn needs_translation(self) -> bool {
        !matches!(self, VocabMode::Flashcards | VocabMode::Listening)
    }

    pub fn needs_multiple_words(self) -> bool {
        matches!(
            self,
            VocabMode::ChoiceQuiz | VocabMode::MatchPairs | VocabMode::Sprint60
        )
    }
}

struct MatchBoardState {
    left: Vec<(String, String)>,
    right: Vec<(String, String)>,
    sel_left: Option<usize>,
    sel_right: Option<usize>,
    matched: HashSet<String>,
    wrong_flash: Option<(usize, usize, Instant)>,
}

pub struct VocabSession {
    mode: VocabMode,
    queue: Vec<SessionPick>,
    pos: usize,
    item_fmt: ItemFormat,
    choices: Vec<String>,
    revealed: bool,
    answered: Option<(bool, String)>,
    typo_note: Option<String>,
    retype_required: bool,
    retype_input: String,
    input: String,
    focus_input_once: bool,
    hint_chars: usize,
    sent_target: Vec<String>,
    sent_pool: Vec<String>,
    sent_picked: Vec<usize>,
    match_board: Option<MatchBoardState>,
    started_at: Instant,
    combo: u32,
    best_combo: u32,
    requeue_counts: HashMap<String, u8>,
    correct: u32,
    total: u32,
    rng: vocab::Rng,
}

pub struct VocabUiState {
    pub tab: VocabTab,
    /// 0 = Английский ("en"), 1 = Японский ("ja")
    pub lang_scope: u8,
    pub filter: u8,
    pub sort: u8,
    pub search: String,
    pub add_open: bool,
    pub add_word: String,
    pub add_tr: String,
    pub add_note: String,
    pub edit_key: Option<String>,
    pub edit_tr: String,
    pub edit_note: String,
    pub session: Option<VocabSession>,
}

impl Default for VocabUiState {
    fn default() -> Self {
        Self {
            tab: VocabTab::Train,
            lang_scope: 0,
            filter: 0,
            sort: 0,
            search: String::new(),
            add_open: false,
            add_word: String::new(),
            add_tr: String::new(),
            add_note: String::new(),
            edit_key: None,
            edit_tr: String::new(),
            edit_note: String::new(),
            session: None,
        }
    }
}

#[derive(Default)]
pub struct VocabAction {
    pub go_home: bool,
    pub toast: Option<String>,
    pub vocab_mutated: bool,
    /// (anime_key, episode, timestamp_ms)
    pub jump_to: Option<(String, u32, u64)>,
}

fn distinct_meaning_count(target: &VocabWord, words: &[VocabWord]) -> usize {
    words
        .iter()
        .filter(|w| {
            w.key != target.key
                && !w.translation.trim().is_empty()
                && !vocab::shares_meaning(target, w)
        })
        .count()
}

/// Cognitive retrieval ladder (Anki FSRS + Migaku + WaniKani):
/// - Level 0 (New): Flashcard / Recognition (low friction, audio + context encoding)
/// - Level 1: Contextual Cloze / Listening (connecting form, sound, and anime sentence)
/// - Level 2–3: Listening / SentenceBuild / Cloze (active recall in context + grammar)
/// - Level 4–5: Active Production (Typing / Listening / SentenceBuild — no passive guessing)
fn pick_smart_format(w: &VocabWord, words: &[VocabWord], rng: &mut vocab::Rng) -> ItemFormat {
    let has_tr = !w.translation.trim().is_empty();
    let has_cloze = vocab::cloze(&w.context, &w.word).is_some();
    let has_sent = vocab::sentence_tiles(&w.context, &w.lang).is_some();
    let can_choice = has_tr && distinct_meaning_count(w, words) >= 1;

    if !has_tr {
        return ItemFormat::Flashcards;
    }
    match w.level {
        0 => match rng.below(3) {
            0 => ItemFormat::Flashcards,
            1 if can_choice => ItemFormat::ChooseTranslation,
            _ => ItemFormat::Listening,
        },
        1 => match rng.below(3) {
            0 if has_cloze && can_choice => ItemFormat::Cloze,
            1 => ItemFormat::Listening,
            _ if can_choice => ItemFormat::ChooseWord,
            _ => ItemFormat::Listening,
        },
        2 => match rng.below(3) {
            0 if has_sent => ItemFormat::SentenceBuild,
            1 if has_cloze && can_choice => ItemFormat::Cloze,
            _ => ItemFormat::Listening,
        },
        3 => match rng.below(3) {
            0 => ItemFormat::Typing,
            1 if has_sent => ItemFormat::SentenceBuild,
            _ => ItemFormat::Listening,
        },
        _ => match rng.below(3) {
            0 => ItemFormat::Typing,
            1 => ItemFormat::Listening,
            _ if has_sent => ItemFormat::SentenceBuild,
            _ => ItemFormat::Typing,
        },
    }
}

fn build_match_board(
    words: &[VocabWord],
    picks: &[SessionPick],
    start: usize,
    rng: &mut vocab::Rng,
) -> Option<MatchBoardState> {
    let mut chosen: Vec<&VocabWord> = Vec::new();
    for p in picks.iter().skip(start) {
        if chosen.len() >= 5 {
            break;
        }
        if let Some(w) = words.iter().find(|x| x.key == p.key) {
            if w.translation.trim().is_empty() {
                continue;
            }
            if chosen.iter().any(|prev| vocab::shares_meaning(prev, w)) {
                continue;
            }
            chosen.push(w);
        }
    }
    if chosen.len() < 2 {
        return None;
    }
    let left: Vec<(String, String)> = chosen
        .iter()
        .map(|w| (w.key.clone(), w.word.clone()))
        .collect();
    let mut right: Vec<(String, String)> = chosen
        .iter()
        .map(|w| (w.key.clone(), w.translation.clone()))
        .collect();
    rng.shuffle(&mut right);
    Some(MatchBoardState {
        left,
        right,
        sel_left: None,
        sel_right: None,
        matched: HashSet::new(),
        wrong_flash: None,
    })
}

fn setup_current_item(sess: &mut VocabSession, words: &[VocabWord]) {
    sess.revealed = false;
    sess.answered = None;
    sess.typo_note = None;
    sess.retype_required = false;
    sess.retype_input.clear();
    sess.input.clear();
    sess.focus_input_once = true;
    sess.hint_chars = 0;
    sess.choices.clear();
    sess.sent_target.clear();
    sess.sent_pool.clear();
    sess.sent_picked.clear();

    if sess.mode == VocabMode::MatchPairs {
        sess.match_board = build_match_board(words, &sess.queue, sess.pos, &mut sess.rng);
        return;
    }
    let Some(pick) = sess.queue.get(sess.pos) else {
        return;
    };
    let Some(w) = words.iter().find(|x| x.key == pick.key) else {
        return;
    };

    let has_cloze = vocab::cloze(&w.context, &w.word).is_some();
    let has_sent = vocab::sentence_tiles(&w.context, &w.lang).is_some();
    let can_choice = distinct_meaning_count(w, words) >= 1;

    let fmt = match sess.mode {
        VocabMode::SmartMix => pick_smart_format(w, words, &mut sess.rng),
        VocabMode::Flashcards => ItemFormat::Flashcards,
        VocabMode::ClozeMode => {
            if has_cloze && can_choice {
                ItemFormat::Cloze
            } else {
                ItemFormat::Typing
            }
        }
        VocabMode::Listening => ItemFormat::Listening,
        VocabMode::SentenceBuild => {
            if has_sent {
                ItemFormat::SentenceBuild
            } else {
                ItemFormat::Typing
            }
        }
        VocabMode::ChoiceQuiz => {
            if !can_choice {
                ItemFormat::Flashcards
            } else {
                match sess.rng.below(3) {
                    0 => ItemFormat::ChooseTranslation,
                    1 => ItemFormat::ChooseWord,
                    _ if has_cloze => ItemFormat::Cloze,
                    _ => ItemFormat::ChooseTranslation,
                }
            }
        }
        VocabMode::Typing => ItemFormat::Typing,
        VocabMode::Sprint60 => {
            if sess.rng.below(2) == 0 {
                ItemFormat::ChooseTranslation
            } else {
                ItemFormat::ChooseWord
            }
        }
        VocabMode::MatchPairs => ItemFormat::Flashcards,
    };

    sess.item_fmt = fmt;
    match fmt {
        ItemFormat::ChooseTranslation => {
            sess.choices = vocab::make_translation_choices(w, words, &mut sess.rng);
        }
        ItemFormat::ChooseWord | ItemFormat::Cloze => {
            sess.choices = vocab::make_word_choices(w, words, &mut sess.rng);
        }
        ItemFormat::Listening => {
            tts::speak_or_clip(&w.clip_path, &w.word, &w.lang);
        }
        ItemFormat::SentenceBuild => {
            if let Some(tiles) = vocab::sentence_tiles(&w.context, &w.lang) {
                sess.sent_target = tiles.clone();
                let mut shuffled = tiles;
                sess.rng.shuffle(&mut shuffled);
                if shuffled == sess.sent_target && shuffled.len() >= 2 {
                    shuffled.swap(0, 1);
                }
                sess.sent_pool = shuffled;
            }
        }
        _ => {}
    }

    // Prefetch TTS audio for the next item in the queue so playback has zero latency
    if let Some(next_pick) = sess.queue.get(sess.pos + 1) {
        if let Some(nw) = words.iter().find(|x| x.key == next_pick.key) {
            if nw.clip_path.is_empty() || !std::path::Path::new(&nw.clip_path).exists() {
                tts::prefetch(&nw.word, &nw.lang);
            }
        }
    }
}

fn start_session(
    ui_state: &mut VocabUiState,
    app_state: &AppState,
    mode: VocabMode,
) -> Option<String> {
    let now = now_millis();
    let mut rng = vocab::Rng::new(now.wrapping_mul(6364136223846793005) ^ 1);
    let want_ja = ui_state.lang_scope == 1;
    let candidates: Vec<VocabWord> = app_state
        .vocab
        .iter()
        .filter(|w| if want_ja { w.lang == "ja" } else { w.lang != "ja" })
        .filter(|w| !mode.needs_translation() || !w.translation.trim().is_empty())
        .filter(|w| match mode {
            VocabMode::SentenceBuild => vocab::sentence_tiles(&w.context, &w.lang).is_some(),
            VocabMode::ClozeMode => vocab::cloze(&w.context, &w.word).is_some(),
            _ => true,
        })
        .cloned()
        .collect();
    if candidates.is_empty() {
        let lang_name = if want_ja { "японских" } else { "английских" };
        return Some(match mode {
            VocabMode::SentenceBuild | VocabMode::ClozeMode => {
                format!("Нет {lang_name} слов с сохранёнными фразами из субтитров")
            }
            _ if app_state.vocab.is_empty() => {
                "Словарь пуст. Кликните по слову в субтитрах.".to_string()
            }
            _ => format!("Нет {lang_name} слов с готовым переводом"),
        });
    }
    if mode.needs_multiple_words() && candidates.len() < 2 {
        return Some("Для этого режима нужно минимум 2 слова в словаре".to_string());
    }
    let round_size = match mode {
        VocabMode::Sprint60 => 30,
        _ => 10,
    };
    let queue = vocab::pick_smart_session(&candidates, round_size, now, &mut rng);
    let mut sess = VocabSession {
        mode,
        queue,
        pos: 0,
        item_fmt: ItemFormat::Flashcards,
        choices: Vec::new(),
        revealed: false,
        answered: None,
        typo_note: None,
        retype_required: false,
        retype_input: String::new(),
        input: String::new(),
        focus_input_once: true,
        hint_chars: 0,
        sent_target: Vec::new(),
        sent_pool: Vec::new(),
        sent_picked: Vec::new(),
        match_board: None,
        started_at: Instant::now(),
        combo: 0,
        best_combo: 0,
        requeue_counts: HashMap::new(),
        correct: 0,
        total: 0,
        rng,
    };
    setup_current_item(&mut sess, &app_state.vocab);
    ui_state.session = Some(sess);
    None
}

pub fn draw_vocab_screen(
    ctx: &egui::Context,
    ui: &mut Ui,
    ui_state: &mut VocabUiState,
    app_state: &mut AppState,
    translator: &mut WordTranslator,
) -> VocabAction {
    let mut action = VocabAction::default();

    // Lazy fill missing translations & alt meanings (up to 3 words per frame)
    let mut pending: Vec<(usize, String, String)> = Vec::new();
    for (idx, w) in app_state.vocab.iter().enumerate() {
        if w.translation.trim().is_empty() {
            pending.push((idx, w.word.clone(), w.context.clone()));
            if pending.len() >= 3 {
                break;
            }
        }
    }
    let mut updates: Vec<(usize, String, String, Vec<String>)> = Vec::new();
    for (idx, word, context) in pending {
        if let LookupState::Ready(tr) = translator.lookup(&word, &context) {
            updates.push((
                idx,
                tr.main.clone(),
                tr.sentence.clone().unwrap_or_default(),
                tr.alts.clone(),
            ));
        }
    }
    let mut updated_any = false;
    for (idx, tr_main, tr_sent, alts) in updates {
        if let Some(w) = app_state.vocab.get_mut(idx) {
            if !tr_main.trim().is_empty() {
                w.translation = tr_main;
                if w.context_translation.is_empty() {
                    w.context_translation = tr_sent;
                }
                if w.alt_translations.is_empty() && !alts.is_empty() {
                    w.alt_translations = alts;
                }
                updated_any = true;
            }
        }
    }
    if updated_any {
        save_state(app_state);
    }

    let now = now_millis();

    let pal = Palette::for_theme(app_state.settings.theme);

    if ui_state.session.is_some() {
        draw_active_session(ctx, ui, ui_state, app_state, now, pal, &mut action);
        return action;
    }

    centered_column(ui, 920.0, |ui| {
        // Segmented header bar
        ui.horizontal(|ui| {
            ui.label(RichText::new("Обучение").font(font_bold(22.0)).color(pal.text));
            ui.add_space(16.0);
            egui::Frame::NONE
                .fill(pal.surface)
                .stroke(Stroke::new(1.0_f32, pal.border))
                .corner_radius(CornerRadius::same(4))
                .inner_margin(Margin::same(4))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        if chip(ui, "Тренировка", ui_state.tab == VocabTab::Train, pal) {
                            ui_state.tab = VocabTab::Train;
                        }
                        let dict_lbl = if app_state.vocab.is_empty() {
                            "Мой словарь".to_string()
                        } else {
                            format!("Мой словарь ({})", app_state.vocab.len())
                        };
                        if chip(ui, &dict_lbl, ui_state.tab == VocabTab::Dictionary, pal) {
                            ui_state.tab = VocabTab::Dictionary;
                        }
                    });
                });

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if secondary_button(ui, "На главную", false, Vec2::new(96.0, 28.0), pal).clicked() {
                    action.go_home = true;
                }
            });
        });

        ui.add_space(20.0);

        match ui_state.tab {
            VocabTab::Train => draw_train_hub(ui, ui_state, app_state, now, pal, &mut action),
            VocabTab::Dictionary => {
                draw_dictionary_tab(ui, ui_state, app_state, now, pal, &mut action)
            }
        }
    });

    action
}

fn draw_level_bars(ui: &mut Ui, level: u8, pal: Palette) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(56.0, 12.0), Sense::hover());
    let fill_col = if level >= 5 { pal.success } else { pal.accent };
    for b in 0..5u8 {
        let x = rect.left() + b as f32 * 11.5;
        let r = Rect::from_min_size(Pos2::new(x, rect.top() + 2.0), Vec2::new(8.0, 8.0));
        if b < level {
            ui.painter().rect_filled(r, CornerRadius::same(2), fill_col);
        } else {
            ui.painter().rect_stroke(
                r,
                CornerRadius::same(2),
                Stroke::new(1.0_f32, pal.border_strong),
                StrokeKind::Inside,
            );
        }
    }
}

fn draw_activity_heatmap(
    ui: &mut Ui,
    app_state: &AppState,
    now: u64,
    pal: Palette,
) {
    let recent = vocab::recent_activity(&app_state.vocab_activity, now, 14);
    let today_count = recent.last().map(|(_, c)| *c).unwrap_or(0);
    let goal = app_state.settings.vocab_daily_goal.max(1);
    let streak = vocab::activity_streak(&app_state.vocab_activity, now);

    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(16.0, 8.0);

        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            ui.label(RichText::new("Сегодня:").size(12.0).color(pal.muted));
            ui.label(
                RichText::new(format!("{today_count} / {goal}"))
                    .font(font_bold(13.5))
                    .color(if today_count >= goal {
                        pal.success
                    } else {
                        pal.text
                    }),
            );
            ui.add_space(10.0);
            ui.label(RichText::new("Стрик:").size(12.0).color(pal.muted));
            ui.label(
                RichText::new(format!("{streak} дн."))
                    .font(font_bold(13.5))
                    .color(if streak > 0 { pal.warning } else { pal.muted_dim }),
            );
        });

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            for (day_key, count) in recent.iter().rev() {
                let (rect, resp) = ui.allocate_exact_size(Vec2::new(13.0, 13.0), Sense::hover());
                let fill = if *count == 0 {
                    pal.surface_2
                } else if *count < goal / 3 {
                    Color32::from_rgba_unmultiplied(pal.success.r(), pal.success.g(), pal.success.b(), 85)
                } else if *count < goal {
                    Color32::from_rgba_unmultiplied(pal.success.r(), pal.success.g(), pal.success.b(), 165)
                } else {
                    pal.success
                };
                ui.painter().rect_filled(rect, CornerRadius::same(2), fill);
                resp.on_hover_text(format!("{day_key}: {count} повторений"));
            }
            ui.add_space(6.0);
            ui.label(RichText::new("14 дней").size(11.0).color(pal.muted_dim));
        });
    });
}

fn draw_train_hub(
    ui: &mut Ui,
    ui_state: &mut VocabUiState,
    app_state: &AppState,
    now: u64,
    pal: Palette,
    action: &mut VocabAction,
) {
    let all_total = app_state.vocab.len();
    if all_total == 0 {
        egui::Frame::NONE
            .fill(pal.surface)
            .stroke(Stroke::NONE)
            .corner_radius(CornerRadius::same(4))
            .inner_margin(Margin::same(32))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.vertical_centered(|ui| {
                    ui.label(
                        RichText::new("Словарь пока пуст")
                            .font(font_bold(20.0))
                            .color(pal.text),
                    );
                    ui.add_space(8.0);
                    ui.label(
                        RichText::new(
                            "Наведите на слово в субтитрах и кликните ЛКМ, чтобы добавить его в словарь.",
                        )
                        .size(14.0)
                        .color(pal.muted),
                    );
                });
            });
        return;
    }

    let en_total = app_state.vocab.iter().filter(|w| w.lang != "ja").count();
    let ja_total = app_state.vocab.iter().filter(|w| w.lang == "ja").count();
    // Auto-select the populated language if the currently selected one has 0 words
    if ui_state.lang_scope == 0 && en_total == 0 && ja_total > 0 {
        ui_state.lang_scope = 1;
    } else if ui_state.lang_scope == 1 && ja_total == 0 && en_total > 0 {
        ui_state.lang_scope = 0;
    }

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        if chip(ui, &format!("Английский ({en_total})"), ui_state.lang_scope == 0, pal) {
            ui_state.lang_scope = 0;
        }
        if chip(ui, &format!("Японский ({ja_total})"), ui_state.lang_scope == 1, pal) {
            ui_state.lang_scope = 1;
        }
    });
    ui.add_space(12.0);

    let want_ja = ui_state.lang_scope == 1;
    let scoped: Vec<&VocabWord> = app_state
        .vocab
        .iter()
        .filter(|w| if want_ja { w.lang == "ja" } else { w.lang != "ja" })
        .collect();
    let total = scoped.len();
    let due_count = scoped.iter().filter(|w| w.due_at <= now).count();
    let weak_count = scoped.iter().filter(|w| vocab::is_weak_word(w)).count();
    let mastered = scoped.iter().filter(|w| w.level >= 5).count();

    let mut launch_mode: Option<VocabMode> = None;
    let learning_count = scoped
        .iter()
        .filter(|w| w.level > 0 && w.level < 5 && !vocab::is_weak_word(w))
        .count();

    egui::Frame::NONE
        .fill(pal.surface)
        .stroke(Stroke::new(1.0_f32, pal.border))
        .corner_radius(CornerRadius::same(4))
        .inner_margin(Margin::same(20))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());

            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(24.0, 6.0);
                for (num, lbl, col) in [
                    (total, "всего", pal.text),
                    (
                        due_count,
                        "к повторению",
                        if due_count > 0 { pal.warning } else { pal.text },
                    ),
                    (
                        weak_count,
                        "сложных",
                        if weak_count > 0 { pal.bad_red } else { pal.text },
                    ),
                    (
                        mastered,
                        "выучено",
                        if mastered > 0 { pal.success } else { pal.text },
                    ),
                ] {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        ui.label(RichText::new(num.to_string()).font(font_bold(18.5)).color(col));
                        ui.label(RichText::new(lbl).size(12.5).color(pal.muted));
                    });
                }
            });

            ui.add_space(10.0);

            // 4-segment memory bar
            let tot_f = total.max(1) as f32;
            let (bar, _) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 4.0), Sense::hover());
            ui.painter()
                .rect_filled(bar, CornerRadius::same(2), pal.surface_3);
            let mut sx = bar.left();
            for (cnt, col) in [
                (mastered, pal.success),
                (learning_count, pal.accent),
                (weak_count, pal.bad_red),
            ] {
                if cnt > 0 {
                    let w = (bar.width() * (cnt as f32 / tot_f)).min(bar.right() - sx);
                    if w > 0.5 {
                        ui.painter().rect_filled(
                            Rect::from_min_size(Pos2::new(sx, bar.top()), Vec2::new(w, bar.height())),
                            CornerRadius::same(2),
                            col,
                        );
                        sx += w;
                    }
                }
            }

            ui.add_space(16.0);
            draw_activity_heatmap(ui, app_state, now, pal);

            ui.add_space(16.0);
            ui.separator();
            ui.add_space(16.0);

            let round_n = due_count.max(1).min(total).min(10);
            if hero_start_button(
                ui,
                &format!("Умная сессия ({round_n})"),
                Vec2::new(220.0, 40.0),
                pal,
            )
            .clicked()
            {
                launch_mode = Some(VocabMode::SmartMix);
            }

            ui.add_space(16.0);

            // Direct 2x4 grid of all practice modes (always 1 click away, no nested borders)
            let mode_rows: [[VocabMode; 4]; 2] = [
                [
                    VocabMode::Flashcards,
                    VocabMode::ClozeMode,
                    VocabMode::Listening,
                    VocabMode::SentenceBuild,
                ],
                [
                    VocabMode::Typing,
                    VocabMode::ChoiceQuiz,
                    VocabMode::MatchPairs,
                    VocabMode::Sprint60,
                ],
            ];
            for (r_idx, row) in mode_rows.iter().enumerate() {
                if r_idx > 0 {
                    ui.add_space(8.0);
                }
                ui.columns(4, |cols| {
                    for (col, m) in cols.iter_mut().zip(row.iter()) {
                        let frame_resp = egui::Frame::NONE
                            .fill(pal.surface_2)
                            .stroke(Stroke::NONE)
                            .corner_radius(CornerRadius::same(4))
                            .inner_margin(Margin::same(12))
                            .show(col, |ui| {
                                ui.set_width(ui.available_width());
                                ui.set_min_height(56.0);
                                ui.label(
                                    RichText::new(m.label())
                                        .font(font_bold(13.5))
                                        .color(pal.text),
                                );
                                ui.add_space(4.0);
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(m.subtitle()).size(11.2).color(pal.muted),
                                    )
                                    .wrap(),
                                );
                            });
                        let resp = col.interact(
                            frame_resp.response.rect,
                            col.id().with(m.label()),
                            Sense::click(),
                        );
                        if resp.hovered() {
                            col.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                            col.painter().rect_stroke(
                                frame_resp.response.rect,
                                CornerRadius::same(4),
                                Stroke::new(1.2_f32, pal.accent),
                                StrokeKind::Inside,
                            );
                        }
                        if resp.clicked() {
                            launch_mode = Some(*m);
                        }
                    }
                });
            }
        });

    ui.add_space(20.0);
    let mut upcoming: Vec<&VocabWord> = scoped;
    upcoming.sort_by(|a, b| {
        let a_due = a.due_at <= now;
        let b_due = b.due_at <= now;
        b_due
            .cmp(&a_due)
            .then_with(|| vocab::weakness_score(b).cmp(&vocab::weakness_score(a)))
            .then_with(|| a.level.cmp(&b.level))
    });

    ui.horizontal(|ui| {
        ui.label(
            RichText::new("Ближайшие на повторение")
                .font(font_bold(15.5))
                .color(pal.text),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let link = ui.add(
                egui::Button::new(
                    RichText::new("Весь словарь")
                        .font(font_medium(12.5))
                        .color(pal.muted),
                )
                .frame(false),
            );
            if link.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if link.clicked() {
                ui_state.tab = VocabTab::Dictionary;
            }
        });
    });
    ui.add_space(8.0);

    egui::Frame::NONE
        .fill(pal.surface)
        .stroke(Stroke::new(1.0_f32, pal.border))
        .corner_radius(CornerRadius::same(4))
        .inner_margin(Margin::symmetric(14, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let show_n = upcoming.len().min(6);
            for (idx, w) in upcoming.into_iter().take(show_n).enumerate() {
                if idx > 0 {
                    ui.separator();
                }
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    draw_speaker_btn(ui, &w.clip_path, &w.word, &w.lang, "Произнести", pal);
                    badge_pill(
                        ui,
                        if w.lang == "ja" { "JP" } else { "EN" },
                        pal.surface_2,
                        pal.muted,
                        pal.border,
                    );
                    ui.label(RichText::new(&w.word).font(font_bold(14.5)).color(pal.text));
                    let tr_line = format_meanings_line(w);
                    ui.add_space(4.0);
                    ui.label(RichText::new(tr_line).size(13.5).color(pal.muted));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        draw_level_bars(ui, w.level, pal);
                        ui.add_space(10.0);
                        let ret_pct = (vocab::retrievability(w, now) * 100.0).round() as u32;
                        let ret_lbl = if w.correct == 0 && w.wrong == 0 {
                            "Новое".to_string()
                        } else {
                            format!("Память {ret_pct}%")
                        };
                        ui.label(
                            RichText::new(ret_lbl)
                                .size(11.5)
                                .color(if ret_pct < 60 && (w.correct > 0 || w.wrong > 0) {
                                    pal.warning
                                } else {
                                    pal.muted_dim
                                }),
                        );
                    });
                });
                ui.add_space(4.0);
            }
        });

    if let Some(m) = launch_mode {
        if let Some(msg) = start_session(ui_state, app_state, m) {
            action.toast = Some(msg);
        }
    }
}

fn draw_dictionary_tab(
    ui: &mut Ui,
    ui_state: &mut VocabUiState,
    app_state: &mut AppState,
    now: u64,
    pal: Palette,
    action: &mut VocabAction,
) {
    // Top toolbar: Search + Add Word toggle + Sort
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
        egui::Frame::NONE
            .fill(pal.surface)
            .stroke(Stroke::new(1.0_f32, pal.border_strong))
            .corner_radius(CornerRadius::same(4))
            .inner_margin(Margin::symmetric(10, 5))
            .show(ui, |ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut ui_state.search)
                        .hint_text("Поиск слова или значения...")
                        .frame(false)
                        .desired_width(220.0),
                );
            });
        if !ui_state.search.is_empty()
            && secondary_button(ui, "Очистить", false, Vec2::new(72.0, 28.0), pal).clicked()
        {
            ui_state.search.clear();
        }
        if secondary_button(
            ui,
            if ui_state.add_open { "Скрыть форму" } else { "+ Добавить слово" },
            ui_state.add_open,
            Vec2::new(132.0, 28.0),
            pal,
        )
        .clicked()
        {
            ui_state.add_open = !ui_state.add_open;
        }
        ui.add_space(6.0);
        for (idx, lbl) in [(0u8, "Сложные"), (1, "Новые"), (2, "По памяти")] {
            if chip(ui, lbl, ui_state.sort == idx, pal) {
                ui_state.sort = idx;
            }
        }
    });

    // Inline "+ Добавить слово" panel (supports EN & JP + personal note/reading)
    if ui_state.add_open {
        ui.add_space(10.0);
        egui::Frame::NONE
            .fill(pal.surface)
            .stroke(Stroke::new(1.0_f32, pal.border_strong))
            .corner_radius(CornerRadius::same(4))
            .inner_margin(Margin::same(12))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
                    ui.add(
                        egui::TextEdit::singleline(&mut ui_state.add_word)
                            .hint_text("Слово (EN / JP)")
                            .desired_width(160.0),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut ui_state.add_tr)
                            .hint_text("Перевод")
                            .desired_width(180.0),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut ui_state.add_note)
                            .hint_text("Заметка / чтение (необяз.)")
                            .desired_width(200.0),
                    );
                    if primary_button(ui, "Добавить", Vec2::new(96.0, 28.0), pal).clicked() {
                        let raw_w = ui_state.add_word.trim().to_string();
                        let key = vocab::vocab_key(&raw_w);
                        if !key.is_empty() {
                            let tr = ui_state.add_tr.trim().to_string();
                            let note = ui_state.add_note.trim().to_string();
                            if let Some(ex) = app_state.vocab.iter_mut().find(|w| w.key == key) {
                                if !tr.is_empty() && !vocab::matches_any_meaning(ex, &tr) {
                                    if ex.translation.is_empty() {
                                        ex.translation = tr;
                                    } else {
                                        ex.alt_translations.push(tr);
                                    }
                                }
                                if !note.is_empty() {
                                    ex.note = note;
                                }
                                action.toast = Some(format!("Обновлено: {}", ex.word));
                            } else {
                                app_state.vocab.push(VocabWord {
                                    word: raw_w.clone(),
                                    key,
                                    lang: vocab::detect_lang(&raw_w).to_string(),
                                    translation: tr,
                                    note,
                                    added_at: now,
                                    due_at: now,
                                    ..Default::default()
                                });
                                action.toast = Some(format!("Добавлено: {raw_w}"));
                            }
                            save_state(app_state);
                            action.vocab_mutated = true;
                            ui_state.add_word.clear();
                            ui_state.add_tr.clear();
                            ui_state.add_note.clear();
                            ui_state.add_open = false;
                        }
                    }
                });
            });
    }

    if app_state.vocab.is_empty() {
        ui.add_space(16.0);
        ui.label(
            RichText::new(
                "Словарь пуст. Наведи на слово в субтитрах и кликни ЛКМ, или добавь слово выше.",
            )
            .size(14.0)
            .color(pal.muted),
        );
        return;
    }

    ui.add_space(10.0);

    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
        for (idx, lbl) in [
            (0u8, "Все"),
            (1, "EN"),
            (2, "JP"),
            (3, "Сложные"),
            (4, "К повторению"),
            (5, "Выучено"),
        ] {
            if chip(ui, lbl, ui_state.filter == idx, pal) {
                ui_state.filter = idx;
            }
        }
    });
    ui.add_space(14.0);

    let q = ui_state.search.trim().to_lowercase();
    let mut indices: Vec<usize> = app_state
        .vocab
        .iter()
        .enumerate()
        .filter(|(_, w)| {
            let filter_ok = match ui_state.filter {
                1 => w.lang == "en",
                2 => w.lang == "ja",
                3 => vocab::is_weak_word(w),
                4 => w.due_at <= now,
                5 => w.level >= 5,
                _ => true,
            };
            if !filter_ok {
                return false;
            }
            if q.is_empty() {
                return true;
            }
            w.word.to_lowercase().contains(&q)
                || w.forms.iter().any(|f| f.to_lowercase().contains(&q))
                || vocab::all_meanings(w)
                    .iter()
                    .any(|m| m.to_lowercase().contains(&q))
        })
        .map(|(i, _)| i)
        .collect();

    match ui_state.sort {
        0 => indices.sort_by(|&a, &b| {
            vocab::weakness_score(&app_state.vocab[b])
                .cmp(&vocab::weakness_score(&app_state.vocab[a]))
        }),
        1 => indices.sort_by(|&a, &b| {
            app_state.vocab[b]
                .added_at
                .cmp(&app_state.vocab[a].added_at)
        }),
        _ => indices.sort_by(|&a, &b| {
            let ra = vocab::retrievability(&app_state.vocab[a], now);
            let rb = vocab::retrievability(&app_state.vocab[b], now);
            ra.partial_cmp(&rb).unwrap_or(std::cmp::Ordering::Equal)
        }),
    }

    if indices.is_empty() {
        ui.label(
            RichText::new("По фильтру ничего не найдено.")
                .size(13.5)
                .color(pal.muted),
        );
        return;
    }

    let mut remove_key: Option<String> = None;
    let mut reset_key: Option<String> = None;
    let mut save_edit: Option<(String, String, String)> = None;

    egui::Frame::NONE
        .fill(pal.surface)
        .stroke(Stroke::new(1.0_f32, pal.border))
        .corner_radius(CornerRadius::same(4))
        .inner_margin(Margin::symmetric(14, 8))
        .show(ui, |ui| {
            let full_w = ui.available_width();
            ui.set_width(full_w);
            for (row_i, idx) in indices.into_iter().enumerate() {
                if row_i > 0 {
                    ui.separator();
                }
                let w = &app_state.vocab[idx];
                let is_editing = ui_state.edit_key.as_deref() == Some(w.key.as_str());
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    draw_speaker_btn(ui, &w.clip_path, &w.word, &w.lang, "Произнести", pal);
                    ui.vertical(|ui| {
                        ui.set_max_width((full_w - 280.0).max(180.0));
                        ui.horizontal_wrapped(|ui| {
                            badge_pill(
                                ui,
                                if w.lang == "ja" { "JP" } else { "EN" },
                                pal.surface_2,
                                pal.muted,
                                pal.border,
                            );
                            ui.label(RichText::new(&w.word).font(font_bold(15.0)).color(pal.text));
                            let tr_txt = format_meanings_line(w);
                            let empty_tr = vocab::all_meanings(w).is_empty();
                            ui.add_space(4.0);
                            ui.label(
                                RichText::new(tr_txt)
                                    .font(font_medium(13.5))
                                    .color(if empty_tr { pal.muted_dim } else { pal.muted }),
                            );
                        });
                        if !w.note.is_empty() {
                            ui.label(RichText::new(&w.note).size(11.5).color(pal.accent));
                        }
                        if !w.context.is_empty() {
                            draw_highlighted_context(ui, &w.context, &w.word, &w.forms, pal);
                        }
                        ui.add_space(4.0);
                        let status = vocab::memory_status_label(w);
                        let due = vocab::format_due_label(w, now);
                        let ret = (vocab::retrievability(w, now) * 100.0).round() as u32;
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::new(12.0, 2.0);
                            ui.label(RichText::new(status).size(11.2).color(pal.muted_dim));
                            ui.label(RichText::new(format!("Память {ret}%")).size(11.2).color(pal.muted_dim));
                            ui.label(
                                RichText::new(format!("Верно {} / Ошибок {}", w.correct, w.wrong))
                                    .size(11.2)
                                    .color(pal.muted_dim),
                            );
                            ui.label(RichText::new(format!("Повтор: {due}")).size(11.2).color(pal.muted_dim));
                            if !w.forms.is_empty() {
                                ui.label(
                                    RichText::new(format!("Формы: {}", w.forms.join(", ")))
                                        .size(11.2)
                                        .color(pal.muted_dim),
                                );
                            }
                        });
                    });

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        if secondary_button(ui, "Удалить", false, Vec2::new(64.0, 26.0), pal)
                            .clicked()
                        {
                            remove_key = Some(w.key.clone());
                        }
                        if (w.level > 0 || w.correct > 0 || w.wrong > 0)
                            && secondary_button(ui, "Сброс", false, Vec2::new(56.0, 26.0), pal)
                                .clicked()
                        {
                            reset_key = Some(w.key.clone());
                        }
                        if secondary_button(
                            ui,
                            if is_editing { "Закрыть" } else { "Изменить" },
                            is_editing,
                            Vec2::new(72.0, 26.0),
                            pal,
                        )
                        .clicked()
                        {
                            if is_editing {
                                ui_state.edit_key = None;
                            } else {
                                ui_state.edit_key = Some(w.key.clone());
                                ui_state.edit_tr = w.translation.clone();
                                ui_state.edit_note = w.note.clone();
                            }
                        }
                        if !w.anime_key.is_empty() && w.episode > 0
                            && secondary_button(ui, "К моменту", false, Vec2::new(78.0, 26.0), pal)
                                .clicked()
                        {
                            action.jump_to = Some((w.anime_key.clone(), w.episode, w.timestamp_ms));
                        }
                        ui.add_space(4.0);
                        draw_level_bars(ui, w.level, pal);
                    });
                });
                if is_editing {
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                        ui.add(
                            egui::TextEdit::singleline(&mut ui_state.edit_tr)
                                .hint_text("Перевод")
                                .desired_width(220.0),
                        );
                        ui.add(
                            egui::TextEdit::singleline(&mut ui_state.edit_note)
                                .hint_text("Заметка / чтение")
                                .desired_width(220.0),
                        );
                        if primary_button(ui, "Сохранить", Vec2::new(92.0, 26.0), pal).clicked() {
                            save_edit = Some((
                                w.key.clone(),
                                ui_state.edit_tr.trim().to_string(),
                                ui_state.edit_note.trim().to_string(),
                            ));
                        }
                        if secondary_button(ui, "Отмена", false, Vec2::new(72.0, 26.0), pal).clicked() {
                            ui_state.edit_key = None;
                        }
                    });
                }
                ui.add_space(5.0);
            }
        });

    if let Some((ek, new_tr, new_note)) = save_edit {
        if let Some(w) = app_state.vocab.iter_mut().find(|w| w.key == ek) {
            if !new_tr.is_empty() {
                w.translation = new_tr;
            }
            w.note = new_note;
        }
        ui_state.edit_key = None;
        save_state(app_state);
        action.toast = Some("Слово обновлено".to_string());
    } else if let Some(rk) = remove_key {
        app_state.vocab.retain(|w| w.key != rk);
        save_state(app_state);
        action.vocab_mutated = true;
        action.toast = Some("Удалено из словаря".to_string());
    } else if let Some(rk) = reset_key {
        if let Some(w) = app_state.vocab.iter_mut().find(|w| w.key == rk) {
            w.level = 0;
            w.correct = 0;
            w.wrong = 0;
            w.streak = 0;
            w.lapses = 0;
            w.stability = 0.0;
            w.difficulty = 5.0;
            w.ease = 2.3;
            w.interval_ms = 0;
            w.due_at = now;
        }
        save_state(app_state);
        action.toast = Some("Прогресс слова сброшен".to_string());
    }
}

fn format_meanings_line(w: &VocabWord) -> String {
    let meanings = vocab::all_meanings(w);
    if meanings.is_empty() {
        "перевод загружается…".to_string()
    } else {
        meanings.join(", ")
    }
}

fn draw_active_session(
    ctx: &egui::Context,
    ui: &mut Ui,
    ui_state: &mut VocabUiState,
    app_state: &mut AppState,
    now: u64,
    pal: Palette,
    action: &mut VocabAction,
) {
    let mut exit_session = false;
    let mut restart_mode: Option<VocabMode> = None;
    let mut review_events: Vec<(String, AnswerQuality)> = Vec::new();
    let dark_on_bright = Color32::from_rgb(10, 12, 18);

    centered_column(ui, 720.0, |ui| {
        if let Some(ref mut sess) = ui_state.session {
            let is_sprint = sess.mode == VocabMode::Sprint60;
            let sprint_rem = if is_sprint {
                (60.0 - sess.started_at.elapsed().as_secs_f32()).max(0.0)
            } else {
                1.0
            };
            if is_sprint && sprint_rem > 0.0 && sess.pos < sess.queue.len() {
                ctx.request_repaint();
            }
            let finished = sess.pos >= sess.queue.len() || (is_sprint && sprint_rem <= 0.0);

            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(sess.mode.label())
                        .font(font_bold(20.0))
                        .color(pal.text),
                );
                if sess.combo >= 2 {
                    ui.add_space(8.0);
                    badge_pill(
                        ui,
                        &format!("Серия ×{}", sess.combo),
                        pal.warning,
                        dark_on_bright,
                        pal.warning,
                    );
                }
                if is_sprint && !finished {
                    ui.add_space(8.0);
                    let urgent = sprint_rem <= 10.0;
                    badge_pill(
                        ui,
                        &format!("{:.0}с", sprint_rem.ceil()),
                        if urgent { pal.bad_red } else { pal.surface_2 },
                        if urgent { Color32::WHITE } else { pal.text },
                        if urgent { pal.bad_red } else { pal.border_strong },
                    );
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if secondary_button(ui, "Завершить", false, Vec2::new(92.0, 28.0), pal).clicked() {
                        exit_session = true;
                    }
                });
            });
            ui.add_space(10.0);

            let frac = if is_sprint {
                (sprint_rem / 60.0).clamp(0.0, 1.0)
            } else if sess.queue.is_empty() {
                1.0
            } else {
                (sess.pos.min(sess.queue.len()) as f32) / (sess.queue.len() as f32)
            };
            let (bar_rect, _) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 5.0), Sense::hover());
            ui.painter()
                .rect_filled(bar_rect, CornerRadius::same(2), pal.surface_3);
            if frac > 0.0 {
                let fill_rect = Rect::from_min_size(
                    bar_rect.min,
                    Vec2::new(bar_rect.width() * frac, bar_rect.height()),
                );
                let bar_col = if is_sprint && sprint_rem <= 10.0 {
                    pal.bad_red
                } else {
                    pal.accent
                };
                ui.painter()
                    .rect_filled(fill_rect, CornerRadius::same(2), bar_col);
            }
            ui.add_space(16.0);

            if finished {
                let acc = if sess.total > 0 {
                    sess.correct as f32 / sess.total as f32
                } else {
                    0.0
                };
                egui::Frame::NONE
                    .fill(pal.surface)
                    .stroke(Stroke::new(
                        1.0_f32,
                        if acc >= 0.8 { pal.success } else { pal.border_strong },
                    ))
                    .corner_radius(CornerRadius::same(4))
                    .inner_margin(Margin::same(32))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.vertical_centered(|ui| {
                            ui.label(
                                RichText::new("Раунд завершён")
                                    .font(font_medium(14.0))
                                    .color(pal.muted),
                            );
                            ui.add_space(8.0);
                            ui.label(
                                RichText::new(format!("Верно {} из {}", sess.correct, sess.total))
                                    .font(font_bold(34.0))
                                    .color(if acc >= 0.8 { pal.success } else { pal.text }),
                            );
                            if sess.best_combo >= 2 {
                                ui.add_space(4.0);
                                ui.label(
                                    RichText::new(format!("Лучшая серия: ×{}", sess.best_combo))
                                        .font(font_bold(13.5))
                                        .color(pal.warning),
                                );
                            }
                            ui.add_space(22.0);
                            ui.horizontal(|ui| {
                                let bw = 324.0_f32;
                                let pad = ((ui.available_width() - bw) * 0.5).max(0.0);
                                ui.add_space(pad);
                                if primary_button(ui, "Ещё раунд", Vec2::new(156.0, 40.0), pal)
                                    .clicked()
                                {
                                    restart_mode = Some(sess.mode);
                                }
                                if secondary_button(
                                    ui,
                                    "К тренировкам",
                                    false,
                                    Vec2::new(156.0, 40.0),
                                    pal,
                                )
                                .clicked()
                                {
                                    exit_session = true;
                                }
                            });
                        });
                    });
            } else if sess.mode == VocabMode::MatchPairs {
                let mut board_done = false;
                if let Some(ref mut board) = sess.match_board {
                    ui.label(
                        RichText::new(format!(
                            "Соедини пары: найдено {} / {}",
                            board.matched.len(),
                            board.left.len()
                        ))
                        .size(13.0)
                        .color(pal.muted),
                    );
                    ui.add_space(12.0);

                    if let Some((_, _, t)) = board.wrong_flash {
                        if t.elapsed().as_millis() > 450 {
                            board.wrong_flash = None;
                        } else {
                            ctx.request_repaint();
                        }
                    }

                    ui.columns(2, |cols| {
                        for (i, (k, word)) in board.left.iter().enumerate() {
                            let is_done = board.matched.contains(k);
                            let is_sel = board.sel_left == Some(i);
                            let is_wrong =
                                matches!(board.wrong_flash, Some((li, _, _)) if li == i);
                            let (fill, stroke, col) = if is_done {
                                (pal.surface, pal.border, pal.success)
                            } else if is_wrong {
                                (pal.surface_2, pal.bad_red, pal.text)
                            } else if is_sel {
                                (pal.accent, pal.accent, pal.accent_fg)
                            } else {
                                (pal.surface_2, pal.border_strong, pal.text)
                            };
                            let lbl = word.clone();
                            let btn = egui::Button::new(
                                RichText::new(lbl).font(font_bold(15.0)).color(col),
                            )
                            .fill(fill)
                            .stroke(Stroke::new(1.2_f32, stroke))
                            .corner_radius(CornerRadius::same(4))
                            .min_size(Vec2::new(cols[0].available_width(), 46.0));
                            let resp = cols[0].add_enabled(!is_done, btn);
                            if !is_done && resp.hovered() {
                                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                            }
                            if resp.clicked() {
                                board.sel_left = Some(i);
                            }
                            cols[0].add_space(8.0);
                        }

                        for (j, (k, tr)) in board.right.iter().enumerate() {
                            let is_done = board.matched.contains(k);
                            let is_sel = board.sel_right == Some(j);
                            let is_wrong =
                                matches!(board.wrong_flash, Some((_, ri, _)) if ri == j);
                            let (fill, stroke, col) = if is_done {
                                (pal.surface, pal.border, pal.success)
                            } else if is_wrong {
                                (pal.surface_2, pal.bad_red, pal.text)
                            } else if is_sel {
                                (pal.accent, pal.accent, pal.accent_fg)
                            } else {
                                (pal.surface_2, pal.border_strong, pal.text)
                            };
                            let lbl = tr.clone();
                            let btn = egui::Button::new(
                                RichText::new(lbl).font(font_medium(14.5)).color(col),
                            )
                            .fill(fill)
                            .stroke(Stroke::new(1.2_f32, stroke))
                            .corner_radius(CornerRadius::same(4))
                            .min_size(Vec2::new(cols[1].available_width(), 46.0));
                            let resp = cols[1].add_enabled(!is_done, btn);
                            if !is_done && resp.hovered() {
                                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                            }
                            if resp.clicked() {
                                board.sel_right = Some(j);
                            }
                            cols[1].add_space(8.0);
                        }
                    });

                    if let (Some(li), Some(ri)) = (board.sel_left, board.sel_right) {
                        let lk = board.left[li].0.clone();
                        let rk = board.right[ri].0.clone();
                        sess.total += 1;
                        if lk == rk {
                            board.matched.insert(lk.clone());
                            sess.correct += 1;
                            sess.combo += 1;
                            sess.best_combo = sess.best_combo.max(sess.combo);
                            review_events.push((lk, AnswerQuality::Good));
                        } else {
                            sess.combo = 0;
                            board.wrong_flash = Some((li, ri, Instant::now()));
                            review_events.push((lk, AnswerQuality::Again));
                        }
                        board.sel_left = None;
                        board.sel_right = None;
                    }

                    if board.matched.len() >= board.left.len() {
                        board_done = true;
                    }
                } else {
                    sess.pos = sess.queue.len();
                }

                if board_done {
                    sess.pos += 5;
                    setup_current_item(sess, &app_state.vocab);
                }
            } else {
                let pick = sess.queue[sess.pos].clone();
                let cur_word = app_state.vocab.iter().find(|w| w.key == pick.key).cloned();

                if let Some(w) = cur_word {
                    let mut advance = false;
                    let mut record_outcome: Option<AnswerQuality> = None;
                    let wants_kbd = ctx.wants_keyboard_input();

                    ui.horizontal(|ui| {
                        if !is_sprint {
                            ui.label(
                                RichText::new(format!("{} / {}", sess.pos + 1, sess.queue.len()))
                                    .font(font_medium(13.0))
                                    .color(pal.muted),
                            );
                            ui.add_space(12.0);
                            ui.label(
                                RichText::new(format!("Верно: {}", sess.correct))
                                    .font(font_medium(13.0))
                                    .color(pal.muted),
                            );
                        } else {
                            ui.label(
                                RichText::new(format!(
                                    "Счёт: {}  (всего {})",
                                    sess.correct, sess.total
                                ))
                                .font(font_medium(13.0))
                                .color(pal.muted),
                            );
                        }
                        if pick.is_refresher {
                            ui.add_space(8.0);
                            badge_pill(
                                ui,
                                "Освежить память",
                                pal.surface_2,
                                pal.warning,
                                pal.warning,
                            );
                        }
                        if matches!(sess.mode, VocabMode::SmartMix | VocabMode::ChoiceQuiz) {
                            ui.add_space(6.0);
                            badge_pill(
                                ui,
                                sess.item_fmt.badge(),
                                pal.surface_2,
                                pal.muted,
                                pal.border_strong,
                            );
                        }
                    });
                    ui.add_space(10.0);

                    let fmt = sess.item_fmt;
                    let all_meanings_str = format_meanings_line(&w);
                    let card_border = match sess.answered {
                        Some((true, _)) => pal.success,
                        Some((false, _)) => pal.bad_red,
                        None => pal.border,
                    };

                    egui::Frame::NONE
                        .fill(pal.surface)
                        .stroke(Stroke::new(1.0_f32, card_border))
                        .corner_radius(CornerRadius::same(4))
                        .inner_margin(Margin::same(24))
                        .show(ui, |ui| {
                            let inner_w = ui.available_width();
                            ui.set_width(inner_w);

                            ui.horizontal(|ui| {
                                badge_pill(
                                    ui,
                                    if w.lang == "ja" { "JP" } else { "EN" },
                                    pal.surface_2,
                                    pal.text,
                                    pal.border,
                                );
                                badge_pill(
                                    ui,
                                    vocab::memory_status_label(&w),
                                    pal.surface_2,
                                    pal.muted,
                                    pal.border,
                                );
                                if !w.anime_title.is_empty() {
                                    let ep_s = if w.episode > 0 {
                                        format!("{}, серия {}", w.anime_title, w.episode)
                                    } else {
                                        w.anime_title.clone()
                                    };
                                    ui.label(RichText::new(ep_s).size(11.5).color(pal.muted_dim));
                                }
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    let speak_txt = if fmt == ItemFormat::SentenceBuild && !w.context.is_empty() {
                                        w.context.as_str()
                                    } else {
                                        w.word.as_str()
                                    };
                                    draw_speaker_btn(ui, &w.clip_path, speak_txt, &w.lang, "Произнести (R)", pal);
                                    if !w.anime_key.is_empty() && w.episode > 0
                                        && secondary_button(ui, "К моменту", false, Vec2::new(78.0, 26.0), pal)
                                            .clicked()
                                    {
                                        action.jump_to = Some((w.anime_key.clone(), w.episode, w.timestamp_ms));
                                    }
                                    if !wants_kbd && ctx.input(|i| i.key_pressed(Key::R)) {
                                        tts::speak_or_clip(&w.clip_path, speak_txt, &w.lang);
                                    }
                                });
                            });
                            ui.add_space(16.0);

                            match fmt {
                                ItemFormat::Flashcards => {
                                    ui.label(
                                        RichText::new(&w.word)
                                            .font(font_bold(34.0))
                                            .color(pal.text),
                                    );
                                    if !w.context.is_empty() {
                                        ui.add_space(8.0);
                                        draw_highlighted_context(ui, &w.context, &w.word, &w.forms, pal);
                                    }
                                    ui.add_space(20.0);
                                    if !sess.revealed {
                                        if primary_button(
                                            ui,
                                            "Показать перевод",
                                            Vec2::new(200.0, 40.0),
                                            pal,
                                        )
                                        .clicked()
                                            || (!wants_kbd
                                                && ctx.input(|i| i.key_pressed(Key::Enter) || i.key_pressed(Key::Space)))
                                        {
                                            sess.revealed = true;
                                            tts::speak(&w.word, &w.lang);
                                        }
                                    } else {
                                        ui.separator();
                                        ui.add_space(12.0);
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(&all_meanings_str)
                                                    .font(font_bold(22.0))
                                                    .color(pal.text),
                                            )
                                            .wrap(),
                                        );
                                        if !w.note.is_empty() {
                                            ui.add_space(4.0);
                                            ui.label(RichText::new(&w.note).size(13.0).color(pal.accent));
                                        }
                                        if !w.context_translation.is_empty() {
                                            ui.add_space(6.0);
                                            ui.add(
                                                egui::Label::new(
                                                    RichText::new(&w.context_translation)
                                                        .size(13.5)
                                                        .color(pal.muted),
                                                )
                                                .wrap(),
                                            );
                                        }
                                        if !w.extra_contexts.is_empty() {
                                            ui.add_space(8.0);
                                            for ex in w.extra_contexts.iter().take(2) {
                                                draw_highlighted_context(ui, ex, &w.word, &w.forms, pal);
                                            }
                                        }
                                        ui.add_space(18.0);
                                        ui.columns(4, |cols| {
                                            let iv_again = vocab::preview_next_interval(&w, AnswerQuality::Again, now);
                                            let iv_hard = vocab::preview_next_interval(&w, AnswerQuality::Hard, now);
                                            let iv_good = vocab::preview_next_interval(&w, AnswerQuality::Good, now);
                                            let iv_easy = vocab::preview_next_interval(&w, AnswerQuality::Easy, now);
                                            let ratings = [
                                                (format!("1. Снова\n{iv_again}"), AnswerQuality::Again, pal.surface_2, pal.bad_red, pal.bad_red, Key::Num1),
                                                (format!("2. Трудно\n{iv_hard}"), AnswerQuality::Hard, pal.surface_2, pal.warning, pal.warning, Key::Num2),
                                                (format!("3. Хорошо\n{iv_good}"), AnswerQuality::Good, pal.accent, pal.accent, pal.accent_fg, Key::Num3),
                                                (format!("4. Легко\n{iv_easy}"), AnswerQuality::Easy, pal.success, pal.success, dark_on_bright, Key::Num4),
                                            ];
                                            for (col, (lbl, q, fill_c, stroke_c, fg_c, key)) in
                                                cols.iter_mut().zip(ratings.iter())
                                            {
                                                let btn = egui::Button::new(
                                                    RichText::new(lbl)
                                                        .font(font_medium(12.5))
                                                        .color(*fg_c),
                                                )
                                                .fill(*fill_c)
                                                .stroke(Stroke::new(1.2_f32, *stroke_c))
                                                .corner_radius(CornerRadius::same(4))
                                                .min_size(Vec2::new(col.available_width(), 46.0));
                                                let resp = col.add(btn);
                                                if resp.hovered() {
                                                    ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                                                }
                                                if resp.clicked()
                                                    || (!wants_kbd
                                                        && ctx.input(|i| i.key_pressed(*key)))
                                                {
                                                    record_outcome = Some(*q);
                                                    advance = true;
                                                }
                                            }
                                        });
                                    }
                                }
                                ItemFormat::Listening => {
                                    ui.label(
                                        RichText::new("Прослушай и напиши слово:")
                                            .size(13.0)
                                            .color(pal.muted),
                                    );
                                    ui.add_space(10.0);
                                    ui.horizontal(|ui| {
                                        if primary_button(ui, "Повторить звук (R)", Vec2::new(176.0, 38.0), pal).clicked() {
                                            tts::speak_or_clip(&w.clip_path, &w.word, &w.lang);
                                        }
                                        if !w.context.is_empty()
                                            && secondary_button(ui, "Озвучить фразу", false, Vec2::new(132.0, 38.0), pal).clicked()
                                        {
                                            tts::speak_or_clip(&w.clip_path, &w.context, &w.lang);
                                        }
                                    });
                                    if sess.hint_chars > 0 {
                                        if let Some(clz) = vocab::cloze(&w.context, &w.word) {
                                            ui.add_space(10.0);
                                            ui.add(egui::Label::new(RichText::new(clz).size(14.0).color(pal.muted)).wrap());
                                        }
                                        if !all_meanings_str.is_empty() {
                                            ui.add_space(4.0);
                                            ui.label(RichText::new(format!("Значение: {all_meanings_str}")).size(13.0).color(pal.warning));
                                        }
                                    }
                                    ui.add_space(14.0);
                                    let te_resp = ui.add_enabled(
                                        sess.answered.is_none(),
                                        egui::TextEdit::singleline(&mut sess.input)
                                            .hint_text(if w.lang == "ja" { "Услышанное слово (JP)" } else { "Услышанное слово (EN)" })
                                            .font(font_medium(18.0))
                                            .desired_width(inner_w),
                                    );
                                    if sess.answered.is_none() && sess.focus_input_once {
                                        te_resp.request_focus();
                                        sess.focus_input_once = false;
                                    }
                                    let enter_pressed = te_resp.lost_focus() && ctx.input(|i| i.key_pressed(Key::Enter));
                                    if sess.answered.is_none() {
                                        ui.add_space(10.0);
                                        ui.horizontal(|ui| {
                                            if primary_button(ui, "Проверить", Vec2::new(140.0, 36.0), pal).clicked() || enter_pressed {
                                                match vocab::check_typed_answer(&sess.input, &w, &app_state.vocab) {
                                                    TypedMatch::Exact => {
                                                        record_outcome = Some(if sess.hint_chars > 0 { AnswerQuality::Hard } else { AnswerQuality::Good });
                                                        sess.answered = Some((true, sess.input.clone()));
                                                    }
                                                    TypedMatch::Typo => {
                                                        record_outcome = Some(AnswerQuality::Hard);
                                                        sess.typo_note = Some(format!("Опечатка. Правильно: {}", w.word));
                                                        sess.answered = Some((true, sess.input.clone()));
                                                    }
                                                    TypedMatch::Wrong => {
                                                        record_outcome = Some(AnswerQuality::Again);
                                                        sess.retype_required = true;
                                                        sess.focus_input_once = true;
                                                        sess.answered = Some((false, sess.input.clone()));
                                                    }
                                                }
                                            }
                                            if sess.hint_chars == 0
                                                && secondary_button(ui, "Подсказка", false, Vec2::new(98.0, 36.0), pal).clicked()
                                            {
                                                sess.hint_chars = 1;
                                            }
                                        });
                                    }
                                }
                                ItemFormat::SentenceBuild => {
                                    ui.label(
                                        RichText::new("Собери фразу из аниме в правильном порядке:")
                                            .size(12.5)
                                            .color(pal.muted),
                                    );
                                    ui.add_space(6.0);
                                    let prompt = if !w.context_translation.is_empty() {
                                        w.context_translation.clone()
                                    } else {
                                        format!("{}: {all_meanings_str}", w.word)
                                    };
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(prompt).font(font_bold(18.0)).color(pal.text),
                                        )
                                        .wrap(),
                                    );
                                    ui.add_space(14.0);

                                    // Assembled answer zone
                                    egui::Frame::NONE
                                        .fill(pal.bg)
                                        .stroke(Stroke::new(1.0_f32, pal.border_strong))
                                        .corner_radius(CornerRadius::same(4))
                                        .inner_margin(Margin::same(10))
                                        .show(ui, |ui| {
                                            ui.set_min_width(ui.available_width());
                                            ui.set_min_height(42.0);
                                            if sess.sent_picked.is_empty() {
                                                ui.label(
                                                    RichText::new("Нажимай на слова ниже...")
                                                        .size(13.0)
                                                        .color(pal.muted_dim),
                                                );
                                            } else {
                                                let mut remove_pos: Option<usize> = None;
                                                ui.horizontal_wrapped(|ui| {
                                                    ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                                                    for (pos_i, &pool_i) in sess.sent_picked.iter().enumerate() {
                                                        let tok = &sess.sent_pool[pool_i];
                                                        if secondary_button(ui, tok, true, Vec2::new(0.0, 30.0), pal).clicked()
                                                            && sess.answered.is_none()
                                                        {
                                                            remove_pos = Some(pos_i);
                                                        }
                                                    }
                                                });
                                                if let Some(rp) = remove_pos {
                                                    sess.sent_picked.remove(rp);
                                                }
                                            }
                                        });

                                    ui.add_space(12.0);

                                    // Shuffled pool tiles
                                    let mut add_idx: Option<usize> = None;
                                    ui.horizontal_wrapped(|ui| {
                                        ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                                        for (pool_i, tok) in sess.sent_pool.iter().enumerate() {
                                            let used = sess.sent_picked.contains(&pool_i);
                                            if !used
                                                && secondary_button(ui, tok, false, Vec2::new(0.0, 32.0), pal).clicked()
                                                && sess.answered.is_none()
                                            {
                                                add_idx = Some(pool_i);
                                            }
                                        }
                                    });
                                    if let Some(ai) = add_idx {
                                        sess.sent_picked.push(ai);
                                    }

                                    if sess.answered.is_none() {
                                        ui.add_space(14.0);
                                        ui.horizontal(|ui| {
                                            let ready = sess.sent_picked.len() == sess.sent_target.len();
                                            if ready
                                                && primary_button(ui, "Проверить", Vec2::new(140.0, 36.0), pal).clicked()
                                            {
                                                let built: Vec<String> = sess
                                                    .sent_picked
                                                    .iter()
                                                    .map(|&i| sess.sent_pool[i].clone())
                                                    .collect();
                                                let ok = built.iter().zip(sess.sent_target.iter()).all(|(a, b)| a.eq_ignore_ascii_case(b));
                                                record_outcome = Some(if ok { AnswerQuality::Good } else { AnswerQuality::Again });
                                                sess.answered = Some((ok, built.join(" ")));
                                                tts::speak(&w.context, &w.lang);
                                            }
                                            if !sess.sent_picked.is_empty()
                                                && secondary_button(ui, "Сбросить", false, Vec2::new(92.0, 36.0), pal).clicked()
                                            {
                                                sess.sent_picked.clear();
                                            }
                                        });
                                    }
                                }
                                ItemFormat::ChooseTranslation
                                | ItemFormat::ChooseWord
                                | ItemFormat::Cloze => {
                                    match fmt {
                                        ItemFormat::ChooseTranslation => {
                                            ui.label(
                                                RichText::new(&w.word)
                                                    .font(font_bold(32.0))
                                                    .color(pal.text),
                                            );
                                            if !w.context.is_empty() {
                                                ui.add_space(6.0);
                                                ui.add(
                                                    egui::Label::new(
                                                        RichText::new(&w.context)
                                                            .size(13.5)
                                                            .color(pal.muted),
                                                    )
                                                    .wrap(),
                                                );
                                            }
                                        }
                                        ItemFormat::ChooseWord => {
                                            ui.label(
                                                RichText::new("Выбери слово для значения:")
                                                    .size(12.5)
                                                    .color(pal.muted),
                                            );
                                            ui.add_space(4.0);
                                            ui.add(
                                                egui::Label::new(
                                                    RichText::new(&all_meanings_str)
                                                        .font(font_bold(24.0))
                                                        .color(pal.text),
                                                )
                                                .wrap(),
                                            );
                                        }
                                        ItemFormat::Cloze => {
                                            if let Some(clz) = vocab::cloze(&w.context, &w.word) {
                                                ui.add(
                                                    egui::Label::new(
                                                        RichText::new(clz)
                                                            .font(font_bold(22.0))
                                                            .color(pal.text),
                                                    )
                                                    .wrap(),
                                                );
                                            }
                                            if !w.translation.is_empty() {
                                                ui.add_space(6.0);
                                                ui.label(
                                                    RichText::new(format!(
                                                        "Значение: {all_meanings_str}"
                                                    ))
                                                    .size(13.5)
                                                    .color(pal.muted),
                                                );
                                            }
                                        }
                                        _ => {}
                                    }
                                    ui.add_space(20.0);
                                    let num_keys = [Key::Num1, Key::Num2, Key::Num3, Key::Num4];
                                    let choices = sess.choices.clone();
                                    let mut picked_now: Option<String> = None;

                                    // Clean 2-column grid for choices with crisp [1]-[4] keycap badges
                                    for pair_idx in (0..choices.len()).step_by(2) {
                                        let row_items = &choices[pair_idx..(pair_idx + 2).min(choices.len())];
                                        ui.columns(2, |cols| {
                                            for (offset, opt) in row_items.iter().enumerate() {
                                                let ci = pair_idx + offset;
                                                let is_correct_opt = match fmt {
                                                    ItemFormat::ChooseTranslation => {
                                                        vocab::matches_any_meaning(&w, opt)
                                                    }
                                                    _ => vocab::vocab_key(opt) == pick.key,
                                                };
                                                let col_ui = &mut cols[offset];
                                                let (rect, resp) = col_ui.allocate_exact_size(
                                                    Vec2::new(col_ui.available_width(), 48.0),
                                                    if sess.answered.is_none() {
                                                        Sense::click()
                                                    } else {
                                                        Sense::hover()
                                                    },
                                                );
                                                let hov = sess.answered.is_none() && resp.hovered();
                                                if hov {
                                                    ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                                                }
                                                let (fill, stroke, text_col, cap_bg, cap_fg, cap_txt) =
                                                    if let Some((ok, ref picked)) = sess.answered {
                                                        let is_picked = opt == picked;
                                                        if is_correct_opt {
                                                            (
                                                                Color32::from_rgba_unmultiplied(pal.success.r(), pal.success.g(), pal.success.b(), 36),
                                                                pal.success,
                                                                pal.text,
                                                                pal.success,
                                                                dark_on_bright,
                                                                "✓".to_string(),
                                                            )
                                                        } else if is_picked && !ok {
                                                            (
                                                                Color32::from_rgba_unmultiplied(pal.bad_red.r(), pal.bad_red.g(), pal.bad_red.b(), 36),
                                                                pal.bad_red,
                                                                pal.text,
                                                                pal.bad_red,
                                                                Color32::WHITE,
                                                                "✗".to_string(),
                                                            )
                                                        } else {
                                                            (
                                                                pal.surface,
                                                                pal.border,
                                                                pal.muted_dim,
                                                                pal.surface_2,
                                                                pal.muted_dim,
                                                                format!("{}", ci + 1),
                                                            )
                                                        }
                                                    } else if hov {
                                                        (
                                                            pal.surface_3,
                                                            pal.accent,
                                                            pal.text,
                                                            pal.accent,
                                                            pal.accent_fg,
                                                            format!("{}", ci + 1),
                                                        )
                                                    } else {
                                                        (
                                                            pal.surface_2,
                                                            pal.border_strong,
                                                            pal.text,
                                                            pal.surface_3,
                                                            pal.muted,
                                                            format!("{}", ci + 1),
                                                        )
                                                    };

                                                col_ui.painter().rect(
                                                    rect,
                                                    CornerRadius::same(4),
                                                    fill,
                                                    Stroke::new(1.2_f32, stroke),
                                                    StrokeKind::Inside,
                                                );
                                                let cap_rect = Rect::from_min_size(
                                                    Pos2::new(rect.left() + 12.0, rect.center().y - 12.0),
                                                    Vec2::new(24.0, 24.0),
                                                );
                                                col_ui.painter().rect_filled(
                                                    cap_rect,
                                                    CornerRadius::same(4),
                                                    cap_bg,
                                                );
                                                col_ui.painter().text(
                                                    cap_rect.center(),
                                                    Align2::CENTER_CENTER,
                                                    cap_txt,
                                                    font_bold(11.5),
                                                    cap_fg,
                                                );
                                                let text_clip = Rect::from_min_max(
                                                    Pos2::new(cap_rect.right() + 10.0, rect.top() + 4.0),
                                                    Pos2::new(rect.right() - 10.0, rect.bottom() - 4.0),
                                                );
                                                let opt_galley = col_ui.painter().layout(
                                                    opt.clone(),
                                                    font_medium(14.5),
                                                    text_col,
                                                    text_clip.width(),
                                                );
                                                let ty = rect.center().y - opt_galley.size().y * 0.5;
                                                col_ui
                                                    .painter()
                                                    .with_clip_rect(text_clip)
                                                    .galley(Pos2::new(text_clip.left(), ty), opt_galley, text_col);

                                                if sess.answered.is_none()
                                                    && (resp.clicked()
                                                        || (!wants_kbd
                                                            && ci < 4
                                                            && ctx.input(|i| {
                                                                i.key_pressed(num_keys[ci])
                                                            })))
                                                {
                                                    picked_now = Some(opt.clone());
                                                }
                                            }
                                        });
                                        ui.add_space(10.0);
                                    }

                                    if let Some(p) = picked_now {
                                        let ok = match fmt {
                                            ItemFormat::ChooseTranslation => {
                                                vocab::matches_any_meaning(&w, &p)
                                            }
                                            _ => vocab::vocab_key(&p) == pick.key,
                                        };
                                        record_outcome = Some(if ok {
                                            AnswerQuality::Good
                                        } else {
                                            AnswerQuality::Again
                                        });
                                        if is_sprint {
                                            advance = true;
                                        } else {
                                            sess.answered = Some((ok, p));
                                        }
                                    }
                                }
                                ItemFormat::Typing => {
                                    ui.label(
                                        RichText::new("Напиши слово по значению:")
                                            .size(12.5)
                                            .color(pal.muted),
                                    );
                                    ui.add_space(4.0);
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(&all_meanings_str)
                                                .font(font_bold(24.0))
                                                .color(pal.text),
                                        )
                                        .wrap(),
                                    );
                                    if let Some(clz) = vocab::cloze(&w.context, &w.word) {
                                        ui.add_space(8.0);
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(clz).size(14.0).color(pal.muted),
                                            )
                                            .wrap(),
                                        );
                                    }
                                    if sess.hint_chars > 0 {
                                        let chars: Vec<char> = w.word.chars().collect();
                                        let vis: String = chars
                                            .iter()
                                            .enumerate()
                                            .map(|(i, &c)| {
                                                if i < sess.hint_chars { c } else { '•' }
                                            })
                                            .collect();
                                        ui.add_space(6.0);
                                        ui.label(
                                            RichText::new(format!("Подсказка: {vis}"))
                                                .font(font_medium(15.0))
                                                .color(pal.warning),
                                        );
                                    }
                                    ui.add_space(16.0);

                                    let te_resp = ui.add_enabled(
                                        sess.answered.is_none(),
                                        egui::TextEdit::singleline(&mut sess.input)
                                            .hint_text(if w.lang == "ja" {
                                                "Введите слово (JP)"
                                            } else {
                                                "Введите слово (EN)"
                                            })
                                            .font(font_medium(18.0))
                                            .desired_width(inner_w),
                                    );
                                    if sess.answered.is_none() && sess.focus_input_once {
                                        te_resp.request_focus();
                                        sess.focus_input_once = false;
                                    }
                                    let enter_pressed = te_resp.lost_focus()
                                        && ctx.input(|i| i.key_pressed(Key::Enter));
                                    if sess.answered.is_none() {
                                        ui.add_space(12.0);
                                        ui.horizontal(|ui| {
                                            if primary_button(
                                                ui,
                                                "Проверить",
                                                Vec2::new(150.0, 38.0),
                                                pal,
                                            )
                                            .clicked()
                                                || enter_pressed
                                            {
                                                match vocab::check_typed_answer(&sess.input, &w, &app_state.vocab) {
                                                    TypedMatch::Exact => {
                                                        record_outcome = Some(if sess.hint_chars > 0 {
                                                            AnswerQuality::Hard
                                                        } else {
                                                            AnswerQuality::Good
                                                        });
                                                        sess.answered = Some((true, sess.input.clone()));
                                                        tts::speak(&w.word, &w.lang);
                                                    }
                                                    TypedMatch::Typo => {
                                                        record_outcome = Some(AnswerQuality::Hard);
                                                        sess.typo_note = Some(format!("Опечатка. Правильно: {}", w.word));
                                                        sess.answered = Some((true, sess.input.clone()));
                                                        tts::speak(&w.word, &w.lang);
                                                    }
                                                    TypedMatch::Wrong => {
                                                        record_outcome = Some(AnswerQuality::Again);
                                                        sess.retype_required = true;
                                                        sess.focus_input_once = true;
                                                        sess.answered = Some((false, sess.input.clone()));
                                                        tts::speak(&w.word, &w.lang);
                                                    }
                                                }
                                            }
                                            let max_h = w.word.chars().count().saturating_sub(1);
                                            if sess.hint_chars < max_h
                                                && secondary_button(ui, "Подсказка", false, Vec2::new(92.0, 30.0), pal).clicked()
                                            {
                                                sess.hint_chars += 1;
                                            }
                                        });
                                    }
                                }
                            }

                            if let Some((ok, _)) = sess.answered {
                                ui.add_space(16.0);
                                if ok {
                                    if let Some(ref tn) = sess.typo_note {
                                        ui.label(
                                            RichText::new(tn)
                                                .font(font_bold(14.5))
                                                .color(pal.warning),
                                        );
                                    } else {
                                        ui.label(
                                            RichText::new("Верно")
                                                .font(font_bold(15.0))
                                                .color(pal.success),
                                        );
                                    }
                                } else {
                                    let corr = match fmt {
                                        ItemFormat::SentenceBuild => w.context.clone(),
                                        _ => format!("{}: {all_meanings_str}", w.word),
                                    };
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(format!("Правильно: {corr}"))
                                                .font(font_bold(15.0))
                                                .color(pal.bad_red),
                                        )
                                        .wrap(),
                                    );
                                }
                                if sess.retype_required {
                                    ui.add_space(8.0);
                                    ui.label(
                                        RichText::new("Перепиши правильное слово один раз для запоминания:")
                                            .size(12.0)
                                            .color(pal.muted),
                                    );
                                    let rt_resp = ui.add(
                                        egui::TextEdit::singleline(&mut sess.retype_input)
                                            .hint_text(&w.word)
                                            .font(font_medium(15.0))
                                            .desired_width(inner_w),
                                    );
                                    if sess.focus_input_once {
                                        rt_resp.request_focus();
                                        sess.focus_input_once = false;
                                    }
                                    let rt_ok = vocab::check_typed_answer(&sess.retype_input, &w, &app_state.vocab)
                                        == TypedMatch::Exact;
                                    if rt_ok && (rt_resp.lost_focus() && ctx.input(|i| i.key_pressed(Key::Enter))) {
                                        advance = true;
                                    }
                                    ui.add_space(8.0);
                                    ui.horizontal(|ui| {
                                        if rt_ok
                                            && primary_button(ui, "Дальше", Vec2::new(140.0, 36.0), pal).clicked()
                                        {
                                            advance = true;
                                        }
                                        if secondary_button(ui, "Пропустить", false, Vec2::new(104.0, 36.0), pal).clicked() {
                                            advance = true;
                                        }
                                    });
                                } else {
                                    ui.add_space(10.0);
                                    if primary_button(ui, "Дальше", Vec2::new(150.0, 38.0), pal)
                                        .clicked()
                                        || (!wants_kbd && ctx.input(|i| i.key_pressed(Key::Enter)))
                                    {
                                        advance = true;
                                    }
                                }
                            }
                        });

                    if let Some(q) = record_outcome {
                        let ok = q != AnswerQuality::Again;
                        sess.total += 1;
                        if ok {
                            sess.correct += 1;
                            sess.combo += 1;
                            sess.best_combo = sess.best_combo.max(sess.combo);
                        } else {
                            sess.combo = 0;
                            let retries = sess.requeue_counts.entry(pick.key.clone()).or_insert(0);
                            if !is_sprint && *retries < 2 {
                                *retries += 1;
                                sess.queue.push(SessionPick {
                                    key: pick.key.clone(),
                                    is_refresher: false,
                                });
                            }
                        }
                        review_events.push((pick.key.clone(), q));
                    }

                    if advance {
                        sess.pos += 1;
                        if is_sprint && sess.pos >= sess.queue.len() && sprint_rem > 0.0 {
                            let extra = vocab::pick_smart_session(
                                &app_state
                                    .vocab
                                    .iter()
                                    .filter(|w| !w.translation.trim().is_empty())
                                    .cloned()
                                    .collect::<Vec<_>>(),
                                15,
                                now,
                                &mut sess.rng,
                            );
                            sess.queue.extend(extra);
                        }
                        setup_current_item(sess, &app_state.vocab);
                    }
                } else {
                    sess.pos += 1;
                    setup_current_item(sess, &app_state.vocab);
                }
            }
        }
    });

    if !review_events.is_empty() {
        let review_cnt = review_events.len() as u32;
        for (key, q) in review_events {
            if let Some(w) = app_state.vocab.iter_mut().find(|w| w.key == key) {
                vocab::apply_review(w, q, now);
            }
        }
        vocab::record_activity(&mut app_state.vocab_activity, now, review_cnt);
        save_state(app_state);
    }

    if let Some(m) = restart_mode {
        if let Some(msg) = start_session(ui_state, app_state, m) {
            action.toast = Some(msg);
        }
    } else if exit_session {
        ui_state.session = None;
    }
}
