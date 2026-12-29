use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum AudioMode {
    #[default]
    RuDub,
    EngDub,
    EngSub,
}

impl AudioMode {
    pub fn label(self) -> &'static str {
        match self {
            AudioMode::RuDub => "RU Дубляж",
            AudioMode::EngDub => "ENG Dub",
            AudioMode::EngSub => "Оригинал + Сабы",
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            AudioMode::RuDub => "ru_dub",
            AudioMode::EngDub => "eng_dub",
            AudioMode::EngSub => "eng_sub",
        }
    }

    pub fn from_str_lossy(s: &str) -> Self {
        match s {
            "eng_dub" => AudioMode::EngDub,
            "eng_sub" => AudioMode::EngSub,
            _ => AudioMode::RuDub,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum SubStyle {
    #[default]
    Outline,
    Shadow,
    Box,
}

impl SubStyle {
    pub fn label(self) -> &'static str {
        match self {
            SubStyle::Outline => "Кино (контур)",
            SubStyle::Shadow => "Мягкая тень",
            SubStyle::Box => "Подложка",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum EnhancePreset {
    Off,
    Clean,
    Sharp,
    #[default]
    Cinema,
    Anime,
}

impl EnhancePreset {
    pub const ALL: [EnhancePreset; 5] = [
        EnhancePreset::Off,
        EnhancePreset::Clean,
        EnhancePreset::Sharp,
        EnhancePreset::Cinema,
        EnhancePreset::Anime,
    ];

    pub fn label(self) -> &'static str {
        match self {
            EnhancePreset::Off => "Выкл",
            EnhancePreset::Clean => "Чище",
            EnhancePreset::Sharp => "Чётче",
            EnhancePreset::Cinema => "Кино",
            EnhancePreset::Anime => "Аниме",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            EnhancePreset::Off => "Исходное видео без обработки",
            EnhancePreset::Clean => "Мягкое шумоподавление",
            EnhancePreset::Sharp => "Повышение резкости",
            EnhancePreset::Cinema => "Сбалансированная чёткость",
            EnhancePreset::Anime => "Максимальная чёткость линий",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum FrameGenMode {
    #[default]
    Off,
    Smooth,
    Flow,
}

impl FrameGenMode {
    pub const ALL: [FrameGenMode; 3] = [FrameGenMode::Off, FrameGenMode::Smooth, FrameGenMode::Flow];

    pub fn label(self) -> &'static str {
        match self {
            FrameGenMode::Off => "Выкл",
            FrameGenMode::Smooth => "Плавный",
            FrameGenMode::Flow => "Максимум",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            FrameGenMode::Off => "Исходная частота кадров",
            FrameGenMode::Smooth => "Мягкое сглаживание движений",
            FrameGenMode::Flow => "Оптический поток с защитой от склеек",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum AsrModel {
    Base,
    #[default]
    Small,
    Medium,
    LargeTurbo,
}

impl AsrModel {
    pub const ALL: [AsrModel; 4] = [
        AsrModel::Base,
        AsrModel::Small,
        AsrModel::Medium,
        AsrModel::LargeTurbo,
    ];

    pub fn model_id(self) -> &'static str {
        match self {
            AsrModel::Base => "base",
            AsrModel::Small => "small",
            AsrModel::Medium => "medium",
            AsrModel::LargeTurbo => "large-v3-turbo",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            AsrModel::Base => "Base",
            AsrModel::Small => "Small",
            AsrModel::Medium => "Medium",
            AsrModel::LargeTurbo => "Turbo",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum BookmarkStatus {
    #[default]
    Watching,
    Planned,
    Completed,
    Favorite,
}

impl BookmarkStatus {
    pub fn label(self) -> &'static str {
        match self {
            BookmarkStatus::Watching => "Смотрю",
            BookmarkStatus::Planned => "В планах",
            BookmarkStatus::Completed => "Просмотрено",
            BookmarkStatus::Favorite => "Избранное",
        }
    }

    pub const ALL: [BookmarkStatus; 4] = [
        BookmarkStatus::Watching,
        BookmarkStatus::Planned,
        BookmarkStatus::Completed,
        BookmarkStatus::Favorite,
    ];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum DownloadStatus {
    #[default]
    Queued,
    Downloading,
    Completed,
    Failed,
}

impl DownloadStatus {
    pub fn label(self) -> &'static str {
        match self {
            DownloadStatus::Queued => "В очереди",
            DownloadStatus::Downloading => "Загрузка",
            DownloadStatus::Completed => "Готово",
            DownloadStatus::Failed => "Ошибка",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TimeRange {
    pub start: f64,
    pub stop: f64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct CatalogCard {
    pub mal_id: Option<u64>,
    pub aniliberty_id: Option<u64>,
    pub anilist_id: Option<u64>,
    pub anizone_slug: Option<String>,
    pub title_ru: Option<String>,
    pub title_en: Option<String>,
    pub title_romaji: Option<String>,
    pub poster: Option<String>,
    pub year: Option<u32>,
    pub anime_type: Option<String>,
    pub rating: Option<f32>,
    pub episodes_count: Option<u32>,
    pub has_aniliberty: bool,
    pub has_anizone: bool,
}

impl CatalogCard {
    pub fn display_title(&self) -> String {
        self.title_ru
            .as_deref()
            .filter(|s| !s.is_empty())
            .or_else(|| self.title_en.as_deref().filter(|s| !s.is_empty()))
            .or_else(|| self.title_romaji.as_deref().filter(|s| !s.is_empty()))
            .unwrap_or("Аниме")
            .to_string()
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct HomeFeed {
    pub latest_ru: Vec<CatalogCard>,
    pub trending: Vec<CatalogCard>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GenreItem {
    pub id: u32,
    pub name: String,
}

#[derive(Debug, Clone)]
pub struct CatalogFilter {
    pub genre_id: Option<u32>,
    pub year: Option<u32>,
    pub anime_type: Option<String>,
    pub sorting: String,
    pub page: u32,
}

impl Default for CatalogFilter {
    fn default() -> Self {
        Self {
            genre_id: None,
            year: None,
            anime_type: None,
            sorting: "RATING_DESC".to_string(),
            page: 1,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct CatalogPage {
    pub items: Vec<CatalogCard>,
    pub page: u32,
    pub total_pages: u32,
}

#[derive(Debug, Clone)]
pub struct RelatedItem {
    pub relation: String,
    pub card: CatalogCard,
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct RuEpisode {
    pub ordinal: u32,
    pub name: Option<String>,
    pub preview: Option<String>,
    pub opening: Option<TimeRange>,
    pub ending: Option<TimeRange>,
    pub hls_1080: Option<String>,
    pub hls_720: Option<String>,
    pub hls_480: Option<String>,
}

impl RuEpisode {
    pub fn available_qualities(&self) -> Vec<u32> {
        let mut q = Vec::new();
        if self.hls_1080.is_some() {
            q.push(1080);
        }
        if self.hls_720.is_some() {
            q.push(720);
        }
        if self.hls_480.is_some() {
            q.push(480);
        }
        q
    }

    pub fn url_for_quality(&self, quality: Option<u32>) -> Option<&str> {
        match quality {
            Some(1080) => self.hls_1080.as_deref().or(self.hls_720.as_deref()).or(self.hls_480.as_deref()),
            Some(720) => self.hls_720.as_deref().or(self.hls_1080.as_deref()).or(self.hls_480.as_deref()),
            Some(480) => self.hls_480.as_deref().or(self.hls_720.as_deref()).or(self.hls_1080.as_deref()),
            _ => self.hls_1080.as_deref().or(self.hls_720.as_deref()).or(self.hls_480.as_deref()),
        }
    }
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct EngEpisode {
    pub number: u32,
    pub slug: String,
    pub title: String,
    pub snapshot: Option<String>,
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct AudioTrack {
    pub name: String,
    pub language: String,
    pub is_default: bool,
}

#[derive(Debug, Clone)]
pub struct SubtitleItem {
    pub title: String,
    pub language: String,
    pub is_default: bool,
    pub is_forced: bool,
    pub url: String,
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct EngStream {
    pub slug: String,
    pub ep_slug: String,
    pub master_url: String,
    pub referer: String,
    pub audio_tracks: Vec<AudioTrack>,
    pub qualities: Vec<u32>,
    pub subtitles: Vec<SubtitleItem>,
    pub opening: Option<TimeRange>,
    pub ending: Option<TimeRange>,
}

#[derive(Debug, Clone, Default)]
#[allow(dead_code)]
pub struct AnimeMeta {
    pub mal_id: Option<u64>,
    pub aniliberty_id: Option<u64>,
    pub anilist_id: Option<u64>,
    pub anizone_slug: Option<String>,
    pub title_ru: Option<String>,
    pub title_en: Option<String>,
    pub title_romaji: Option<String>,
    pub display_title: String,
    pub poster: Option<String>,
    pub year: Option<u32>,
    pub anime_type: Option<String>,
    pub rating: Option<f32>,
    pub genres: Vec<String>,
    pub description_ru: Option<String>,
    pub description_en: Option<String>,
}

impl AnimeMeta {
    pub fn history_key(&self) -> String {
        if let Some(id) = self.mal_id {
            format!("mal:{id}")
        } else if let Some(id) = self.aniliberty_id {
            format!("al:{id}")
        } else if let Some(ref slug) = self.anizone_slug {
            format!("az:{slug}")
        } else {
            self.display_title.clone()
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct ResolvedAnime {
    pub meta: AnimeMeta,
    pub ru_episodes: Vec<RuEpisode>,
    pub anizone_slug: Option<String>,
    pub eng_episodes: Vec<EngEpisode>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    #[serde(default)]
    pub default_mode: AudioMode,
    #[serde(default = "default_sub_font_size")]
    pub sub_font_size: f32,
    #[serde(default)]
    pub sub_style: SubStyle,
    #[serde(default)]
    pub sub_show_sentence_translation: bool,
    #[serde(default)]
    pub asr_model: AsrModel,
    #[serde(default)]
    pub auto_asr_dub: bool,
    #[serde(default = "default_volume")]
    pub volume: f32,
    #[serde(default = "default_true")]
    pub auto_next: bool,
    #[serde(default)]
    pub auto_skip_op_ed: bool,
    #[serde(default)]
    pub auto_pause_unfocused: bool,
    #[serde(default)]
    pub always_on_top: bool,
    #[serde(default)]
    pub audio_normalize: bool,
    #[serde(default = "default_volume")]
    pub voice_volume: f32,
    #[serde(default = "default_volume")]
    pub bgm_volume: f32,
    #[serde(default = "default_true")]
    pub discord_rpc: bool,
    #[serde(default)]
    pub discord_client_id: String,
    #[serde(default)]
    pub anilist_token: String,
    #[serde(default)]
    pub shikimori_token: String,
    #[serde(default)]
    pub episodes_view_cards: bool,
    #[serde(default)]
    pub enhance_preset: EnhancePreset,
    #[serde(default = "default_enhance_strength")]
    pub enhance_strength: f32,
    #[serde(default)]
    pub frame_gen: FrameGenMode,
    #[serde(default)]
    pub theme: AppTheme,
    #[serde(default = "default_vocab_daily_goal")]
    pub vocab_daily_goal: u32,
    #[serde(default)]
    pub kodik_token: String,
    #[serde(default)]
    pub consumet_url: String,
}

fn default_vocab_daily_goal() -> u32 {
    20
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum AppTheme {
    #[default]
    Wallfor,
    WallforContrast,
    WallforLight,
    Linear,
    Raycast,
    Spotify,
    Cinema,
    Graphite,
    Oled,
    Cyber,
    Matcha,
    Amber,
}

impl AppTheme {
    pub const ALL: [AppTheme; 12] = [
        AppTheme::Linear,
        AppTheme::Raycast,
        AppTheme::Spotify,
        AppTheme::Wallfor,
        AppTheme::WallforContrast,
        AppTheme::WallforLight,
        AppTheme::Cinema,
        AppTheme::Graphite,
        AppTheme::Oled,
        AppTheme::Cyber,
        AppTheme::Matcha,
        AppTheme::Amber,
    ];

    pub fn label(self) -> &'static str {
        match self {
            AppTheme::Linear => "Linear Dark",
            AppTheme::Raycast => "Raycast Command",
            AppTheme::Spotify => "Spotify Cinema",
            AppTheme::Wallfor => "Wallfor Dark",
            AppTheme::WallforContrast => "Wallfor Контраст",
            AppTheme::WallforLight => "Wallfor Светлая",
            AppTheme::Cinema => "Кино (Crimson)",
            AppTheme::Graphite => "Графит",
            AppTheme::Oled => "OLED Чёрный",
            AppTheme::Cyber => "Неон (Indigo)",
            AppTheme::Matcha => "Матча (Emerald)",
            AppTheme::Amber => "Янтарь (Gold)",
        }
    }

    pub fn subtitle(self) -> &'static str {
        match self {
            AppTheme::Linear => "Обсидиан #08090a и лавандовый индиго #5e6ad2",
            AppTheme::Raycast => "Глубокий тёмный #07080a и коралловый #ff6161",
            AppTheme::Spotify => "Угольный кокон #121212 и зелёный #1ed760",
            AppTheme::Wallfor => "Спокойный графит #16171a и синий акцент",
            AppTheme::WallforContrast => "Глубокий контраст и яркий голубой акцент",
            AppTheme::WallforLight => "Чистая дневная палитра с синим акцентом",
            AppTheme::Cinema => "Тёмно-синий кинозал и кармин",
            AppTheme::Graphite => "Сдержанный студийный монохром",
            AppTheme::Oled => "Абсолютный чёрный для OLED",
            AppTheme::Cyber => "Обсидиан и электрический индиго",
            AppTheme::Matcha => "Тёмный лес и живой изумруд",
            AppTheme::Amber => "Тёплый тёмный и золотой янтарь",
        }
    }
}

fn default_enhance_strength() -> f32 {
    0.75
}

fn default_sub_font_size() -> f32 {
    24.0
}

fn default_volume() -> f32 {
    1.0
}

fn default_true() -> bool {
    true
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            default_mode: AudioMode::RuDub,
            sub_font_size: 24.0,
            sub_style: SubStyle::Outline,
            sub_show_sentence_translation: false,
            asr_model: AsrModel::Small,
            auto_asr_dub: false,
            volume: 1.0,
            auto_next: true,
            auto_skip_op_ed: false,
            auto_pause_unfocused: false,
            always_on_top: false,
            audio_normalize: false,
            voice_volume: 1.0,
            bgm_volume: 1.0,
            discord_rpc: true,
            discord_client_id: String::new(),
            anilist_token: String::new(),
            shikimori_token: String::new(),
            episodes_view_cards: false,
            enhance_preset: EnhancePreset::Cinema,
            enhance_strength: 0.75,
            frame_gen: FrameGenMode::Off,
            theme: AppTheme::Wallfor,
            vocab_daily_goal: 20,
            kodik_token: String::new(),
            consumet_url: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryItem {
    pub key: String,
    #[serde(default)]
    pub mal_id: Option<u64>,
    #[serde(default)]
    pub aniliberty_id: Option<u64>,
    #[serde(default)]
    pub anilist_id: Option<u64>,
    #[serde(default)]
    pub anizone_slug: Option<String>,
    #[serde(default)]
    pub title_ru: Option<String>,
    #[serde(default)]
    pub title_en: Option<String>,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub poster: Option<String>,
    #[serde(default = "default_ep")]
    pub episode: u32,
    #[serde(default)]
    pub mode: String,
    #[serde(default)]
    pub time: f64,
    #[serde(default)]
    pub duration: f64,
    #[serde(default)]
    pub updated_at: u64,
}

fn default_ep() -> u32 {
    1
}

impl HistoryItem {
    pub fn parsed_mode(&self) -> AudioMode {
        AudioMode::from_str_lossy(&self.mode)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BookmarkItem {
    pub key: String,
    #[serde(default)]
    pub mal_id: Option<u64>,
    #[serde(default)]
    pub aniliberty_id: Option<u64>,
    #[serde(default)]
    pub anilist_id: Option<u64>,
    #[serde(default)]
    pub anizone_slug: Option<String>,
    #[serde(default)]
    pub title_ru: Option<String>,
    #[serde(default)]
    pub title_en: Option<String>,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub poster: Option<String>,
    #[serde(default)]
    pub status: BookmarkStatus,
    #[serde(default)]
    pub known_episodes: u32,
    #[serde(default)]
    pub latest_episodes: u32,
    #[serde(default)]
    pub updated_at: u64,
}

impl BookmarkItem {
    pub fn has_new_episode(&self) -> bool {
        self.latest_episodes > self.known_episodes
    }

    pub fn to_catalog_card(&self) -> CatalogCard {
        CatalogCard {
            mal_id: self.mal_id,
            aniliberty_id: self.aniliberty_id,
            anilist_id: self.anilist_id,
            anizone_slug: self.anizone_slug.clone(),
            title_ru: self.title_ru.clone(),
            title_en: self.title_en.clone(),
            title_romaji: self.title_en.clone(),
            poster: self.poster.clone(),
            episodes_count: if self.latest_episodes > 0 {
                Some(self.latest_episodes)
            } else if self.known_episodes > 0 {
                Some(self.known_episodes)
            } else {
                None
            },
            has_aniliberty: self.aniliberty_id.is_some(),
            has_anizone: self.anizone_slug.is_some(),
            ..Default::default()
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadItem {
    pub id: String,
    #[serde(default)]
    pub anime_key: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub poster: Option<String>,
    #[serde(default = "default_ep")]
    pub episode: u32,
    #[serde(default)]
    pub mode: String,
    #[serde(default)]
    pub quality_label: String,
    #[serde(default)]
    pub file_path: String,
    #[serde(default)]
    pub subtitle_path: Option<String>,
    #[serde(default)]
    pub status: DownloadStatus,
    #[serde(default)]
    pub progress_pct: f32,
    #[serde(default)]
    pub downloaded_bytes: u64,
    #[serde(default)]
    pub duration_sec: f64,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub created_at: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VocabWord {
    pub word: String,
    #[serde(default)]
    pub key: String,
    #[serde(default)]
    pub lang: String,
    #[serde(default)]
    pub translation: String,
    #[serde(default)]
    pub alt_translations: Vec<String>,
    #[serde(default)]
    pub context: String,
    #[serde(default)]
    pub context_translation: String,
    #[serde(default)]
    pub anime_title: String,
    #[serde(default)]
    pub anime_key: String,
    #[serde(default)]
    pub episode: u32,
    #[serde(default)]
    pub timestamp_ms: u64,
    #[serde(default)]
    pub clip_path: String,
    #[serde(default)]
    pub added_at: u64,
    #[serde(default)]
    pub correct: u32,
    #[serde(default)]
    pub wrong: u32,
    #[serde(default)]
    pub level: u8,
    #[serde(default)]
    pub due_at: u64,
    #[serde(default = "default_ease")]
    pub ease: f32,
    #[serde(default)]
    pub last_seen_at: u64,
    #[serde(default)]
    pub streak: u32,
    #[serde(default)]
    pub interval_ms: u64,
    #[serde(default)]
    pub stability: f32,
    #[serde(default = "default_difficulty")]
    pub difficulty: f32,
    #[serde(default)]
    pub lapses: u32,
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub extra_contexts: Vec<String>,
    #[serde(default)]
    pub forms: Vec<String>,
}

fn default_ease() -> f32 {
    2.3
}

fn default_difficulty() -> f32 {
    5.0
}

impl Default for VocabWord {
    fn default() -> Self {
        Self {
            word: String::new(),
            key: String::new(),
            lang: String::new(),
            translation: String::new(),
            alt_translations: Vec::new(),
            context: String::new(),
            context_translation: String::new(),
            anime_title: String::new(),
            anime_key: String::new(),
            episode: 0,
            timestamp_ms: 0,
            clip_path: String::new(),
            added_at: 0,
            correct: 0,
            wrong: 0,
            level: 0,
            due_at: 0,
            ease: default_ease(),
            last_seen_at: 0,
            streak: 0,
            interval_ms: 0,
            stability: 0.0,
            difficulty: default_difficulty(),
            lapses: 0,
            note: String::new(),
            extra_contexts: Vec::new(),
            forms: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct AppState {
    #[serde(default)]
    pub settings: AppSettings,
    #[serde(default)]
    pub history: Vec<HistoryItem>,
    #[serde(default)]
    pub watched: HashMap<String, Vec<u32>>,
    #[serde(default)]
    pub bookmarks: Vec<BookmarkItem>,
    #[serde(default)]
    pub downloads: Vec<DownloadItem>,
    #[serde(default)]
    pub vocab: Vec<VocabWord>,
    #[serde(default)]
    pub vocab_activity: HashMap<String, u32>,
}

#[derive(Debug, Clone)]
pub struct ProviderHealth {
    pub name: String,
    pub ok: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_state_json_deserializes_with_defaults() {
        let legacy = r#"{
            "settings": { "defaultMode": "eng_sub", "subFontSize": 26.0, "subStyle": "outline", "volume": 0.9, "autoNext": true },
            "history": [{ "key": "mal:1", "title": "Test", "episode": 2, "mode": "ru_dub", "time": 120.0, "duration": 1440.0, "updatedAt": 123 }],
            "watched": { "mal:1": [1] }
        }"#;
        let state: AppState = serde_json::from_str(legacy).expect("must deserialize legacy state");
        assert_eq!(state.settings.default_mode, AudioMode::EngSub);
        assert!(state.settings.discord_rpc);
        assert!(!state.settings.auto_skip_op_ed);
        assert!(state.bookmarks.is_empty());
        assert!(state.downloads.is_empty());
        assert!(state.vocab.is_empty());
        assert_eq!(state.history.len(), 1);
    }

    #[test]
    fn bookmark_new_episode_detection() {
        let mut bm = BookmarkItem {
            key: "al:100".to_string(),
            mal_id: None,
            aniliberty_id: Some(100),
            anilist_id: None,
            anizone_slug: None,
            title_ru: Some("Тест".to_string()),
            title_en: None,
            title: "Тест".to_string(),
            poster: None,
            status: BookmarkStatus::Watching,
            known_episodes: 5,
            latest_episodes: 5,
            updated_at: 0,
        };
        assert!(!bm.has_new_episode());
        bm.latest_episodes = 6;
        assert!(bm.has_new_episode());
    }
}
