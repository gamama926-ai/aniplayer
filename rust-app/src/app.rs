use crate::api::{aniliberty, anizone, catalog, sync};
use crate::asr::{self, AsrEvent, AsrManager, AsrSource};
use crate::cache;
use crate::discord::{DiscordClient, DiscordPresence};
use crate::downloader::{self, DownloadManager};
use crate::enhancer::VideoEnhancer;
use crate::icons;
use crate::images::ImageCache;
use crate::models::{
    AppState, AppTheme, AsrModel, AudioMode, BookmarkItem, BookmarkStatus, CatalogCard,
    CatalogFilter, CatalogPage, DownloadItem, DownloadStatus, EngStream, EnhancePreset,
    FrameGenMode, GenreItem, HistoryItem, HomeFeed, ProviderHealth, RelatedItem, ResolvedAnime,
    SubStyle, TimeRange, VocabWord,
};
use crate::mpris::{MprisCmd, MprisServer, MprisState};
use crate::player::GstPlayer;
use crate::proxy::LocalProxy;
use crate::screenshot;
use crate::state::{load_state, now_millis, save_state};
use crate::subtitles::{active_subtitle_text_with_offset, parse_subtitles, SubCue};
use crate::sync as lan_sync;
use crate::theme::{self, Palette};
use crate::translate::{self, LookupState, WordTranslator};
use crate::tts;
use crate::vocab;
use crate::vocab_ui::{self, VocabUiState};
use egui::{
    text::LayoutJob, Align, Align2, Color32, ColorImage, CornerRadius, FontFamily, FontId, Image,
    Key, Layout, Margin, Painter, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, TextFormat,
    TextureHandle, TextureOptions, Ui, Vec2, ViewportCommand, WindowLevel,
};
use std::collections::HashSet;
use std::fs;
use std::path::Path;
use std::time::Instant;
use tokio::sync::mpsc;

const BLACK: Color32 = Color32::BLACK;
const WHITE: Color32 = Color32::WHITE;
const SUB_WHITE: Color32 = Color32::from_rgb(248, 248, 248);
const SUB_SEC_WHITE: Color32 = Color32::from_rgb(228, 228, 228);
const MUTED: Color32 = Color32::from_rgb(154, 154, 154);
const MAX_CONTENT_W: f32 = 1380.0;

fn font_bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}

fn font_medium(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("medium".into()))
}

fn font_sub(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("sub".into()))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PlayerMenuTab {
    Video,
    Subtitles,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SettingsTab {
    Appearance,
    Video,
    Playback,
    Subtitles,
    Integrations,
}

impl SettingsTab {
    fn title(self) -> &'static str {
        match self {
            SettingsTab::Appearance => "Оформление",
            SettingsTab::Video => "Видео",
            SettingsTab::Playback => "Звук и плеер",
            SettingsTab::Subtitles => "Субтитры",
            SettingsTab::Integrations => "Интеграции",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum View {
    Home,
    Catalog,
    Library,
    History,
    Vocab,
    Downloads,
    Search,
    Watch,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HomeQuickFilter {
    All,
    RuOnly,
    TopRated,
    Recent,
    Movies,
}

impl HomeQuickFilter {
    const ALL: [HomeQuickFilter; 5] = [
        HomeQuickFilter::All,
        HomeQuickFilter::RuOnly,
        HomeQuickFilter::TopRated,
        HomeQuickFilter::Recent,
        HomeQuickFilter::Movies,
    ];

    fn label(self) -> &'static str {
        match self {
            HomeQuickFilter::All => "Все",
            HomeQuickFilter::RuOnly => "Только RU",
            HomeQuickFilter::TopRated => "Рейтинг 8+",
            HomeQuickFilter::Recent => "Свежие (2025–2026)",
            HomeQuickFilter::Movies => "Фильмы",
        }
    }

    fn matches(self, c: &CatalogCard) -> bool {
        match self {
            HomeQuickFilter::All => true,
            HomeQuickFilter::RuOnly => c.has_aniliberty || c.aniliberty_id.is_some(),
            HomeQuickFilter::TopRated => c.rating.unwrap_or(0.0) >= 8.0,
            HomeQuickFilter::Recent => c.year.unwrap_or(0) >= 2025,
            HomeQuickFilter::Movies => c
                .anime_type
                .as_deref()
                .map(|t| t.eq_ignore_ascii_case("MOVIE"))
                .unwrap_or(false),
        }
    }
}

enum AppEvent {
    HomeLoaded(HomeFeed),
    SearchLoaded(String, Vec<CatalogCard>),
    RandomLoaded(Result<CatalogCard, String>),
    GenresLoaded(Vec<GenreItem>),
    CatalogLoaded(Result<CatalogPage, String>),
    BookmarkUpdates(Vec<(String, u32)>),
    RelatedLoaded {
        key: String,
        items: Vec<RelatedItem>,
    },
    AnimeResolved {
        anime: ResolvedAnime,
        wanted_mode: Option<AudioMode>,
        wanted_ep: Option<u32>,
        resume_sec: f64,
    },
    EngStreamLoaded {
        gen: u64,
        stream: Result<EngStream, String>,
        mode: AudioMode,
        resume_sec: f64,
    },
    SubtitlesLoaded {
        gen: u64,
        sub_idx: i32,
        cues: Result<Vec<SubCue>, String>,
    },
    Subtitles2Loaded {
        gen: u64,
        sub2_idx: i32,
        cues: Result<Vec<SubCue>, String>,
    },
    HealthLoaded(Vec<ProviderHealth>),
    ScreenshotSaved(Result<String, String>),
    TokenVerified {
        service: String,
        result: Result<String, String>,
    },
    SyncFinished(Result<String, String>),
    PrefetchAsrReady {
        key: String,
        source: AsrSource,
        lang: String,
        model: AsrModel,
        cache_path: std::path::PathBuf,
    },
    NextStreamPreloaded {
        slug: String,
        ep: u32,
        stream: EngStream,
    },
    LanPeersFound(Vec<lan_sync::PeerInfo>),
    LanSyncDone(Result<lan_sync::SyncPayload, String>),
    SeasonEpStreamReady {
        item: DownloadItem,
        stream: EngStream,
        mode: AudioMode,
        quality: Option<u32>,
    },
}

pub struct AniPlayerApp {
    rt: tokio::runtime::Handle,
    tx: mpsc::UnboundedSender<AppEvent>,
    rx: mpsc::UnboundedReceiver<AppEvent>,
    proxy: Option<LocalProxy>,
    player: GstPlayer,
    images: ImageCache,
    translator: WordTranslator,
    downloader: DownloadManager,
    asr: AsrManager,
    discord: DiscordClient,
    mpris: Option<MprisServer>,
    mpris_rx: mpsc::UnboundedReceiver<MprisCmd>,

    app_state: AppState,
    view: View,
    prev_view: View,
    fullscreen: bool,
    mini_player: bool,
    saved_window_size: Option<Vec2>,
    cursor_hidden: bool,
    show_settings: bool,
    settings_tab: SettingsTab,
    show_player_menu: bool,
    player_menu_tab: PlayerMenuTab,
    search_filter: HomeQuickFilter,
    focus_search: bool,
    search_focused: bool,
    was_focused: bool,
    paused_by_unfocus: bool,

    // Home / Search
    home: HomeFeed,
    home_loading: bool,
    home_filter: HomeQuickFilter,
    hero_spot_idx: usize,
    theater_wide: bool,
    random_loading: bool,
    search_input: String,
    search_query: String,
    search_results: Vec<CatalogCard>,
    search_loading: bool,

    // Catalog
    genres: Vec<GenreItem>,
    catalog_filter: CatalogFilter,
    catalog_page: CatalogPage,
    catalog_loading: bool,
    catalog_loaded_once: bool,
    catalog_error: Option<String>,

    // Library
    library_filter: Option<BookmarkStatus>,
    checking_updates: bool,

    // Watch / Playback
    resolving: bool,
    anime: Option<ResolvedAnime>,
    related: Vec<RelatedItem>,
    related_loading: bool,
    mode: AudioMode,
    current_ep: u32,
    playing_offline: bool,
    eng_stream: Option<EngStream>,
    eng_audio_idx: usize,
    eng_quality: Option<u32>,
    ru_quality: Option<u32>,
    sub_idx: i32, // -3 = AI ASR, -2 = external, -1 = off, >=0 = stream index
    sub_cues: Vec<SubCue>,
    sub_loading: bool,
    sub2_idx: i32, // -1 = off, >=0 = stream index
    sub2_cues: Vec<SubCue>,
    sub2_loading: bool,
    sub_offset_ms: i64,
    external_sub_name: Option<String>,
    asr_job_id: u64,
    asr_running: bool,
    asr_status: String,
    asr_pct: f32,
    asr_device: String,
    asr_prefetched_key: Option<String>,
    current_media_url: Option<String>,
    playback_rate: f64,
    muted: bool,
    stream_gen: u64,
    opening: Option<TimeRange>,
    ending: Option<TimeRange>,
    auto_skipped_op: bool,
    auto_skipped_ed: bool,
    ep_range_idx: usize,
    ep_filter: String,
    notice: Option<String>,
    auto_next_fired: bool,
    preloaded_eng: Option<(String, u32, EngStream)>,
    preload_inflight_ep: Option<(String, u32)>,
    lan_sync: Option<lan_sync::LanSyncServer>,
    lan_peers: Vec<lan_sync::PeerInfo>,
    lan_scanning: bool,
    lan_manual_url: String,
    synced_keys: HashSet<String>,

    // Video texture & state
    video_tex: Option<TextureHandle>,
    enhancer: VideoEnhancer,
    last_frame_id: u64,
    last_save: Instant,
    last_integration_sync: Instant,
    health: Vec<ProviderHealth>,
    health_loading: bool,
    cache_bytes: u64,
    anilist_status: String,
    shikimori_status: String,

    // Toast & OSD
    toast: Option<(String, Instant)>,
    center_osd: Option<(String, Instant)>,
    scrubbing: bool,
    scrub_pos: f64,
    last_mouse_move: Instant,

    // Personal dictionary & mini-games
    vocab_keys: HashSet<String>,
    sub_word_hover_prev: bool,
    vocab_ui: VocabUiState,
}

impl AniPlayerApp {
    pub fn new(ctx: egui::Context, rt: tokio::runtime::Handle) -> Self {
        let (tx, rx) = mpsc::unbounded_channel();
        let (mpris_tx, mpris_rx) = mpsc::unbounded_channel();
        let mut app_state = load_state();
        if vocab::deduplicate_vocab(&mut app_state.vocab) > 0 {
            save_state(&app_state);
        }
        let vocab_keys: HashSet<String> = app_state
            .vocab
            .iter()
            .map(|w| vocab::vocab_key(&w.word))
            .collect();
        let proxy = LocalProxy::start().ok();
        let player = GstPlayer::new(
            ctx.clone(),
            app_state.settings.volume as f64,
            app_state.settings.audio_normalize,
            app_state.settings.voice_volume as f64,
            app_state.settings.bgm_volume as f64,
        );
        let images = ImageCache::new(rt.clone(), ctx.clone());
        let translator = WordTranslator::new(rt.clone(), ctx.clone());
        let downloader = DownloadManager::new();
        let asr = AsrManager::new();
        let discord = DiscordClient::start(
            app_state.settings.discord_rpc,
            app_state.settings.discord_client_id.clone(),
        );
        let mpris = MprisServer::start(mpris_tx, ctx.clone());
        let lan_sync_srv = lan_sync::LanSyncServer::start(
            lan_sync::SyncPayload::from_state(&app_state),
            ctx.clone(),
        );

        if app_state.settings.always_on_top {
            ctx.send_viewport_cmd(ViewportCommand::WindowLevel(WindowLevel::AlwaysOnTop));
        }

        // Instant startup from disk cache if present
        let cached_home = cache::load_json_cache::<HomeFeed>("home_feed", 0).unwrap_or_default();
        let has_cached_home = !cached_home.latest_ru.is_empty() || !cached_home.trending.is_empty();

        let tx_home = tx.clone();
        let ctx_home = ctx.clone();
        rt.spawn(async move {
            let feed = catalog::get_home_feed().await;
            if !feed.latest_ru.is_empty() || !feed.trending.is_empty() {
                cache::save_json_cache("home_feed", &feed);
            }
            let _ = tx_home.send(AppEvent::HomeLoaded(feed));
            ctx_home.request_repaint();
        });

        // Background bookmark episode check
        if !app_state.bookmarks.is_empty() {
            let bms = app_state.bookmarks.clone();
            let tx_bm = tx.clone();
            let ctx_bm = ctx.clone();
            rt.spawn(async move {
                let updates = catalog::check_bookmarks_updates(bms).await;
                let _ = tx_bm.send(AppEvent::BookmarkUpdates(updates));
                ctx_bm.request_repaint();
            });
        }

        let cache_bytes = cache::cache_size_bytes();

        Self {
            rt,
            tx,
            rx,
            proxy,
            player,
            images,
            translator,
            downloader,
            asr,
            discord,
            mpris,
            mpris_rx,
            app_state,
            view: View::Home,
            prev_view: View::Home,
            fullscreen: false,
            mini_player: false,
            saved_window_size: None,
            cursor_hidden: false,
            show_settings: false,
            settings_tab: SettingsTab::Appearance,
            show_player_menu: false,
            player_menu_tab: PlayerMenuTab::Video,
            search_filter: HomeQuickFilter::All,
            focus_search: false,
            search_focused: false,
            was_focused: true,
            paused_by_unfocus: false,
            home: cached_home,
            home_loading: !has_cached_home,
            home_filter: HomeQuickFilter::All,
            hero_spot_idx: 0,
            theater_wide: false,
            random_loading: false,
            search_input: String::new(),
            search_query: String::new(),
            search_results: Vec::new(),
            search_loading: false,
            genres: Vec::new(),
            catalog_filter: CatalogFilter::default(),
            catalog_page: CatalogPage::default(),
            catalog_loading: false,
            catalog_loaded_once: false,
            catalog_error: None,
            library_filter: None,
            checking_updates: false,
            resolving: false,
            anime: None,
            related: Vec::new(),
            related_loading: false,
            mode: AudioMode::RuDub,
            current_ep: 1,
            playing_offline: false,
            eng_stream: None,
            eng_audio_idx: 0,
            eng_quality: None,
            ru_quality: Some(1080),
            sub_idx: -1,
            sub_cues: Vec::new(),
            sub_loading: false,
            sub2_idx: -1,
            sub2_cues: Vec::new(),
            sub2_loading: false,
            sub_offset_ms: 0,
            external_sub_name: None,
            asr_job_id: 0,
            asr_running: false,
            asr_status: String::new(),
            asr_pct: 0.0,
            asr_device: String::new(),
            asr_prefetched_key: None,
            current_media_url: None,
            playback_rate: 1.0,
            muted: false,
            stream_gen: 0,
            opening: None,
            ending: None,
            auto_skipped_op: false,
            auto_skipped_ed: false,
            ep_range_idx: 0,
            ep_filter: String::new(),
            notice: None,
            auto_next_fired: false,
            preloaded_eng: None,
            preload_inflight_ep: None,
            lan_sync: lan_sync_srv,
            lan_peers: Vec::new(),
            lan_scanning: false,
            lan_manual_url: String::new(),
            synced_keys: HashSet::new(),
            video_tex: None,
            enhancer: VideoEnhancer::new(),
            last_frame_id: 0,
            last_save: Instant::now(),
            last_integration_sync: Instant::now(),
            health: Vec::new(),
            health_loading: false,
            cache_bytes,
            anilist_status: String::new(),
            shikimori_status: String::new(),
            toast: None,
            center_osd: None,
            scrubbing: false,
            scrub_pos: 0.0,
            last_mouse_move: Instant::now(),
            vocab_keys,
            sub_word_hover_prev: false,
            vocab_ui: VocabUiState::default(),
        }
    }

    pub fn current_theme(&self) -> AppTheme {
        self.app_state.settings.theme
    }

    fn rebuild_vocab_keys(&mut self) {
        self.vocab_keys = self
            .app_state
            .vocab
            .iter()
            .map(|w| vocab::vocab_key(&w.word))
            .collect();
    }

    fn show_toast(&mut self, msg: impl Into<String>) {
        self.toast = Some((msg.into(), Instant::now()));
    }

    fn trigger_center_osd(&mut self, msg: impl Into<String>) {
        self.center_osd = Some((msg.into(), Instant::now()));
    }

    fn set_mini_player(&mut self, ctx: &egui::Context, on: bool) {
        if self.mini_player == on {
            return;
        }
        if on {
            if self.fullscreen {
                self.set_fullscreen(ctx, false);
            }
            self.saved_window_size = Some(ctx.screen_rect().size());
            self.show_player_menu = false;
            self.mini_player = true;
            ctx.send_viewport_cmd(ViewportCommand::MinInnerSize(Vec2::new(320.0, 180.0)));
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(Vec2::new(480.0, 270.0)));
            ctx.send_viewport_cmd(ViewportCommand::WindowLevel(WindowLevel::AlwaysOnTop));
        } else {
            self.mini_player = false;
            ctx.send_viewport_cmd(ViewportCommand::MinInnerSize(Vec2::new(840.0, 560.0)));
            let restore = self
                .saved_window_size
                .unwrap_or(Vec2::new(1360.0, 860.0));
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(restore));
            let lvl = if self.app_state.settings.always_on_top {
                WindowLevel::AlwaysOnTop
            } else {
                WindowLevel::Normal
            };
            ctx.send_viewport_cmd(ViewportCommand::WindowLevel(lvl));
        }
    }

    fn open_random_anime(&mut self, ctx: &egui::Context) {
        if self.random_loading {
            return;
        }
        self.random_loading = true;
        self.show_toast("Ищем случайный тайтл...");
        let tx = self.tx.clone();
        let ctx_c = ctx.clone();
        self.rt.spawn(async move {
            let res = aniliberty::get_random().await;
            let _ = tx.send(AppEvent::RandomLoaded(res));
            ctx_c.request_repaint();
        });
    }

    fn set_cursor_visible(&mut self, ctx: &egui::Context, visible: bool) {
        let should_hide = !visible;
        if self.cursor_hidden != should_hide {
            self.cursor_hidden = should_hide;
            ctx.send_viewport_cmd(ViewportCommand::CursorVisible(visible));
        }
    }

    fn toggle_always_on_top(&mut self, ctx: &egui::Context) {
        self.app_state.settings.always_on_top = !self.app_state.settings.always_on_top;
        let lvl = if self.app_state.settings.always_on_top {
            WindowLevel::AlwaysOnTop
        } else {
            WindowLevel::Normal
        };
        ctx.send_viewport_cmd(ViewportCommand::WindowLevel(lvl));
        save_state(&self.app_state);
        self.show_toast(if self.app_state.settings.always_on_top {
            "Поверх всех окон: Вкл"
        } else {
            "Поверх всех окон: Выкл"
        });
    }

    fn take_screenshot(&mut self, ctx: &egui::Context) {
        let frame_data = self.player.frame.lock().ok().and_then(|f| {
            if f.width > 0 && f.height > 0 && f.rgba.len() >= f.width * f.height * 4 {
                Some((f.width, f.height, f.rgba[..f.width * f.height * 4].to_vec()))
            } else {
                None
            }
        });
        let Some((w, h, rgba)) = frame_data else {
            self.show_toast("Нет кадра для скриншота");
            return;
        };
        let title = self
            .anime
            .as_ref()
            .map(|a| a.meta.display_title.clone())
            .unwrap_or_else(|| "aniplayer".to_string());
        let ep = self.current_ep;
        let tx = self.tx.clone();
        let ctx_c = ctx.clone();
        std::thread::spawn(move || {
            let res = screenshot::save_rgba_png(&title, ep, w, h, rgba);
            let _ = tx.send(AppEvent::ScreenshotSaved(res));
            ctx_c.request_repaint();
        });
    }

    fn current_asr_lang(&self) -> String {
        match self.mode {
            AudioMode::RuDub => "ru".to_string(),
            AudioMode::EngDub => self
                .eng_stream
                .as_ref()
                .and_then(|s| s.audio_tracks.get(self.eng_audio_idx))
                .map(|t| {
                    let l = t.language.to_lowercase();
                    if l.starts_with("ru") {
                        "ru".to_string()
                    } else if l.starts_with("ja") || l.starts_with("jp") {
                        "ja".to_string()
                    } else {
                        "en".to_string()
                    }
                })
                .unwrap_or_else(|| "en".to_string()),
            AudioMode::EngSub => self
                .eng_stream
                .as_ref()
                .and_then(|s| s.audio_tracks.get(self.eng_audio_idx))
                .map(|t| {
                    let l = t.language.to_lowercase();
                    if l.starts_with("ja") || l.starts_with("jp") {
                        "ja".to_string()
                    } else if l.starts_with("en") {
                        "en".to_string()
                    } else if l.starts_with("ru") {
                        "ru".to_string()
                    } else {
                        "auto".to_string()
                    }
                })
                .unwrap_or_else(|| "auto".to_string()),
        }
    }

    fn current_asr_cache_path(&self) -> Option<std::path::PathBuf> {
        let anime = self.anime.as_ref()?;
        Some(asr::asr_cache_path(
            &anime.meta.history_key(),
            self.current_ep,
            self.mode,
            self.eng_audio_idx,
            self.app_state.settings.asr_model,
        ))
    }

    fn cancel_asr(&mut self) {
        self.asr.cancel();
        self.asr_running = false;
        self.asr_status.clear();
        self.asr_pct = 0.0;
        self.asr_prefetched_key = None;
    }

    fn current_asr_source(&self) -> Option<AsrSource> {
        let mut skip_ranges = Vec::new();
        if let Some(ref op) = self.opening {
            if op.stop > op.start + 5.0 {
                skip_ranges.push((op.start, op.stop));
            }
        }
        if let Some(ref ed) = self.ending {
            if ed.stop > ed.start + 5.0 {
                skip_ranges.push((ed.start, ed.stop));
            }
        }

        if self.playing_offline {
            return Some(AsrSource {
                media_url: self.current_media_url.clone()?,
                referer: None,
                audio_index: None,
                skip_ranges,
            });
        }

        if self.mode == AudioMode::RuDub {
            // Pull lowest-bitrate 480p stream ONLY for background ASR audio extraction.
            // Video playback in GstPlayer stays at full self.ru_quality (e.g. 1080p).
            let asr_url = self
                .anime
                .as_ref()
                .and_then(|a| {
                    a.ru_episodes
                        .iter()
                        .find(|e| e.ordinal == self.current_ep)
                        .and_then(|e| e.url_for_quality(Some(480)))
                        .map(str::to_string)
                })
                .or_else(|| self.current_media_url.clone())?;
            return Some(AsrSource {
                media_url: asr_url,
                referer: None,
                audio_index: None,
                skip_ranges,
            });
        }

        if let Some(ref st) = self.eng_stream {
            // Pull audio-only HLS playlist directly from master_url (15-25 MB vs 400 MB video).
            // Video playback in GstPlayer keeps full 1080p + original audio untouched.
            return Some(AsrSource {
                media_url: st.master_url.clone(),
                referer: Some(st.referer.clone()),
                audio_index: Some(self.eng_audio_idx),
                skip_ranges,
            });
        }

        Some(AsrSource {
            media_url: self.current_media_url.clone()?,
            referer: None,
            audio_index: None,
            skip_ranges,
        })
    }

    fn start_asr_for_current(&mut self, ctx: &egui::Context) {
        let Some(source) = self.current_asr_source() else {
            self.show_toast("Сначала запустите серию");
            return;
        };
        let Some(cache_path) = self.current_asr_cache_path() else {
            self.show_toast("Нет активного тайтла");
            return;
        };
        let lang = self.current_asr_lang();
        let model = self.app_state.settings.asr_model;
        self.sub_cues.clear();
        self.sub_idx = -3;
        self.sub_loading = false;
        self.external_sub_name = Some("Из озвучки (AI)".to_string());
        self.asr_running = true;
        self.asr_pct = 1.0;
        self.asr_status = "Подготовка...".to_string();
        self.asr_device.clear();
        self.asr_job_id = self.asr.start(source, lang, model, cache_path, ctx.clone());
        self.show_toast("Генерация сабов из озвучки запущена");
    }

    fn maybe_prefetch_next_asr(&mut self, ctx: &egui::Context) {
        if self.asr_running || self.playing_offline || !asr::is_asr_installed() {
            return;
        }
        if !self.app_state.settings.auto_asr_dub && self.sub_idx != -3 {
            return;
        }
        let (pos, dur, playing) = self
            .player
            .status
            .lock()
            .map(|s| (s.position_sec, s.duration_sec, s.is_playing))
            .unwrap_or((0.0, 0.0, false));
        if !playing || dur < 120.0 || (pos / dur) < 0.45 {
            return;
        }

        let ep_nums = self.current_episode_numbers();
        let Some(cur_pos) = ep_nums.iter().position(|&n| n == self.current_ep) else {
            return;
        };
        let Some(&next_ep) = ep_nums.get(cur_pos + 1) else {
            return;
        };
        let Some(ref anime) = self.anime else {
            return;
        };

        let anime_key = anime.meta.history_key();
        let model = self.app_state.settings.asr_model;
        let mode = self.mode;
        let key = format!("{anime_key}|ep{next_ep}|{}|{}", mode.as_str(), model.model_id());
        if self.asr_prefetched_key.as_deref() == Some(key.as_str()) {
            return;
        }
        self.asr_prefetched_key = Some(key.clone());

        if mode == AudioMode::RuDub {
            let Some(ep) = anime.ru_episodes.iter().find(|e| e.ordinal == next_ep) else {
                return;
            };
            let Some(url) = ep.url_for_quality(Some(480)) else {
                return;
            };
            let cache_path = asr::asr_cache_path(&anime_key, next_ep, mode, 0, model);
            if cache_path.exists() {
                return;
            }
            let mut skip_ranges = Vec::new();
            if let Some(ref op) = ep.opening {
                if op.stop > op.start + 5.0 {
                    skip_ranges.push((op.start, op.stop));
                }
            }
            if let Some(ref ed) = ep.ending {
                if ed.stop > ed.start + 5.0 {
                    skip_ranges.push((ed.start, ed.stop));
                }
            }
            let source = AsrSource {
                media_url: url.to_string(),
                referer: None,
                audio_index: None,
                skip_ranges,
            };
            self.asr.prefetch(source, "ru".to_string(), model, cache_path);
            return;
        }

        let Some(slug) = anime.anizone_slug.clone() else {
            return;
        };
        let Some(ep) = anime.eng_episodes.iter().find(|e| e.number == next_ep) else {
            return;
        };
        let ep_slug = ep.slug.clone();
        let tx = self.tx.clone();
        let ctx_c = ctx.clone();
        self.rt.spawn(async move {
            let Ok(st) = anizone::get_stream(&slug, &ep_slug).await else {
                return;
            };
            let (aidx, _) = Self::pick_eng_audio_idx(&st, mode);
            let cache_path = asr::asr_cache_path(&anime_key, next_ep, mode, aidx, model);
            if cache_path.exists() {
                return;
            }
            let lang = st
                .audio_tracks
                .get(aidx)
                .map(|t| {
                    let l = t.language.to_lowercase();
                    if l.starts_with("ru") {
                        "ru".to_string()
                    } else if l.starts_with("ja") || l.starts_with("jp") {
                        "ja".to_string()
                    } else if l.starts_with("en") {
                        "en".to_string()
                    } else if mode == AudioMode::EngDub {
                        "en".to_string()
                    } else {
                        "auto".to_string()
                    }
                })
                .unwrap_or_else(|| {
                    if mode == AudioMode::EngDub {
                        "en".to_string()
                    } else {
                        "auto".to_string()
                    }
                });
            let mut skip_ranges = Vec::new();
            if let Some(ref op) = st.opening {
                if op.stop > op.start + 5.0 {
                    skip_ranges.push((op.start, op.stop));
                }
            }
            if let Some(ref ed) = st.ending {
                if ed.stop > ed.start + 5.0 {
                    skip_ranges.push((ed.start, ed.stop));
                }
            }
            let source = AsrSource {
                media_url: st.master_url,
                referer: Some(st.referer),
                audio_index: Some(aidx),
                skip_ranges,
            };
            let _ = tx.send(AppEvent::PrefetchAsrReady {
                key,
                source,
                lang,
                model,
                cache_path,
            });
            ctx_c.request_repaint();
        });
    }

    fn reload_home(&mut self, ctx: &egui::Context) {
        self.home_loading = true;
        let tx = self.tx.clone();
        let ctx_c = ctx.clone();
        self.rt.spawn(async move {
            let feed = catalog::get_home_feed().await;
            if !feed.latest_ru.is_empty() || !feed.trending.is_empty() {
                cache::save_json_cache("home_feed", &feed);
            }
            let _ = tx.send(AppEvent::HomeLoaded(feed));
            ctx_c.request_repaint();
        });
    }

    fn load_catalog(&mut self, ctx: &egui::Context) {
        self.catalog_loading = true;
        self.catalog_loaded_once = true;
        self.catalog_error = None;
        let filter = self.catalog_filter.clone();
        let need_genres = self.genres.is_empty();
        let tx = self.tx.clone();
        let ctx_c = ctx.clone();
        self.rt.spawn(async move {
            if need_genres {
                if let Ok(gs) = aniliberty::get_genres().await {
                    let _ = tx.send(AppEvent::GenresLoaded(gs));
                }
            }
            let res = aniliberty::get_catalog(&filter).await;
            let _ = tx.send(AppEvent::CatalogLoaded(res));
            ctx_c.request_repaint();
        });
    }

    fn refresh_bookmarks_updates(&mut self, ctx: &egui::Context) {
        self.checking_updates = true;
        let bms = self.app_state.bookmarks.clone();
        let tx = self.tx.clone();
        let ctx_c = ctx.clone();
        self.rt.spawn(async move {
            let updates = catalog::check_bookmarks_updates(bms).await;
            let _ = tx.send(AppEvent::BookmarkUpdates(updates));
            ctx_c.request_repaint();
        });
    }

    fn set_title(&self, ctx: &egui::Context) {
        let title = match (&self.view, &self.anime) {
            (View::Watch, Some(a)) => {
                format!(
                    "AniPlayer — {} • Серия {}",
                    a.meta.display_title, self.current_ep
                )
            }
            (View::Catalog, _) => "AniPlayer — Каталог".to_string(),
            (View::Library, _) => "AniPlayer — Библиотека".to_string(),
            (View::History, _) => "AniPlayer — История".to_string(),
            (View::Vocab, _) => "AniPlayer — Обучение".to_string(),
            (View::Downloads, _) => "AniPlayer — Загрузки".to_string(),
            _ => "AniPlayer".to_string(),
        };
        ctx.send_viewport_cmd(ViewportCommand::Title(title));
    }

    fn switch_view(&mut self, ctx: &egui::Context, next: View) {
        if next != self.view && next == View::Watch {
            self.prev_view = self.view;
        }
        if self.view == View::Watch && next != View::Watch {
            self.save_progress(true);
            self.player.stop();
            self.video_tex = None;
            self.enhancer.clear();
            self.last_frame_id = 0;
            self.playing_offline = false;
            self.show_player_menu = false;
            self.paused_by_unfocus = false;
            self.cancel_asr();
            self.current_media_url = None;
            if self.mini_player {
                self.set_mini_player(ctx, false);
            }
            self.set_fullscreen(ctx, false);
            self.set_cursor_visible(ctx, true);
        }
        self.view = next;
        if next == View::Catalog && !self.catalog_loaded_once {
            self.load_catalog(ctx);
        }
        self.set_title(ctx);
    }

    fn set_fullscreen(&mut self, ctx: &egui::Context, on: bool) {
        if on && self.mini_player {
            self.set_mini_player(ctx, false);
        }
        self.fullscreen = on;
        self.last_mouse_move = Instant::now();
        if !on {
            self.set_cursor_visible(ctx, true);
        }
        ctx.send_viewport_cmd(ViewportCommand::Fullscreen(on));
    }

    fn start_search(&mut self, ctx: &egui::Context) {
        let q = self.search_input.trim().to_string();
        if q.is_empty() {
            self.switch_view(ctx, View::Home);
            return;
        }
        self.search_query = q.clone();
        self.search_loading = true;
        self.search_results.clear();
        self.switch_view(ctx, View::Search);

        let tx = self.tx.clone();
        let ctx_c = ctx.clone();
        self.rt.spawn(async move {
            let res = catalog::unified_search(&q).await;
            let _ = tx.send(AppEvent::SearchLoaded(q, res));
            ctx_c.request_repaint();
        });
    }

    fn open_anime(
        &mut self,
        ctx: &egui::Context,
        card: CatalogCard,
        wanted_mode: Option<AudioMode>,
        wanted_ep: Option<u32>,
        resume_sec: f64,
    ) {
        self.switch_view(ctx, View::Watch);
        self.player.stop();
        self.video_tex = None;
        self.enhancer.clear();
        self.last_frame_id = 0;
        self.resolving = true;
        self.anime = None;
        self.related.clear();
        self.related_loading = false;
        self.playing_offline = false;
        self.show_player_menu = false;
        self.cancel_asr();
        self.current_media_url = None;
        self.eng_stream = None;
        self.sub_cues.clear();
        self.sub2_cues.clear();
        self.sub_idx = -1;
        self.sub2_idx = -1;
        self.sub_offset_ms = 0;
        self.external_sub_name = None;
        self.opening = None;
        self.ending = None;
        self.auto_skipped_op = false;
        self.auto_skipped_ed = false;
        self.notice = None;
        self.ep_range_idx = 0;
        self.ep_filter.clear();
        self.auto_next_fired = false;
        self.preloaded_eng = None;
        self.preload_inflight_ep = None;

        let tx = self.tx.clone();
        let ctx_c = ctx.clone();
        self.rt.spawn(async move {
            let resolved = catalog::resolve_anime(card).await;
            let _ = tx.send(AppEvent::AnimeResolved {
                anime: resolved,
                wanted_mode,
                wanted_ep,
                resume_sec,
            });
            ctx_c.request_repaint();
        });
    }

    fn open_offline_download(&mut self, ctx: &egui::Context, item: DownloadItem) {
        if !Path::new(&item.file_path).exists() {
            self.show_toast("Локальный файл не найден");
            return;
        }
        self.switch_view(ctx, View::Watch);
        self.resolving = false;
        self.playing_offline = true;
        self.show_player_menu = false;
        self.cancel_asr();
        self.notice = Some(format!("Офлайн воспроизведение: Серия {} ({})", item.episode, item.quality_label));
        self.current_ep = item.episode;
        self.mode = AudioMode::from_str_lossy(&item.mode);
        self.eng_stream = None;
        self.sub_cues.clear();
        self.sub2_cues.clear();
        self.sub_idx = -1;
        self.sub2_idx = -1;
        self.sub_offset_ms = 0;
        self.external_sub_name = None;
        self.opening = None;
        self.ending = None;
        self.auto_skipped_op = false;
        self.auto_skipped_ed = false;

        // Keep lightweight anime meta for title/MPRIS/history
        if self.anime.as_ref().map(|a| a.meta.history_key()).as_deref() != Some(&item.anime_key) {
            let mut fake = ResolvedAnime::default();
            fake.meta.display_title = item.title.clone();
            fake.meta.poster = item.poster.clone();
            self.anime = Some(fake);
        }

        if let Some(ref sp) = item.subtitle_path {
            if let Ok(raw) = fs::read_to_string(sp) {
                self.sub_cues = parse_subtitles(&raw);
                if !self.sub_cues.is_empty() {
                    self.sub_idx = -2;
                    self.external_sub_name = Path::new(sp)
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned());
                }
            }
        }

        let uri = format!("file://{}", item.file_path);
        self.current_media_url = Some(uri.clone());
        self.player.open(uri, 0.0);
        self.set_title(ctx);
    }

    fn current_episode_numbers(&self) -> Vec<u32> {
        let Some(ref a) = self.anime else {
            return Vec::new();
        };
        match self.mode {
            AudioMode::RuDub => {
                if !a.ru_episodes.is_empty() {
                    a.ru_episodes.iter().map(|e| e.ordinal).collect()
                } else if !a.eng_episodes.is_empty() {
                    a.eng_episodes.iter().map(|e| e.number).collect()
                } else {
                    (1..=12).collect()
                }
            }
            AudioMode::EngDub | AudioMode::EngSub => {
                if !a.eng_episodes.is_empty() {
                    a.eng_episodes.iter().map(|e| e.number).collect()
                } else if !a.ru_episodes.is_empty() {
                    a.ru_episodes.iter().map(|e| e.ordinal).collect()
                } else {
                    (1..=12).collect()
                }
            }
        }
    }

    fn completed_download_for(&self, anime_key: &str, ep: u32, mode: AudioMode) -> Option<&DownloadItem> {
        self.app_state.downloads.iter().find(|d| {
            d.anime_key == anime_key
                && d.episode == ep
                && d.mode == mode.as_str()
                && d.status == DownloadStatus::Completed
                && Path::new(&d.file_path).exists()
        })
    }

    fn active_download_for(&self, anime_key: &str, ep: u32, mode: AudioMode) -> Option<&DownloadItem> {
        self.app_state.downloads.iter().find(|d| {
            d.anime_key == anime_key
                && d.episode == ep
                && d.mode == mode.as_str()
                && (d.status == DownloadStatus::Downloading || d.status == DownloadStatus::Queued)
        })
    }

    fn trigger_download_episode(&mut self, ctx: &egui::Context, ep_num: u32) {
        let Some(anime) = self.anime.clone() else {
            return;
        };
        let Some(proxy) = self.proxy.clone() else {
            self.show_toast("Прокси не запущен");
            return;
        };
        let key = anime.meta.history_key();
        if self.active_download_for(&key, ep_num, self.mode).is_some() {
            self.show_toast("Эта серия уже загружается");
            return;
        }
        if let Some(done) = self.completed_download_for(&key, ep_num, self.mode).cloned() {
            self.open_offline_download(ctx, done);
            return;
        }

        let dir = downloader::downloads_dir();
        let slug = downloader::sanitize_slug(&anime.meta.display_title);
        let id = format!("{}_{}_ep{}_{}", slug, self.mode.as_str(), ep_num, now_millis());
        let file_path = dir.join(format!("{id}.mkv")).to_string_lossy().into_owned();
        let dur = self.player.status.lock().map(|s| s.duration_sec).unwrap_or(0.0);

        if self.mode == AudioMode::RuDub {
            let Some(ep) = anime.ru_episodes.iter().find(|e| e.ordinal == ep_num) else {
                self.show_toast("Серия не найдена в AniLibria");
                return;
            };
            let q = self.ru_quality.or_else(|| ep.available_qualities().first().copied());
            let Some(raw_url) = ep.url_for_quality(q) else {
                self.show_toast("Нет HLS-ссылки для загрузки");
                return;
            };
            let hls = proxy.hls_url(raw_url, None, None, None);
            let q_label = q.map(|v| format!("{v}p")).unwrap_or_else(|| "Авто".to_string());
            let item = DownloadItem {
                id,
                anime_key: key,
                title: anime.meta.display_title.clone(),
                poster: anime.meta.poster.clone(),
                episode: ep_num,
                mode: self.mode.as_str().to_string(),
                quality_label: q_label,
                file_path,
                subtitle_path: None,
                status: DownloadStatus::Queued,
                progress_pct: 0.0,
                downloaded_bytes: 0,
                duration_sec: if dur > 30.0 { dur } else { 1440.0 },
                error: None,
                created_at: now_millis(),
            };
            self.app_state.downloads.insert(0, item.clone());
            save_state(&self.app_state);
            self.downloader.start_download(item, hls, None, None, ctx.clone());
            self.show_toast(format!("Загрузка серии {ep_num} начата"));
            return;
        }

        // ENG Dub / EngSub download via AniZone
        if anime.anizone_slug.is_none() {
            self.show_toast("Источник AniZone недоступен");
            return;
        }

        let (hls_url, sub_url, sub_ref, q_label) = if let Some(ref st) = self.eng_stream {
            if ep_num == self.current_ep {
                let hls = proxy.hls_url(
                    &st.master_url,
                    Some(&st.referer),
                    Some(self.eng_audio_idx),
                    self.eng_quality,
                );
                let sub = if self.sub_idx >= 0 {
                    st.subtitles.get(self.sub_idx as usize).map(|s| s.url.clone())
                } else {
                    None
                };
                let ql = self
                    .eng_quality
                    .map(|v| format!("{v}p"))
                    .unwrap_or_else(|| "Авто".to_string());
                (hls, sub, Some(st.referer.clone()), ql)
            } else {
                self.show_toast("Откройте эту серию на экране для скачивания с выбранной дорожкой");
                return;
            }
        } else {
            self.show_toast("Дождитесь загрузки потока серии");
            return;
        };

        let item = DownloadItem {
            id,
            anime_key: key,
            title: anime.meta.display_title.clone(),
            poster: anime.meta.poster.clone(),
            episode: ep_num,
            mode: self.mode.as_str().to_string(),
            quality_label: q_label,
            file_path,
            subtitle_path: None,
            status: DownloadStatus::Queued,
            progress_pct: 0.0,
            downloaded_bytes: 0,
            duration_sec: if dur > 30.0 { dur } else { 1440.0 },
            error: None,
            created_at: now_millis(),
        };
        self.app_state.downloads.insert(0, item.clone());
        save_state(&self.app_state);
        self.downloader
            .start_download(item, hls_url, sub_url, sub_ref, ctx.clone());
        self.show_toast(format!("Загрузка серии {ep_num} начата"));
    }

    fn trigger_download_season(&mut self, ctx: &egui::Context) {
        let Some(anime) = self.anime.clone() else {
            return;
        };
        let Some(proxy) = self.proxy.clone() else {
            self.show_toast("Прокси не запущен");
            return;
        };
        let key = anime.meta.history_key();
        let dir = downloader::downloads_dir();
        let slug_fs = downloader::sanitize_slug(&anime.meta.display_title);
        let mut queued = 0usize;

        if self.mode == AudioMode::RuDub {
            for ep in &anime.ru_episodes {
                if self.active_download_for(&key, ep.ordinal, self.mode).is_some()
                    || self.completed_download_for(&key, ep.ordinal, self.mode).is_some()
                {
                    continue;
                }
                let q = self.ru_quality.or_else(|| ep.available_qualities().first().copied());
                let Some(raw_url) = ep.url_for_quality(q) else {
                    continue;
                };
                let hls = proxy.hls_url(raw_url, None, None, None);
                let id = format!("{}_{}_ep{}_{}", slug_fs, self.mode.as_str(), ep.ordinal, now_millis() + queued as u64);
                let file_path = dir.join(format!("{id}.mkv")).to_string_lossy().into_owned();
                let item = DownloadItem {
                    id,
                    anime_key: key.clone(),
                    title: anime.meta.display_title.clone(),
                    poster: anime.meta.poster.clone(),
                    episode: ep.ordinal,
                    mode: self.mode.as_str().to_string(),
                    quality_label: q.map(|v| format!("{v}p")).unwrap_or_else(|| "Авто".to_string()),
                    file_path,
                    subtitle_path: None,
                    status: DownloadStatus::Queued,
                    progress_pct: 0.0,
                    downloaded_bytes: 0,
                    duration_sec: 1440.0,
                    error: None,
                    created_at: now_millis(),
                };
                self.app_state.downloads.insert(0, item.clone());
                self.downloader.start_download(item, hls, None, None, ctx.clone());
                queued += 1;
            }
            if queued > 0 {
                save_state(&self.app_state);
                self.show_toast(format!("В очередь загрузки добавлено серий: {queued}"));
            } else {
                self.show_toast("Все серии уже скачаны или в очереди");
            }
            return;
        }

        let Some(az_slug) = anime.anizone_slug.clone() else {
            self.show_toast("Источник AniZone недоступен");
            return;
        };
        let mode = self.mode;
        let wanted_q = self.eng_quality;
        for ep in &anime.eng_episodes {
            if self.active_download_for(&key, ep.number, mode).is_some()
                || self.completed_download_for(&key, ep.number, mode).is_some()
            {
                continue;
            }
            let id = format!("{}_{}_ep{}_{}", slug_fs, mode.as_str(), ep.number, now_millis() + queued as u64);
            let file_path = dir.join(format!("{id}.mkv")).to_string_lossy().into_owned();
            let item = DownloadItem {
                id,
                anime_key: key.clone(),
                title: anime.meta.display_title.clone(),
                poster: anime.meta.poster.clone(),
                episode: ep.number,
                mode: mode.as_str().to_string(),
                quality_label: wanted_q.map(|v| format!("{v}p")).unwrap_or_else(|| "Авто".to_string()),
                file_path,
                subtitle_path: None,
                status: DownloadStatus::Queued,
                progress_pct: 0.0,
                downloaded_bytes: 0,
                duration_sec: 1440.0,
                error: None,
                created_at: now_millis(),
            };
            self.app_state.downloads.insert(0, item.clone());
            let tx = self.tx.clone();
            let ctx_c = ctx.clone();
            let s_clone = az_slug.clone();
            let ep_slug = ep.slug.clone();
            self.rt.spawn(async move {
                if let Ok(stream) = anizone::get_stream(&s_clone, &ep_slug).await {
                    let _ = tx.send(AppEvent::SeasonEpStreamReady {
                        item,
                        stream,
                        mode,
                        quality: wanted_q,
                    });
                    ctx_c.request_repaint();
                }
            });
            queued += 1;
        }
        if queued > 0 {
            save_state(&self.app_state);
            self.show_toast(format!("В очередь загрузки добавлено серий: {queued}"));
        } else {
            self.show_toast("Все серии уже скачаны или в очереди");
        }
    }

    fn maybe_preload_next_episode(&mut self, ctx: &egui::Context) {
        if self.playing_offline || self.mode == AudioMode::RuDub {
            return;
        }
        let Some(ref anime) = self.anime else {
            return;
        };
        let Some(slug) = anime.anizone_slug.clone() else {
            return;
        };
        let next_ep_num = self.current_ep + 1;
        if let Some((ref ps, pe, _)) = self.preloaded_eng {
            if ps == &slug && pe == next_ep_num {
                return;
            }
        }
        if let Some((ref is, ie)) = self.preload_inflight_ep {
            if is == &slug && ie == next_ep_num {
                return;
            }
        }
        let Some(next_ep) = anime.eng_episodes.iter().find(|e| e.number == next_ep_num) else {
            return;
        };
        let ep_slug = next_ep.slug.clone();
        self.preload_inflight_ep = Some((slug.clone(), next_ep_num));
        let tx = self.tx.clone();
        let ctx_c = ctx.clone();
        self.rt.spawn(async move {
            if let Ok(stream) = anizone::get_stream(&slug, &ep_slug).await {
                let _ = tx.send(AppEvent::NextStreamPreloaded {
                    slug,
                    ep: next_ep_num,
                    stream,
                });
                ctx_c.request_repaint();
            }
        });
    }

    fn load_current_stream(&mut self, ctx: &egui::Context, resume_sec: f64) {
        self.stream_gen = self.stream_gen.wrapping_add(1);
        let gen = self.stream_gen;
        self.notice = None;
        self.playing_offline = false;
        self.cancel_asr();
        self.current_media_url = None;
        self.sub_cues.clear();
        self.sub2_cues.clear();
        self.sub_loading = false;
        self.sub2_loading = false;
        self.sub2_idx = -1;
        self.external_sub_name = None;
        self.opening = None;
        self.ending = None;
        self.auto_skipped_op = false;
        self.auto_skipped_ed = false;
        self.auto_next_fired = false;
        self.preloaded_eng = None;
        self.preload_inflight_ep = None;

        let Some(ref anime) = self.anime else {
            return;
        };
        let Some(proxy) = self.proxy.clone() else {
            self.notice = Some("Встроенный HLS-прокси не запустился.".to_string());
            return;
        };

        if self.mode == AudioMode::RuDub {
            let ep = anime
                .ru_episodes
                .iter()
                .find(|e| e.ordinal == self.current_ep)
                .or_else(|| anime.ru_episodes.first());
            let Some(ep) = ep else {
                self.player.stop();
                self.notice = Some(
                    "Нет русской озвучки AniLibria. Выберите ENG Dub или Оригинал + Сабы."
                        .to_string(),
                );
                return;
            };
            self.current_ep = ep.ordinal;
            self.eng_stream = None;
            self.sub_idx = -1;
            self.opening = ep.opening.clone();
            self.ending = ep.ending.clone();
            let avail = ep.available_qualities();
            if self.ru_quality.map(|q| !avail.contains(&q)).unwrap_or(true) {
                self.ru_quality = avail.first().copied();
            }
            if let Some(raw_url) = ep.url_for_quality(self.ru_quality) {
                let local_url = proxy.hls_url(raw_url, None, None, None);
                self.current_media_url = Some(local_url.clone());
                self.player.open(local_url, resume_sec);
                self.set_title(ctx);
                self.save_progress(false);
                if self.app_state.settings.auto_asr_dub {
                    self.start_asr_for_current(ctx);
                }
            } else {
                self.notice = Some("HLS-ссылка не найдена для этой серии.".to_string());
            }
            return;
        }

        let anilist_id = anime.meta.anilist_id;
        let want_dub = self.mode == AudioMode::EngDub;
        let ep_num = self.current_ep.max(1);
        let title_en = anime
            .meta
            .title_en
            .clone()
            .filter(|s| !s.is_empty())
            .or_else(|| anime.meta.title_romaji.clone().filter(|s| !s.is_empty()))
            .unwrap_or_else(|| anime.meta.display_title.clone());
        let title_ru = anime
            .meta
            .title_ru
            .clone()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| anime.meta.display_title.clone());
        let year = anime.meta.year;

        let Some(slug) = anime.anizone_slug.clone() else {
            let tx = self.tx.clone();
            let ctx_c = ctx.clone();
            let mode = self.mode;
            self.notice = Some("Поиск ENG/Оригинал потока (KAA / прокси)...".to_string());
            self.rt.spawn(async move {
                let stream = crate::api::eng_proxy::resolve_eng_stream(
                    anilist_id,
                    &title_en,
                    &title_ru,
                    year,
                    ep_num,
                    want_dub,
                )
                .await;
                let _ = tx.send(AppEvent::EngStreamLoaded {
                    gen,
                    stream,
                    mode,
                    resume_sec,
                });
                ctx_c.request_repaint();
            });
            return;
        };
        let ep = anime
            .eng_episodes
            .iter()
            .find(|e| e.number == self.current_ep)
            .or_else(|| anime.eng_episodes.first());
        let Some(ep) = ep else {
            self.player.stop();
            self.notice = Some("Серии AniZone не найдены.".to_string());
            return;
        };
        self.current_ep = ep.number;
        let ep_slug = ep.slug.clone();
        let mode = self.mode;
        self.set_title(ctx);

        // Instant hit from background next-episode preload!
        if let Some((ps, pe, preloaded_stream)) = self.preloaded_eng.take() {
            if ps == slug && pe == ep.number {
                let _ = self.tx.send(AppEvent::EngStreamLoaded {
                    gen,
                    stream: Ok(preloaded_stream),
                    mode,
                    resume_sec,
                });
                ctx.request_repaint();
                return;
            } else {
                self.preloaded_eng = Some((ps, pe, preloaded_stream));
            }
        }

        let tx = self.tx.clone();
        let ctx_c = ctx.clone();
        let ep_for_proxy = ep.number;
        self.rt.spawn(async move {
            let mut stream = anizone::get_stream(&slug, &ep_slug).await;
            if stream.is_err() {
                if let Ok(fallback) = crate::api::eng_proxy::resolve_eng_stream(
                    anilist_id,
                    &title_en,
                    &title_ru,
                    year,
                    ep_for_proxy,
                    want_dub,
                )
                .await
                {
                    stream = Ok(fallback);
                }
            }
            let _ = tx.send(AppEvent::EngStreamLoaded {
                gen,
                stream,
                mode,
                resume_sec,
            });
            ctx_c.request_repaint();
        });
    }

    fn pick_eng_audio_idx(stream: &EngStream, mode: AudioMode) -> (usize, Option<String>) {
        let tracks = &stream.audio_tracks;
        if tracks.is_empty() {
            return (0, None);
        }
        if mode == AudioMode::EngDub {
            if let Some(i) = tracks.iter().position(|t| {
                t.language == "en"
                    || t.language.starts_with("en-")
                    || t.name.to_lowercase().contains("english")
            }) {
                return (i, None);
            }
            let ja = tracks.iter().position(|t| {
                t.language == "ja"
                    || t.language == "jp"
                    || t.name.to_lowercase().contains("japanese")
            });
            return (
                ja.unwrap_or(0),
                Some("Для этой серии нет английского дубляжа. Включён оригинал.".to_string()),
            );
        }
        let ja = tracks.iter().position(|t| {
            t.language == "ja"
                || t.language == "jp"
                || t.name.to_lowercase().contains("japanese")
        });
        (ja.unwrap_or(0), None)
    }

    fn pick_default_sub_idx(stream: &EngStream, mode: AudioMode) -> i32 {
        let subs = &stream.subtitles;
        if subs.is_empty() {
            return -1;
        }
        if mode == AudioMode::EngSub {
            if let Some(i) = subs
                .iter()
                .position(|s| s.language.starts_with("ru") && !s.is_forced)
            {
                return i as i32;
            }
            if let Some(i) = subs
                .iter()
                .position(|s| s.language.starts_with("en") && !s.is_forced)
            {
                return i as i32;
            }
            if let Some(i) = subs.iter().position(|s| s.is_default) {
                return i as i32;
            }
            return 0;
        }
        // In ENG Dub mode: prefer English (forced or full), else first available track
        subs.iter()
            .position(|s| s.language.starts_with("en") && !s.is_forced)
            .or_else(|| subs.iter().position(|s| s.language.starts_with("en")))
            .or_else(|| subs.iter().position(|s| s.title.to_lowercase().contains("eng")))
            .map(|i| i as i32)
            .unwrap_or(0)
    }

    fn load_subtitle(&mut self, ctx: &egui::Context, idx: i32) {
        self.sub_idx = idx;
        self.sub_cues.clear();
        self.external_sub_name = None;
        if idx < 0 {
            self.sub_loading = false;
            return;
        }
        let Some(ref stream) = self.eng_stream else {
            return;
        };
        let Some(item) = stream.subtitles.get(idx as usize) else {
            return;
        };
        let url = item.url.clone();
        let referer = stream.referer.clone();
        let gen = self.stream_gen;
        self.sub_loading = true;
        let tx = self.tx.clone();
        let ctx_c = ctx.clone();
        self.rt.spawn(async move {
            let cues = anizone::fetch_subtitle_cues(&url, &referer).await;
            let _ = tx.send(AppEvent::SubtitlesLoaded {
                gen,
                sub_idx: idx,
                cues,
            });
            ctx_c.request_repaint();
        });
    }

    fn load_subtitle_secondary(&mut self, ctx: &egui::Context, idx: i32) {
        self.sub2_idx = idx;
        self.sub2_cues.clear();
        if idx < 0 {
            self.sub2_loading = false;
            return;
        }
        let Some(ref stream) = self.eng_stream else {
            return;
        };
        let Some(item) = stream.subtitles.get(idx as usize) else {
            return;
        };
        let url = item.url.clone();
        let referer = stream.referer.clone();
        let gen = self.stream_gen;
        self.sub2_loading = true;
        let tx = self.tx.clone();
        let ctx_c = ctx.clone();
        self.rt.spawn(async move {
            let cues = anizone::fetch_subtitle_cues(&url, &referer).await;
            let _ = tx.send(AppEvent::Subtitles2Loaded {
                gen,
                sub2_idx: idx,
                cues,
            });
            ctx_c.request_repaint();
        });
    }

    fn open_eng_filtered(&mut self, resume_sec: f64) {
        let Some(ref stream) = self.eng_stream else {
            return;
        };
        let Some(ref proxy) = self.proxy else {
            return;
        };
        let url = proxy.hls_url(
            &stream.master_url,
            Some(&stream.referer),
            Some(self.eng_audio_idx),
            self.eng_quality,
        );
        self.current_media_url = Some(url.clone());
        self.player.open(url, resume_sec);
    }

    fn switch_mode(&mut self, ctx: &egui::Context, new_mode: AudioMode) {
        if self.anime.is_none() || self.mode == new_mode {
            return;
        }
        let prev = self.mode;
        let cur_pos = self.player.status.lock().map(|s| s.position_sec).unwrap_or(0.0);
        self.mode = new_mode;

        if (prev == AudioMode::EngDub || prev == AudioMode::EngSub)
            && (new_mode == AudioMode::EngDub || new_mode == AudioMode::EngSub)
            && self
                .eng_stream
                .as_ref()
                .map(|s| s.audio_tracks.len() > 1)
                .unwrap_or(false)
        {
            if let Some(stream) = self.eng_stream.clone() {
                let (aidx, note) = Self::pick_eng_audio_idx(&stream, new_mode);
                let sidx = Self::pick_default_sub_idx(&stream, new_mode);
                self.eng_audio_idx = aidx;
                self.notice = note;
                self.open_eng_filtered(cur_pos);
                self.load_subtitle(ctx, sidx);
                self.save_progress(true);
                self.show_toast(format!("Режим: {}", new_mode.label()));
                return;
            }
        }

        self.load_current_stream(ctx, cur_pos);
        self.show_toast(format!("Режим: {}", new_mode.label()));
    }

    fn play_step(&mut self, ctx: &egui::Context, delta: i32) {
        let nums = self.current_episode_numbers();
        let Some(pos) = nums.iter().position(|&n| n == self.current_ep) else {
            return;
        };
        let next = pos as i32 + delta;
        if next >= 0 && (next as usize) < nums.len() {
            self.current_ep = nums[next as usize];
            self.load_current_stream(ctx, 0.0);
        }
    }

    fn set_bookmark(&mut self, status: Option<BookmarkStatus>) {
        let Some(ref anime) = self.anime else {
            return;
        };
        let key = anime.meta.history_key();
        match status {
            None => {
                self.app_state.bookmarks.retain(|b| b.key != key);
                self.show_toast("Убрано из библиотеки");
            }
            Some(st) => {
                let ep_count = anime
                    .ru_episodes
                    .len()
                    .max(anime.eng_episodes.len()) as u32;
                let item = BookmarkItem {
                    key: key.clone(),
                    mal_id: anime.meta.mal_id,
                    aniliberty_id: anime.meta.aniliberty_id,
                    anilist_id: anime.meta.anilist_id,
                    anizone_slug: anime.meta.anizone_slug.clone(),
                    title_ru: anime.meta.title_ru.clone(),
                    title_en: anime.meta.title_en.clone(),
                    title: anime.meta.display_title.clone(),
                    poster: anime.meta.poster.clone(),
                    status: st,
                    known_episodes: ep_count,
                    latest_episodes: ep_count,
                    updated_at: now_millis(),
                };
                self.app_state.bookmarks.retain(|b| b.key != key);
                self.app_state.bookmarks.insert(0, item);
                self.show_toast(format!("Библиотека: {}", st.label()));
            }
        }
        save_state(&self.app_state);
    }

    fn save_progress(&mut self, force_disk: bool) {
        if self.view != View::Watch {
            return;
        }
        let Some(ref anime) = self.anime else {
            return;
        };
        let (pos, dur) = self
            .player
            .status
            .lock()
            .map(|s| (s.position_sec, s.duration_sec))
            .unwrap_or((0.0, 0.0));
        let key = anime.meta.history_key();
        let mode_str = self.mode.as_str().to_string();

        let item = HistoryItem {
            key: key.clone(),
            mal_id: anime.meta.mal_id,
            aniliberty_id: anime.meta.aniliberty_id,
            anilist_id: anime.meta.anilist_id,
            anizone_slug: anime.meta.anizone_slug.clone(),
            title_ru: anime.meta.title_ru.clone(),
            title_en: anime.meta.title_en.clone(),
            title: anime.meta.display_title.clone(),
            poster: anime.meta.poster.clone(),
            episode: self.current_ep,
            mode: mode_str,
            time: pos.max(0.0).floor(),
            duration: dur.max(0.0).floor(),
            updated_at: now_millis(),
        };

        if !self.playing_offline || anime.meta.mal_id.is_some() || anime.meta.aniliberty_id.is_some() {
            self.app_state.history.retain(|h| h.key != key);
            self.app_state.history.insert(0, item);
            self.app_state.history.truncate(100);
        }

        // Update bookmark known episodes when user watches it
        let current_total = anime.ru_episodes.len().max(anime.eng_episodes.len()) as u32;
        if let Some(bm) = self.app_state.bookmarks.iter_mut().find(|b| b.key == key) {
            if current_total > bm.known_episodes {
                bm.known_episodes = current_total;
                bm.latest_episodes = bm.latest_episodes.max(current_total);
            }
        }

        if dur > 30.0 && pos / dur > 0.85 {
            let entry = self.app_state.watched.entry(key.clone()).or_default();
            if !entry.contains(&self.current_ep) {
                entry.push(self.current_ep);
            }
            // Trigger AniList / Shikimori progress sync once per (anime, ep)
            let sync_key = format!("{key}#{}", self.current_ep);
            if self.synced_keys.insert(sync_key) {
                let completed = current_total > 0 && self.current_ep >= current_total;
                let al_tok = self.app_state.settings.anilist_token.clone();
                let sh_tok = self.app_state.settings.shikimori_token.clone();
                let al_id = anime.meta.anilist_id;
                let mal_id = anime.meta.mal_id;
                let ep = self.current_ep;
                if (!al_tok.trim().is_empty() && al_id.is_some())
                    || (!sh_tok.trim().is_empty() && mal_id.is_some())
                {
                    let tx = self.tx.clone();
                    self.rt.spawn(async move {
                        let mut msgs = Vec::new();
                        if let (Some(id), false) = (al_id, al_tok.trim().is_empty()) {
                            if sync::sync_anilist(&al_tok, id, ep, completed).await.is_ok() {
                                msgs.push("AniList");
                            }
                        }
                        if let (Some(mid), false) = (mal_id, sh_tok.trim().is_empty()) {
                            if sync::sync_shikimori(&sh_tok, mid, ep, completed).await.is_ok() {
                                msgs.push("Shikimori");
                            }
                        }
                        if !msgs.is_empty() {
                            let _ = tx.send(AppEvent::SyncFinished(Ok(format!(
                                "Синхронизировано ({}) • Серия {ep}",
                                msgs.join(", ")
                            ))));
                        }
                    });
                }
            }
        }

        if force_disk || self.last_save.elapsed().as_secs() >= 5 {
            self.last_save = Instant::now();
            save_state(&self.app_state);
        }
    }

    fn refresh_health(&mut self, ctx: &egui::Context) {
        self.health_loading = true;
        self.cache_bytes = cache::cache_size_bytes();
        let tx = self.tx.clone();
        let ctx_c = ctx.clone();
        self.rt.spawn(async move {
            let list = catalog::check_all_health().await;
            let _ = tx.send(AppEvent::HealthLoaded(list));
            ctx_c.request_repaint();
        });
    }

    fn handle_dropped_files(&mut self, ctx: &egui::Context) {
        let dropped = ctx.input(|i| i.raw.dropped_files.clone());
        if dropped.is_empty() {
            return;
        }
        for f in dropped {
            let Some(path) = f.path else {
                continue;
            };
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_lowercase();
            if matches!(ext.as_str(), "srt" | "ass" | "ssa" | "vtt") {
                match fs::read_to_string(&path) {
                    Ok(text) => {
                        let cues = parse_subtitles(&text);
                        if cues.is_empty() {
                            self.show_toast("Файл субтитров пуст или не распознан");
                        } else {
                            let name = path
                                .file_name()
                                .map(|n| n.to_string_lossy().into_owned())
                                .unwrap_or_else(|| "external.srt".to_string());
                            self.sub_cues = cues;
                            self.sub_idx = -2;
                            self.external_sub_name = Some(name.clone());
                            self.show_toast(format!("Загружены субтитры: {name}"));
                        }
                    }
                    Err(e) => self.show_toast(format!("Ошибка чтения файла: {e}")),
                }
                break;
            }
        }
    }

    fn poll_mpris_and_discord(&mut self, ctx: &egui::Context) {
        while let Ok(cmd) = self.mpris_rx.try_recv() {
            let status = self.player.status.lock().map(|s| s.clone()).unwrap_or_default();
            match cmd {
                MprisCmd::Play => self.player.set_paused(false),
                MprisCmd::Pause => {
                    self.player.set_paused(true);
                    self.save_progress(true);
                }
                MprisCmd::PlayPause => {
                    let was = status.is_playing;
                    self.player.toggle_pause();
                    if was {
                        self.save_progress(true);
                    }
                }
                MprisCmd::Stop => self.player.stop(),
                MprisCmd::Next => self.play_step(ctx, 1),
                MprisCmd::Previous => self.play_step(ctx, -1),
                MprisCmd::SeekOffsetUs(off) => {
                    let delta = off as f64 / 1_000_000.0;
                    self.player.seek_sec((status.position_sec + delta).max(0.0));
                }
                MprisCmd::SetPositionUs(pos) => {
                    self.player.seek_sec((pos as f64 / 1_000_000.0).max(0.0));
                }
                MprisCmd::SetVolume(vol) => {
                    let v = vol.clamp(0.0, 2.0) as f32;
                    self.app_state.settings.volume = v;
                    self.player.set_volume(v as f64);
                }
                MprisCmd::SetRate(r) => {
                    let clamped = r.clamp(0.25, 4.0);
                    self.playback_rate = clamped;
                    self.player.set_rate(clamped);
                }
            }
        }

        if self.last_integration_sync.elapsed().as_millis() < 600 {
            return;
        }
        self.last_integration_sync = Instant::now();

        let status = self.player.status.lock().map(|s| s.clone()).unwrap_or_default();
        let ep_nums = self.current_episode_numbers();
        let cur_idx = ep_nums.iter().position(|&n| n == self.current_ep);
        let can_prev = cur_idx.map(|i| i > 0).unwrap_or(false);
        let can_next = cur_idx.map(|i| i + 1 < ep_nums.len()).unwrap_or(false);

        if let Some(ref srv) = self.mpris {
            let ms = if self.view == View::Watch && self.anime.is_some() && status.has_media {
                let a = self.anime.as_ref().unwrap();
                MprisState {
                    playback_status: if status.is_playing {
                        "Playing".to_string()
                    } else {
                        "Paused".to_string()
                    },
                    title: format!("{} • Серия {}", a.meta.display_title, self.current_ep),
                    album: self.mode.label().to_string(),
                    art_url: a.meta.poster.clone().unwrap_or_default(),
                    length_us: (status.duration_sec * 1_000_000.0) as i64,
                    position_us: (status.position_sec * 1_000_000.0) as i64,
                    volume: self.app_state.settings.volume as f64,
                    rate: self.playback_rate,
                    can_next,
                    can_prev,
                }
            } else {
                MprisState::default()
            };
            srv.update(ms);
        }

        if self.app_state.settings.discord_rpc {
            let presence = if self.view == View::Watch {
                self.anime.as_ref().map(|a| {
                    let st_label = if status.is_playing {
                        format!("Серия {} · {}", self.current_ep, self.mode.label())
                    } else {
                        format!("Пауза · Серия {}", self.current_ep)
                    };
                    DiscordPresence {
                        details: format!("Смотрит {}", truncate_chars(&a.meta.display_title, 48)),
                        state: st_label,
                        start_epoch: None,
                        end_epoch: None,
                    }
                })
            } else {
                None
            };
            self.discord.set_presence(presence);
        }
    }

    fn drain_events(&mut self, ctx: &egui::Context) {
        // Poll ASR dubtitle events (live streaming cues while watching)
        let mut asr_toasts = Vec::new();
        while let Ok(ev) = self.asr.rx.try_recv() {
            match ev {
                AsrEvent::Status { job_id, text, pct } => {
                    if job_id == self.asr_job_id {
                        self.asr_status = text;
                        self.asr_pct = pct;
                    }
                }
                AsrEvent::Cue { job_id, cue } => {
                    if job_id == self.asr_job_id && self.sub_idx == -3 {
                        let insert_pos = self
                            .sub_cues
                            .binary_search_by_key(&cue.start_ms, |c| c.start_ms)
                            .unwrap_or_else(|p| p);
                        self.sub_cues.insert(insert_pos, cue);
                    }
                }
                AsrEvent::Done { job_id, count, device } => {
                    if job_id == self.asr_job_id {
                        self.asr_running = false;
                        self.asr_pct = 100.0;
                        self.asr_device = device.clone();
                        self.asr_status = format!("Готово ({count} фраз · {device})");
                        asr_toasts.push(format!("Сабы из озвучки готовы ({count} фраз · {device})"));
                    }
                }
                AsrEvent::Error { job_id, message } => {
                    if job_id == self.asr_job_id {
                        self.asr_running = false;
                        self.asr_status = message.clone();
                        asr_toasts.push(format!("ASR: {message}"));
                    }
                }
            }
        }
        for t in asr_toasts {
            self.show_toast(t);
        }

        // Poll download progress updates
        let mut dl_dirty = false;
        let mut dl_toasts = Vec::new();
        while let Ok(p) = self.downloader.rx.try_recv() {
            if let Some(item) = self.app_state.downloads.iter_mut().find(|d| d.id == p.id) {
                let prev_status = item.status;
                item.status = p.status;
                item.progress_pct = p.progress_pct;
                item.downloaded_bytes = p.downloaded_bytes;
                if p.subtitle_path.is_some() {
                    item.subtitle_path = p.subtitle_path;
                }
                item.error = p.error;
                if prev_status != p.status {
                    dl_dirty = true;
                    if p.status == DownloadStatus::Completed {
                        dl_toasts.push(format!("Скачано: {} • Серия {}", item.title, item.episode));
                    } else if p.status == DownloadStatus::Failed {
                        if let Some(ref e) = item.error {
                            if e != "Отменено" {
                                dl_toasts.push(format!("Ошибка загрузки: {e}"));
                            }
                        }
                    }
                }
            }
        }
        if dl_dirty {
            save_state(&self.app_state);
        }
        for t in dl_toasts {
            self.show_toast(t);
        }

        // Poll incoming LAN sync payloads pushed by Android / another PC
        let mut incoming_sync: Option<lan_sync::SyncPayload> = None;
        if let Some(ref mut srv) = self.lan_sync {
            while let Ok(merged) = srv.incoming_rx.try_recv() {
                incoming_sync = Some(merged);
            }
        }
        if let Some(merged) = incoming_sync {
            lan_sync::apply_payload_to_state(&mut self.app_state, merged);
            self.rebuild_vocab_keys();
            save_state(&self.app_state);
            self.show_toast("Синхронизировано по локальной сети");
        }

        while let Ok(ev) = self.rx.try_recv() {
            match ev {
                AppEvent::HomeLoaded(feed) => {
                    if !feed.latest_ru.is_empty() || self.home.latest_ru.is_empty() {
                        self.home.latest_ru = feed.latest_ru;
                    }
                    if !feed.trending.is_empty() || self.home.trending.is_empty() {
                        self.home.trending = feed.trending;
                    }
                    self.home_loading = false;
                }
                AppEvent::SearchLoaded(q, results) => {
                    if q == self.search_query {
                        self.search_results = results;
                        self.search_loading = false;
                    }
                }
                AppEvent::RandomLoaded(res) => {
                    self.random_loading = false;
                    match res {
                        Ok(card) => self.open_anime(ctx, card, None, None, 0.0),
                        Err(e) => self.show_toast(format!("Не удалось выбрать: {e}")),
                    }
                }
                AppEvent::GenresLoaded(gs) => self.genres = gs,
                AppEvent::CatalogLoaded(res) => {
                    self.catalog_loading = false;
                    match res {
                        Ok(page) => self.catalog_page = page,
                        Err(e) => self.catalog_error = Some(e),
                    }
                }
                AppEvent::BookmarkUpdates(updates) => {
                    self.checking_updates = false;
                    let mut found_new = 0u32;
                    for (key, latest) in updates {
                        if let Some(bm) = self.app_state.bookmarks.iter_mut().find(|b| b.key == key) {
                            if latest > bm.latest_episodes {
                                if latest > bm.known_episodes {
                                    found_new += 1;
                                }
                                bm.latest_episodes = latest;
                            }
                        }
                    }
                    if found_new > 0 {
                        save_state(&self.app_state);
                        self.show_toast(format!("Новые серии доступны: {found_new}"));
                    }
                }
                AppEvent::RelatedLoaded { key, items } => {
                    if self.anime.as_ref().map(|a| a.meta.history_key()).as_deref() == Some(&key) {
                        self.related = items;
                        self.related_loading = false;
                    }
                }
                AppEvent::AnimeResolved {
                    anime,
                    wanted_mode,
                    wanted_ep,
                    resume_sec,
                } => {
                    self.resolving = false;
                    let pref = wanted_mode.unwrap_or(self.app_state.settings.default_mode);
                    self.mode = if pref == AudioMode::RuDub && !anime.ru_episodes.is_empty() {
                        AudioMode::RuDub
                    } else if (pref == AudioMode::EngDub || pref == AudioMode::EngSub)
                        && !anime.eng_episodes.is_empty()
                    {
                        pref
                    } else if !anime.ru_episodes.is_empty() {
                        AudioMode::RuDub
                    } else if !anime.eng_episodes.is_empty() {
                        if pref == AudioMode::EngSub {
                            AudioMode::EngSub
                        } else {
                            AudioMode::EngDub
                        }
                    } else {
                        pref
                    };

                    let ep_num = wanted_ep.unwrap_or_else(|| match self.mode {
                        AudioMode::RuDub => anime.ru_episodes.first().map(|e| e.ordinal).unwrap_or(1),
                        AudioMode::EngDub | AudioMode::EngSub => {
                            anime.eng_episodes.first().map(|e| e.number).unwrap_or(1)
                        }
                    });
                    self.current_ep = ep_num;

                    // Load related seasons / recommendations in background
                    let r_key = anime.meta.history_key();
                    let lid = anime.meta.aniliberty_id;
                    let alid = anime.meta.anilist_id;
                    let mid = anime.meta.mal_id;
                    self.related.clear();
                    self.related_loading = true;
                    let tx_r = self.tx.clone();
                    let ctx_r = ctx.clone();
                    self.rt.spawn(async move {
                        let items = catalog::get_related_anime(lid, alid, mid).await;
                        let _ = tx_r.send(AppEvent::RelatedLoaded { key: r_key, items });
                        ctx_r.request_repaint();
                    });

                    self.anime = Some(anime);
                    self.load_current_stream(ctx, resume_sec);
                }
                AppEvent::EngStreamLoaded {
                    gen,
                    stream,
                    mode,
                    resume_sec,
                } => {
                    if gen != self.stream_gen {
                        continue;
                    }
                    match stream {
                        Ok(st) => {
                            let (aidx, note) = Self::pick_eng_audio_idx(&st, mode);
                            let sidx = Self::pick_default_sub_idx(&st, mode);
                            if let Some(q) = self.eng_quality {
                                if !st.qualities.contains(&q) {
                                    self.eng_quality = None;
                                }
                            }
                            self.eng_audio_idx = aidx;
                            self.notice = note;
                            self.opening = st.opening.clone();
                            self.ending = st.ending.clone();
                            self.eng_stream = Some(st);
                            self.open_eng_filtered(resume_sec);
                            if sidx >= 0 {
                                self.load_subtitle(ctx, sidx);
                            } else if self.app_state.settings.auto_asr_dub && mode == AudioMode::EngDub {
                                self.start_asr_for_current(ctx);
                            } else {
                                self.load_subtitle(ctx, -1);
                            }
                            self.save_progress(false);
                        }
                        Err(err) => {
                            self.player.stop();
                            self.notice = Some(format!("Ошибка AniZone: {err}"));
                        }
                    }
                }
                AppEvent::SubtitlesLoaded { gen, sub_idx, cues } => {
                    if gen != self.stream_gen || sub_idx != self.sub_idx {
                        continue;
                    }
                    self.sub_loading = false;
                    match cues {
                        Ok(list) => self.sub_cues = list,
                        Err(err) => {
                            self.notice = Some(format!("Не удалось загрузить субтитры: {err}"));
                        }
                    }
                }
                AppEvent::Subtitles2Loaded { gen, sub2_idx, cues } => {
                    if gen != self.stream_gen || sub2_idx != self.sub2_idx {
                        continue;
                    }
                    self.sub2_loading = false;
                    match cues {
                        Ok(list) => self.sub2_cues = list,
                        Err(err) => {
                            self.show_toast(format!("2-е сабы: {err}"));
                        }
                    }
                }
                AppEvent::HealthLoaded(list) => {
                    self.health = list;
                    self.health_loading = false;
                }
                AppEvent::ScreenshotSaved(res) => match res {
                    Ok(path) => {
                        let name = Path::new(&path)
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or(path);
                        self.show_toast(format!("Скриншот сохранён: {name}"));
                    }
                    Err(e) => self.show_toast(format!("Ошибка скриншота: {e}")),
                },
                AppEvent::TokenVerified { service, result } => {
                    let msg = match result {
                        Ok(user) => format!("Подключено: {user}"),
                        Err(e) => format!("Ошибка: {e}"),
                    };
                    if service == "anilist" {
                        self.anilist_status = msg;
                    } else {
                        self.shikimori_status = msg;
                    }
                }
                AppEvent::SyncFinished(res) => match res {
                    Ok(m) => self.show_toast(m),
                    Err(e) => self.show_toast(e),
                },
                AppEvent::PrefetchAsrReady {
                    key,
                    source,
                    lang,
                    model,
                    cache_path,
                } => {
                    if !self.asr_running
                        && self.asr_prefetched_key.as_deref() == Some(key.as_str())
                    {
                        self.asr.prefetch(source, lang, model, cache_path);
                    }
                }
                AppEvent::NextStreamPreloaded { slug, ep, stream } => {
                    self.preload_inflight_ep = None;
                    self.preloaded_eng = Some((slug, ep, stream));
                }
                AppEvent::LanPeersFound(peers) => {
                    self.lan_scanning = false;
                    if peers.is_empty() {
                        self.show_toast("Устройства AniPlayer в сети не найдены");
                    } else {
                        self.show_toast(format!("Найдено устройств: {}", peers.len()));
                    }
                    self.lan_peers = peers;
                }
                AppEvent::LanSyncDone(res) => match res {
                    Ok(merged) => {
                        lan_sync::apply_payload_to_state(&mut self.app_state, merged);
                        self.rebuild_vocab_keys();
                        save_state(&self.app_state);
                        if let Some(ref srv) = self.lan_sync {
                            srv.update_snapshot(&self.app_state);
                        }
                        self.show_toast("Синхронизация завершена");
                    }
                    Err(err) => {
                        self.show_toast(err);
                    }
                },
                AppEvent::SeasonEpStreamReady {
                    item,
                    stream,
                    mode,
                    quality,
                } => {
                    if let Some(ref proxy) = self.proxy {
                        let (aidx, _) = Self::pick_eng_audio_idx(&stream, mode);
                        let sidx = Self::pick_default_sub_idx(&stream, mode);
                        let hls = proxy.hls_url(
                            &stream.master_url,
                            Some(&stream.referer),
                            Some(aidx),
                            quality,
                        );
                        let sub = if sidx >= 0 {
                            stream.subtitles.get(sidx as usize).map(|s| s.url.clone())
                        } else {
                            None
                        };
                        self.downloader.start_download(
                            item,
                            hls,
                            sub,
                            Some(stream.referer),
                            ctx.clone(),
                        );
                    }
                }
            }
        }
    }

    fn upload_video_frame(&mut self, ctx: &egui::Context) {
        if let Ok(frame) = self.player.frame.lock() {
            if frame.frame_id != self.last_frame_id && frame.width > 0 && frame.height > 0 {
                self.last_frame_id = frame.frame_id;
                let expected = frame.width * frame.height * 4;
                if frame.rgba.len() >= expected {
                    let use_gl = (self.app_state.settings.enhance_preset != EnhancePreset::Off
                        || self.app_state.settings.frame_gen != FrameGenMode::Off)
                        && !self.enhancer.has_failed();
                    if use_gl {
                        self.enhancer.update_frame(
                            frame.frame_id,
                            frame.width,
                            frame.height,
                            &frame.rgba[..expected],
                        );
                    } else {
                        let img = ColorImage::from_rgba_unmultiplied(
                            [frame.width, frame.height],
                            &frame.rgba[..expected],
                        );
                        if let Some(ref mut tex) = self.video_tex {
                            tex.set(img, TextureOptions::LINEAR);
                        } else {
                            self.video_tex =
                                Some(ctx.load_texture("video_frame", img, TextureOptions::LINEAR));
                        }
                    }
                }
            }
        }
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.modifiers.ctrl && i.key_pressed(Key::Q)) {
            self.save_progress(true);
            ctx.send_viewport_cmd(ViewportCommand::Close);
            return;
        }
        if ctx.input(|i| i.modifiers.ctrl && i.key_pressed(Key::F)) {
            if self.fullscreen {
                self.set_fullscreen(ctx, false);
            }
            self.focus_search = true;
            return;
        }
        if ctx.input(|i| i.key_pressed(Key::F11)) {
            self.set_fullscreen(ctx, !self.fullscreen);
            return;
        }
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            if self.show_player_menu {
                self.show_player_menu = false;
            } else if self.show_settings {
                self.show_settings = false;
            } else if self.mini_player {
                self.set_mini_player(ctx, false);
            } else if self.fullscreen {
                self.set_fullscreen(ctx, false);
            }
            return;
        }

        if self.view != View::Watch || ctx.wants_keyboard_input() {
            return;
        }
        let pos = self.player.status.lock().map(|s| s.position_sec).unwrap_or(0.0);
        let mut take_shot = false;
        let mut center_msg: Option<String> = None;
        ctx.input(|i| {
            if i.key_pressed(Key::Space) || i.key_pressed(Key::K) {
                let was_playing = self.player.status.lock().map(|s| s.is_playing).unwrap_or(false);
                self.player.toggle_pause();
                self.paused_by_unfocus = false;
                if was_playing {
                    self.save_progress(true);
                    center_msg = Some("⏸ Пауза".to_string());
                } else {
                    center_msg = Some("▶ Пуск".to_string());
                }
                self.last_mouse_move = Instant::now();
            } else if i.key_pressed(Key::ArrowLeft) {
                self.player.seek_sec((pos - 5.0).max(0.0));
                center_msg = Some("-5с".to_string());
                self.last_mouse_move = Instant::now();
            } else if i.key_pressed(Key::ArrowRight) {
                self.player.seek_sec(pos + 5.0);
                center_msg = Some("+5с".to_string());
                self.last_mouse_move = Instant::now();
            } else if i.key_pressed(Key::J) {
                self.player.seek_sec((pos - 10.0).max(0.0));
                center_msg = Some("-10с".to_string());
                self.last_mouse_move = Instant::now();
            } else if i.key_pressed(Key::L) {
                self.player.seek_sec(pos + 10.0);
                center_msg = Some("+10с".to_string());
                self.last_mouse_move = Instant::now();
            } else if i.key_pressed(Key::M) {
                self.muted = !self.muted;
                self.player.set_mute(self.muted);
                center_msg = Some(if self.muted {
                    "Без звука".to_string()
                } else {
                    format!("Звук {}%", (self.app_state.settings.volume * 100.0).round() as i32)
                });
            } else if i.key_pressed(Key::F) {
                self.set_fullscreen(ctx, !self.fullscreen);
            } else if i.key_pressed(Key::P) {
                self.set_mini_player(ctx, !self.mini_player);
            } else if i.key_pressed(Key::S) {
                take_shot = true;
            } else if i.key_pressed(Key::OpenBracket) {
                self.sub_offset_ms -= 500;
                self.show_toast(format!("Сдвиг сабов: {:+.1}с", self.sub_offset_ms as f32 / 1000.0));
            } else if i.key_pressed(Key::CloseBracket) {
                self.sub_offset_ms += 500;
                self.show_toast(format!("Сдвиг сабов: {:+.1}с", self.sub_offset_ms as f32 / 1000.0));
            } else if i.key_pressed(Key::Backslash) {
                self.sub_offset_ms = 0;
                self.show_toast("Сдвиг сабов сброшен (0.0с)");
            }
        });
        if let Some(m) = center_msg {
            self.trigger_center_osd(m);
        }
        if take_shot {
            self.take_screenshot(ctx);
        }
    }

    fn draw_sidebar(&mut self, ctx: &egui::Context) {
        let pal = Palette::for_theme(self.app_state.settings.theme);
        let new_ep_count = self
            .app_state
            .bookmarks
            .iter()
            .filter(|b| b.has_new_episode())
            .count();
        let active_dl_count = self
            .app_state
            .downloads
            .iter()
            .filter(|d| d.status == DownloadStatus::Downloading || d.status == DownloadStatus::Queued)
            .count();
        let vocab_now = now_millis();
        let due_vocab = self
            .app_state
            .vocab
            .iter()
            .filter(|w| w.due_at <= vocab_now)
            .count();

        let mut next_view: Option<View> = None;
        let mut resume_hist: Option<HistoryItem> = None;
        let mut open_settings = false;
        let mut toggle_pin = false;

        egui::SidePanel::left("nav_sidebar")
            .exact_width(224.0)
            .resizable(false)
            .frame(
                egui::Frame::NONE
                    .fill(pal.topbar)
                    .stroke(Stroke::NONE)
                    .inner_margin(Margin::symmetric(14, 16)),
            )
            .show(ctx, |ui| {
                // Crisp 1px vertical hairline on right edge of sidebar
                let panel_rect = ui.max_rect().expand2(Vec2::new(14.0, 16.0));
                ui.painter().line_segment(
                    [
                        Pos2::new(panel_rect.right(), panel_rect.top()),
                        Pos2::new(panel_rect.right(), panel_rect.bottom()),
                    ],
                    Stroke::new(1.0_f32, pal.border),
                );

                // Top brand lockup (crisp geometric mark, no glow or redundant subtitle — U3, U17)
                let (brand_rect, brand_resp) =
                    ui.allocate_exact_size(Vec2::new(ui.available_width(), 36.0), Sense::click());
                let brand_hov = brand_resp.hovered();
                if brand_hov {
                    ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                let bh_t = ctx.animate_bool_with_time(brand_resp.id, brand_hov, 0.14_f32);
                let icon_rect = Rect::from_min_size(
                    Pos2::new(brand_rect.left() + 2.0, brand_rect.center().y - 14.0),
                    Vec2::new(28.0, 28.0),
                );
                ui.painter().rect_filled(
                    icon_rect,
                    CornerRadius::same(4),
                    theme::blend_color(pal.accent, pal.accent_hover, bh_t),
                );
                icons::draw_play(ui.painter(), icon_rect, pal.accent_fg);
                ui.painter().text(
                    Pos2::new(icon_rect.right() + 10.0, brand_rect.center().y),
                    Align2::LEFT_CENTER,
                    "AniPlayer",
                    font_bold(16.5),
                    pal.text,
                );
                if brand_resp.clicked() {
                    next_view = Some(View::Home);
                }

                ui.add_space(16.0);

                // Group 1: Discover (no decorative uppercase eyebrow — U1)
                if sidebar_nav_item(ui, "Главная", None, None, self.view == View::Home, pal, icons::draw_home) {
                    next_view = Some(View::Home);
                }
                if sidebar_nav_item(ui, "Каталог", None, None, self.view == View::Catalog, pal, icons::draw_compass) {
                    next_view = Some(View::Catalog);
                }

                ui.add_space(16.0);
                let lib_b = (new_ep_count > 0).then(|| new_ep_count.to_string());
                if sidebar_nav_item(
                    ui,
                    "Библиотека",
                    lib_b.as_deref(),
                    (new_ep_count > 0).then_some(pal.accent),
                    self.view == View::Library,
                    pal,
                    icons::draw_bookmark,
                ) {
                    next_view = Some(View::Library);
                }
                let hist_b = (!self.app_state.history.is_empty())
                    .then(|| self.app_state.history.len().to_string());
                if sidebar_nav_item(
                    ui,
                    "История",
                    hist_b.as_deref(),
                    None,
                    self.view == View::History,
                    pal,
                    icons::draw_clock,
                ) {
                    next_view = Some(View::History);
                }
                let dl_b = (active_dl_count > 0).then(|| active_dl_count.to_string());
                if sidebar_nav_item(
                    ui,
                    "Загрузки",
                    dl_b.as_deref(),
                    (active_dl_count > 0).then_some(pal.accent),
                    self.view == View::Downloads,
                    pal,
                    icons::draw_download,
                ) {
                    next_view = Some(View::Downloads);
                }

                ui.add_space(16.0);
                let vocab_b = if due_vocab > 0 {
                    Some(due_vocab.to_string())
                } else if !self.app_state.vocab.is_empty() {
                    Some(self.app_state.vocab.len().to_string())
                } else {
                    None
                };
                if sidebar_nav_item(
                    ui,
                    "Обучение",
                    vocab_b.as_deref(),
                    (due_vocab > 0).then_some(pal.warning),
                    self.view == View::Vocab,
                    pal,
                    icons::draw_book,
                ) {
                    next_view = Some(View::Vocab);
                }

                // Bottom pinned section: Settings + Mini Now-Playing / Quick Resume card
                ui.with_layout(Layout::bottom_up(Align::LEFT), |ui| {
                    ui.spacing_mut().item_spacing.y = 10.0;

                    // Settings & Pin utility row
                    ui.horizontal(|ui| {
                        let pin_on = self.app_state.settings.always_on_top;
                        let set_w = (ui.available_width() - 40.0).max(110.0);
                        let (srect, sresp) =
                            ui.allocate_exact_size(Vec2::new(set_w, 34.0), Sense::click());
                        let shov = sresp.hovered();
                        if shov {
                            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                        }
                        ui.painter().rect(
                            srect,
                            CornerRadius::same(4),
                            if shov { pal.surface_2 } else { pal.surface },
                            Stroke::new(1.0_f32, if shov { pal.border_strong } else { pal.border }),
                            StrokeKind::Inside,
                        );
                        let ir = Rect::from_min_size(
                            Pos2::new(srect.left() + 8.0, srect.center().y - 10.0),
                            Vec2::new(20.0, 20.0),
                        );
                        icons::draw_settings(ui.painter(), ir, if shov { pal.text } else { pal.muted });
                        ui.painter().text(
                            Pos2::new(ir.right() + 7.0, srect.center().y),
                            Align2::LEFT_CENTER,
                            "Настройки",
                            font_medium(12.5),
                            if shov { pal.text } else { pal.muted },
                        );
                        if !self.health.is_empty() {
                            let all_ok = self.health.iter().all(|h| h.ok);
                            let any_ok = self.health.iter().any(|h| h.ok);
                            let dot_c = if all_ok {
                                pal.success
                            } else if any_ok {
                                pal.warning
                            } else {
                                pal.bad_red
                            };
                            ui.painter().circle_filled(
                                Pos2::new(srect.right() - 12.0, srect.center().y),
                                3.5_f32,
                                dot_c,
                            );
                        }
                        if sresp.clicked() {
                            open_settings = true;
                        }

                        if icons::icon_button(
                            ui,
                            Vec2::new(34.0, 34.0),
                            true,
                            if pin_on { "Открепить окно" } else { "Поверх всех окон" },
                            |p, r, c| icons::draw_pin(p, r, if pin_on { pal.accent } else { c }, pin_on),
                        )
                        .clicked()
                        {
                            toggle_pin = true;
                        }
                    });

                    // Quick Resume / Now Playing mini-card
                    if self.view != View::Watch {
                        if let Some(ref active_anime) = self.anime {
                            let is_playing = self
                                .player
                                .status
                                .lock()
                                .map(|s| s.is_playing)
                                .unwrap_or(false);
                            let w = ui.available_width();
                            let (crect, chov_resp) =
                                ui.allocate_exact_size(Vec2::new(w, 66.0), Sense::hover());
                            let play_btn_rect = Rect::from_min_size(
                                Pos2::new(crect.right() - 32.0, crect.center().y - 13.0),
                                Vec2::new(26.0, 26.0),
                            );
                            let play_resp = ui.interact(
                                play_btn_rect,
                                ui.id().with("sb_now_play_toggle"),
                                Sense::click(),
                            );
                            let cresp = ui.interact(crect, ui.id().with("sb_now_play_card"), Sense::click());
                            let chov = chov_resp.hovered() || cresp.hovered() || play_resp.hovered();
                            if chov {
                                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                            }
                            let h_t = ctx.animate_bool_with_time(cresp.id, chov, 0.13_f32);
                            ui.painter().rect(
                                crect,
                                CornerRadius::same(4),
                                theme::blend_color(pal.surface, pal.surface_2, h_t),
                                Stroke::new(1.0_f32, theme::blend_color(pal.border, pal.border_strong, h_t)),
                                StrokeKind::Inside,
                            );
                            let pr = Rect::from_min_size(crect.min + Vec2::new(8.0, 8.0), Vec2::new(36.0, 50.0));
                            if let Some(ref p) = active_anime.meta.poster {
                                if let Some(tex) = self.images.get(p) {
                                    paint_cover_image(ui, tex, pr, CornerRadius::same(2));
                                } else {
                                    ui.painter().rect_filled(pr, CornerRadius::same(2), pal.surface_2);
                                }
                            } else {
                                ui.painter().rect_filled(pr, CornerRadius::same(2), pal.surface_2);
                            }
                            let tx = pr.right() + 9.0;
                            ui.painter().text(
                                Pos2::new(tx, crect.top() + 24.0),
                                Align2::LEFT_CENTER,
                                truncate_chars(&active_anime.meta.display_title, 13),
                                font_medium(12.0),
                                pal.text,
                            );
                            ui.painter().text(
                                Pos2::new(tx, crect.top() + 42.0),
                                Align2::LEFT_CENTER,
                                format!("Серия {}", self.current_ep),
                                FontId::proportional(11.0),
                                pal.muted,
                            );
                            // Quick Play/Pause square button directly on mini-card
                            let p_bg = if play_resp.hovered() {
                                pal.accent_hover
                            } else {
                                pal.accent
                            };
                            ui.painter().rect_filled(play_btn_rect, CornerRadius::same(4), p_bg);
                            if is_playing {
                                icons::draw_pause(ui.painter(), play_btn_rect.shrink(3.0), pal.accent_fg);
                            } else {
                                icons::draw_play(
                                    ui.painter(),
                                    Rect::from_center_size(play_btn_rect.center() + Vec2::new(1.0, 0.0), Vec2::splat(20.0)),
                                    pal.accent_fg,
                                );
                            }
                            if play_resp.clicked() {
                                self.player.toggle_pause();
                            } else if cresp.clicked() && !play_resp.hovered() {
                                next_view = Some(View::Watch);
                            }
                        } else if let Some(top_h) = self.app_state.history.first().cloned() {
                            let w = ui.available_width();
                            let (crect, cresp) =
                                ui.allocate_exact_size(Vec2::new(w, 68.0), Sense::click());
                            let chov = cresp.hovered();
                            if chov {
                                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                            }
                            ui.painter().rect(
                                crect,
                                CornerRadius::same(4),
                                if chov { pal.surface_2 } else { pal.surface },
                                Stroke::new(1.0_f32, if chov { pal.border_strong } else { pal.border }),
                                StrokeKind::Inside,
                            );
                            let pr = Rect::from_min_size(crect.min + Vec2::new(8.0, 8.0), Vec2::new(36.0, 50.0));
                            if let Some(ref p) = top_h.poster {
                                if let Some(tex) = self.images.get(p) {
                                    paint_cover_image(ui, tex, pr, CornerRadius::same(2));
                                } else {
                                    ui.painter().rect_filled(pr, CornerRadius::same(2), pal.surface_2);
                                }
                            } else {
                                ui.painter().rect_filled(pr, CornerRadius::same(2), pal.surface_2);
                            }
                            let tx = pr.right() + 9.0;
                            ui.painter().text(
                                Pos2::new(tx, crect.top() + 24.0),
                                Align2::LEFT_CENTER,
                                truncate_chars(&top_h.title, 15),
                                font_medium(12.0),
                                pal.text,
                            );
                            ui.painter().text(
                                Pos2::new(tx, crect.top() + 42.0),
                                Align2::LEFT_CENTER,
                                format!("Серия {} · {}", top_h.episode, format_time(top_h.time)),
                                FontId::proportional(10.5),
                                pal.muted,
                            );
                            let pct = if top_h.duration > 0.0 {
                                (top_h.time / top_h.duration).clamp(0.0, 1.0) as f32
                            } else {
                                0.0
                            };
                            let bar = Rect::from_min_max(
                                Pos2::new(crect.left() + 8.0, crect.bottom() - 4.0),
                                Pos2::new(crect.right() - 8.0, crect.bottom() - 2.0),
                            );
                            ui.painter().rect_filled(bar, CornerRadius::same(1), pal.surface_3);
                            if pct > 0.0 {
                                ui.painter().rect_filled(
                                    Rect::from_min_size(bar.min, Vec2::new(bar.width() * pct, bar.height())),
                                    CornerRadius::same(1),
                                    pal.accent,
                                );
                            }
                            if cresp.clicked() {
                                resume_hist = Some(top_h);
                            }
                        }
                    }
                });
            });

        if let Some(v) = next_view {
            self.switch_view(ctx, v);
        }
        if let Some(item) = resume_hist {
            let card = CatalogCard {
                mal_id: item.mal_id,
                aniliberty_id: item.aniliberty_id,
                anilist_id: item.anilist_id,
                anizone_slug: item.anizone_slug.clone(),
                title_ru: item.title_ru.clone(),
                title_en: item.title_en.clone(),
                poster: item.poster.clone(),
                ..Default::default()
            };
            self.open_anime(
                ctx,
                card,
                Some(item.parsed_mode()),
                Some(item.episode),
                item.time,
            );
        }
        if open_settings {
            self.show_settings = true;
            self.refresh_health(ctx);
        }
        if toggle_pin {
            self.toggle_always_on_top(ctx);
        }
    }

    fn draw_topbar(&mut self, ctx: &egui::Context) {
        let pal = Palette::for_theme(self.app_state.settings.theme);

        egui::TopBottomPanel::top("topbar")
            .exact_height(56.0)
            .frame(
                egui::Frame::NONE
                    .fill(pal.bg)
                    .stroke(Stroke::NONE)
                    .inner_margin(Margin::symmetric(24, 11)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;

                    // Crisp flat search bar (4px radius, no outer glow — U17)
                    let search_w = (ui.available_width() - 265.0).clamp(180.0, 420.0);
                    let focus_t = ctx.animate_bool_with_time(
                        ui.id().with("topbar_search_focus"),
                        self.search_focused,
                        0.14_f32,
                    );
                    let search_border = theme::blend_color(pal.border, pal.border_strong, focus_t);
                    let search_fill = theme::blend_color(pal.surface, pal.surface_2, focus_t * 0.55);
                    egui::Frame::NONE
                        .fill(search_fill)
                        .stroke(Stroke::new(1.0_f32, search_border))
                        .corner_radius(CornerRadius::same(4))
                        .inner_margin(Margin::symmetric(10, 5))
                        .show(ui, |ui| {
                            ui.set_width(search_w);
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 7.0;
                                let (sr, _) = ui.allocate_exact_size(Vec2::new(16.0, 16.0), Sense::hover());
                                icons::draw_search(
                                    ui.painter(),
                                    sr,
                                    theme::blend_color(pal.muted, pal.text, focus_t),
                                );
                                let right_reserve = if self.search_input.is_empty() { 70.0 } else { 32.0 };
                                let text_w = (search_w - right_reserve).max(70.0);
                                let edit = egui::TextEdit::singleline(&mut self.search_input)
                                    .frame(false)
                                    .font(FontId::proportional(13.0))
                                    .hint_text("Поиск аниме (RU / ENG)...")
                                    .desired_width(text_w);
                                let resp = ui.add(edit);
                                if self.focus_search {
                                    resp.request_focus();
                                    self.focus_search = false;
                                }
                                self.search_focused = resp.has_focus();
                                if (resp.has_focus() || resp.lost_focus())
                                    && ui.input(|i| i.key_pressed(Key::Enter))
                                {
                                    self.start_search(ctx);
                                }
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if self.search_input.is_empty() {
                                        egui::Frame::NONE
                                            .fill(pal.surface_2)
                                            .stroke(Stroke::new(1.0_f32, pal.border))
                                            .corner_radius(CornerRadius::same(3))
                                            .inner_margin(Margin::symmetric(5, 1))
                                            .show(ui, |ui| {
                                                ui.label(
                                                    RichText::new("Ctrl+F")
                                                        .font(font_medium(10.0))
                                                        .color(pal.muted),
                                                );
                                            });
                                    } else {
                                        let clr_resp = ui.add(
                                            egui::Label::new(
                                                RichText::new("✕").size(12.0).color(pal.muted),
                                            )
                                            .sense(Sense::click()),
                                        );
                                        if clr_resp.hovered() {
                                            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                                        }
                                        if clr_resp.clicked() {
                                            self.search_input.clear();
                                            if self.view == View::Search {
                                                self.switch_view(ctx, View::Home);
                                            }
                                        }
                                    }
                                });
                            });
                        });

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;

                        // "Мне повезёт" button (crisp 4px radius)
                        let (rrect, rresp) =
                            ui.allocate_exact_size(Vec2::new(132.0, 32.0), Sense::click());
                        let rhov = rresp.hovered();
                        if rhov {
                            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                        }
                        let rh_t = ctx.animate_bool_with_time(rresp.id, rhov, 0.14_f32);
                        ui.painter().rect(
                            rrect,
                            CornerRadius::same(4),
                            theme::blend_color(pal.surface, pal.surface_2, rh_t),
                            Stroke::new(1.0_f32, theme::blend_color(pal.border, pal.border_strong, rh_t)),
                            StrokeKind::Inside,
                        );
                        let rfg = theme::blend_color(pal.muted, pal.text, rh_t);
                        icons::draw_dice(
                            ui.painter(),
                            Rect::from_min_size(Pos2::new(rrect.left() + 8.0, rrect.center().y - 10.0), Vec2::new(20.0, 20.0)),
                            rfg,
                        );
                        ui.painter().text(
                            Pos2::new(rrect.left() + 34.0, rrect.center().y),
                            Align2::LEFT_CENTER,
                            if self.random_loading { "Поиск..." } else { "Мне повезёт" },
                            font_medium(12.5),
                            rfg,
                        );
                        if rresp.clicked() {
                            self.open_random_anime(ctx);
                        }
                    });
                });
            });
    }

    fn draw_poster_card(
        &mut self,
        ctx: &egui::Context,
        ui: &mut Ui,
        card: &CatalogCard,
        card_w: f32,
        top_tag: Option<&str>,
        rank: Option<usize>,
        pal: Palette,
    ) -> bool {
        let poster_h = (card_w * 1.44).round();
        let total_h = poster_h + 56.0;
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(card_w, total_h), Sense::click());
        let hovered = resp.hovered();
        if hovered {
            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let h_t = ctx.animate_bool_with_time(resp.id, hovered, 0.13_f32);

        let poster_rect = Rect::from_min_size(rect.min, Vec2::new(card_w, poster_h));
        let poster_rounding = CornerRadius::same(4);

        if let Some(ref p_url) = card.poster {
            if let Some(tex) = self.images.get(p_url) {
                paint_cover_image(ui, tex, poster_rect, poster_rounding);
            } else {
                ui.painter()
                    .rect_filled(poster_rect, poster_rounding, skeleton_pulse_color(ctx));
            }
        } else {
            ui.painter()
                .rect_filled(poster_rect, poster_rounding, pal.surface_2);
        }

        // Crisp subtle frame idle, smooth accent outline on hover
        let border_stroke = if h_t > 0.04 {
            Stroke::new(
                1.8_f32,
                theme::blend_color(pal.border, pal.accent, h_t),
            )
        } else {
            Stroke::new(1.0_f32, pal.border)
        };
        ui.painter()
            .rect_stroke(poster_rect, poster_rounding, border_stroke, StrokeKind::Inside);

        let badge_dark = Color32::from_rgba_unmultiplied(10, 12, 16, 214);
        let badge_hairline = pal.overlay_hairline();
        let bx = poster_rect.left() + 8.0;
        let by = poster_rect.top() + 8.0;

        // Bottom vignette whenever we show a rank number or bottom tag
        if rank.is_some() || top_tag.is_some() {
            let vig_h = if rank.is_some() { 64.0_f32 } else { 46.0_f32 };
            let vig_steps = 7usize;
            let sh = vig_h / vig_steps as f32;
            for i in 0..vig_steps {
                let f = (i + 1) as f32 / vig_steps as f32;
                let a = (f * f * 205.0).round() as u8;
                let vr = Rect::from_min_size(
                    Pos2::new(poster_rect.left() + 1.0, poster_rect.bottom() - vig_h + i as f32 * sh),
                    Vec2::new(poster_rect.width() - 2.0, sh + 0.6),
                );
                let cr = if i + 1 == vig_steps {
                    CornerRadius { nw: 0, ne: 0, sw: 11, se: 11 }
                } else {
                    CornerRadius::ZERO
                };
                ui.painter().rect_filled(vr, cr, Color32::from_rgba_unmultiplied(8, 10, 14, a));
            }
        }

        // Smooth hover scrim + crisp square Play button (no glowing circle halo — U17)
        if h_t > 0.03 {
            ui.painter().rect_filled(
                poster_rect,
                poster_rounding,
                Color32::from_rgba_unmultiplied(8, 10, 14, (125.0_f32 * h_t).round() as u8),
            );
            let play_sz = 38.0_f32;
            let play_rect = Rect::from_center_size(poster_rect.center(), Vec2::splat(play_sz));
            let play_bg = Color32::from_rgba_unmultiplied(
                pal.accent.r(),
                pal.accent.g(),
                pal.accent.b(),
                (245.0_f32 * h_t).round() as u8,
            );
            let play_fg = Color32::from_rgba_unmultiplied(
                pal.accent_fg.r(),
                pal.accent_fg.g(),
                pal.accent_fg.b(),
                (255.0_f32 * h_t).round() as u8,
            );
            ui.painter().rect_filled(play_rect, CornerRadius::same(4), play_bg);
            let tri_rect = Rect::from_center_size(
                poster_rect.center() + Vec2::new(1.5, 0.0),
                Vec2::splat(22.0),
            );
            icons::draw_play(ui.painter(), tri_rect, play_fg);
        }

        // Unified compact top-left audio source badge (RU · ENG / RU / ENG)
        let has_ru = card.has_aniliberty || card.aniliberty_id.is_some();
        let has_eng = card.has_anizone || card.anizone_slug.is_some();
        let src_lbl = match (has_ru, has_eng) {
            (true, true) => Some("RU · ENG"),
            (true, false) => Some("RU"),
            (false, true) => Some("ENG"),
            (false, false) => None,
        };
        if let Some(lbl) = src_lbl {
            let g = ui
                .painter()
                .layout_no_wrap(lbl.to_string(), font_bold(9.0), Color32::WHITE);
            let bw = g.size().x + 10.0;
            let br = Rect::from_min_size(Pos2::new(bx, by), Vec2::new(bw, 18.0));
            ui.painter().rect(
                br,
                CornerRadius::same(2),
                badge_dark,
                Stroke::new(1.0_f32, badge_hairline),
                StrokeKind::Inside,
            );
            ui.painter().galley(
                Pos2::new(br.center().x - g.size().x * 0.5, br.center().y - g.size().y * 0.5),
                g,
                Color32::WHITE,
            );
        }

        // Top-right rating badge
        if let Some(rating) = card.rating {
            let rr = Rect::from_min_size(
                Pos2::new(poster_rect.right() - 42.0, by),
                Vec2::new(34.0, 18.0),
            );
            ui.painter().rect(
                rr,
                CornerRadius::same(2),
                badge_dark,
                Stroke::new(1.0_f32, badge_hairline),
                StrokeKind::Inside,
            );
            ui.painter().text(
                rr.center(),
                Align2::CENTER_CENTER,
                format!("{rating:.1}"),
                font_bold(9.5),
                pal.warning,
            );
        }

        // Oversized editorial rank number anchored bottom-left for Top-10 charts
        if let Some(r_num) = rank {
            let r_col = if r_num == 1 {
                pal.accent
            } else if r_num <= 3 {
                pal.warning
            } else {
                Color32::from_rgba_unmultiplied(245, 247, 250, 235)
            };
            let pos = Pos2::new(poster_rect.left() + 10.0, poster_rect.bottom() - 6.0);
            // Crisp dark drop shadow behind editorial numeral
            ui.painter().text(
                pos + Vec2::new(1.5, 1.5),
                Align2::LEFT_BOTTOM,
                format!("#{r_num}"),
                font_bold(26.0),
                Color32::from_rgba_unmultiplied(0, 0, 0, 210),
            );
            ui.painter().text(
                pos,
                Align2::LEFT_BOTTOM,
                format!("#{r_num}"),
                font_bold(26.0),
                r_col,
            );
        }

        if let Some(tag) = top_tag {
            let is_new = tag.contains("НОВАЯ") || tag.contains("Новая");
            let tag_w = (tag.chars().count() as f32 * 6.5 + 14.0).min(poster_rect.width() - 16.0);
            let tr = Rect::from_min_size(
                Pos2::new(poster_rect.left() + 8.0, poster_rect.bottom() - 27.0),
                Vec2::new(tag_w, 19.0),
            );
            if is_new {
                ui.painter().rect_filled(tr, CornerRadius::same(2), pal.accent);
            } else {
                ui.painter().rect(
                    tr,
                    CornerRadius::same(2),
                    badge_dark,
                    Stroke::new(1.0_f32, badge_hairline),
                    StrokeKind::Inside,
                );
            }
            ui.painter().text(
                tr.center(),
                Align2::CENTER_CENTER,
                truncate_chars(tag, 18),
                font_bold(9.5),
                if is_new { pal.accent_fg } else { Color32::WHITE },
            );
        }

        // Clean borderless floating typography directly below the poster
        let title_rect = Rect::from_min_max(
            Pos2::new(rect.left() + 2.0, poster_rect.bottom() + 8.0),
            Pos2::new(rect.right() - 2.0, rect.bottom() - 16.0),
        );
        let title_col = theme::blend_color(pal.text, pal.accent_hover, h_t * 0.45);
        let mut job = LayoutJob::single_section(
            card.display_title(),
            TextFormat {
                font_id: font_bold(12.8),
                color: title_col,
                ..Default::default()
            },
        );
        job.wrap.max_width = title_rect.width();
        job.wrap.max_rows = 2;
        job.wrap.overflow_character = Some('…');
        let galley = ui.painter().layout_job(job);
        ui.painter()
            .with_clip_rect(title_rect)
            .galley(title_rect.min, galley, title_col);

        let mut parts = Vec::new();
        if let Some(y) = card.year {
            parts.push(y.to_string());
        }
        if let Some(ep) = card.episodes_count {
            parts.push(format!("{ep} сер."));
        }
        if let Some(ref t) = card.anime_type {
            parts.push(t.clone());
        }
        ui.painter().text(
            Pos2::new(rect.left() + 2.0, rect.bottom() - 7.0),
            Align2::LEFT_CENTER,
            truncate_chars(&parts.join(" · "), 26),
            FontId::proportional(11.2),
            pal.muted,
        );

        resp.clicked()
    }

    fn draw_poster_rail(
        &mut self,
        ctx: &egui::Context,
        ui: &mut Ui,
        id_salt: &str,
        cards: &[CatalogCard],
        ranked: bool,
    ) {
        let pal = Palette::for_theme(self.app_state.settings.theme);
        let mut clicked: Option<CatalogCard> = None;
        let delta: f32 = ctx
            .data_mut(|d| d.remove_temp::<f32>(egui::Id::new(("rail_delta", id_salt))))
            .unwrap_or(0.0);
        let mut area = egui::ScrollArea::horizontal()
            .id_salt(id_salt)
            .auto_shrink([false, true]);
        if delta.abs() > 0.1 {
            let cur = ctx
                .data(|d| d.get_temp::<f32>(egui::Id::new(("rail_pos", id_salt))))
                .unwrap_or(0.0);
            area = area.horizontal_scroll_offset((cur + delta).max(0.0));
        }
        let out = area.show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 16.0;
                for (idx, card) in cards.iter().enumerate() {
                    let rank = if ranked { Some(idx + 1) } else { None };
                    if self.draw_poster_card(ctx, ui, card, 170.0, None, rank, pal) {
                        clicked = Some(card.clone());
                    }
                }
            });
            ui.add_space(6.0);
        });
        ctx.data_mut(|d| d.insert_temp(egui::Id::new(("rail_pos", id_salt)), out.state.offset.x));
        if let Some(card) = clicked {
            self.open_anime(ctx, card, None, None, 0.0);
        }
    }

    fn draw_card_grid_with_labels(
        &mut self,
        ctx: &egui::Context,
        ui: &mut Ui,
        cards: &[(CatalogCard, Option<String>)],
    ) {
        let pal = Palette::for_theme(self.app_state.settings.theme);
        let avail = ui.available_width();
        let spacing = 18.0;
        let min_w = 168.0;
        let cols = ((avail + spacing) / (min_w + spacing)).floor().max(1.0) as usize;
        let card_w = ((avail - spacing * (cols as f32 - 1.0)) / cols as f32)
            .floor()
            .max(140.0);

        let mut clicked: Option<CatalogCard> = None;

        for row in cards.chunks(cols) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = spacing;
                for (card, top_tag) in row {
                    if self.draw_poster_card(ctx, ui, card, card_w, top_tag.as_deref(), None, pal) {
                        clicked = Some(card.clone());
                    }
                }
            });
            ui.add_space(18.0);
        }

        if let Some(card) = clicked {
            self.open_anime(ctx, card, None, None, 0.0);
        }
    }

    fn draw_card_grid(&mut self, ctx: &egui::Context, ui: &mut Ui, cards: &[CatalogCard]) {
        let wrapped: Vec<(CatalogCard, Option<String>)> =
            cards.iter().cloned().map(|c| (c, None)).collect();
        self.draw_card_grid_with_labels(ctx, ui, &wrapped);
    }

    fn draw_history_wide_card(
        &mut self,
        ctx: &egui::Context,
        ui: &mut Ui,
        item: &HistoryItem,
        card_w: f32,
        pal: Palette,
    ) -> (bool, bool) {
        let thumb_h = (card_w * 9.0 / 16.0).round();
        let total_h = thumb_h + 46.0;
        let (rect, hover_resp) = ui.allocate_exact_size(Vec2::new(card_w, total_h), Sense::hover());
        let thumb_rect = Rect::from_min_size(rect.min, Vec2::new(card_w, thumb_h));
        let x_rect = Rect::from_min_size(
            Pos2::new(thumb_rect.right() - 28.0, thumb_rect.top() + 8.0),
            Vec2::new(20.0, 20.0),
        );
        let x_resp = ui.interact(x_rect, ui.id().with(("del_hist", &item.key)), Sense::click());
        let card_resp = ui.interact(rect, ui.id().with(("open_hist", &item.key)), Sense::click());
        let hovered = hover_resp.hovered() || card_resp.hovered() || x_resp.hovered();
        if hovered {
            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let h_t = ctx.animate_bool_with_time(card_resp.id, hovered, 0.13_f32);

        let rounding = CornerRadius::same(4);
        if let Some(ref p) = item.poster {
            if let Some(tex) = self.images.get(p) {
                paint_cover_image(ui, tex, thumb_rect, rounding);
            } else {
                ui.painter().rect_filled(thumb_rect, rounding, pal.surface_2);
            }
        } else {
            ui.painter().rect_filled(thumb_rect, rounding, pal.surface_2);
        }

        ui.painter().rect_stroke(
            thumb_rect,
            rounding,
            if h_t > 0.04 {
                Stroke::new(
                    1.8_f32,
                    Color32::from_rgba_unmultiplied(
                        pal.accent.r(),
                        pal.accent.g(),
                        pal.accent.b(),
                        (240.0 * h_t).round() as u8,
                    ),
                )
            } else {
                Stroke::new(1.0_f32, pal.border)
            },
            StrokeKind::Inside,
        );

        // Hover scrim + crisp square Play button (U17)
        if h_t > 0.03 {
            ui.painter().rect_filled(
                thumb_rect,
                rounding,
                Color32::from_rgba_unmultiplied(8, 10, 14, (125.0 * h_t).round() as u8),
            );
            ui.painter().rect_filled(
                Rect::from_center_size(thumb_rect.center(), Vec2::splat(36.0)),
                CornerRadius::same(4),
                Color32::from_rgba_unmultiplied(pal.accent.r(), pal.accent.g(), pal.accent.b(), (245.0 * h_t).round() as u8),
            );
            icons::draw_play(
                ui.painter(),
                Rect::from_center_size(thumb_rect.center() + Vec2::new(1.5, 0.0), Vec2::splat(20.0)),
                Color32::from_rgba_unmultiplied(pal.accent_fg.r(), pal.accent_fg.g(), pal.accent_fg.b(), (255.0 * h_t).round() as u8),
            );
        }

        // Episode badge top-left (sentence case — U29)
        let ep_rect = Rect::from_min_size(thumb_rect.min + Vec2::new(8.0, 8.0), Vec2::new(56.0, 19.0));
        ui.painter().rect(
            ep_rect,
            CornerRadius::same(2),
            Color32::from_rgba_unmultiplied(10, 12, 16, 214),
            Stroke::new(1.0_f32, pal.overlay_hairline()),
            StrokeKind::Inside,
        );
        ui.painter().text(
            ep_rect.center(),
            Align2::CENTER_CENTER,
            format!("Серия {}", item.episode),
            font_medium(10.0),
            Color32::WHITE,
        );

        // Remove button on hover top-right
        if hovered {
            ui.painter().rect_filled(
                x_rect,
                CornerRadius::same(5),
                Color32::from_rgba_unmultiplied(10, 12, 18, 224),
            );
            ui.painter().text(
                x_rect.center(),
                Align2::CENTER_CENTER,
                "✕",
                FontId::proportional(11.0),
                if x_resp.hovered() { pal.accent } else { pal.text },
            );
        }

        // Full-width crimson progress bar across bottom edge of thumbnail
        let pct = if item.duration > 0.0 {
            (item.time / item.duration).clamp(0.0, 1.0) as f32
        } else {
            0.0
        };
        let bar_bg = Rect::from_min_max(
            Pos2::new(thumb_rect.left() + 8.0, thumb_rect.bottom() - 8.0),
            Pos2::new(thumb_rect.right() - 8.0, thumb_rect.bottom() - 4.0),
        );
        ui.painter().rect_filled(
            bar_bg,
            CornerRadius::same(2),
            Color32::from_rgba_unmultiplied(10, 12, 18, 210),
        );
        if pct > 0.0 {
            ui.painter().rect_filled(
                Rect::from_min_size(bar_bg.min, Vec2::new(bar_bg.width() * pct, bar_bg.height())),
                CornerRadius::same(2),
                pal.accent,
            );
        }

        // Floating typography directly below thumbnail
        ui.painter().text(
            Pos2::new(rect.left() + 2.0, thumb_rect.bottom() + 14.0),
            Align2::LEFT_CENTER,
            truncate_chars(&item.title, 30),
            font_bold(13.0),
            pal.text,
        );
        let meta = if item.duration > 0.0 {
            format!(
                "{} · {} / {}",
                item.parsed_mode().label(),
                format_time(item.time),
                format_time(item.duration)
            )
        } else {
            format!("{} · {}", item.parsed_mode().label(), format_time(item.time))
        };
        ui.painter().text(
            Pos2::new(rect.left() + 2.0, thumb_rect.bottom() + 32.0),
            Align2::LEFT_CENTER,
            truncate_chars(&meta, 34),
            FontId::proportional(11.2),
            pal.muted,
        );

        let clicked_open = card_resp.clicked() && !x_resp.hovered();
        (clicked_open, x_resp.clicked())
    }

    fn draw_history_rail(&mut self, ctx: &egui::Context, ui: &mut Ui, limit: usize) {
        let pal = Palette::for_theme(self.app_state.settings.theme);
        let items: Vec<HistoryItem> = self.app_state.history.iter().take(limit).cloned().collect();
        let mut open_item: Option<HistoryItem> = None;
        let mut remove_key: Option<String> = None;

        let delta: f32 = ctx
            .data_mut(|d| d.remove_temp::<f32>(egui::Id::new(("rail_delta", "home_history_rail"))))
            .unwrap_or(0.0);
        let mut area = egui::ScrollArea::horizontal()
            .id_salt("home_history_rail")
            .auto_shrink([false, true]);
        if delta.abs() > 0.1 {
            let cur = ctx
                .data(|d| d.get_temp::<f32>(egui::Id::new(("rail_pos", "home_history_rail"))))
                .unwrap_or(0.0);
            area = area.horizontal_scroll_offset((cur + delta).max(0.0));
        }
        let out = area.show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 16.0;
                for item in &items {
                    let (open, del) = self.draw_history_wide_card(ctx, ui, item, 260.0, pal);
                    if del {
                        remove_key = Some(item.key.clone());
                    } else if open {
                        open_item = Some(item.clone());
                    }
                }
            });
            ui.add_space(6.0);
        });
        ctx.data_mut(|d| d.insert_temp(egui::Id::new(("rail_pos", "home_history_rail")), out.state.offset.x));

        if let Some(key) = remove_key {
            self.app_state.history.retain(|h| h.key != key);
            save_state(&self.app_state);
        }
        if let Some(item) = open_item {
            let card = CatalogCard {
                mal_id: item.mal_id,
                aniliberty_id: item.aniliberty_id,
                anilist_id: item.anilist_id,
                anizone_slug: item.anizone_slug.clone(),
                title_ru: item.title_ru.clone(),
                title_en: item.title_en.clone(),
                poster: item.poster.clone(),
                ..Default::default()
            };
            self.open_anime(
                ctx,
                card,
                Some(item.parsed_mode()),
                Some(item.episode),
                item.time,
            );
        }
    }

    fn draw_history_cards(&mut self, ctx: &egui::Context, ui: &mut Ui, limit: usize) {
        let pal = Palette::for_theme(self.app_state.settings.theme);
        let items: Vec<HistoryItem> = self
            .app_state
            .history
            .iter()
            .take(limit)
            .cloned()
            .collect();
        let avail = ui.available_width();
        let spacing = 16.0;
        let min_w = 250.0;
        let cols = ((avail + spacing) / (min_w + spacing)).floor().max(1.0) as usize;
        let card_w = ((avail - spacing * (cols as f32 - 1.0)) / cols as f32)
            .floor()
            .max(220.0);

        let mut open_item: Option<HistoryItem> = None;
        let mut remove_key: Option<String> = None;

        for row in items.chunks(cols) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = spacing;
                for item in row {
                    let (open, del) = self.draw_history_wide_card(ctx, ui, item, card_w, pal);
                    if del {
                        remove_key = Some(item.key.clone());
                    } else if open {
                        open_item = Some(item.clone());
                    }
                }
            });
            ui.add_space(16.0);
        }

        if let Some(key) = remove_key {
            self.app_state.history.retain(|h| h.key != key);
            save_state(&self.app_state);
        }
        if let Some(item) = open_item {
            let card = CatalogCard {
                mal_id: item.mal_id,
                aniliberty_id: item.aniliberty_id,
                anilist_id: item.anilist_id,
                anizone_slug: item.anizone_slug.clone(),
                title_ru: item.title_ru.clone(),
                title_en: item.title_en.clone(),
                poster: item.poster.clone(),
                ..Default::default()
            };
            self.open_anime(
                ctx,
                card,
                Some(item.parsed_mode()),
                Some(item.episode),
                item.time,
            );
        }
    }

    fn draw_home(&mut self, ctx: &egui::Context, ui: &mut Ui) {
        let pal = Palette::for_theme(self.app_state.settings.theme);

        // Build Spotlight Deck for Split-Stage Billboard (up to 5 interactive slides)
        enum HeroSlide {
            Continue(HistoryItem),
            Spotlight(CatalogCard),
        }
        let mut slides: Vec<HeroSlide> = Vec::new();
        if let Some(top_h) = self.app_state.history.first().cloned() {
            slides.push(HeroSlide::Continue(top_h));
        }
        for c in self.home.latest_ru.iter().take(4) {
            if slides.len() >= 5 {
                break;
            }
            slides.push(HeroSlide::Spotlight(c.clone()));
        }
        if slides.is_empty() {
            for c in self.home.trending.iter().take(5) {
                slides.push(HeroSlide::Spotlight(c.clone()));
            }
        }

        if !slides.is_empty() {
            if self.hero_spot_idx >= slides.len() {
                self.hero_spot_idx = 0;
            }
            let slide_count = slides.len();
            let cur_idx = self.hero_spot_idx;
            let billboard_h = 336.0_f32;
            let full_w = ui.available_width();
            // Full-bleed cinema stage: artwork fills the right 72% and melts into the dark left stage
            let art_w = (full_w * 0.72).clamp(320.0, 920.0);
            let stage_w = (full_w * 0.56).clamp(300.0, 620.0);

            let (bb_rect, _) =
                ui.allocate_exact_size(Vec2::new(full_w, billboard_h), Sense::hover());
            let bb_rounding = CornerRadius::same(6);
            ui.painter().rect_filled(bb_rect, bb_rounding, pal.surface);

            // Right full-bleed cinema artwork backdrop
            let art_rect = Rect::from_min_max(
                Pos2::new(bb_rect.right() - art_w, bb_rect.top() + 1.0),
                Pos2::new(bb_rect.right() - 1.0, bb_rect.bottom() - 1.0),
            );
            let art_rounding = CornerRadius {
                nw: 0,
                ne: 5,
                sw: 0,
                se: 5,
            };
            let poster_url = match &slides[cur_idx] {
                HeroSlide::Continue(h) => h.poster.as_deref(),
                HeroSlide::Spotlight(c) => c.poster.as_deref(),
            };
            if let Some(p) = poster_url {
                if let Some(tex) = self.images.get(p) {
                    paint_cover_image(ui, tex, art_rect, art_rounding);
                } else {
                    ui.painter()
                        .rect_filled(art_rect, art_rounding, skeleton_pulse_color(ctx));
                }
            } else {
                ui.painter()
                    .rect_filled(art_rect, art_rounding, pal.surface_2);
            }

            // Deep cinematic horizontal gradient scrim (melts artwork smoothly into editorial canvas)
            let scrim_w = (art_rect.width() * 0.78).max(200.0);
            let steps = 20usize;
            let step_w = scrim_w / steps as f32;
            for i in 0..steps {
                let frac = 1.0 - (i as f32 / steps as f32);
                let eased = frac * frac * (3.0 - 2.0 * frac);
                let alpha = (eased * 255.0).round() as u8;
                let sr = Rect::from_min_size(
                    Pos2::new(art_rect.left() + i as f32 * step_w, art_rect.top()),
                    Vec2::new(step_w + 1.0, art_rect.height()),
                );
                ui.painter().rect_filled(
                    sr,
                    CornerRadius::ZERO,
                    Color32::from_rgba_unmultiplied(pal.surface.r(), pal.surface.g(), pal.surface.b(), alpha),
                );
            }
            // Subtle bottom vignette across artwork so the thumbnail dock floats cleanly
            let bvig_h = 92.0_f32;
            let bsteps = 8usize;
            let bsh = bvig_h / bsteps as f32;
            for i in 0..bsteps {
                let f = (i + 1) as f32 / bsteps as f32;
                let alpha = (f * f * 190.0).round() as u8;
                let sr = Rect::from_min_size(
                    Pos2::new(art_rect.left(), art_rect.bottom() - bvig_h + i as f32 * bsh),
                    Vec2::new(art_rect.width(), bsh + 0.8),
                );
                let cr = if i + 1 == bsteps {
                    CornerRadius { nw: 0, ne: 0, sw: 0, se: 17 }
                } else {
                    CornerRadius::ZERO
                };
                ui.painter().rect_filled(
                    sr,
                    cr,
                    Color32::from_rgba_unmultiplied(pal.surface.r(), pal.surface.g(), pal.surface.b(), alpha),
                );
            }

            // Crisp outer hairline (no specular slop — U17)
            ui.painter().rect_stroke(
                bb_rect,
                bb_rounding,
                Stroke::new(1.0_f32, pal.border),
                StrokeKind::Inside,
            );

            // Bottom-right Visual Spotlight Thumbnail Dock
            if slide_count > 1 && full_w >= 760.0 {
                let thumb_w = 46.0_f32;
                let thumb_h = 64.0_f32;
                let thumb_gap = 8.0_f32;
                let dock_w = slide_count as f32 * thumb_w + (slide_count as f32 - 1.0) * thumb_gap + 12.0;
                let dock_h = thumb_h + 12.0;
                let dock_rect = Rect::from_min_size(
                    Pos2::new(bb_rect.right() - dock_w - 16.0, bb_rect.bottom() - dock_h - 16.0),
                    Vec2::new(dock_w, dock_h),
                );
                ui.painter().rect(
                    dock_rect,
                    CornerRadius::same(4),
                    Color32::from_rgba_unmultiplied(pal.bg.r(), pal.bg.g(), pal.bg.b(), 215),
                    Stroke::new(1.0_f32, pal.border),
                    StrokeKind::Inside,
                );
                for (idx, sl) in slides.iter().enumerate() {
                    let is_cur = idx == cur_idx;
                    let tx = dock_rect.left() + 6.0 + idx as f32 * (thumb_w + thumb_gap);
                    let ty = dock_rect.top() + 6.0;
                    let tr = Rect::from_min_size(Pos2::new(tx, ty), Vec2::new(thumb_w, thumb_h));
                    let tresp = ui.interact(tr, ui.id().with(("hero_thumb", idx)), Sense::click());
                    if tresp.hovered() {
                        ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    let purl = match sl {
                        HeroSlide::Continue(h) => h.poster.as_deref(),
                        HeroSlide::Spotlight(c) => c.poster.as_deref(),
                    };
                    if let Some(p) = purl {
                        if let Some(tex) = self.images.get(p) {
                            paint_cover_image(ui, tex, tr, CornerRadius::same(2));
                        } else {
                            ui.painter().rect_filled(tr, CornerRadius::same(2), pal.surface_2);
                        }
                    } else {
                        ui.painter().rect_filled(tr, CornerRadius::same(2), pal.surface_2);
                    }
                    if !is_cur && !tresp.hovered() {
                        ui.painter().rect_filled(
                            tr,
                            CornerRadius::same(2),
                            Color32::from_rgba_unmultiplied(0, 0, 0, 88),
                        );
                    }
                    ui.painter().rect_stroke(
                        tr,
                        CornerRadius::same(2),
                        Stroke::new(
                            if is_cur { 2.0_f32 } else { 1.0_f32 },
                            if is_cur {
                                pal.accent
                            } else if tresp.hovered() {
                                pal.text
                            } else {
                                pal.overlay_hairline()
                            },
                        ),
                        StrokeKind::Inside,
                    );
                    if tresp.clicked() {
                        self.hero_spot_idx = idx;
                    }
                }
            }

            // Left editorial stage content
            let stage_rect = Rect::from_min_max(
                Pos2::new(bb_rect.left() + 32.0, bb_rect.top() + 28.0),
                Pos2::new(bb_rect.left() + stage_w, bb_rect.bottom() - 24.0),
            );
            let mut stage_ui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(stage_rect)
                    .layout(Layout::top_down(Align::LEFT)),
            );
            stage_ui.set_width(stage_rect.width());

            let mut open_hist: Option<HistoryItem> = None;
            let mut open_card: Option<CatalogCard> = None;
            let mut go_history = false;
            let mut go_catalog = false;

            match &slides[cur_idx] {
                HeroSlide::Continue(top_hist) => {
                    stage_ui.horizontal(|ui| {
                        pill(ui, top_hist.parsed_mode().label());
                    });
                    stage_ui.add_space(10.0);
                    stage_ui.add(
                        egui::Label::new(
                            RichText::new(truncate_chars(&top_hist.title, 62))
                                .font(font_bold(29.0))
                                .color(pal.text),
                        )
                        .wrap(),
                    );
                    stage_ui.add_space(8.0);
                    let remain = if top_hist.duration > top_hist.time {
                        format!(" · осталось {}", format_time(top_hist.duration - top_hist.time))
                    } else {
                        String::new()
                    };
                    stage_ui.label(
                        RichText::new(format!(
                            "Серия {} · {}{}",
                            top_hist.episode,
                            format_time(top_hist.time),
                            remain
                        ))
                        .font(font_medium(14.0))
                        .color(pal.muted),
                    );
                    stage_ui.add_space(14.0);
                    let bar_w = stage_rect.width().min(440.0);
                    let (br, _) =
                        stage_ui.allocate_exact_size(Vec2::new(bar_w, 5.0), Sense::hover());
                    stage_ui
                        .painter()
                        .rect_filled(br, CornerRadius::same(3), pal.surface_3);
                    let pct = if top_hist.duration > 0.0 {
                        (top_hist.time / top_hist.duration).clamp(0.0, 1.0) as f32
                    } else {
                        0.0
                    };
                    if pct > 0.0 {
                        stage_ui.painter().rect_filled(
                            Rect::from_min_size(br.min, Vec2::new(br.width() * pct, br.height())),
                            CornerRadius::same(3),
                            pal.accent,
                        );
                    }
                    stage_ui.with_layout(Layout::bottom_up(Align::LEFT), |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 10.0;
                            if hero_play_button(ui, "Продолжить", 168.0, pal).clicked() {
                                open_hist = Some(top_hist.clone());
                            }
                            let hist_btn = egui::Button::new(
                                RichText::new("Вся история")
                                    .font(font_medium(13.0))
                                    .color(pal.text),
                            )
                            .fill(pal.surface_2)
                            .stroke(Stroke::new(1.0_f32, pal.border_strong))
                            .corner_radius(CornerRadius::same(4))
                            .min_size(Vec2::new(118.0, 38.0));
                            let hresp = ui.add(hist_btn);
                            if hresp.hovered() {
                                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                            }
                            if hresp.clicked() {
                                go_history = true;
                            }

                            if slide_count > 1 {
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.spacing_mut().item_spacing.x = 6.0;
                                    if small_nav_arrow(ui, "›", pal) {
                                        self.hero_spot_idx = (cur_idx + 1) % slide_count;
                                    }
                                    for idx in (0..slide_count).rev() {
                                        let is_cur = idx == cur_idx;
                                        let dw = if is_cur { 20.0 } else { 7.0 };
                                        let (dr, dresp) =
                                            ui.allocate_exact_size(Vec2::new(dw, 14.0), Sense::click());
                                        if dresp.hovered() {
                                            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                                        }
                                        let pill_r = Rect::from_center_size(dr.center(), Vec2::new(dw, 6.0));
                                        ui.painter().rect_filled(
                                            pill_r,
                                            CornerRadius::same(3),
                                            if is_cur {
                                                pal.accent
                                            } else if dresp.hovered() {
                                                pal.muted
                                            } else {
                                                pal.surface_3
                                            },
                                        );
                                        if dresp.clicked() {
                                            self.hero_spot_idx = idx;
                                        }
                                    }
                                    if small_nav_arrow(ui, "‹", pal) {
                                        self.hero_spot_idx = (cur_idx + slide_count - 1) % slide_count;
                                    }
                                });
                            }
                        });
                    });
                }
                HeroSlide::Spotlight(spot) => {
                    stage_ui.horizontal(|ui| {
                        if let Some(r) = spot.rating {
                            ui.label(
                                RichText::new(format!("★ {r:.1}"))
                                    .font(font_bold(13.5))
                                    .color(pal.warning),
                            );
                            ui.add_space(6.0);
                        }
                        if spot.has_aniliberty || spot.aniliberty_id.is_some() {
                            pill(ui, "RU");
                        }
                        if spot.has_anizone || spot.anizone_slug.is_some() {
                            pill(ui, "ENG");
                        }
                    });
                    stage_ui.add_space(10.0);
                    stage_ui.add(
                        egui::Label::new(
                            RichText::new(truncate_chars(&spot.display_title(), 62))
                                .font(font_bold(29.0))
                                .color(pal.text),
                        )
                        .wrap(),
                    );
                    stage_ui.add_space(8.0);
                    let mut meta_parts = Vec::new();
                    if let Some(y) = spot.year {
                        meta_parts.push(y.to_string());
                    }
                    if let Some(ep) = spot.episodes_count {
                        meta_parts.push(format!("{ep} сер."));
                    }
                    if let Some(ref t) = spot.anime_type {
                        meta_parts.push(t.clone());
                    }
                    if !meta_parts.is_empty() {
                        stage_ui.label(
                            RichText::new(meta_parts.join("  ·  "))
                                .font(font_medium(14.0))
                                .color(pal.muted),
                        );
                    }
                    if let Some(ref en) = spot.title_en {
                        if en != &spot.display_title() {
                            stage_ui.add_space(4.0);
                            stage_ui.label(
                                RichText::new(truncate_chars(en, 64))
                                    .size(12.5)
                                    .color(pal.muted_dim),
                            );
                        }
                    }
                    stage_ui.with_layout(Layout::bottom_up(Align::LEFT), |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 10.0;
                            if hero_play_button(ui, "Смотреть", 156.0, pal).clicked() {
                                open_card = Some(spot.clone());
                            }
                            let cat_btn = egui::Button::new(
                                RichText::new("Каталог")
                                    .font(font_medium(13.0))
                                    .color(pal.text),
                            )
                            .fill(pal.surface_2)
                            .stroke(Stroke::new(1.0_f32, pal.border_strong))
                            .corner_radius(CornerRadius::same(4))
                            .min_size(Vec2::new(104.0, 38.0));
                            let cresp = ui.add(cat_btn);
                            if cresp.hovered() {
                                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                            }
                            if cresp.clicked() {
                                go_catalog = true;
                            }

                            if slide_count > 1 {
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.spacing_mut().item_spacing.x = 6.0;
                                    if small_nav_arrow(ui, "›", pal) {
                                        self.hero_spot_idx = (cur_idx + 1) % slide_count;
                                    }
                                    for idx in (0..slide_count).rev() {
                                        let is_cur = idx == cur_idx;
                                        let dw = if is_cur { 20.0 } else { 7.0 };
                                        let (dr, dresp) =
                                            ui.allocate_exact_size(Vec2::new(dw, 14.0), Sense::click());
                                        if dresp.hovered() {
                                            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                                        }
                                        let pill_r = Rect::from_center_size(dr.center(), Vec2::new(dw, 6.0));
                                        ui.painter().rect_filled(
                                            pill_r,
                                            CornerRadius::same(3),
                                            if is_cur {
                                                pal.accent
                                            } else if dresp.hovered() {
                                                pal.muted
                                            } else {
                                                pal.surface_3
                                            },
                                        );
                                        if dresp.clicked() {
                                            self.hero_spot_idx = idx;
                                        }
                                    }
                                    if small_nav_arrow(ui, "‹", pal) {
                                        self.hero_spot_idx = (cur_idx + slide_count - 1) % slide_count;
                                    }
                                });
                            }
                        });
                    });
                }
            }

            if let Some(h) = open_hist {
                let card = CatalogCard {
                    mal_id: h.mal_id,
                    aniliberty_id: h.aniliberty_id,
                    anilist_id: h.anilist_id,
                    anizone_slug: h.anizone_slug.clone(),
                    title_ru: h.title_ru.clone(),
                    title_en: h.title_en.clone(),
                    poster: h.poster.clone(),
                    ..Default::default()
                };
                self.open_anime(ctx, card, Some(h.parsed_mode()), Some(h.episode), h.time);
            } else if let Some(c) = open_card {
                self.open_anime(ctx, c, None, None, 0.0);
            } else if go_history {
                self.switch_view(ctx, View::History);
            } else if go_catalog {
                self.switch_view(ctx, View::Catalog);
            }

            ui.add_space(28.0);
        }

        // Rail 1: Continue Watching (Wide 16:9 horizontal carousel with 1-click scroll arrows)
        if !self.app_state.history.is_empty() {
            ui.horizontal(|ui| {
                section_heading(ui, "Продолжить просмотр", None, pal);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    if ghost_action_button(ui, "Вся история", pal) {
                        self.switch_view(ctx, View::History);
                    }
                    if small_nav_arrow(ui, "›", pal) {
                        ctx.data_mut(|d| d.insert_temp(egui::Id::new(("rail_delta", "home_history_rail")), 480.0_f32));
                    }
                    if small_nav_arrow(ui, "‹", pal) {
                        ctx.data_mut(|d| d.insert_temp(egui::Id::new(("rail_delta", "home_history_rail")), -480.0_f32));
                    }
                });
            });
            ui.add_space(12.0);
            self.draw_history_rail(ctx, ui, 10);
            ui.add_space(26.0);
        }

        // Rail 2: Latest RU Releases
        ui.horizontal_wrapped(|ui| {
            section_heading(ui, "Новинки (RU дубляж)", None, pal);
            ui.add_space(12.0);
            for f in HomeQuickFilter::ALL {
                if chip_button(ui, f.label(), self.home_filter == f) {
                    self.home_filter = f;
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                if ghost_action_button(ui, "Каталог", pal) {
                    self.switch_view(ctx, View::Catalog);
                }
                if small_nav_arrow(ui, "›", pal) {
                    ctx.data_mut(|d| d.insert_temp(egui::Id::new(("rail_delta", "home_latest_ru_rail")), 540.0_f32));
                }
                if small_nav_arrow(ui, "‹", pal) {
                    ctx.data_mut(|d| d.insert_temp(egui::Id::new(("rail_delta", "home_latest_ru_rail")), -540.0_f32));
                }
            });
        });
        ui.add_space(12.0);
        if self.home_loading && self.home.latest_ru.is_empty() {
            draw_skeleton_grid(ctx, ui, 6);
        } else if self.home.latest_ru.is_empty() {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Не удалось загрузить новинки.").color(pal.muted));
                if ghost_action_button(ui, "Обновить", pal) {
                    self.reload_home(ctx);
                }
            });
        } else {
            let cards: Vec<CatalogCard> = self
                .home
                .latest_ru
                .iter()
                .filter(|c| self.home_filter.matches(c))
                .cloned()
                .collect();
            if cards.is_empty() {
                ui.label(RichText::new("Нет новинок под выбранный фильтр.").color(pal.muted));
            } else {
                self.draw_poster_rail(ctx, ui, "home_latest_ru_rail", &cards, false);
            }
        }

        // Rail 3: Trending Top-10 Ranked Horizontal Carousel
        ui.add_space(26.0);
        ui.horizontal(|ui| {
            section_heading(ui, "Топ сейчас", None, pal);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                if small_nav_arrow(ui, "›", pal) {
                    ctx.data_mut(|d| d.insert_temp(egui::Id::new(("rail_delta", "home_trending_rail")), 540.0_f32));
                }
                if small_nav_arrow(ui, "‹", pal) {
                    ctx.data_mut(|d| d.insert_temp(egui::Id::new(("rail_delta", "home_trending_rail")), -540.0_f32));
                }
            });
        });
        ui.add_space(12.0);
        if self.home_loading && self.home.trending.is_empty() {
            draw_skeleton_grid(ctx, ui, 6);
        } else if self.home.trending.is_empty() {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Не удалось загрузить популярное.").color(pal.muted));
                if ghost_action_button(ui, "Обновить", pal) {
                    self.reload_home(ctx);
                }
            });
        } else {
            let cards: Vec<CatalogCard> = self
                .home
                .trending
                .iter()
                .filter(|c| self.home_filter.matches(c))
                .cloned()
                .collect();
            if cards.is_empty() {
                ui.label(RichText::new("Нет популярных тайтлов под выбранный фильтр.").color(pal.muted));
            } else {
                self.draw_poster_rail(ctx, ui, "home_trending_rail", &cards, true);
            }
        }

        // Learning Bento Widget with Visual Daily Goal Progress
        if !self.app_state.vocab.is_empty() {
            let now = now_millis();
            let total_w = self.app_state.vocab.len();
            let due_w = self.app_state.vocab.iter().filter(|w| w.due_at <= now).count();
            let mastered_w = self.app_state.vocab.iter().filter(|w| w.level >= 5).count();
            let streak = vocab::activity_streak(&self.app_state.vocab_activity, now);
            let today_key = vocab::day_key_from_ms(now);
            let today_done = self.app_state.vocab_activity.get(&today_key).copied().unwrap_or(0);
            let daily_goal = self.app_state.settings.vocab_daily_goal.max(1);
            let goal_pct = (today_done as f32 / daily_goal as f32).clamp(0.0, 1.0);

            ui.add_space(24.0);
            egui::Frame::NONE
                .fill(pal.surface)
                .stroke(Stroke::new(1.0_f32, pal.border))
                .corner_radius(CornerRadius::same(6))
                .inner_margin(Margin::symmetric(16, 14))
                .show(ui, |ui| {
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 10.0;
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::new(16.0, 8.0);
                            ui.label(
                                RichText::new("Словарь")
                                    .font(font_bold(15.0))
                                    .color(pal.text),
                            );
                            ui.label(
                                RichText::new(format!("К повторению: {due_w}"))
                                    .size(12.5)
                                    .color(if due_w > 0 { pal.warning } else { pal.muted }),
                            );
                            ui.label(
                                RichText::new(format!("Выучено: {mastered_w}/{total_w}"))
                                    .size(12.5)
                                    .color(pal.muted),
                            );
                            if streak > 0 {
                                ui.label(
                                    RichText::new(format!("Стрик: {streak} дн."))
                                        .size(12.5)
                                        .color(pal.muted),
                                );
                            }
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let go_btn = egui::Button::new(
                                    RichText::new("Тренироваться")
                                        .font(font_medium(12.5))
                                        .color(pal.accent_fg),
                                )
                                .fill(pal.accent)
                                .stroke(Stroke::NONE)
                                .corner_radius(CornerRadius::same(4))
                                .min_size(Vec2::new(124.0, 30.0));
                                let resp = ui.add(go_btn);
                                if resp.hovered() {
                                    ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                                }
                                if resp.clicked() {
                                    self.switch_view(ctx, View::Vocab);
                                }
                            });
                        });
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 10.0;
                            ui.label(
                                RichText::new(format!("Сегодня: {today_done} / {daily_goal}"))
                                    .size(11.5)
                                    .color(if goal_pct >= 1.0 { pal.success } else { pal.muted }),
                            );
                            let bw = ui.available_width().max(80.0);
                            let (br, _) = ui.allocate_exact_size(Vec2::new(bw, 4.0), Sense::hover());
                            ui.painter().rect_filled(br, CornerRadius::same(2), pal.surface_3);
                            if goal_pct > 0.0 {
                                ui.painter().rect_filled(
                                    Rect::from_min_size(br.min, Vec2::new(br.width() * goal_pct, br.height())),
                                    CornerRadius::same(2),
                                    if goal_pct >= 1.0 { pal.success } else { pal.accent },
                                );
                            }
                        });
                    });
                });
        }
    }

    fn draw_catalog_view(&mut self, ctx: &egui::Context, ui: &mut Ui) {
        let pal = Palette::for_theme(self.app_state.settings.theme);
        ui.horizontal(|ui| {
            section_heading(ui, "Каталог", None, pal);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ghost_action_button(ui, "Сбросить фильтры", pal) {
                    self.catalog_filter = CatalogFilter::default();
                    self.load_catalog(ctx);
                }
            });
        });
        ui.add_space(10.0);

        let mut changed = false;
        egui::Frame::NONE
            .fill(pal.surface)
            .stroke(Stroke::new(1.0_f32, pal.border))
            .corner_radius(CornerRadius::same(4))
            .inner_margin(Margin::symmetric(12, 8))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 12.0;

                    let cur_genre = self
                        .catalog_filter
                        .genre_id
                        .and_then(|id| self.genres.iter().find(|g| g.id == id))
                        .map(|g| g.name.as_str())
                        .unwrap_or("Все жанры");
                    egui::ComboBox::from_id_salt("cat_genre")
                        .selected_text(format!("Жанр: {cur_genre}"))
                        .show_ui(ui, |ui| {
                            if select_item(ui, self.catalog_filter.genre_id.is_none(), "Все жанры") {
                                self.catalog_filter.genre_id = None;
                                changed = true;
                            }
                            for g in &self.genres {
                                if select_item(ui, self.catalog_filter.genre_id == Some(g.id), &g.name) {
                                    self.catalog_filter.genre_id = Some(g.id);
                                    changed = true;
                                }
                            }
                        });

                    let cur_year = self
                        .catalog_filter
                        .year
                        .map(|y| y.to_string())
                        .unwrap_or_else(|| "Все годы".to_string());
                    egui::ComboBox::from_id_salt("cat_year")
                        .selected_text(format!("Год: {cur_year}"))
                        .show_ui(ui, |ui| {
                            if select_item(ui, self.catalog_filter.year.is_none(), "Все годы") {
                                self.catalog_filter.year = None;
                                changed = true;
                            }
                            for y in (2000..=2026).rev() {
                                if select_item(ui, self.catalog_filter.year == Some(y), &y.to_string()) {
                                    self.catalog_filter.year = Some(y);
                                    changed = true;
                                }
                            }
                        });

                    let cur_type = self
                        .catalog_filter
                        .anime_type
                        .as_deref()
                        .unwrap_or("Все типы");
                    egui::ComboBox::from_id_salt("cat_type")
                        .selected_text(format!("Тип: {cur_type}"))
                        .show_ui(ui, |ui| {
                            for (val, label) in [
                                (None, "Все типы"),
                                (Some("TV"), "TV"),
                                (Some("MOVIE"), "Фильм"),
                                (Some("OVA"), "OVA"),
                                (Some("ONA"), "ONA"),
                                (Some("SPECIAL"), "Спешл"),
                            ] {
                                if select_item(ui, self.catalog_filter.anime_type.as_deref() == val, label) {
                                    self.catalog_filter.anime_type = val.map(|s| s.to_string());
                                    changed = true;
                                }
                            }
                        });

                    // Inline segmented sort control (crisp 4px radius)
                    egui::Frame::NONE
                        .fill(pal.bg)
                        .stroke(Stroke::new(1.0_f32, pal.border))
                        .corner_radius(CornerRadius::same(4))
                        .inner_margin(Margin::same(2))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 3.0;
                                for (val, label) in [
                                    ("RATING_DESC", "По рейтингу"),
                                    ("FRESH_AT_DESC", "По новизне"),
                                    ("YEAR_DESC", "По году"),
                                ] {
                                    if segmented_pill_tab(ui, label, self.catalog_filter.sorting == val, pal) {
                                        self.catalog_filter.sorting = val.to_string();
                                        changed = true;
                                    }
                                }
                            });
                        });
                });
            });

        if changed {
            self.catalog_filter.page = 1;
            self.load_catalog(ctx);
        }

        ui.add_space(14.0);
        if self.catalog_loading {
            draw_skeleton_grid(ctx, ui, 12);
        } else if let Some(err) = self.catalog_error.clone() {
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("Ошибка: {err}")).color(pal.bad_red));
                if ghost_action_button(ui, "Повторить", pal) {
                    self.load_catalog(ctx);
                }
            });
        } else if self.catalog_page.items.is_empty() {
            empty_state_card(
                ui,
                pal,
                "Ничего не найдено",
                "По выбранным фильтрам тайтлы не найдены. Попробуйте ослабить или сбросить фильтры.",
            );
        } else {
            let cards = self.catalog_page.items.clone();
            self.draw_card_grid(ctx, ui, &cards);
            ui.add_space(12.0);
            ui.vertical_centered(|ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    let p = self.catalog_page.page;
                    let tp = self.catalog_page.total_pages;
                    if p > 1 && ghost_action_button(ui, "Назад", pal) {
                        self.catalog_filter.page = p.saturating_sub(1);
                        self.load_catalog(ctx);
                    }
                    ui.label(
                        RichText::new(format!("Страница {p} из {tp}"))
                            .font(font_medium(12.5))
                            .color(pal.text),
                    );
                    if p < tp && ghost_action_button(ui, "Вперёд", pal) {
                        self.catalog_filter.page = p + 1;
                        self.load_catalog(ctx);
                    }
                });
            });
        }
    }

    fn draw_library_view(&mut self, ctx: &egui::Context, ui: &mut Ui) {
        let pal = Palette::for_theme(self.app_state.settings.theme);
        ui.horizontal(|ui| {
            let title = if self.app_state.bookmarks.is_empty() {
                "Библиотека".to_string()
            } else {
                format!("Библиотека ({})", self.app_state.bookmarks.len())
            };
            section_heading(ui, &title, None, pal);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let label = if self.checking_updates {
                    "Проверка..."
                } else {
                    "Проверить новые серии"
                };
                if !self.checking_updates && ghost_action_button(ui, label, pal) {
                    self.refresh_bookmarks_updates(ctx);
                } else if self.checking_updates {
                    pill(ui, label);
                }
            });
        });
        ui.add_space(12.0);

        // Unified segmented track for Library statuses (crisp 4px radius)
        egui::Frame::NONE
            .fill(pal.surface)
            .stroke(Stroke::new(1.0_f32, pal.border))
            .corner_radius(CornerRadius::same(4))
            .inner_margin(Margin::same(3))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
                    if segmented_pill_tab(ui, "Все", self.library_filter.is_none(), pal) {
                        self.library_filter = None;
                    }
                    for st in BookmarkStatus::ALL {
                        let cnt = self
                            .app_state
                            .bookmarks
                            .iter()
                            .filter(|b| b.status == st)
                            .count();
                        let lbl = if cnt > 0 {
                            format!("{} ({cnt})", st.label())
                        } else {
                            st.label().to_string()
                        };
                        if segmented_pill_tab(ui, &lbl, self.library_filter == Some(st), pal) {
                            self.library_filter = Some(st);
                        }
                    }
                });
            });
        ui.add_space(14.0);

        let cards: Vec<(CatalogCard, Option<String>)> = self
            .app_state
            .bookmarks
            .iter()
            .filter(|b| self.library_filter.map(|f| b.status == f).unwrap_or(true))
            .map(|b| {
                let badge = if b.has_new_episode() {
                    Some("Новая серия".to_string())
                } else {
                    Some(b.status.label().to_string())
                };
                (b.to_catalog_card(), badge)
            })
            .collect();

        if cards.is_empty() {
            empty_state_card(
                ui,
                pal,
                "Библиотека пуста",
                "Откройте любое аниме и нажмите «В библиотеку», чтобы отслеживать новые серии.",
            );
        } else {
            self.draw_card_grid_with_labels(ctx, ui, &cards);
        }
    }

    fn draw_downloads_view(&mut self, ctx: &egui::Context, ui: &mut Ui) {
        let pal = Palette::for_theme(self.app_state.settings.theme);
        ui.horizontal(|ui| {
            section_heading(
                ui,
                &format!("Загрузки ({})", self.app_state.downloads.len()),
                None,
                pal,
            );
        });
        ui.add_space(12.0);

        if self.app_state.downloads.is_empty() {
            empty_state_card(
                ui,
                pal,
                "Нет скачанных серий",
                "На странице просмотра нажмите кнопку загрузки, чтобы сохранить серию для офлайн-просмотра.",
            );
            return;
        }

        let items = self.app_state.downloads.clone();
        let mut play_item: Option<DownloadItem> = None;
        let mut cancel_id: Option<String> = None;
        let mut delete_item: Option<DownloadItem> = None;

        for item in items {
            egui::Frame::NONE
                .fill(pal.surface)
                .stroke(Stroke::new(1.0_f32, pal.border))
                .corner_radius(CornerRadius::same(6))
                .inner_margin(Margin::same(14))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let (img_rect, _) =
                            ui.allocate_exact_size(Vec2::new(50.0, 70.0), Sense::hover());
                        if let Some(ref p) = item.poster {
                            if let Some(tex) = self.images.get(p) {
                                paint_cover_image(ui, tex, img_rect, CornerRadius::same(6));
                            } else {
                                ui.painter()
                                    .rect_filled(img_rect, CornerRadius::same(6), pal.surface_2);
                            }
                        } else {
                            ui.painter()
                                .rect_filled(img_rect, CornerRadius::same(6), pal.surface_2);
                        }
                        ui.add_space(10.0);

                        let mid_w = (ui.available_width() - 210.0).max(160.0);
                        ui.allocate_ui_with_layout(
                            Vec2::new(mid_w, 70.0),
                            Layout::top_down(Align::LEFT),
                            |ui| {
                                ui.set_width(mid_w);
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 8.0;
                                    ui.label(RichText::new(&item.title).font(font_bold(14.0)).color(pal.text));
                                    let (st_col, st_fg) = match item.status {
                                        DownloadStatus::Completed => (pal.success, Color32::from_rgb(10, 12, 16)),
                                        DownloadStatus::Failed => (pal.bad_red, Color32::WHITE),
                                        DownloadStatus::Downloading => (pal.accent, pal.accent_fg),
                                        DownloadStatus::Queued => (pal.warning, Color32::from_rgb(10, 12, 16)),
                                    };
                                    egui::Frame::NONE
                                        .fill(st_col)
                                        .corner_radius(CornerRadius::same(3))
                                        .inner_margin(Margin::symmetric(6, 1))
                                        .show(ui, |ui| {
                                            ui.label(
                                                RichText::new(item.status.label())
                                                    .font(font_bold(9.5))
                                                    .color(st_fg),
                                            );
                                        });
                                });
                                let mb = item.downloaded_bytes as f64 / (1024.0 * 1024.0);
                                let mode_lbl = AudioMode::from_str_lossy(&item.mode).label();
                                let meta_line = if mb > 0.05 {
                                    format!(
                                        "Серия {} · {} · {} · {:.1} МБ",
                                        item.episode, mode_lbl, item.quality_label, mb
                                    )
                                } else {
                                    format!(
                                        "Серия {} · {} · {}",
                                        item.episode, mode_lbl, item.quality_label
                                    )
                                };
                                ui.label(RichText::new(meta_line).size(12.0).color(pal.muted));

                                if item.status == DownloadStatus::Downloading
                                    || item.status == DownloadStatus::Queued
                                {
                                    let (br, _) = ui.allocate_exact_size(
                                        Vec2::new(mid_w, 5.0),
                                        Sense::hover(),
                                    );
                                    ui.painter().rect_filled(
                                        br,
                                        CornerRadius::same(3),
                                        pal.surface_3,
                                    );
                                    let fw = br.width() * (item.progress_pct / 100.0).clamp(0.0, 1.0);
                                    ui.painter().rect_filled(
                                        Rect::from_min_size(br.min, Vec2::new(fw, br.height())),
                                        CornerRadius::same(3),
                                        pal.accent,
                                    );
                                    ui.label(
                                        RichText::new(format!("{:.0}%", item.progress_pct))
                                            .size(11.0)
                                            .color(pal.text),
                                    );
                                } else if let Some(ref e) = item.error {
                                    ui.label(RichText::new(e).size(11.0).color(pal.bad_red));
                                }
                            },
                        );

                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            if item.status == DownloadStatus::Downloading
                                || item.status == DownloadStatus::Queued
                            {
                                if ghost_action_button(ui, "Отменить", pal) {
                                    cancel_id = Some(item.id.clone());
                                }
                            } else {
                                if ghost_action_button(ui, "Удалить", pal) {
                                    delete_item = Some(item.clone());
                                }
                                if item.status == DownloadStatus::Completed {
                                    let play_btn = egui::Button::new(
                                        RichText::new("Смотреть")
                                            .font(font_medium(12.0))
                                            .color(pal.accent_fg),
                                    )
                                    .fill(pal.accent)
                                    .stroke(Stroke::NONE)
                                    .corner_radius(CornerRadius::same(4))
                                    .min_size(Vec2::new(88.0, 28.0));
                                    let presp = ui.add(play_btn);
                                    if presp.hovered() {
                                        ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                                    }
                                    if presp.clicked() {
                                        play_item = Some(item.clone());
                                    }
                                }
                            }
                        });
                    });
                });
            ui.add_space(10.0);
        }

        if let Some(id) = cancel_id {
            self.downloader.cancel(&id);
            self.show_toast("Загрузка отменена");
        }
        if let Some(item) = delete_item {
            downloader::delete_download_files(&item);
            self.app_state.downloads.retain(|d| d.id != item.id);
            save_state(&self.app_state);
            self.show_toast("Файл удалён");
        }
        if let Some(item) = play_item {
            self.open_offline_download(ctx, item);
        }
    }

    fn draw_history_view(&mut self, ctx: &egui::Context, ui: &mut Ui) {
        let pal = Palette::for_theme(self.app_state.settings.theme);
        ui.horizontal(|ui| {
            let title = if self.app_state.history.is_empty() {
                "История просмотра".to_string()
            } else {
                format!("История просмотра ({})", self.app_state.history.len())
            };
            section_heading(ui, &title, None, pal);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                if ghost_action_button(ui, "На главную", pal) {
                    self.switch_view(ctx, View::Home);
                }
                if !self.app_state.history.is_empty() && ghost_action_button(ui, "Очистить историю", pal) {
                    self.app_state.history.clear();
                    save_state(&self.app_state);
                    self.show_toast("История очищена");
                }
            });
        });
        ui.add_space(14.0);
        if self.app_state.history.is_empty() {
            empty_state_card(
                ui,
                pal,
                "История пуста",
                "Включите любое аниме, прогресс просмотра сохранится автоматически.",
            );
        } else {
            self.draw_history_cards(ctx, ui, 100);
        }
    }

    fn draw_vocab_view(&mut self, ctx: &egui::Context, ui: &mut Ui) {
        let act = vocab_ui::draw_vocab_screen(
            ctx,
            ui,
            &mut self.vocab_ui,
            &mut self.app_state,
            &mut self.translator,
        );
        if act.vocab_mutated {
            self.rebuild_vocab_keys();
            if let Some(ref srv) = self.lan_sync {
                srv.update_snapshot(&self.app_state);
            }
        }
        if let Some(msg) = act.toast {
            self.show_toast(msg);
        }
        if let Some((akey, ep, ts_ms)) = act.jump_to {
            let resume = (ts_ms as f64 / 1000.0 - 1.5).max(0.0);
            if let Some(h) = self.app_state.history.iter().find(|h| h.key == akey).cloned() {
                let card = CatalogCard {
                    mal_id: h.mal_id,
                    aniliberty_id: h.aniliberty_id,
                    anilist_id: h.anilist_id,
                    anizone_slug: h.anizone_slug.clone(),
                    title_ru: h.title_ru.clone(),
                    title_en: h.title_en.clone(),
                    title_romaji: h.title_en.clone(),
                    poster: h.poster.clone(),
                    has_aniliberty: h.aniliberty_id.is_some(),
                    has_anizone: h.anizone_slug.is_some(),
                    ..Default::default()
                };
                self.open_anime(ctx, card, Some(h.parsed_mode()), Some(ep), resume);
            } else if let Some(b) = self.app_state.bookmarks.iter().find(|b| b.key == akey).cloned() {
                let card = b.to_catalog_card();
                self.open_anime(ctx, card, None, Some(ep), resume);
            } else {
                self.show_toast("Аниме не найдено в истории или библиотеке");
            }
        }
        if act.go_home {
            self.switch_view(ctx, View::Home);
        }
    }

    fn draw_search_view(&mut self, ctx: &egui::Context, ui: &mut Ui) {
        let pal = Palette::for_theme(self.app_state.settings.theme);
        let filtered: Vec<CatalogCard> = self
            .search_results
            .iter()
            .filter(|c| self.search_filter.matches(c))
            .cloned()
            .collect();
        ui.horizontal_wrapped(|ui| {
            let count_tag = if !self.search_loading && !self.search_results.is_empty() {
                Some(format!("{} НАЙДЕНО", filtered.len()))
            } else {
                None
            };
            section_heading(
                ui,
                &format!("Поиск: «{}»", self.search_query),
                count_tag.as_deref(),
                pal,
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                if ghost_action_button(ui, "На главную", pal) {
                    self.switch_view(ctx, View::Home);
                }
                if !self.search_results.is_empty() {
                    egui::Frame::NONE
                        .fill(pal.surface)
                        .stroke(Stroke::new(1.0_f32, pal.border))
                        .corner_radius(CornerRadius::same(4))
                        .inner_margin(Margin::same(2))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 3.0;
                                for f in HomeQuickFilter::ALL {
                                    if segmented_pill_tab(ui, f.label(), self.search_filter == f, pal) {
                                        self.search_filter = f;
                                    }
                                }
                            });
                        });
                }
            });
        });
        ui.add_space(14.0);
        if self.search_loading {
            draw_skeleton_grid(ctx, ui, 12);
        } else if filtered.is_empty() {
            empty_state_card(
                ui,
                pal,
                "Ничего не найдено",
                "Попробуйте другое название на русском, английском или ромадзи, либо смените фильтр.",
            );
        } else {
            self.draw_card_grid(ctx, ui, &filtered);
        }
    }

    fn draw_subtitle_core(
        painter: &Painter,
        anchor_x: f32,
        anchor_y: f32,
        max_w: f32,
        text: &str,
        font_size: f32,
        style: SubStyle,
        text_color: Color32,
    ) -> std::sync::Arc<egui::Galley> {
        let font_id = font_sub(font_size);

        let build_job = |color: Color32| {
            let mut job = LayoutJob::single_section(
                text.to_string(),
                TextFormat {
                    font_id: font_id.clone(),
                    color,
                    line_height: Some(font_size * 1.24_f32),
                    ..Default::default()
                },
            );
            job.halign = Align::Center;
            job.wrap.max_width = max_w;
            job
        };

        let main_galley = painter.layout_job(build_job(text_color));
        let text_size = main_galley.size();
        let text_origin = Pos2::new(anchor_x, anchor_y);

        match style {
            SubStyle::Outline => {
                let r = (font_size * 0.068_f32).clamp(1.2_f32, 2.5_f32);
                let d = r * 0.72_f32;
                let shadow_col = Color32::from_rgba_unmultiplied(0, 0, 0, 155);
                let outline_col = Color32::from_rgba_unmultiplied(0, 0, 0, 238);

                let sh_galley = painter.layout_job(build_job(shadow_col));
                painter.galley(
                    text_origin + Vec2::new(0.0_f32, r * 1.45_f32),
                    sh_galley,
                    shadow_col,
                );

                let out_galley = painter.layout_job(build_job(outline_col));
                let offsets = [
                    Vec2::new(-r, 0.0_f32),
                    Vec2::new(r, 0.0_f32),
                    Vec2::new(0.0_f32, -r),
                    Vec2::new(0.0_f32, r),
                    Vec2::new(-d, -d),
                    Vec2::new(d, -d),
                    Vec2::new(-d, d),
                    Vec2::new(d, d),
                ];
                for off in offsets {
                    painter.galley(text_origin + off, out_galley.clone(), outline_col);
                }
                painter.galley(text_origin, main_galley.clone(), text_color);
            }
            SubStyle::Shadow => {
                let s1 = Color32::from_rgba_unmultiplied(0, 0, 0, 195);
                let s2 = Color32::from_rgba_unmultiplied(0, 0, 0, 120);
                let g2 = painter.layout_job(build_job(s2));
                painter.galley(text_origin + Vec2::new(0.0_f32, 3.0_f32), g2, s2);
                let g1 = painter.layout_job(build_job(s1));
                painter.galley(text_origin + Vec2::new(1.0_f32, 1.5_f32), g1, s1);
                painter.galley(text_origin, main_galley.clone(), text_color);
            }
            SubStyle::Box => {
                let pad = Vec2::new(14.0_f32, 6.0_f32);
                let box_rect = Rect::from_center_size(
                    Pos2::new(anchor_x, anchor_y + text_size.y * 0.5_f32),
                    text_size + pad * 2.0_f32,
                );
                painter.rect_filled(
                    box_rect,
                    CornerRadius::same(6),
                    Color32::from_rgba_unmultiplied(0, 0, 0, 165),
                );
                painter.galley(text_origin, main_galley.clone(), text_color);
            }
        }
        main_galley
    }

    fn sub_word_spans(galley: &egui::Galley, origin: Pos2) -> Vec<(String, Rect, usize)> {
        let mut out = Vec::new();
        let mut seen: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
        for row in &galley.rows {
            if row.glyphs.is_empty() {
                continue;
            }
            let chars: Vec<char> = row.glyphs.iter().map(|g| g.chr).collect();
            for (start, end) in vocab::tokenize_chars(&chars) {
                if start >= end || end > row.glyphs.len() {
                    continue;
                }
                let word_raw: String = chars[start..end].iter().collect();
                let cleaned = translate::clean_word(&word_raw);
                if translate::is_translatable(&cleaned) {
                    let x0 = origin.x + row.glyphs[start].pos.x;
                    let last = &row.glyphs[end - 1];
                    let x1 = origin.x + last.pos.x + last.advance_width;
                    let wrect = Rect::from_min_max(
                        Pos2::new(x0, origin.y + row.rect.top()),
                        Pos2::new(x1, origin.y + row.rect.bottom()),
                    );
                    let cnt = seen.entry(cleaned.to_lowercase()).or_insert(0);
                    let occ = *cnt;
                    *cnt += 1;
                    out.push((cleaned, wrect, occ));
                }
            }
        }
        out
    }

    fn find_hovered_sub_word(
        spans: &[(String, Rect, usize)],
        pointer: Pos2,
    ) -> Option<(String, Rect, usize)> {
        for (cleaned, wrect, occ) in spans {
            let hit = wrect.expand2(Vec2::new(2.0_f32, 3.0_f32));
            if hit.contains(pointer) {
                return Some((cleaned.clone(), *wrect, *occ));
            }
        }
        None
    }

    fn draw_organic_subtitles(
        painter: &Painter,
        draw_rect: Rect,
        text: &str,
        base_size_pref: f32,
        style: SubStyle,
        bottom_margin: f32,
        text_color: Color32,
        pointer_pos: Option<Pos2>,
        marked: &HashSet<String>,
    ) -> (f32, Option<(String, Rect, usize)>) {
        let font_size =
            (draw_rect.height() * 0.048_f32 * (base_size_pref / 24.0_f32)).clamp(14.0_f32, 54.0_f32);
        let max_w = draw_rect.width() * 0.82_f32;
        let mut measure_job = LayoutJob::single_section(
            text.to_string(),
            TextFormat {
                font_id: font_sub(font_size),
                color: text_color,
                line_height: Some(font_size * 1.24_f32),
                ..Default::default()
            },
        );
        measure_job.halign = Align::Center;
        measure_job.wrap.max_width = max_w;
        let text_h = painter.layout_job(measure_job).size().y;
        let anchor_x = draw_rect.center().x;
        let anchor_y = draw_rect.bottom() - bottom_margin - text_h;
        let galley = Self::draw_subtitle_core(
            painter,
            anchor_x,
            anchor_y,
            max_w,
            text,
            font_size,
            style,
            text_color,
        );
        let spans = Self::sub_word_spans(&galley, Pos2::new(anchor_x, anchor_y));
        for (cleaned, wrect, _) in &spans {
            if marked.contains(&vocab::vocab_key(cleaned)) {
                painter.line_segment(
                    [
                        Pos2::new(wrect.left(), wrect.bottom() - 1.0_f32),
                        Pos2::new(wrect.right(), wrect.bottom() - 1.0_f32),
                    ],
                    Stroke::new(2.0_f32, MUTED),
                );
            }
        }
        let hovered = pointer_pos.and_then(|p| Self::find_hovered_sub_word(&spans, p));
        (text_h, hovered)
    }

    fn draw_video_surface(
        &mut self,
        ctx: &egui::Context,
        ui: &mut Ui,
        video_rect: Rect,
        osd_visible: bool,
    ) {
        let status = self.player.status.lock().map(|s| s.clone()).unwrap_or_default();
        if status.eos && !self.auto_next_fired && self.app_state.settings.auto_next && !self.playing_offline {
            self.auto_next_fired = true;
            self.save_progress(true);
            self.play_step(ctx, 1);
        }

        let pos_s = status.position_sec;

        // Background preload of next episode when <= 75s remain
        if status.duration_sec > 90.0 && (status.duration_sec - pos_s) <= 75.0 {
            self.maybe_preload_next_episode(ctx);
        }

        // Auto-skip OP/ED logic
        if self.app_state.settings.auto_skip_op_ed && status.is_playing {
            if let Some(ref op) = self.opening {
                if pos_s >= op.start && pos_s < op.stop - 2.0 && !self.auto_skipped_op {
                    self.auto_skipped_op = true;
                    let target = op.stop;
                    self.player.seek_sec(target);
                    self.trigger_center_osd("⏭ Опенинг пропущен");
                }
            }
            if let Some(ref ed) = self.ending {
                if pos_s >= ed.start && pos_s < ed.stop - 2.0 && !self.auto_skipped_ed {
                    self.auto_skipped_ed = true;
                    let target = ed.stop;
                    self.player.seek_sec(target);
                    self.trigger_center_osd("⏭ Эндинг пропущен");
                }
            }
        }

        let skip_info = if let Some(ref op) = self.opening {
            if pos_s >= op.start && pos_s < op.stop - 2.0 {
                Some(("Пропустить опенинг", op.stop))
            } else {
                None
            }
        } else {
            None
        }
        .or_else(|| {
            let ed = self.ending.as_ref()?;
            if pos_s >= ed.start && pos_s < ed.stop - 2.0 {
                Some(("Пропустить эндинг", ed.stop))
            } else {
                None
            }
        });

        let skip_rect = skip_info.map(|_| {
            let bottom_off = if self.fullscreen && osd_visible {
                98.0
            } else {
                24.0
            };
            Rect::from_min_size(
                Pos2::new(
                    video_rect.right() - 208.0,
                    video_rect.bottom() - bottom_off - 38.0,
                ),
                Vec2::new(186.0, 38.0),
            )
        });
        let skip_resp =
            skip_rect.map(|srect| ui.interact(srect, ui.id().with("skip_btn"), Sense::click()));
        let skip_interacted = skip_resp
            .as_ref()
            .map(|r| r.hovered() || r.clicked())
            .unwrap_or(false);

        let resp = ui.interact(video_rect, ui.id().with("video_canvas"), Sense::click());
        if resp.hovered() && !self.show_player_menu {
            let scroll_y = ctx.input(|i| i.smooth_scroll_delta.y);
            if scroll_y.abs() > 1.0_f32 {
                let step = if scroll_y > 0.0 { 0.05_f32 } else { -0.05_f32 };
                let new_vol = (self.app_state.settings.volume + step).clamp(0.0, 2.0);
                if (new_vol - self.app_state.settings.volume).abs() > 0.001 {
                    self.app_state.settings.volume = new_vol;
                    self.muted = false;
                    self.player.set_mute(false);
                    self.player.set_volume(new_vol as f64);
                    self.trigger_center_osd(format!("Громкость {}%", (new_vol * 100.0).round() as i32));
                }
            }
        }
        if resp.hovered() && ctx.input(|i| i.pointer.delta().length_sq() > 1.0_f32) {
            self.last_mouse_move = Instant::now();
        }
        if !skip_interacted && !self.sub_word_hover_prev {
            if resp.middle_clicked() {
                self.set_fullscreen(ctx, !self.fullscreen);
            } else if resp.double_clicked() {
                let rel_x = resp
                    .interact_pointer_pos()
                    .map(|p| (p.x - video_rect.left()) / video_rect.width().max(1.0))
                    .unwrap_or(0.5);
                if rel_x < 0.28 {
                    self.player.seek_sec((pos_s - 10.0).max(0.0));
                    self.trigger_center_osd("-10с");
                } else if rel_x > 0.72 {
                    self.player.seek_sec(pos_s + 10.0);
                    self.trigger_center_osd("+10с");
                } else {
                    self.show_player_menu = false;
                    self.set_fullscreen(ctx, !self.fullscreen);
                }
            } else if resp.clicked() {
                if self.show_player_menu {
                    self.show_player_menu = false;
                } else if !self.resolving && status.has_media {
                    let was_playing = status.is_playing;
                    self.player.toggle_pause();
                    self.paused_by_unfocus = false;
                    if was_playing {
                        self.save_progress(true);
                        self.trigger_center_osd("⏸ Пауза");
                    } else {
                        self.trigger_center_osd("▶ Пуск");
                    }
                }
                self.last_mouse_move = Instant::now();
            }
        }

        ui.painter().rect_filled(video_rect, CornerRadius::ZERO, BLACK);

        let mut draw_rect = video_rect;
        let use_gl = (self.app_state.settings.enhance_preset != EnhancePreset::Off
            || self.app_state.settings.frame_gen != FrameGenMode::Off)
            && !self.enhancer.has_failed();
        if use_gl {
            let (tw, th) = self.enhancer.frame_size();
            if tw > 0 && th > 0 {
                let aspect = tw as f32 / th as f32;
                let rect_aspect = video_rect.width() / video_rect.height().max(1.0);
                let draw_size = if rect_aspect > aspect {
                    Vec2::new(video_rect.height() * aspect, video_rect.height())
                } else {
                    Vec2::new(video_rect.width(), video_rect.width() / aspect)
                };
                draw_rect = Rect::from_center_size(video_rect.center(), draw_size);
                ui.painter().add(self.enhancer.paint_callback(
                    draw_rect,
                    self.app_state.settings.enhance_preset,
                    self.app_state.settings.enhance_strength,
                    self.app_state.settings.frame_gen,
                    status.is_playing,
                ));
                if self.app_state.settings.frame_gen != FrameGenMode::Off && status.is_playing {
                    ctx.request_repaint();
                }
            }
        } else if let Some(ref tex) = self.video_tex {
            let [tw, th] = tex.size();
            if tw > 0 && th > 0 {
                let aspect = tw as f32 / th as f32;
                let rect_aspect = video_rect.width() / video_rect.height().max(1.0);
                let draw_size = if rect_aspect > aspect {
                    Vec2::new(video_rect.height() * aspect, video_rect.height())
                } else {
                    Vec2::new(video_rect.width(), video_rect.width() / aspect)
                };
                draw_rect = Rect::from_center_size(video_rect.center(), draw_size);
                ui.painter().image(
                    tex.id(),
                    draw_rect,
                    Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                    WHITE,
                );
            }
        }

        // Organic dual subtitles (primary bottom, secondary stacked neatly above)
        let pos_ms = (status.position_sec * 1000.0) as i64;
        let base_bottom_margin = if self.fullscreen && osd_visible {
            96.0_f32
        } else if self.fullscreen {
            (draw_rect.height() * 0.055_f32).clamp(28.0_f32, 60.0_f32)
        } else {
            (draw_rect.height() * 0.048_f32).clamp(18.0_f32, 34.0_f32)
        };

        let pointer_pos = if self.show_player_menu || self.show_settings {
            None
        } else {
            ctx.input(|i| i.pointer.hover_pos())
        };
        let mut hovered_word: Option<(String, Rect, String, usize)> = None;

        let mut primary_h = 0.0_f32;
        if (self.sub_idx >= 0 || self.sub_idx == -2 || self.sub_idx == -3) && !self.sub_cues.is_empty() {
            // Silently prefetch Yandex NMT + align for upcoming cues so hover translation is 0ms
            self.translator
                .prefetch_upcoming(&self.sub_cues, pos_ms, self.sub_offset_ms);
            if let Some(text) =
                active_subtitle_text_with_offset(&self.sub_cues, pos_ms, self.sub_offset_ms)
            {
                let (h, hw) = Self::draw_organic_subtitles(
                    ui.painter(),
                    draw_rect,
                    &text,
                    self.app_state.settings.sub_font_size,
                    self.app_state.settings.sub_style,
                    base_bottom_margin,
                    SUB_WHITE,
                    pointer_pos,
                    &self.vocab_keys,
                );
                primary_h = h;
                if let Some((w, wr, occ)) = hw {
                    hovered_word = Some((w, wr, text, occ));
                }
            }
        }

        if self.sub2_idx >= 0 && !self.sub2_cues.is_empty() {
            self.translator
                .prefetch_upcoming(&self.sub2_cues, pos_ms, self.sub_offset_ms);
            if let Some(text2) =
                active_subtitle_text_with_offset(&self.sub2_cues, pos_ms, self.sub_offset_ms)
            {
                let sec_margin = if primary_h > 0.0 {
                    base_bottom_margin + primary_h + 10.0_f32
                } else {
                    base_bottom_margin
                };
                let (_, hw2) = Self::draw_organic_subtitles(
                    ui.painter(),
                    draw_rect,
                    &text2,
                    self.app_state.settings.sub_font_size * 0.84_f32,
                    self.app_state.settings.sub_style,
                    sec_margin,
                    SUB_SEC_WHITE,
                    pointer_pos,
                    &self.vocab_keys,
                );
                if hovered_word.is_none() {
                    if let Some((w, wr, occ)) = hw2 {
                        hovered_word = Some((w, wr, text2, occ));
                    }
                }
            }
        }

        // Hover-to-translate tooltip for subtitle words + LMB toggle in personal dictionary
        self.sub_word_hover_prev = hovered_word.is_some();
        if let Some((word, wrect, ctx_sent, occ)) = hovered_word {
            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
            ui.painter().line_segment(
                [Pos2::new(wrect.left(), wrect.bottom() - 1.0_f32), Pos2::new(wrect.right(), wrect.bottom() - 1.0_f32)],
                Stroke::new(2.0_f32, WHITE),
            );
            let tip_painter = ctx.layer_painter(egui::LayerId::new(
                egui::Order::Tooltip,
                ui.id().with("sub_word_translate"),
            ));
            let key = vocab::vocab_key(&word);
            let (
                header_label,
                main_line,
                phrase_line,
                sent_line,
                alts_line,
                ready_tr,
                ready_ctx_tr,
                ready_alts,
            ) = match self.translator.lookup_at(&word, &ctx_sent, occ) {
                LookupState::Ready(tr) => {
                    let mut hdr = word.clone();
                    if let Some(ref rd) = tr.reading {
                        hdr.push_str(&format!(" [{rd}]"));
                    }
                    if let Some(ref pos) = tr.pos {
                        hdr.push_str(&format!(" · {pos}"));
                    }
                    let sent_txt = if self.app_state.settings.sub_show_sentence_translation {
                        tr.sentence
                            .as_deref()
                            .map(str::trim)
                            .filter(|s| {
                                !s.is_empty() && s.to_lowercase() != tr.main.to_lowercase()
                            })
                            .map(str::to_string)
                            .unwrap_or_default()
                    } else {
                        String::new()
                    };
                    let alts_txt = if tr.alts.is_empty() {
                        String::new()
                    } else {
                        tr.alts.join(" · ")
                    };
                    (
                        hdr,
                        tr.main.clone(),
                        tr.phrase_hint
                            .as_ref()
                            .map(|p| format!("фраза: {p}"))
                            .unwrap_or_default(),
                        sent_txt,
                        alts_txt,
                        tr.main.clone(),
                        tr.sentence.clone().unwrap_or_default(),
                        tr.alts.clone(),
                    )
                }
                LookupState::Loading => (
                    word.clone(),
                    "Перевод...".to_string(),
                    String::new(),
                    String::new(),
                    String::new(),
                    String::new(),
                    String::new(),
                    Vec::new(),
                ),
                LookupState::Unavailable => (
                    word.clone(),
                    "Не удалось перевести".to_string(),
                    String::new(),
                    String::new(),
                    String::new(),
                    String::new(),
                    String::new(),
                    Vec::new(),
                ),
            };
            if ctx.input(|i| i.pointer.primary_clicked()) {
                let norm_ctx = translate::normalize_sentence(&ctx_sent);
                if let Some(existing_idx) = self
                    .app_state
                    .vocab
                    .iter()
                    .position(|w| vocab::vocab_key(&w.word) == key)
                {
                    let same_spot = self.app_state.vocab[existing_idx].episode == self.current_ep
                        && self.app_state.vocab[existing_idx]
                            .context
                            .eq_ignore_ascii_case(&norm_ctx);
                    if same_spot {
                        self.app_state.vocab.remove(existing_idx);
                        self.rebuild_vocab_keys();
                        save_state(&self.app_state);
                        self.show_toast(format!("Убрано из словаря: {word}"));
                    } else {
                        // Already in dictionary from another episode/sentence:
                        // never duplicate and never wipe SRS progress — enrich with new context & form!
                        let dst = &mut self.app_state.vocab[existing_idx];
                        let mut added_ctx = false;
                        if !word.eq_ignore_ascii_case(&dst.word)
                            && !dst.forms.iter().any(|f| f.eq_ignore_ascii_case(&word))
                        {
                            dst.forms.push(word.clone());
                        }
                        if dst.context.trim().is_empty() && !norm_ctx.is_empty() {
                            dst.context = norm_ctx;
                            if dst.context_translation.trim().is_empty() {
                                dst.context_translation = ready_ctx_tr;
                            }
                            added_ctx = true;
                        } else if !norm_ctx.is_empty()
                            && !norm_ctx.eq_ignore_ascii_case(&dst.context)
                            && !dst.extra_contexts.iter().any(|c| c.eq_ignore_ascii_case(&norm_ctx))
                            && dst.extra_contexts.len() < 4
                        {
                            dst.extra_contexts.push(norm_ctx);
                            added_ctx = true;
                        }
                        if !ready_tr.trim().is_empty() && !vocab::matches_any_meaning(dst, &ready_tr) {
                            if dst.translation.trim().is_empty() {
                                dst.translation = ready_tr;
                            } else {
                                dst.alt_translations.push(ready_tr);
                            }
                        }
                        let dst_word = dst.word.clone();
                        save_state(&self.app_state);
                        if added_ctx {
                            self.show_toast(format!("Уже в словаре (+новый пример): {dst_word}"));
                        } else {
                            self.show_toast(format!("Уже в словаре: {dst_word}"));
                        }
                    }
                } else {
                    let now = now_millis();
                    let cur_pos_sec = self
                        .player
                        .status
                        .lock()
                        .map(|s| s.position_sec)
                        .unwrap_or(0.0);
                    let ts_ms = (cur_pos_sec.max(0.0) * 1000.0) as u64;
                    let (anime_title, anime_key) = self
                        .anime
                        .as_ref()
                        .map(|a| (a.meta.display_title.clone(), a.meta.history_key()))
                        .unwrap_or_default();
                    let mut clip_path = String::new();
                    if let Some(ref media_url) = self.current_media_url {
                        let slug_c = downloader::sanitize_slug(&key);
                        let cp = tts::clips_dir()
                            .join(format!("{slug_c}_ep{}_{}.mp3", self.current_ep, ts_ms / 1000));
                        clip_path = cp.to_string_lossy().into_owned();
                        tts::capture_episode_clip_async(media_url.clone(), cur_pos_sec, cp);
                    }
                    let mut forms = Vec::new();
                    let base_word = if key != word.to_lowercase() && vocab::detect_lang(&word) == "en" {
                        forms.push(word.clone());
                        key.clone()
                    } else {
                        word.clone()
                    };
                    self.app_state.vocab.push(VocabWord {
                        word: base_word.clone(),
                        key: key.clone(),
                        lang: vocab::detect_lang(&word).to_string(),
                        translation: ready_tr,
                        alt_translations: ready_alts,
                        context: norm_ctx,
                        context_translation: ready_ctx_tr,
                        anime_title,
                        anime_key,
                        episode: self.current_ep,
                        timestamp_ms: ts_ms,
                        clip_path,
                        added_at: now,
                        correct: 0,
                        wrong: 0,
                        level: 0,
                        due_at: now,
                        forms,
                        ..Default::default()
                    });
                    self.rebuild_vocab_keys();
                    save_state(&self.app_state);
                    if let Some(ref srv) = self.lan_sync {
                        srv.update_snapshot(&self.app_state);
                    }
                    self.show_toast(format!("В словарь: {base_word}"));
                }
            }
            let pal = Palette::for_theme(self.app_state.settings.theme);
            let marked_now = self.vocab_keys.contains(&key);
            let mark_icon = if marked_now { "★" } else { "+" };
            let max_tip_w = 360.0_f32;
            let word_galley = tip_painter.layout_no_wrap(header_label, font_medium(11.0), pal.muted);
            let icon_galley = tip_painter.layout_no_wrap(
                mark_icon.to_string(),
                font_bold(12.5),
                if marked_now { pal.accent } else { pal.muted_dim },
            );
            let main_galley = tip_painter.layout_job({
                let mut j = LayoutJob::single_section(
                    main_line,
                    TextFormat {
                        font_id: font_bold(14.5),
                        color: pal.text,
                        ..Default::default()
                    },
                );
                j.wrap.max_width = max_tip_w;
                j
            });
            let phrase_galley = if phrase_line.is_empty() {
                None
            } else {
                Some(tip_painter.layout_job({
                    let mut j = LayoutJob::single_section(
                        phrase_line,
                        TextFormat {
                            font_id: font_medium(11.5),
                            color: pal.accent,
                            ..Default::default()
                        },
                    );
                    j.wrap.max_width = max_tip_w;
                    j
                }))
            };
            let sent_galley = if sent_line.is_empty() {
                None
            } else {
                Some(tip_painter.layout_job({
                    let mut j = LayoutJob::single_section(
                        sent_line,
                        TextFormat {
                            font_id: FontId::proportional(11.5),
                            color: pal.muted,
                            ..Default::default()
                        },
                    );
                    j.wrap.max_width = max_tip_w;
                    j
                }))
            };
            let alts_galley = if alts_line.is_empty() {
                None
            } else {
                Some(tip_painter.layout_job({
                    let mut j = LayoutJob::single_section(
                        alts_line,
                        TextFormat {
                            font_id: FontId::proportional(11.0),
                            color: pal.muted_dim,
                            ..Default::default()
                        },
                    );
                    j.wrap.max_width = max_tip_w;
                    j
                }))
            };
            let pad = Vec2::new(12.0_f32, 9.0_f32);
            let header_w = word_galley.size().x + 14.0_f32 + icon_galley.size().x;
            let header_h = word_galley.size().y.max(icon_galley.size().y);
            let mut inner_w = header_w.max(main_galley.size().x);
            let mut inner_h = header_h + 3.0_f32 + main_galley.size().y;
            if let Some(ref pg) = phrase_galley {
                inner_w = inner_w.max(pg.size().x);
                inner_h += 4.0_f32 + pg.size().y;
            }
            if let Some(ref sg) = sent_galley {
                inner_w = inner_w.max(sg.size().x);
                inner_h += 5.0_f32 + sg.size().y;
            }
            if let Some(ref ag) = alts_galley {
                inner_w = inner_w.max(ag.size().x);
                inner_h += 4.0_f32 + ag.size().y;
            }
            let tip_size = Vec2::new(inner_w + pad.x * 2.0_f32, inner_h + pad.y * 2.0_f32);
            let screen = ctx.screen_rect();
            let min_x = screen.left() + tip_size.x * 0.5_f32 + 8.0_f32;
            let max_x = screen.right() - tip_size.x * 0.5_f32 - 8.0_f32;
            let tip_x = if min_x <= max_x {
                wrect.center().x.clamp(min_x, max_x)
            } else {
                screen.center().x
            };
            let tip_bottom = (wrect.top() - 8.0_f32).max(screen.top() + tip_size.y + 8.0_f32);
            let tip_rect = Rect::from_min_size(
                Pos2::new(tip_x - tip_size.x * 0.5_f32, tip_bottom - tip_size.y),
                tip_size,
            );
            tip_painter.rect(
                tip_rect,
                CornerRadius::same(4),
                Color32::from_rgba_unmultiplied(pal.surface.r(), pal.surface.g(), pal.surface.b(), 248),
                Stroke::new(1.0_f32, pal.border_strong),
                StrokeKind::Inside,
            );
            let mut cy = tip_rect.top() + pad.y;
            let cx = tip_rect.left() + pad.x;
            tip_painter.galley(Pos2::new(cx, cy), word_galley, pal.muted);
            tip_painter.galley(
                Pos2::new(tip_rect.right() - pad.x - icon_galley.size().x, cy - 1.0_f32),
                icon_galley,
                if marked_now { pal.accent } else { pal.muted_dim },
            );
            cy += header_h + 3.0_f32;
            tip_painter.galley(Pos2::new(cx, cy), main_galley.clone(), pal.text);
            cy += main_galley.size().y;
            if let Some(pg) = phrase_galley {
                cy += 4.0_f32;
                let ph = pg.size().y;
                tip_painter.galley(Pos2::new(cx, cy), pg, pal.accent);
                cy += ph;
            }
            if let Some(sg) = sent_galley {
                cy += 5.0_f32;
                let sh = sg.size().y;
                tip_painter.galley(Pos2::new(cx, cy), sg, pal.muted);
                cy += sh;
            }
            if let Some(ag) = alts_galley {
                cy += 4.0_f32;
                tip_painter.galley(Pos2::new(cx, cy), ag, pal.muted_dim);
            }
        }

        // Visual indicator while dragging external subtitle file over window
        if !ctx.input(|i| i.raw.hovered_files.is_empty()) {
            ui.painter().rect(
                video_rect.shrink(6.0),
                CornerRadius::same(4),
                Color32::from_rgba_unmultiplied(0, 0, 0, 140),
                Stroke::new(2.0_f32, WHITE),
                StrokeKind::Inside,
            );
            ui.painter().text(
                video_rect.center(),
                Align2::CENTER_CENTER,
                "Отпустите файл субтитров (.srt / .ass / .vtt)",
                font_bold(16.0),
                WHITE,
            );
        }

        if let (Some((label, target)), Some(srect), Some(sresp)) = (skip_info, skip_rect, skip_resp) {
            let pal = Palette::for_theme(self.app_state.settings.theme);
            let hovered = sresp.hovered();
            if hovered {
                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            ui.painter().rect(
                srect,
                CornerRadius::same(4),
                if hovered {
                    pal.accent
                } else {
                    Color32::from_rgba_unmultiplied(pal.surface.r(), pal.surface.g(), pal.surface.b(), 228)
                },
                Stroke::new(1.5_f32, pal.accent),
                StrokeKind::Inside,
            );
            ui.painter().text(
                srect.center(),
                Align2::CENTER_CENTER,
                label,
                font_bold(12.5),
                if hovered { pal.accent_fg } else { pal.text },
            );
            if sresp.clicked() {
                self.player.seek_sec(target);
            }
        }

        if self.resolving {
            self.draw_video_message(ui, video_rect, "Поиск источников RU и ENG...");
        } else if let Some(ref err) = status.error {
            self.draw_video_message(ui, video_rect, err);
        } else if status.is_loading {
            self.draw_video_message(ui, video_rect, "Буферизация видео...");
        }

        // Brief center-screen OSD pill for Play / Pause / Seek / Volume gestures
        if let Some((ref text, at)) = self.center_osd.clone() {
            let elapsed = at.elapsed().as_secs_f32();
            if elapsed < 0.70 {
                let alpha = if elapsed < 0.12 {
                    elapsed / 0.12
                } else if elapsed > 0.42 {
                    (1.0 - (elapsed - 0.42) / 0.28).clamp(0.0, 1.0)
                } else {
                    1.0
                };
                let pill_w = (text.chars().count() as f32 * 11.5 + 38.0).clamp(86.0, 260.0);
                let pill_r = Rect::from_center_size(video_rect.center(), Vec2::new(pill_w, 48.0));
                let bg = Color32::from_rgba_unmultiplied(0, 0, 0, (215.0 * alpha) as u8);
                let fg = Color32::from_rgba_unmultiplied(255, 255, 255, (255.0 * alpha) as u8);
                ui.painter().rect(pill_r, CornerRadius::same(4), bg, Stroke::new(1.0_f32, fg), StrokeKind::Inside);
                ui.painter().text(pill_r.center(), Align2::CENTER_CENTER, text, font_bold(17.0), fg);
                ctx.request_repaint_after(std::time::Duration::from_millis(16));
            } else {
                self.center_osd = None;
            }
        }
    }

    fn draw_video_message(&self, ui: &Ui, rect: Rect, msg: &str) {
        ui.painter().rect_filled(
            rect,
            CornerRadius::ZERO,
            Color32::from_rgba_unmultiplied(0, 0, 0, 195),
        );
        ui.painter()
            .text(rect.center(), Align2::CENTER_CENTER, msg, font_medium(15.0), WHITE);
    }

    fn player_summary_badge(&self) -> String {
        let q_s = if self.playing_offline {
            "Офлайн".to_string()
        } else if self.mode == AudioMode::RuDub {
            self.ru_quality
                .map(|q| format!("{q}p"))
                .unwrap_or_else(|| "Авто".to_string())
        } else {
            self.eng_quality
                .map(|q| format!("{q}p"))
                .unwrap_or_else(|| "Авто".to_string())
        };
        let sub_on = self.sub_idx >= 0 || self.sub_idx == -2 || self.sub_idx == -3;
        if sub_on {
            format!("{q_s} · Сабы")
        } else {
            q_s
        }
    }

    fn draw_player_menu(&mut self, ctx: &egui::Context, anchor_pos: Pos2, max_h: f32) {
        if !self.show_player_menu {
            return;
        }
        let pal = Palette::for_theme(self.app_state.settings.theme);
        let anime = self.anime.clone();
        let mut close_menu = false;

        egui::Area::new(egui::Id::new("player_settings_menu"))
            .order(egui::Order::Foreground)
            .pivot(Align2::RIGHT_BOTTOM)
            .fixed_pos(anchor_pos)
            .show(ctx, |ui| {
                egui::Frame::NONE
                    .fill(Color32::from_rgba_unmultiplied(pal.surface.r(), pal.surface.g(), pal.surface.b(), 252))
                    .stroke(Stroke::new(1.0_f32, pal.border_strong))
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(Margin::same(14))
                    .show(ui, |ui| {
                        ui.set_width(356.0);
                        ui.spacing_mut().item_spacing.y = 10.0;

                        // Header
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("Настройки плеера")
                                    .font(font_bold(14.5))
                                    .color(pal.text),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let (cr, cresp) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::click());
                                if cresp.hovered() {
                                    ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                                    ui.painter().rect_filled(cr, CornerRadius::same(4), pal.surface_3);
                                }
                                ui.painter().text(
                                    cr.center(),
                                    Align2::CENTER_CENTER,
                                    "✕",
                                    font_bold(12.0),
                                    if cresp.hovered() { pal.text } else { pal.muted },
                                );
                                if cresp.clicked() {
                                    close_menu = true;
                                }
                            });
                        });

                        // 2-Tab Segmented Switcher (Видео | Сабы) — no duplicate global settings
                        egui::Frame::NONE
                            .fill(pal.bg)
                            .stroke(Stroke::new(1.0_f32, pal.border))
                            .corner_radius(CornerRadius::same(4))
                            .inner_margin(Margin::same(2))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 2.0;
                                    let tab_w = (ui.available_width() - 2.0) / 2.0;
                                    for (tab, lbl) in [
                                        (PlayerMenuTab::Video, "Видео и звук"),
                                        (PlayerMenuTab::Subtitles, "Субтитры"),
                                    ] {
                                        let active = self.player_menu_tab == tab;
                                        let (tr, tresp) = ui.allocate_exact_size(Vec2::new(tab_w, 26.0), Sense::click());
                                        if tresp.hovered() {
                                            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                                        }
                                        let ht = ctx.animate_bool_with_time(tresp.id, tresp.hovered(), 0.12_f32);
                                        if active {
                                            ui.painter().rect_filled(tr, CornerRadius::same(3), pal.accent);
                                        } else if ht > 0.02 {
                                            ui.painter().rect_filled(
                                                tr,
                                                CornerRadius::same(3),
                                                Color32::from_rgba_unmultiplied(
                                                    pal.surface_2.r(),
                                                    pal.surface_2.g(),
                                                    pal.surface_2.b(),
                                                    (220.0 * ht).round() as u8,
                                                ),
                                            );
                                        }
                                        ui.painter().text(
                                            tr.center(),
                                            Align2::CENTER_CENTER,
                                            lbl,
                                            font_medium(12.0),
                                            if active { pal.accent_fg } else { theme::blend_color(pal.muted, pal.text, ht) },
                                        );
                                        if tresp.clicked() {
                                            self.player_menu_tab = tab;
                                        }
                                    }
                                });
                            });

                        egui::ScrollArea::vertical()
                            .id_salt(("pm_scroll", self.player_menu_tab as u8))
                            .max_height((max_h - 90.0).clamp(180.0, 420.0))
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing.y = 9.0;
                                let mut changed = false;

                                match self.player_menu_tab {
                                    PlayerMenuTab::Video => {
                                        // Dub / audio language selector right inside the player menu (also works in fullscreen!)
                                        if !self.playing_offline {
                                            if let Some(ref a) = anime {
                                                let has_ru = !a.ru_episodes.is_empty();
                                                let mut next_mode_menu: Option<AudioMode> = None;
                                                ui.label(RichText::new("Озвучка").font(font_medium(12.0)).color(pal.muted));
                                                ui.horizontal_wrapped(|ui| {
                                                    ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                                                    for (m, lbl, avail) in [
                                                        (AudioMode::RuDub, "RU Dub", has_ru),
                                                        (AudioMode::EngDub, "ENG Dub", true),
                                                        (AudioMode::EngSub, "Оригинал", true),
                                                    ] {
                                                        if avail && chip_button(ui, lbl, self.mode == m) && self.mode != m {
                                                            next_mode_menu = Some(m);
                                                        }
                                                    }
                                                });
                                                if let Some(m) = next_mode_menu {
                                                    self.switch_mode(ctx, m);
                                                }
                                            }
                                        }
                                        // Quality chips
                                        if self.mode == AudioMode::RuDub && !self.playing_offline {
                                            if let Some(ref a) = anime {
                                                if let Some(ep) = a
                                                    .ru_episodes
                                                    .iter()
                                                    .find(|e| e.ordinal == self.current_ep)
                                                {
                                                    let avail = ep.available_qualities();
                                                    if !avail.is_empty() {
                                                        ui.label(RichText::new("Качество").font(font_medium(12.0)).color(pal.muted));
                                                        ui.horizontal_wrapped(|ui| {
                                                            ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                                                            for q in avail {
                                                                let active = self.ru_quality == Some(q);
                                                                if chip_button(ui, &format!("{q}p"), active) {
                                                                    self.ru_quality = Some(q);
                                                                    let pos = self
                                                                        .player
                                                                        .status
                                                                        .lock()
                                                                        .map(|s| s.position_sec)
                                                                        .unwrap_or(0.0);
                                                                    if let (Some(proxy), Some(raw)) =
                                                                        (&self.proxy, ep.url_for_quality(Some(q)))
                                                                    {
                                                                        let lu = proxy.hls_url(raw, None, None, None);
                                                                        self.current_media_url = Some(lu.clone());
                                                                        self.player.open(lu, pos);
                                                                    }
                                                                    self.show_toast(format!("Качество: {q}p"));
                                                                }
                                                            }
                                                        });
                                                    }
                                                }
                                            }
                                        } else if let Some(stream) = self.eng_stream.clone() {
                                            if !stream.qualities.is_empty() {
                                                ui.label(RichText::new("Качество").font(font_medium(12.0)).color(pal.muted));
                                                ui.horizontal_wrapped(|ui| {
                                                    ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                                                    if chip_button(ui, "Авто", self.eng_quality.is_none()) {
                                                        self.eng_quality = None;
                                                        let pos = self
                                                            .player
                                                            .status
                                                            .lock()
                                                            .map(|s| s.position_sec)
                                                            .unwrap_or(0.0);
                                                        self.open_eng_filtered(pos);
                                                        self.show_toast("Качество: Авто");
                                                    }
                                                    for q in stream.qualities {
                                                        if chip_button(ui, &format!("{q}p"), self.eng_quality == Some(q)) {
                                                            self.eng_quality = Some(q);
                                                            let pos = self
                                                                .player
                                                                .status
                                                                .lock()
                                                                .map(|s| s.position_sec)
                                                                .unwrap_or(0.0);
                                                            self.open_eng_filtered(pos);
                                                            self.show_toast(format!("Качество: {q}p"));
                                                        }
                                                    }
                                                });
                                            }
                                            if self.mode != AudioMode::RuDub && !stream.audio_tracks.is_empty() {
                                                ui.label(RichText::new("Аудиодорожка").font(font_medium(12.0)).color(pal.muted));
                                                let cur_name = stream
                                                    .audio_tracks
                                                    .get(self.eng_audio_idx)
                                                    .map(|t| t.name.as_str())
                                                    .unwrap_or("Audio");
                                                egui::ComboBox::from_id_salt("pm_audio_cb")
                                                    .width(ui.available_width())
                                                    .selected_text(truncate_chars(cur_name, 30))
                                                    .show_ui(ui, |ui| {
                                                        for (i, t) in stream.audio_tracks.iter().enumerate() {
                                                            if select_item(ui, self.eng_audio_idx == i, &t.name) {
                                                                self.eng_audio_idx = i;
                                                                let pos = self
                                                                    .player
                                                                    .status
                                                                    .lock()
                                                                    .map(|s| s.position_sec)
                                                                    .unwrap_or(0.0);
                                                                self.open_eng_filtered(pos);
                                                                self.show_toast(format!("Аудио: {}", t.name));
                                                            }
                                                        }
                                                    });
                                            }
                                        }

                                        // Speed chips
                                        ui.label(RichText::new("Скорость").font(font_medium(12.0)).color(pal.muted));
                                        ui.horizontal_wrapped(|ui| {
                                            ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                                            for r in [0.75_f64, 1.0, 1.25, 1.5, 2.0] {
                                                let lbl = if (r - 1.0).abs() < 0.01 {
                                                    "1×".to_string()
                                                } else {
                                                    format!("{r}×")
                                                };
                                                if chip_button(ui, &lbl, (self.playback_rate - r).abs() < 0.01) {
                                                    self.playback_rate = r;
                                                    self.player.set_rate(r);
                                                }
                                            }
                                        });
                                    }

                                    PlayerMenuTab::Subtitles => {
                                        let eng_subs = self
                                            .eng_stream
                                            .as_ref()
                                            .filter(|s| self.mode != AudioMode::RuDub && !s.subtitles.is_empty())
                                            .map(|s| s.subtitles.clone());
                                        let asr_cached = self
                                            .current_asr_cache_path()
                                            .map(|p| p.exists())
                                            .unwrap_or(false);

                                        // Live AI dubtitles from audio track (Whisper)
                                        if self.asr_running {
                                            ui.horizontal(|ui| {
                                                ui.label(
                                                    RichText::new(truncate_chars(&self.asr_status, 34))
                                                        .size(11.5)
                                                        .color(pal.text),
                                                );
                                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                                    if ghost_action_button(ui, "✕", pal) {
                                                        self.cancel_asr();
                                                    }
                                                });
                                            });
                                            let bw = ui.available_width();
                                            let (br, _) = ui.allocate_exact_size(Vec2::new(bw, 5.0), Sense::hover());
                                            ui.painter().rect_filled(br, CornerRadius::same(3), pal.surface_3);
                                            let fw = br.width() * (self.asr_pct / 100.0).clamp(0.0, 1.0);
                                            ui.painter().rect_filled(
                                                Rect::from_min_size(br.min, Vec2::new(fw, br.height())),
                                                CornerRadius::same(3),
                                                pal.accent,
                                            );
                                        } else {
                                            let ai_lbl = if self.sub_idx == -3 {
                                                "Из озвучки (активно)".to_string()
                                            } else if asr_cached {
                                                "Из озвучки (в кэше)".to_string()
                                            } else {
                                                "Распознать из озвучки".to_string()
                                            };
                                            let active_ai = self.sub_idx == -3;
                                            let ai_btn = egui::Button::new(
                                                RichText::new(ai_lbl)
                                                    .font(font_medium(12.0))
                                                    .color(if active_ai { pal.accent_fg } else { pal.text }),
                                            )
                                            .fill(if active_ai { pal.accent } else { pal.surface_2 })
                                            .stroke(Stroke::new(
                                                1.0_f32,
                                                if active_ai { pal.accent } else { pal.border_strong },
                                            ))
                                            .corner_radius(CornerRadius::same(4))
                                            .min_size(Vec2::new(ui.available_width(), 30.0));
                                            let ai_resp = ui.add(ai_btn);
                                            if ai_resp.hovered() {
                                                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                                            }
                                            if ai_resp.clicked() {
                                                if self.sub_idx == -3 {
                                                    self.load_subtitle(ctx, -1);
                                                } else {
                                                    self.start_asr_for_current(ctx);
                                                }
                                            }
                                        }

                                        if let Some(subs) = eng_subs {
                                            let sel1 = if self.sub_loading {
                                                "Загрузка...".to_string()
                                            } else if self.sub_idx == -3 {
                                                "Из озвучки (AI)".to_string()
                                            } else if self.sub_idx == -2 {
                                                format!(
                                                    "Файл: {}",
                                                    self.external_sub_name.as_deref().unwrap_or("SRT")
                                                )
                                            } else if self.sub_idx < 0 {
                                                "Выкл".to_string()
                                            } else {
                                                subs.get(self.sub_idx as usize)
                                                    .map(|s| s.title.clone())
                                                    .unwrap_or_else(|| "Вкл".to_string())
                                            };
                                            egui::ComboBox::from_id_salt("pm_sub1_cb")
                                                .width(ui.available_width())
                                                .selected_text(format!("Сабы 1: {}", truncate_chars(&sel1, 26)))
                                                .show_ui(ui, |ui| {
                                                    if select_item(ui, self.sub_idx == -1, "Выкл") {
                                                        self.cancel_asr();
                                                        self.load_subtitle(ctx, -1);
                                                    }
                                                    for (i, s) in subs.iter().enumerate() {
                                                        if select_item(ui, self.sub_idx == i as i32, &s.title) {
                                                            self.cancel_asr();
                                                            self.load_subtitle(ctx, i as i32);
                                                            self.show_toast(format!("Сабы 1: {}", s.title));
                                                        }
                                                    }
                                                });

                                            let sel2 = if self.sub2_loading {
                                                "Загрузка...".to_string()
                                            } else if self.sub2_idx < 0 {
                                                "Выкл".to_string()
                                            } else {
                                                subs.get(self.sub2_idx as usize)
                                                    .map(|s| s.title.clone())
                                                    .unwrap_or_else(|| "Вкл".to_string())
                                            };
                                            egui::ComboBox::from_id_salt("pm_sub2_cb")
                                                .width(ui.available_width())
                                                .selected_text(format!("Сабы 2: {}", truncate_chars(&sel2, 26)))
                                                .show_ui(ui, |ui| {
                                                    if select_item(ui, self.sub2_idx == -1, "Выкл") {
                                                        self.load_subtitle_secondary(ctx, -1);
                                                    }
                                                    for (i, s) in subs.iter().enumerate() {
                                                        if select_item(ui, self.sub2_idx == i as i32, &s.title) {
                                                            self.load_subtitle_secondary(ctx, i as i32);
                                                            self.show_toast(format!("Сабы 2: {}", s.title));
                                                        }
                                                    }
                                                });
                                        } else if self.sub_idx == -2 {
                                            ui.horizontal(|ui| {
                                                ui.label(
                                                    RichText::new(format!(
                                                        "Файл: {}",
                                                        truncate_chars(
                                                            self.external_sub_name.as_deref().unwrap_or("SRT"),
                                                            24
                                                        )
                                                    ))
                                                    .size(12.0)
                                                    .color(pal.text),
                                                );
                                                if ghost_action_button(ui, "Выкл", pal) {
                                                    self.load_subtitle(ctx, -1);
                                                }
                                            });
                                        }

                                        if self.sub_idx >= 0 || self.sub_idx == -2 || self.sub_idx == -3 {
                                            ui.horizontal(|ui| {
                                                ui.label(RichText::new("Сдвиг:").size(12.0).color(pal.muted));
                                                if ghost_action_button(ui, "-0.5с", pal) {
                                                    self.sub_offset_ms -= 500;
                                                }
                                                if ghost_action_button(
                                                    ui,
                                                    &format!("{:+.1}с", self.sub_offset_ms as f32 / 1000.0),
                                                    pal,
                                                ) {
                                                    self.sub_offset_ms = 0;
                                                }
                                                if ghost_action_button(ui, "+0.5с", pal) {
                                                    self.sub_offset_ms += 500;
                                                }
                                            });
                                        }

                                        if toggle_row(
                                            ui,
                                            "Перевод фразы при наведении",
                                            &mut self.app_state.settings.sub_show_sentence_translation,
                                            pal,
                                        ) {
                                            changed = true;
                                        }
                                    }
                                }

                                if changed {
                                    save_state(&self.app_state);
                                }
                            });
                    });
            });

        if close_menu {
            self.show_player_menu = false;
        }
    }

    fn draw_playback_deck(&mut self, ctx: &egui::Context, ui: &mut Ui, floating: bool) {
        let status = self.player.status.lock().map(|s| s.clone()).unwrap_or_default();
        let dur = status.duration_sec.max(0.0);
        let display_pos = if self.scrubbing {
            self.scrub_pos
        } else {
            status.position_sec
        };

        let pal = Palette::for_theme(self.app_state.settings.theme);
        let bg = if floating {
            Color32::from_rgba_unmultiplied(pal.surface.r(), pal.surface.g(), pal.surface.b(), 234)
        } else {
            pal.surface
        };

        egui::Frame::NONE
            .fill(bg)
            .stroke(if floating {
                Stroke::new(1.0_f32, pal.border_strong)
            } else {
                Stroke::NONE
            })
            .corner_radius(if floating {
                CornerRadius::same(6)
            } else {
                CornerRadius::ZERO
            })
            .inner_margin(Margin::symmetric(14, 8))
            .show(ui, |ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 6.0;

                    // Full-width seekbar smoothly expanding 3px -> 7px on hover/drag
                    let bar_w = ui.available_width();
                    let (bar_rect, bar_resp) =
                        ui.allocate_exact_size(Vec2::new(bar_w, 18.0), Sense::click_and_drag());
                    let active = bar_resp.hovered() || bar_resp.dragged();
                    let expand_t = ctx.animate_bool_with_time(
                        ui.id().with("seek_expand"),
                        active,
                        0.12_f32,
                    );
                    let track_h = 3.0_f32 + 4.0_f32 * expand_t;
                    let track_rect =
                        Rect::from_center_size(bar_rect.center(), Vec2::new(bar_w, track_h));
                    ui.painter().rect_filled(
                        track_rect,
                        CornerRadius::same(4),
                        pal.surface_3,
                    );

                    // Buffered range bar behind playhead
                    if dur > 0.0 && status.buffered_sec > 0.0 {
                        let buf_frac = (status.buffered_sec / dur).clamp(0.0, 1.0) as f32;
                        let buf_rect = Rect::from_min_size(
                            track_rect.min,
                            Vec2::new(track_rect.width() * buf_frac, track_rect.height()),
                        );
                        ui.painter()
                            .rect_filled(buf_rect, CornerRadius::same(3), pal.border_strong);
                    }

                    // Chapter markers (Opening / Ending) in semantic amber
                    if dur > 0.0 {
                        for range in [self.opening.as_ref(), self.ending.as_ref()].into_iter().flatten() {
                            let s_f = (range.start / dur).clamp(0.0, 1.0) as f32;
                            let e_f = (range.stop / dur).clamp(0.0, 1.0) as f32;
                            if e_f > s_f {
                                let x0 = track_rect.left() + track_rect.width() * s_f;
                                let x1 = track_rect.left() + track_rect.width() * e_f;
                                ui.painter().rect_filled(
                                    Rect::from_min_max(Pos2::new(x0, track_rect.top()), Pos2::new(x1, track_rect.bottom())),
                                    CornerRadius::same(2),
                                    Color32::from_rgba_unmultiplied(pal.warning.r(), pal.warning.g(), pal.warning.b(), 170),
                                );
                                ui.painter().line_segment(
                                    [Pos2::new(x0, track_rect.top() - 2.0), Pos2::new(x0, track_rect.bottom() + 2.0)],
                                    Stroke::new(2.0_f32, pal.warning),
                                );
                                ui.painter().line_segment(
                                    [Pos2::new(x1, track_rect.top() - 2.0), Pos2::new(x1, track_rect.bottom() + 2.0)],
                                    Stroke::new(2.0_f32, pal.warning),
                                );
                            }
                        }
                    }

                    let frac = if dur > 0.0 {
                        (display_pos / dur).clamp(0.0, 1.0) as f32
                    } else {
                        0.0
                    };
                    let fill_w = track_rect.width() * frac;
                    let fill_rect =
                        Rect::from_min_size(track_rect.min, Vec2::new(fill_w, track_rect.height()));
                    ui.painter()
                        .rect_filled(fill_rect, CornerRadius::same(3), pal.accent);
                    if active {
                        ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                        let thumb_c = Pos2::new(track_rect.left() + fill_w, track_rect.center().y);
                        ui.painter().rect_filled(
                            Rect::from_center_size(thumb_c, Vec2::new(8.0, 14.0)),
                            CornerRadius::same(2),
                            pal.accent,
                        );
                    }

                    if dur > 0.0 {
                        if let Some(hp) = bar_resp.hover_pos() {
                            let hf = ((hp.x - track_rect.left()) / track_rect.width())
                                .clamp(0.0, 1.0) as f64;
                            let hsec = hf * dur;
                            let chapter_lbl = if self
                                .opening
                                .as_ref()
                                .map(|r| hsec >= r.start && hsec <= r.stop)
                                .unwrap_or(false)
                            {
                                " · OP"
                            } else if self
                                .ending
                                .as_ref()
                                .map(|r| hsec >= r.start && hsec <= r.stop)
                                .unwrap_or(false)
                            {
                                " · ED"
                            } else {
                                ""
                            };
                            let tip_text = format!("{}{chapter_lbl}", format_time(hsec));
                            let tip_w = if chapter_lbl.is_empty() { 52.0 } else { 88.0 };
                            let tip_rect = Rect::from_center_size(
                                Pos2::new(
                                    hp.x.clamp(track_rect.left() + tip_w * 0.5, track_rect.right() - tip_w * 0.5),
                                    bar_rect.top() - 16.0,
                                ),
                                Vec2::new(tip_w, 22.0),
                            );
                            let tip_painter = ctx.layer_painter(egui::LayerId::new(
                                egui::Order::Tooltip,
                                ui.id().with("seek_tip"),
                            ));
                            tip_painter.rect(
                                tip_rect,
                                CornerRadius::same(5),
                                pal.surface,
                                Stroke::new(1.0_f32, pal.border_strong),
                                StrokeKind::Inside,
                            );
                            tip_painter.text(
                                tip_rect.center(),
                                Align2::CENTER_CENTER,
                                tip_text,
                                font_medium(11.0),
                                pal.text,
                            );
                        }
                    }

                    if bar_resp.dragged() {
                        if let Some(p) = bar_resp.interact_pointer_pos() {
                            self.scrubbing = true;
                            self.last_mouse_move = Instant::now();
                            let f = ((p.x - track_rect.left()) / track_rect.width())
                                .clamp(0.0, 1.0) as f64;
                            self.scrub_pos = f * dur;
                        }
                    } else if self.scrubbing && bar_resp.drag_stopped() {
                        self.scrubbing = false;
                        self.player.seek_sec(self.scrub_pos);
                    } else if bar_resp.clicked() {
                        if let Some(p) = bar_resp.interact_pointer_pos() {
                            let f = ((p.x - track_rect.left()) / track_rect.width())
                                .clamp(0.0, 1.0) as f64;
                            self.player.seek_sec(f * dur);
                        }
                    }

                    // Main controls row
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 7.0;

                        // Crisp primary Play/Pause button (4px radius)
                        let play_tip = if status.is_playing {
                            "Пауза (Space)"
                        } else {
                            "Воспроизвести (Space)"
                        };
                        let (p_rect, p_resp) =
                            ui.allocate_exact_size(Vec2::new(34.0, 32.0), Sense::click());
                        let p_hov = p_resp.hovered();
                        if p_hov {
                            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                        }
                        let p_t = ctx.animate_bool_with_time(p_resp.id, p_hov, 0.12_f32);
                        let p_bg = theme::blend_color(pal.accent, pal.accent_hover, p_t);
                        ui.painter().rect_filled(p_rect, CornerRadius::same(4), p_bg);
                        if status.is_playing {
                            icons::draw_pause(ui.painter(), p_rect, pal.accent_fg);
                        } else {
                            let tri_r = Rect::from_center_size(
                                p_rect.center() + Vec2::new(1.0, 0.0),
                                p_rect.size(),
                            );
                            icons::draw_play(ui.painter(), tri_r, pal.accent_fg);
                        }
                        if p_resp.on_hover_text(play_tip).clicked() {
                            let was_playing = status.is_playing;
                            self.player.toggle_pause();
                            if was_playing {
                                self.save_progress(true);
                            }
                        }

                        let ep_nums = self.current_episode_numbers();
                        let cur_idx = ep_nums.iter().position(|&n| n == self.current_ep);
                        if icons::icon_button(
                            ui,
                            Vec2::new(32.0, 32.0),
                            cur_idx.map(|i| i > 0).unwrap_or(false),
                            "Предыдущая серия",
                            icons::draw_prev,
                        )
                        .clicked()
                        {
                            self.play_step(ctx, -1);
                        }
                        if icons::icon_button(
                            ui,
                            Vec2::new(32.0, 32.0),
                            cur_idx.map(|i| i + 1 < ep_nums.len()).unwrap_or(false),
                            "Следующая серия",
                            icons::draw_next,
                        )
                        .clicked()
                        {
                            self.play_step(ctx, 1);
                        }

                        if ghost_action_button(ui, "-10с", pal) {
                            self.player.seek_sec((status.position_sec - 10.0).max(0.0));
                        }
                        if ghost_action_button(ui, "+10с", pal) {
                            self.player.seek_sec(status.position_sec + 10.0);
                        }

                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(format!(
                                "{}  /  {}",
                                format_time(display_pos),
                                format_time(dur)
                            ))
                            .font(font_medium(12.5))
                            .color(pal.text),
                        );

                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 7.0;
                            let fs_tip = if self.fullscreen {
                                "Выйти из полного экрана (F / Esc)"
                            } else {
                                "Полный экран (F / F11)"
                            };
                            let is_fs = self.fullscreen;
                            if icons::icon_button(ui, Vec2::new(32.0, 32.0), true, fs_tip, |p, r, c| {
                                icons::draw_fullscreen(p, r, c, is_fs);
                            })
                            .clicked()
                            {
                                self.set_fullscreen(ctx, !self.fullscreen);
                            }

                            let is_mini = self.mini_player;
                            if icons::icon_button(
                                ui,
                                Vec2::new(32.0, 32.0),
                                true,
                                "Мини-плеер (P)",
                                |p, r, c| icons::draw_pip(p, r, c, is_mini),
                            )
                            .clicked()
                            {
                                self.set_mini_player(ctx, !self.mini_player);
                            }

                            if icons::icon_button(
                                ui,
                                Vec2::new(32.0, 32.0),
                                status.has_media,
                                "Скриншот кадра (S)",
                                icons::draw_camera,
                            )
                            .clicked()
                            {
                                self.take_screenshot(ctx);
                            }

                            // Single player settings trigger (removed duplicate gear button)
                            let menu_open = self.show_player_menu;
                            let badge = self.player_summary_badge();
                            let badge_btn = egui::Button::new(
                                RichText::new(badge)
                                    .font(font_medium(11.5))
                                    .color(if menu_open { pal.accent_fg } else { pal.text }),
                            )
                            .fill(if menu_open { pal.accent } else { pal.surface_2 })
                            .stroke(Stroke::new(
                                1.0_f32,
                                if menu_open { pal.accent } else { pal.border },
                            ))
                            .corner_radius(CornerRadius::same(4))
                            .min_size(Vec2::new(0.0, 30.0));
                            let badge_resp = ui
                                .add(badge_btn)
                                .on_hover_text("Качество, скорость, субтитры");
                            if badge_resp.hovered() {
                                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                            }
                            if badge_resp.clicked() {
                                self.show_player_menu = !self.show_player_menu;
                                self.last_mouse_move = Instant::now();
                            }

                            let pct_lbl = format!(
                                "{}%",
                                (self.app_state.settings.volume * 100.0).round() as i32
                            );
                            ui.label(RichText::new(pct_lbl).font(font_medium(11.0)).color(pal.muted));

                            // Custom sleek painted volume track (replaces clunky default egui::Slider)
                            let mut vol = self.app_state.settings.volume;
                            let (vrect, vresp) =
                                ui.allocate_exact_size(Vec2::new(92.0, 22.0), Sense::click_and_drag());
                            let v_act = vresp.hovered() || vresp.dragged();
                            if v_act {
                                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                            }
                            let v_t = ctx.animate_bool_with_time(vresp.id, v_act, 0.12_f32);
                            let vh = 3.5_f32 + 2.0_f32 * v_t;
                            let vtrack = Rect::from_center_size(vrect.center(), Vec2::new(vrect.width(), vh));
                            ui.painter().rect_filled(vtrack, CornerRadius::same(3), pal.surface_3);
                            let vfrac = (vol / 2.0).clamp(0.0, 1.0);
                            let vfill_w = vtrack.width() * vfrac;
                            let vcol = if self.muted {
                                pal.muted_dim
                            } else if vol > 1.05 {
                                pal.warning
                            } else {
                                pal.accent
                            };
                            ui.painter().rect_filled(
                                Rect::from_min_size(vtrack.min, Vec2::new(vfill_w, vh)),
                                CornerRadius::same(3),
                                vcol,
                            );
                            // 100% nominal tick mark in center of 0..200% track
                            ui.painter().line_segment(
                                [
                                    Pos2::new(vtrack.center().x, vtrack.top() - 2.0),
                                    Pos2::new(vtrack.center().x, vtrack.bottom() + 2.0),
                                ],
                                Stroke::new(1.0_f32, pal.border_strong),
                            );
                            let thumb_h = 10.0_f32 + 2.0_f32 * v_t;
                            ui.painter().rect_filled(
                                Rect::from_center_size(
                                    Pos2::new(vtrack.left() + vfill_w, vtrack.center().y),
                                    Vec2::new(7.0, thumb_h),
                                ),
                                CornerRadius::same(2),
                                vcol,
                            );
                            if vresp.clicked() || vresp.dragged() {
                                if let Some(p) = vresp.interact_pointer_pos() {
                                    vol = (((p.x - vtrack.left()) / vtrack.width()).clamp(0.0, 1.0)) * 2.0;
                                    if self.muted && vol > 0.01 {
                                        self.muted = false;
                                        self.player.set_mute(false);
                                    }
                                }
                            }
                            if (vol - self.app_state.settings.volume).abs() > 0.001 {
                                self.app_state.settings.volume = vol;
                                self.player.set_volume(vol as f64);
                            }

                            let muted = self.muted;
                            if icons::icon_button(ui, Vec2::new(32.0, 32.0), true, "Звук (M)", |p, r, c| {
                                icons::draw_volume(p, r, c, muted);
                            })
                            .clicked()
                            {
                                self.muted = !self.muted;
                                self.player.set_mute(self.muted);
                            }
                        });
                    });
                });
            });
    }

    fn draw_watch_view(&mut self, ctx: &egui::Context, ui: &mut Ui) {
        let pal = Palette::for_theme(self.app_state.settings.theme);
        if self.mini_player {
            let status = self.player.status.lock().map(|s| s.clone()).unwrap_or_default();
            let full_rect = ui.available_rect_before_wrap();
            let (moved, hovered) = ctx.input(|i| {
                (
                    i.pointer.delta().length_sq() > 0.5_f32,
                    i.pointer.hover_pos().map(|p| full_rect.contains(p)).unwrap_or(false),
                )
            });
            if moved {
                self.last_mouse_move = Instant::now();
            }
            let show_mini_bar = !status.is_playing
                || self.scrubbing
                || (hovered && self.last_mouse_move.elapsed().as_secs_f32() < 2.2);
            self.draw_video_surface(ctx, ui, full_rect, false);
            let fade = ctx.animate_bool_with_time(egui::Id::new("mini_osd_fade"), show_mini_bar, 0.14_f32);
            if fade > 0.04 {
                let bar_rect = Rect::from_min_size(
                    Pos2::new(full_rect.left() + 8.0, full_rect.bottom() - 46.0),
                    Vec2::new((full_rect.width() - 16.0).max(160.0), 38.0),
                );
                let mut bar_ui = ui.new_child(egui::UiBuilder::new().max_rect(bar_rect));
                egui::Frame::NONE
                    .fill(Color32::from_rgba_unmultiplied(0, 0, 0, (224.0 * fade) as u8))
                    .stroke(Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(88, 88, 88, (255.0 * fade) as u8)))
                    .corner_radius(CornerRadius::same(4))
                    .inner_margin(Margin::symmetric(8, 4))
                    .show(&mut bar_ui, |ui| {
                        ui.horizontal(|ui| {
                            if icons::icon_button(ui, Vec2::new(28.0, 26.0), true, "Пауза / Пуск", |p, r, c| {
                                if status.is_playing {
                                    icons::draw_pause(p, r, c);
                                } else {
                                    icons::draw_play(p, r, c);
                                }
                            })
                            .clicked()
                            {
                                self.player.toggle_pause();
                            }
                            let dur = status.duration_sec.max(0.0);
                            let sw = (ui.available_width() - 78.0).max(40.0);
                            let (sr, sresp) = ui.allocate_exact_size(Vec2::new(sw, 16.0), Sense::click_and_drag());
                            let tr = Rect::from_center_size(sr.center(), Vec2::new(sw, 3.0_f32));
                            ui.painter().rect_filled(tr, CornerRadius::same(2), pal.surface_3);
                            let frac = if dur > 0.0 { (status.position_sec / dur).clamp(0.0, 1.0) as f32 } else { 0.0 };
                            ui.painter().rect_filled(Rect::from_min_size(tr.min, Vec2::new(tr.width() * frac, tr.height())), CornerRadius::same(2), pal.accent);
                            if (sresp.clicked() || sresp.dragged()) && dur > 0.0 {
                                if let Some(p) = sresp.interact_pointer_pos() {
                                    let f = ((p.x - tr.left()) / tr.width()).clamp(0.0, 1.0) as f64;
                                    self.player.seek_sec(f * dur);
                                }
                            }
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if icons::icon_button(ui, Vec2::new(28.0, 26.0), true, "Развернуть (P / Esc)", |p, r, c| {
                                    icons::draw_pip(p, r, c, true);
                                })
                                .clicked()
                                {
                                    self.set_mini_player(ctx, false);
                                }
                            });
                        });
                    });
            }
            return;
        }

        if self.fullscreen {
            let status = self.player.status.lock().map(|s| s.clone()).unwrap_or_default();
            let full_rect = ui.available_rect_before_wrap();
            let deck_w = (full_rect.width() - 48.0).min(1200.0);
            let deck_h = 74.0;
            let deck_rect = Rect::from_min_size(
                Pos2::new(
                    full_rect.center().x - deck_w * 0.5,
                    full_rect.bottom() - deck_h - 14.0,
                ),
                Vec2::new(deck_w, deck_h),
            );
            let top_osd_rect = Rect::from_min_size(
                Pos2::new(full_rect.left() + 24.0, full_rect.top() + 14.0),
                Vec2::new((full_rect.width() - 48.0).max(200.0), 40.0),
            );
            let popup_open = ctx.memory(|m| m.any_popup_open());
            let (moved, hover_osd) = ctx.input(|i| {
                let moved = i.pointer.delta().length_sq() > 0.5_f32;
                let over = i
                    .pointer
                    .hover_pos()
                    .map(|p| deck_rect.contains(p) || top_osd_rect.contains(p))
                    .unwrap_or(false);
                (moved, over)
            });
            if moved || hover_osd || popup_open || self.show_player_menu {
                self.last_mouse_move = Instant::now();
            }
            let osd_visible = !status.is_playing
                || self.scrubbing
                || hover_osd
                || popup_open
                || self.show_player_menu
                || self.last_mouse_move.elapsed().as_secs_f32() < 2.6;

            // Synchronized cursor auto-hide in fullscreen
            self.set_cursor_visible(ctx, osd_visible);

            self.draw_video_surface(ctx, ui, full_rect, osd_visible);

            let osd_fade = ctx.animate_bool_with_time(egui::Id::new("fs_osd_fade"), osd_visible, 0.16_f32);
            if osd_fade > 0.03 {
                ctx.request_repaint_after(std::time::Duration::from_millis(16));

                // Cinematic top & bottom gradient scrims behind fullscreen floating OSD
                let scrim_h = 128.0_f32;
                let scrim_steps = 8usize;
                let sh = scrim_h / scrim_steps as f32;
                for i in 0..scrim_steps {
                    let f_top = 1.0 - (i as f32 / scrim_steps as f32);
                    let a_top = (f_top * f_top * 165.0 * osd_fade).round() as u8;
                    ui.painter().rect_filled(
                        Rect::from_min_size(
                            Pos2::new(full_rect.left(), full_rect.top() + i as f32 * sh),
                            Vec2::new(full_rect.width(), sh + 0.8),
                        ),
                        CornerRadius::ZERO,
                        Color32::from_rgba_unmultiplied(0, 0, 0, a_top),
                    );
                    let f_bot = (i + 1) as f32 / scrim_steps as f32;
                    let a_bot = (f_bot * f_bot * 195.0 * osd_fade).round() as u8;
                    ui.painter().rect_filled(
                        Rect::from_min_size(
                            Pos2::new(full_rect.left(), full_rect.bottom() - scrim_h + i as f32 * sh),
                            Vec2::new(full_rect.width(), sh + 0.8),
                        ),
                        CornerRadius::ZERO,
                        Color32::from_rgba_unmultiplied(0, 0, 0, a_bot),
                    );
                }

                // Sleek top OSD bar
                let mut top_ui = ui.new_child(egui::UiBuilder::new().max_rect(top_osd_rect));
                egui::Frame::NONE
                    .fill(Color32::from_rgba_unmultiplied(pal.surface.r(), pal.surface.g(), pal.surface.b(), (230.0 * osd_fade) as u8))
                    .stroke(Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(pal.border_strong.r(), pal.border_strong.g(), pal.border_strong.b(), (255.0 * osd_fade) as u8)))
                    .corner_radius(CornerRadius::same(4))
                    .inner_margin(Margin::symmetric(12, 6))
                    .show(&mut top_ui, |ui| {
                        ui.horizontal(|ui| {
                            if icons::icon_button(ui, Vec2::new(28.0, 26.0), true, "Выйти", icons::draw_back)
                                .clicked()
                            {
                                self.set_fullscreen(ctx, false);
                            }
                            if let Some(ref a) = self.anime {
                                ui.label(
                                    RichText::new(format!(
                                        "{}  ·  Серия {}",
                                        a.meta.display_title, self.current_ep
                                    ))
                                    .font(font_bold(13.5))
                                    .color(Color32::from_rgba_unmultiplied(255, 255, 255, (255.0 * osd_fade) as u8)),
                                );
                            }
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let pin_on = self.app_state.settings.always_on_top;
                                if icons::icon_button(
                                    ui,
                                    Vec2::new(28.0, 26.0),
                                    true,
                                    "Поверх всех окон",
                                    |p, r, c| icons::draw_pin(p, r, if pin_on { WHITE } else { c }, pin_on),
                                )
                                .clicked()
                                {
                                    self.toggle_always_on_top(ctx);
                                }
                            });
                        });
                    });

                let mut deck_ui = ui.new_child(egui::UiBuilder::new().max_rect(deck_rect));
                self.draw_playback_deck(ctx, &mut deck_ui, true);
                let menu_anchor = Pos2::new(deck_rect.right(), deck_rect.top() - 10.0);
                self.draw_player_menu(ctx, menu_anchor, (full_rect.height() - 150.0).max(240.0));
            }
            return;
        }

        // Watch theater header bar with episode badge, wide-mode toggle, bookmark & download
        let anime_meta = self.anime.as_ref().map(|a| a.meta.clone());
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            if icons::icon_button(ui, Vec2::new(32.0, 30.0), true, "Назад", icons::draw_back).clicked() {
                let back = match self.prev_view {
                    View::Home
                    | View::Catalog
                    | View::Library
                    | View::History
                    | View::Vocab
                    | View::Downloads
                    | View::Search => self.prev_view,
                    View::Watch => View::Home,
                };
                self.switch_view(ctx, back);
                return;
            }
            if let Some(ref meta) = anime_meta {
                ui.label(
                    RichText::new(truncate_chars(&meta.display_title, 42))
                        .font(font_bold(16.0))
                        .color(pal.text),
                );
                ui.label(
                    RichText::new(format!("Серия {}", self.current_ep))
                        .font(font_medium(13.0))
                        .color(pal.muted),
                );
                if self.playing_offline {
                    pill(ui, "Офлайн");
                } else if let Some(ref anime_ref) = self.anime.clone() {
                    let has_ru = !anime_ref.ru_episodes.is_empty();
                    let mut next_mode: Option<AudioMode> = None;
                    egui::Frame::NONE
                        .fill(pal.surface)
                        .stroke(Stroke::new(1.0_f32, pal.border))
                        .corner_radius(CornerRadius::same(4))
                        .inner_margin(Margin::same(2))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 2.0;
                                for (m, lbl, avail) in [
                                    (AudioMode::RuDub, "RU", has_ru),
                                    (AudioMode::EngDub, "ENG", true),
                                    (AudioMode::EngSub, "Ориг", true),
                                ] {
                                    if avail && segmented_pill_tab(ui, lbl, self.mode == m, pal) && self.mode != m {
                                        next_mode = Some(m);
                                    }
                                }
                            });
                        });
                    if let Some(m) = next_mode {
                        self.switch_mode(ctx, m);
                    }
                }

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let key = meta.history_key();
                    let cur_ep = self.current_ep;

                    // Toggle Theater Wide mode (hide/show right episode drawer)
                    let drawer_shown = !self.theater_wide;
                    if icons::icon_button(
                        ui,
                        Vec2::new(32.0, 30.0),
                        true,
                        if drawer_shown {
                            "Широкий режим (скрыть панель серий справа)"
                        } else {
                            "Показать панель серий справа"
                        },
                        |p, r, c| {
                            icons::draw_sidebar_panel(
                                p,
                                r,
                                if drawer_shown { pal.accent } else { c },
                                drawer_shown,
                            )
                        },
                    )
                    .clicked()
                    {
                        self.theater_wide = !self.theater_wide;
                    }

                    // Download current episode or play offline
                    let dl_active = self
                        .active_download_for(&key, cur_ep, self.mode)
                        .map(|d| d.progress_pct);
                    let dl_done = self
                        .completed_download_for(&key, cur_ep, self.mode)
                        .cloned();
                    if let Some(pct) = dl_active {
                        ui.label(
                            RichText::new(format!("Загрузка {pct:.0}%"))
                                .font(font_medium(12.0))
                                .color(pal.accent),
                        );
                    } else if let Some(done_item) = dl_done {
                        if ghost_action_button(ui, "Офлайн", pal) {
                            self.open_offline_download(ctx, done_item);
                        }
                    } else if !self.playing_offline {
                        if icons::icon_button(
                            ui,
                            Vec2::new(32.0, 30.0),
                            true,
                            "Скачать серию для офлайн-просмотра",
                            icons::draw_download,
                        )
                        .clicked()
                        {
                            self.trigger_download_episode(ctx, cur_ep);
                        }
                    }

                    // Bookmark status selector
                    let cur_bm = self
                        .app_state
                        .bookmarks
                        .iter()
                        .find(|b| b.key == key)
                        .map(|b| b.status);
                    let bm_lbl = cur_bm
                        .map(|s| s.label().to_string())
                        .unwrap_or_else(|| "В библиотеку".to_string());
                    egui::ComboBox::from_id_salt("watch_bm_cb")
                        .selected_text(bm_lbl)
                        .show_ui(ui, |ui| {
                            for st in BookmarkStatus::ALL {
                                if select_item(ui, cur_bm == Some(st), st.label()) {
                                    self.set_bookmark(Some(st));
                                }
                            }
                            if cur_bm.is_some() {
                                ui.separator();
                                if select_item(ui, false, "Убрать из библиотеки") {
                                    self.set_bookmark(None);
                                }
                            }
                        });
                });
            }
        });
        ui.add_space(10.0);

        let avail_w = ui.available_width();
        let anime_opt = self.anime.clone();
        let side_drawer = anime_opt.is_some() && !self.theater_wide && avail_w >= 920.0;
        let drawer_gap = 14.0_f32;
        let drawer_w = if side_drawer {
            (avail_w * 0.28).clamp(286.0, 344.0)
        } else {
            0.0
        };
        let stage_w = if side_drawer {
            (avail_w - drawer_w - drawer_gap).max(520.0)
        } else {
            avail_w
        };
        let max_vh = (ctx.screen_rect().height() * if side_drawer { 0.60 } else { 0.64 }).clamp(300.0, 680.0);
        let ideal_h = (stage_w * 9.0 / 16.0).min(max_vh);
        let drawer_h = ideal_h + 76.0;

        let mut pick_ep: Option<u32> = None;
        let mut dl_ep: Option<u32> = None;

        // Top Theater Stage: Video + Deck on left, Scrollable Episode Drawer on right (when side_drawer)
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = drawer_gap;

            ui.allocate_ui_with_layout(
                Vec2::new(stage_w, 0.0),
                Layout::top_down(Align::LEFT),
                |ui| {
                    ui.set_width(stage_w);
                    // Unified Cinema Theater Container (crisp 6px frame, no blurry shadow — U17)
                    egui::Frame::NONE
                        .fill(pal.surface)
                        .stroke(Stroke::new(1.0_f32, pal.border))
                        .corner_radius(CornerRadius::same(6))
                        .inner_margin(Margin::same(1))
                        .show(ui, |ui| {
                            let inner_stage_w = (stage_w - 2.0).max(320.0);
                            ui.set_width(inner_stage_w);
                            ui.spacing_mut().item_spacing.y = 0.0;
                            let (video_rect, _) = ui.allocate_exact_size(
                                Vec2::new(inner_stage_w, ideal_h),
                                Sense::hover(),
                            );
                            self.draw_video_surface(ctx, ui, video_rect, true);
                            ui.painter().line_segment(
                                [
                                    Pos2::new(video_rect.left(), video_rect.bottom()),
                                    Pos2::new(video_rect.right(), video_rect.bottom()),
                                ],
                                Stroke::new(1.0_f32, pal.border),
                            );
                            self.draw_playback_deck(ctx, ui, false);
                            let menu_anchor =
                                Pos2::new(video_rect.right() - 10.0, video_rect.bottom() - 10.0);
                            self.draw_player_menu(
                                ctx,
                                menu_anchor,
                                (video_rect.height() - 24.0).max(240.0),
                            );
                        });
                },
            );

            if side_drawer {
                if let Some(ref anime) = anime_opt {
                    ui.allocate_ui_with_layout(
                        Vec2::new(drawer_w, drawer_h),
                        Layout::top_down(Align::LEFT),
                        |ui| {
                            ui.set_width(drawer_w);
                            egui::Frame::NONE
                                .fill(pal.surface)
                                .stroke(Stroke::new(1.0_f32, pal.border))
                                .corner_radius(CornerRadius::same(6))
                                .inner_margin(Margin::same(12))
                                .show(ui, |ui| {
                                    ui.set_width(drawer_w - 24.0);
                                    ui.set_min_height(drawer_h - 24.0);
                                    let (p, d) = self.draw_episodes_panel_contents(
                                        ctx,
                                        ui,
                                        anime,
                                        pal,
                                        Some((drawer_h - 76.0).max(200.0)),
                                    );
                                    if p.is_some() {
                                        pick_ep = p;
                                    }
                                    if d.is_some() {
                                        dl_ep = d;
                                    }
                                });
                        },
                    );
                }
            }
        });

        if let Some(anime) = anime_opt {
            if let Some(ref note) = self.notice {
                ui.add_space(10.0);
                egui::Frame::NONE
                    .fill(pal.surface)
                    .stroke(Stroke::new(1.0_f32, pal.warning))
                    .corner_radius(CornerRadius::same(4))
                    .inner_margin(Margin::symmetric(12, 8))
                    .show(ui, |ui| {
                        ui.label(RichText::new(note).color(pal.text).size(13.0));
                    });
            }

            // If Theater Wide or narrow window, render Episodes panel full-width below player
            if !side_drawer {
                ui.add_space(16.0);
                egui::Frame::NONE
                    .fill(pal.surface)
                    .stroke(Stroke::new(1.0_f32, pal.border))
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(Margin::same(14))
                    .show(ui, |ui| {
                        let (p, d) =
                            self.draw_episodes_panel_contents(ctx, ui, &anime, pal, None);
                        if p.is_some() {
                            pick_ep = p;
                        }
                        if d.is_some() {
                            dl_ep = d;
                        }
                    });
            }

            if let Some(ep) = dl_ep {
                self.trigger_download_episode(ctx, ep);
            }
            if let Some(ep) = pick_ep {
                self.current_ep = ep;
                self.load_current_stream(ctx, 0.0);
            }

            // Full-width Editorial Info Bento Card below the Theater stage
            ui.add_space(18.0);
            egui::Frame::NONE
                .fill(pal.surface)
                .stroke(Stroke::new(1.0_f32, pal.border))
                .corner_radius(CornerRadius::same(6))
                .inner_margin(Margin::same(16))
                .show(ui, |ui| {
                    ui.horizontal_top(|ui| {
                        let (p_rect, _) =
                            ui.allocate_exact_size(Vec2::new(96.0, 138.0), Sense::hover());
                        if let Some(ref p) = anime.meta.poster {
                            if let Some(tex) = self.images.get(p) {
                                paint_cover_image(ui, tex, p_rect, CornerRadius::same(4));
                            } else {
                                ui.painter().rect_filled(
                                    p_rect,
                                    CornerRadius::same(4),
                                    pal.surface_2,
                                );
                            }
                        } else {
                            ui.painter()
                                .rect_filled(p_rect, CornerRadius::same(4), pal.surface_2);
                        }
                        ui.add_space(18.0);
                        ui.vertical(|ui| {
                            ui.label(
                                RichText::new(&anime.meta.display_title)
                                    .font(font_bold(20.0))
                                    .color(pal.text),
                            );
                            if let Some(ref en) = anime.meta.title_en {
                                if en != &anime.meta.display_title {
                                    ui.label(RichText::new(en).size(13.0).color(pal.muted_dim));
                                }
                            }
                            ui.add_space(4.0);
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = Vec2::new(8.0, 6.0);
                                if let Some(r) = anime.meta.rating {
                                    ui.label(
                                        RichText::new(format!("★ {r:.1}"))
                                            .font(font_bold(13.5))
                                            .color(pal.warning),
                                    );
                                }
                                let mut parts = Vec::new();
                                if let Some(y) = anime.meta.year {
                                    parts.push(y.to_string());
                                }
                                if let Some(ref t) = anime.meta.anime_type {
                                    parts.push(t.clone());
                                }
                                if !parts.is_empty() {
                                    ui.label(
                                        RichText::new(parts.join("  ·  "))
                                            .font(font_medium(12.5))
                                            .color(pal.muted),
                                    );
                                }
                                for g in &anime.meta.genres {
                                    pill(ui, g);
                                }
                            });
                            if let Some(desc) = anime
                                .meta
                                .description_ru
                                .as_ref()
                                .or(anime.meta.description_en.as_ref())
                            {
                                ui.add_space(10.0);
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(desc).size(13.0).color(pal.muted),
                                    )
                                    .wrap(),
                                );
                            }
                        });
                    });
                });

            // Related / Sequel / Recommendations Horizontal Rail
            if self.related_loading || !self.related.is_empty() {
                ui.add_space(26.0);
                section_heading(ui, "Связанные сезоны и похожие", None, pal);
                ui.add_space(12.0);
                if self.related_loading {
                    ui.label(RichText::new("Поиск сиквелов и похожих...").color(pal.muted));
                } else {
                    let mut rel_clicked: Option<CatalogCard> = None;
                    let rel_items = self.related.clone();
                    egui::ScrollArea::horizontal()
                        .id_salt("watch_related_rail")
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 16.0;
                                for r in &rel_items {
                                    let rel_tag = r.relation.clone();
                                    if self.draw_poster_card(
                                        ctx,
                                        ui,
                                        &r.card,
                                        164.0,
                                        Some(rel_tag.as_str()),
                                        None,
                                        pal,
                                    ) {
                                        rel_clicked = Some(r.card.clone());
                                    }
                                }
                            });
                            ui.add_space(6.0);
                        });
                    if let Some(card) = rel_clicked {
                        self.open_anime(ctx, card, None, None, 0.0);
                    }
                }
            }
        }
    }

    fn draw_episodes_panel_contents(
        &mut self,
        ctx: &egui::Context,
        ui: &mut Ui,
        anime: &ResolvedAnime,
        pal: Palette,
        scroll_max_h: Option<f32>,
    ) -> (Option<u32>, Option<u32>) {
        let ep_nums = self.current_episode_numbers();
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format!("Серии ({})", ep_nums.len()))
                    .font(font_bold(15.5))
                    .color(pal.text),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                if ep_nums.len() > 1 && ghost_action_button(ui, "Скачать сезон", pal) {
                    self.trigger_download_season(ctx);
                }
                let cards_mode = self.app_state.settings.episodes_view_cards;
                if icons::icon_button(
                    ui,
                    Vec2::new(28.0, 26.0),
                    true,
                    if cards_mode {
                        "Показать компактной сеткой"
                    } else {
                        "Показать карточками с превью"
                    },
                    |p, r, c| {
                        if cards_mode {
                            icons::draw_grid(p, r, c);
                        } else {
                            icons::draw_list(p, r, c);
                        }
                    },
                )
                .clicked()
                {
                    self.app_state.settings.episodes_view_cards = !cards_mode;
                    save_state(&self.app_state);
                }

                egui::Frame::NONE
                    .fill(pal.bg)
                    .stroke(Stroke::new(1.0_f32, pal.border))
                    .corner_radius(CornerRadius::same(4))
                    .inner_margin(Margin::symmetric(8, 3))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            let (sr, _) = ui.allocate_exact_size(Vec2::new(12.0, 12.0), Sense::hover());
                            icons::draw_search(ui.painter(), sr, pal.muted_dim);
                            ui.add(
                                egui::TextEdit::singleline(&mut self.ep_filter)
                                    .frame(false)
                                    .font(FontId::proportional(12.0))
                                    .hint_text("№...")
                                    .desired_width(48.0),
                            );
                        });
                    });
                if ep_nums.len() > 100 {
                    let chunks = (ep_nums.len() + 49) / 50;
                    if self.ep_range_idx >= chunks {
                        self.ep_range_idx = 0;
                    }
                    let cur_s = ep_nums[self.ep_range_idx * 50];
                    let cur_e = ep_nums[((self.ep_range_idx + 1) * 50).min(ep_nums.len()) - 1];
                    egui::ComboBox::from_id_salt("ep_range_cb")
                        .selected_text(format!("{cur_s}–{cur_e}"))
                        .show_ui(ui, |ui| {
                            for idx in 0..chunks {
                                let s = ep_nums[idx * 50];
                                let e = ep_nums[((idx + 1) * 50).min(ep_nums.len()) - 1];
                                if select_item(ui, self.ep_range_idx == idx, &format!("{s}–{e}")) {
                                    self.ep_range_idx = idx;
                                }
                            }
                        });
                }
            });
        });
        ui.add_space(10.0);

        let visible: Vec<u32> = if !self.ep_filter.trim().is_empty() {
            let q = self.ep_filter.trim().to_string();
            ep_nums
                .into_iter()
                .filter(|n| n.to_string().contains(&q))
                .collect()
        } else if ep_nums.len() > 100 {
            let start = self.ep_range_idx * 50;
            let end = (start + 50).min(ep_nums.len());
            ep_nums[start..end].to_vec()
        } else {
            ep_nums
        };

        let hkey = anime.meta.history_key();
        let watched = self
            .app_state
            .watched
            .get(&hkey)
            .cloned()
            .unwrap_or_default();
        let mut pick_ep: Option<u32> = None;
        let mut dl_ep: Option<u32> = None;

        let mut render_list = |ui: &mut Ui| {
            if self.app_state.settings.episodes_view_cards {
                let eg = 8.0;
                let cols = if ui.available_width() >= 520.0 { 2 } else { 1 };
                let cw = ((ui.available_width() - eg * (cols as f32 - 1.0)) / cols as f32)
                    .floor()
                    .max(180.0);
                for row in visible.chunks(cols) {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = eg;
                        for &num in row {
                            let (title, thumb) = match self.mode {
                                AudioMode::RuDub => anime
                                    .ru_episodes
                                    .iter()
                                    .find(|e| e.ordinal == num)
                                    .map(|e| {
                                        (
                                            e.name
                                                .clone()
                                                .filter(|s| !s.is_empty())
                                                .unwrap_or_else(|| format!("Серия {num}")),
                                            e.preview.clone().or_else(|| anime.meta.poster.clone()),
                                        )
                                    })
                                    .unwrap_or_else(|| {
                                        (format!("Серия {num}"), anime.meta.poster.clone())
                                    }),
                                AudioMode::EngDub | AudioMode::EngSub => anime
                                    .eng_episodes
                                    .iter()
                                    .find(|e| e.number == num)
                                    .map(|e| {
                                        (
                                            e.title.clone(),
                                            e.snapshot.clone().or_else(|| anime.meta.poster.clone()),
                                        )
                                    })
                                    .unwrap_or_else(|| {
                                        (format!("Episode {num}"), anime.meta.poster.clone())
                                    }),
                            };
                            let active = num == self.current_ep;
                            let is_w = watched.contains(&num);
                            let (rect, card_hover) =
                                ui.allocate_exact_size(Vec2::new(cw, 62.0), Sense::hover());
                            let dl_rect = Rect::from_min_size(
                                Pos2::new(rect.right() - 30.0, rect.bottom() - 28.0),
                                Vec2::new(22.0, 20.0),
                            );
                            let dl_resp =
                                ui.interact(dl_rect, ui.id().with(("ep_dl", num)), Sense::click());
                            let resp =
                                ui.interact(rect, ui.id().with(("ep_card", num)), Sense::click());
                            let hovered =
                                card_hover.hovered() || resp.hovered() || dl_resp.hovered();
                            if hovered {
                                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                            }
                            let fill = if active {
                                pal.accent
                            } else if hovered {
                                pal.surface_3
                            } else {
                                pal.surface_2
                            };
                            let stroke = if active {
                                pal.accent
                            } else if hovered || is_w {
                                pal.border_strong
                            } else {
                                pal.border
                            };
                            ui.painter().rect(
                                rect,
                                CornerRadius::same(4),
                                fill,
                                Stroke::new(1.0_f32, stroke),
                                StrokeKind::Inside,
                            );
                            let tr = Rect::from_min_size(
                                rect.min + Vec2::new(6.0, 6.0),
                                Vec2::new(88.0, 50.0),
                            );
                            if let Some(ref tu) = thumb {
                                if let Some(tex) = self.images.get(tu) {
                                    paint_cover_image(ui, tex, tr, CornerRadius::same(5));
                                } else {
                                    ui.painter().rect_filled(tr, CornerRadius::same(5), pal.bg);
                                }
                            } else {
                                ui.painter().rect_filled(tr, CornerRadius::same(5), pal.bg);
                            }
                            let fg = if active { pal.accent_fg } else { pal.text };
                            let fg_sub = if active {
                                Color32::from_rgba_unmultiplied(
                                    pal.accent_fg.r(),
                                    pal.accent_fg.g(),
                                    pal.accent_fg.b(),
                                    205,
                                )
                            } else {
                                pal.muted
                            };
                            ui.painter().text(
                                Pos2::new(tr.right() + 9.0, rect.top() + 21.0),
                                Align2::LEFT_CENTER,
                                format!("Серия {num}"),
                                font_bold(12.5),
                                fg,
                            );
                            ui.painter().text(
                                Pos2::new(tr.right() + 9.0, rect.top() + 41.0),
                                Align2::LEFT_CENTER,
                                truncate_chars(&title, 20),
                                FontId::proportional(11.0),
                                fg_sub,
                            );
                            if is_w && !active {
                                ui.painter().circle_filled(
                                    Pos2::new(rect.right() - 10.0, rect.top() + 12.0),
                                    3.0_f32,
                                    pal.success,
                                );
                            }
                            if hovered || dl_resp.hovered() {
                                let dl_bg = if dl_resp.hovered() {
                                    pal.accent
                                } else {
                                    Color32::from_rgba_unmultiplied(pal.bg.r(), pal.bg.g(), pal.bg.b(), 200)
                                };
                                let dl_fg = if dl_resp.hovered() {
                                    pal.accent_fg
                                } else {
                                    pal.text
                                };
                                ui.painter().rect(
                                    dl_rect,
                                    CornerRadius::same(5),
                                    dl_bg,
                                    Stroke::new(
                                        1.0_f32,
                                        if active { pal.accent_fg } else { pal.border_strong },
                                    ),
                                    StrokeKind::Inside,
                                );
                                icons::draw_download(ui.painter(), dl_rect, dl_fg);
                            }
                            if dl_resp.clicked() {
                                dl_ep = Some(num);
                            } else if resp.clicked() && !dl_resp.hovered() {
                                pick_ep = Some(num);
                            }
                        }
                    });
                    ui.add_space(eg);
                }
            } else {
                let btn_w = 56.0;
                let btn_h = 36.0;
                let eg = 7.0;
                let cols = ((ui.available_width() + eg) / (btn_w + eg))
                    .floor()
                    .max(1.0) as usize;
                for row in visible.chunks(cols) {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = eg;
                        for &num in row {
                            let active = num == self.current_ep;
                            let is_w = watched.contains(&num);
                            let (rect, resp) =
                                ui.allocate_exact_size(Vec2::new(btn_w, btn_h), Sense::click());
                            if resp.hovered() {
                                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                            }
                            let fill = if active {
                                pal.accent
                            } else if resp.hovered() {
                                pal.surface_3
                            } else if is_w {
                                pal.accent_surface
                            } else {
                                pal.surface_2
                            };
                            let stroke = if active || resp.hovered() {
                                pal.accent
                            } else if is_w {
                                pal.border_strong
                            } else {
                                pal.border
                            };
                            let fg = if active { pal.accent_fg } else { pal.text };
                            ui.painter().rect(
                                rect,
                                CornerRadius::same(7),
                                fill,
                                Stroke::new(1.0_f32, stroke),
                                StrokeKind::Inside,
                            );
                            ui.painter().text(
                                rect.center(),
                                Align2::CENTER_CENTER,
                                num.to_string(),
                                if active { font_bold(13.0) } else { font_medium(13.0) },
                                fg,
                            );
                            if is_w && !active {
                                ui.painter().circle_filled(
                                    Pos2::new(rect.right() - 7.0, rect.top() + 7.0),
                                    2.5_f32,
                                    pal.success,
                                );
                            }
                            if resp.clicked() {
                                pick_ep = Some(num);
                            }
                        }
                    });
                    ui.add_space(eg);
                }
            }
        };

        if let Some(mh) = scroll_max_h {
            egui::ScrollArea::vertical()
                .id_salt("theater_ep_drawer_scroll")
                .max_height(mh)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    render_list(ui);
                });
        } else {
            render_list(ui);
        }

        (pick_ep, dl_ep)
    }

    fn draw_settings_modal(&mut self, ctx: &egui::Context) {
        if !self.show_settings {
            return;
        }
        let pal = Palette::for_theme(self.app_state.settings.theme);
        let screen = ctx.screen_rect();
        let modal_w = (screen.width() - 64.0).clamp(620.0, 860.0);
        let modal_h = (screen.height() - 64.0).clamp(480.0, 620.0);
        let mut close_now = false;
        let mut changed = false;
        let discord_status = self.discord.status_text();

        // Darkened backdrop scrim — click outside modal to dismiss
        egui::Area::new(egui::Id::new("settings_backdrop"))
            .fixed_pos(screen.min)
            .order(egui::Order::Middle)
            .show(ctx, |ui| {
                let (rect, resp) = ui.allocate_exact_size(screen.size(), Sense::click());
                ui.painter().rect_filled(
                    rect,
                    CornerRadius::ZERO,
                    Color32::from_rgba_unmultiplied(4, 6, 10, 178),
                );
                if resp.clicked() {
                    close_now = true;
                }
            });

        egui::Area::new(egui::Id::new("settings_modal_panel"))
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                let (modal_rect, _) =
                    ui.allocate_exact_size(Vec2::new(modal_w, modal_h), Sense::click());

                // Main modal container (crisp 6px frame, no shadow or specular slop — U17)
                ui.painter().rect(
                    modal_rect,
                    CornerRadius::same(6),
                    pal.bg,
                    Stroke::new(1.0_f32, pal.border_strong),
                    StrokeKind::Inside,
                );

                let nav_w = 208.0_f32;
                let nav_outer = Rect::from_min_max(
                    Pos2::new(modal_rect.left() + 1.0, modal_rect.top() + 1.0),
                    Pos2::new(modal_rect.left() + nav_w, modal_rect.bottom() - 1.0),
                );
                let body_outer = Rect::from_min_max(
                    Pos2::new(modal_rect.left() + nav_w + 1.0, modal_rect.top() + 1.0),
                    Pos2::new(modal_rect.right() - 1.0, modal_rect.bottom() - 1.0),
                );

                // Left rail background & vertical separator
                ui.painter().rect_filled(
                    nav_outer,
                    CornerRadius {
                        nw: 5,
                        ne: 0,
                        sw: 5,
                        se: 0,
                    },
                    pal.topbar,
                );
                ui.painter().line_segment(
                    [
                        Pos2::new(nav_outer.right(), nav_outer.top()),
                        Pos2::new(nav_outer.right(), nav_outer.bottom()),
                    ],
                    Stroke::new(1.0_f32, pal.border),
                );

                // 1. Left Settings Navigation Rail (strictly vertical top-down layout)
                let nav_inner = Rect::from_min_max(
                    Pos2::new(nav_outer.left() + 14.0, nav_outer.top() + 18.0),
                    Pos2::new(nav_outer.right() - 14.0, nav_outer.bottom() - 72.0),
                );
                let mut nav_ui = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(nav_inner)
                        .layout(Layout::top_down(Align::LEFT)),
                );
                nav_ui.set_width(nav_inner.width());
                nav_ui.spacing_mut().item_spacing.y = 4.0;

                nav_ui.label(
                    RichText::new("Настройки")
                        .font(font_bold(18.0))
                        .color(pal.text),
                );
                nav_ui.add_space(14.0);

                let api_dot = if self.health.is_empty() {
                    None
                } else if self.health.iter().all(|h| h.ok) {
                    Some(pal.success)
                } else if self.health.iter().any(|h| h.ok) {
                    Some(pal.warning)
                } else {
                    Some(pal.bad_red)
                };

                if settings_tab_btn(
                    &mut nav_ui,
                    "Оформление",
                    self.settings_tab == SettingsTab::Appearance,
                    None,
                    pal,
                    draw_palette_icon,
                ) {
                    self.settings_tab = SettingsTab::Appearance;
                }
                if settings_tab_btn(
                    &mut nav_ui,
                    "Видео",
                    self.settings_tab == SettingsTab::Video,
                    None,
                    pal,
                    icons::draw_play,
                ) {
                    self.settings_tab = SettingsTab::Video;
                }
                if settings_tab_btn(
                    &mut nav_ui,
                    "Звук и плеер",
                    self.settings_tab == SettingsTab::Playback,
                    None,
                    pal,
                    |p, r, c| icons::draw_volume(p, r, c, false),
                ) {
                    self.settings_tab = SettingsTab::Playback;
                }
                if settings_tab_btn(
                    &mut nav_ui,
                    "Субтитры",
                    self.settings_tab == SettingsTab::Subtitles,
                    None,
                    pal,
                    icons::draw_book,
                ) {
                    self.settings_tab = SettingsTab::Subtitles;
                }
                if settings_tab_btn(
                    &mut nav_ui,
                    "Интеграции",
                    self.settings_tab == SettingsTab::Integrations,
                    api_dot,
                    pal,
                    icons::draw_compass,
                ) {
                    self.settings_tab = SettingsTab::Integrations;
                    self.refresh_health(ctx);
                }

                // Bottom active-theme label (no decorative dot — U10)
                let badge_rect = Rect::from_min_max(
                    Pos2::new(nav_outer.left() + 14.0, nav_outer.bottom() - 56.0),
                    Pos2::new(nav_outer.right() - 14.0, nav_outer.bottom() - 14.0),
                );
                ui.painter().rect(
                    badge_rect,
                    CornerRadius::same(4),
                    pal.surface,
                    Stroke::new(1.0_f32, pal.border),
                    StrokeKind::Inside,
                );
                ui.painter().text(
                    Pos2::new(badge_rect.left() + 10.0, badge_rect.top() + 13.0),
                    Align2::LEFT_CENTER,
                    "Тема",
                    FontId::proportional(10.0),
                    pal.muted_dim,
                );
                ui.painter().text(
                    Pos2::new(badge_rect.left() + 10.0, badge_rect.top() + 28.0),
                    Align2::LEFT_CENTER,
                    self.app_state.settings.theme.label(),
                    font_medium(11.5),
                    pal.text,
                );

                // 2. Right Content Canvas (strictly vertical top-down layout)
                let body_inner = Rect::from_min_max(
                    Pos2::new(body_outer.left() + 22.0, body_outer.top() + 18.0),
                    Pos2::new(body_outer.right() - 22.0, body_outer.bottom() - 16.0),
                );
                let mut body_ui = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(body_inner)
                        .layout(Layout::top_down(Align::LEFT)),
                );
                body_ui.set_width(body_inner.width());

                // Header bar with explicit right-aligned Close button
                let close_rect = Rect::from_min_size(
                    Pos2::new(body_inner.right() - 30.0, body_inner.top()),
                    Vec2::new(30.0, 30.0),
                );
                let close_resp = body_ui.interact(close_rect, body_ui.id().with("settings_close_x"), Sense::click());
                let chov = close_resp.hovered();
                if chov {
                    ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                body_ui.painter().rect(
                    close_rect,
                    CornerRadius::same(4),
                    if chov { pal.surface_3 } else { pal.surface_2 },
                    Stroke::new(1.0_f32, if chov { pal.border_strong } else { pal.border }),
                    StrokeKind::Inside,
                );
                body_ui.painter().text(
                    close_rect.center(),
                    Align2::CENTER_CENTER,
                    "✕",
                    font_bold(13.0),
                    if chov { pal.text } else { pal.muted },
                );
                if close_resp.clicked() {
                    close_now = true;
                }

                body_ui.allocate_ui_with_layout(
                    Vec2::new((body_inner.width() - 42.0).max(160.0), 30.0),
                    Layout::top_down(Align::LEFT),
                    |ui| {
                        ui.label(
                            RichText::new(self.settings_tab.title())
                                .font(font_bold(18.0))
                                .color(pal.text),
                        );
                    },
                );

                body_ui.add_space(10.0);
                body_ui.separator();
                body_ui.add_space(12.0);

                let scroll_h = (body_inner.bottom() - body_ui.cursor().top()).max(200.0);
                egui::ScrollArea::vertical()
                    .id_salt(("settings_scroll", self.settings_tab as u8))
                    .max_height(scroll_h)
                    .auto_shrink([false, false])
                    .show(&mut body_ui, |ui| {
                        ui.set_width((body_inner.width() - 10.0).max(240.0));
                        ui.spacing_mut().item_spacing.y = 14.0;

                        match self.settings_tab {
                            SettingsTab::Appearance => {
                                // Live 2-column Theme Preview Gallery (6 themes)
                                let avail = ui.available_width();
                                let gap = 14.0_f32;
                                let card_w = ((avail - gap) * 0.5).floor().max(190.0);
                                let mut picked_theme: Option<AppTheme> = None;

                                for pair in AppTheme::ALL.chunks(2) {
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = gap;
                                        for &th in pair {
                                            let active = self.app_state.settings.theme == th;
                                            if draw_theme_preview_card(ui, th, active, card_w, pal) {
                                                picked_theme = Some(th);
                                            }
                                        }
                                    });
                                }
                                if let Some(th) = picked_theme {
                                    self.app_state.settings.theme = th;
                                    theme::apply_theme(ctx, th);
                                    changed = true;
                                }

                                settings_card(
                                    ui,
                                    pal,
                                    "Ежедневная цель словаря",
                                    "",
                                    |ui| {
                                        let mut g = self.app_state.settings.vocab_daily_goal as f32;
                                        if sleek_slider_row(ui, "Ежедневная цель", &mut g, 5.0..=100.0, " слов", 0, pal) {
                                            self.app_state.settings.vocab_daily_goal = g.round() as u32;
                                            changed = true;
                                        }
                                    },
                                );
                            }
                            SettingsTab::Video => {
                                settings_card(
                                    ui,
                                    pal,
                                    "Чёткость видео",
                                    self.app_state.settings.enhance_preset.description(),
                                    |ui| {
                                        ui.horizontal_wrapped(|ui| {
                                            ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                                            for p in EnhancePreset::ALL {
                                                if chip_button(
                                                    ui,
                                                    p.label(),
                                                    self.app_state.settings.enhance_preset == p,
                                                ) {
                                                    self.app_state.settings.enhance_preset = p;
                                                    self.last_frame_id = 0;
                                                    changed = true;
                                                }
                                            }
                                        });
                                        if self.app_state.settings.enhance_preset != EnhancePreset::Off {
                                            ui.add_space(6.0);
                                            let mut pct = (self.app_state.settings.enhance_strength * 100.0).round();
                                            if sleek_slider_row(ui, "Интенсивность", &mut pct, 0.0..=150.0, "%", 0, pal) {
                                                self.app_state.settings.enhance_strength = pct / 100.0;
                                                changed = true;
                                            }
                                        }
                                    },
                                );

                                settings_card(
                                    ui,
                                    pal,
                                    "Плавность кадров",
                                    self.app_state.settings.frame_gen.description(),
                                    |ui| {
                                        ui.horizontal_wrapped(|ui| {
                                            ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                                            for m in FrameGenMode::ALL {
                                                if chip_button(
                                                    ui,
                                                    m.label(),
                                                    self.app_state.settings.frame_gen == m,
                                                ) {
                                                    self.app_state.settings.frame_gen = m;
                                                    self.last_frame_id = 0;
                                                    changed = true;
                                                }
                                            }
                                        });
                                    },
                                );
                            }
                            SettingsTab::Playback => {
                                settings_card(
                                    ui,
                                    pal,
                                    "Озвучка по умолчанию",
                                    "",
                                    |ui| {
                                        ui.horizontal_wrapped(|ui| {
                                            ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                                            for m in [AudioMode::RuDub, AudioMode::EngDub, AudioMode::EngSub] {
                                                if chip_button(
                                                    ui,
                                                    m.label(),
                                                    self.app_state.settings.default_mode == m,
                                                ) {
                                                    self.app_state.settings.default_mode = m;
                                                    changed = true;
                                                }
                                            }
                                        });
                                    },
                                );

                                settings_card(
                                    ui,
                                    pal,
                                    "Баланс голоса и фона",
                                    "",
                                    |ui| {
                                        let mut v_pct = (self.app_state.settings.voice_volume * 100.0).round();
                                        if sleek_slider_row(ui, "Голос персонажей", &mut v_pct, 0.0..=200.0, "%", 0, pal) {
                                            self.app_state.settings.voice_volume = v_pct / 100.0;
                                            self.player.set_audio_mix(
                                                self.app_state.settings.voice_volume as f64,
                                                self.app_state.settings.bgm_volume as f64,
                                            );
                                            changed = true;
                                        }
                                        let mut b_pct = (self.app_state.settings.bgm_volume * 100.0).round();
                                        if sleek_slider_row(ui, "Фоновые звуки", &mut b_pct, 0.0..=200.0, "%", 0, pal) {
                                            self.app_state.settings.bgm_volume = b_pct / 100.0;
                                            self.player.set_audio_mix(
                                                self.app_state.settings.voice_volume as f64,
                                                self.app_state.settings.bgm_volume as f64,
                                            );
                                            changed = true;
                                        }
                                        if toggle_row(
                                            ui,
                                            "Нормализация громкости",
                                            &mut self.app_state.settings.audio_normalize,
                                            pal,
                                        ) {
                                            self.player.set_normalize(self.app_state.settings.audio_normalize);
                                            changed = true;
                                        }
                                        if (self.app_state.settings.voice_volume - 1.0).abs() > 0.01
                                            || (self.app_state.settings.bgm_volume - 1.0).abs() > 0.01
                                        {
                                            if ghost_action_button(ui, "Сбросить баланс 100%", pal) {
                                                self.app_state.settings.voice_volume = 1.0;
                                                self.app_state.settings.bgm_volume = 1.0;
                                                self.player.set_audio_mix(1.0, 1.0);
                                                changed = true;
                                            }
                                        }
                                    },
                                );

                                settings_card(
                                    ui,
                                    pal,
                                    "Поведение плеера",
                                    "",
                                    |ui| {
                                        if toggle_row(
                                            ui,
                                            "Автоматически переключать на следующую серию",
                                            &mut self.app_state.settings.auto_next,
                                            pal,
                                        ) {
                                            changed = true;
                                        }
                                        if toggle_row(
                                            ui,
                                            "Автоматически пропускать опенинг и эндинг",
                                            &mut self.app_state.settings.auto_skip_op_ed,
                                            pal,
                                        ) {
                                            changed = true;
                                        }
                                        if toggle_row(
                                            ui,
                                            "Авто-пауза при сворачивании / потере фокуса",
                                            &mut self.app_state.settings.auto_pause_unfocused,
                                            pal,
                                        ) {
                                            changed = true;
                                        }
                                        if toggle_row(
                                            ui,
                                            "Поверх всех окон",
                                            &mut self.app_state.settings.always_on_top,
                                            pal,
                                        ) {
                                            let lvl = if self.app_state.settings.always_on_top {
                                                WindowLevel::AlwaysOnTop
                                            } else {
                                                WindowLevel::Normal
                                            };
                                            ctx.send_viewport_cmd(ViewportCommand::WindowLevel(lvl));
                                            changed = true;
                                        }
                                    },
                                );
                            }
                            SettingsTab::Subtitles => {
                                settings_card(
                                    ui,
                                    pal,
                                    "Стиль и размер",
                                    "",
                                    |ui| {
                                        ui.horizontal_wrapped(|ui| {
                                            ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                                            for st in [SubStyle::Outline, SubStyle::Shadow, SubStyle::Box] {
                                                if chip_button(
                                                    ui,
                                                    st.label(),
                                                    self.app_state.settings.sub_style == st,
                                                ) {
                                                    self.app_state.settings.sub_style = st;
                                                    changed = true;
                                                }
                                            }
                                        });
                                        if sleek_slider_row(
                                            ui,
                                            "Размер шрифта",
                                            &mut self.app_state.settings.sub_font_size,
                                            16.0..=38.0,
                                            " px",
                                            1,
                                            pal,
                                        ) {
                                            changed = true;
                                        }
                                        if toggle_row(
                                            ui,
                                            "Перевод всей фразы при наведении на слово",
                                            &mut self.app_state.settings.sub_show_sentence_translation,
                                            pal,
                                        ) {
                                            changed = true;
                                        }

                                        let (prev_rect, _) = ui.allocate_exact_size(
                                            Vec2::new(ui.available_width(), 74.0),
                                            Sense::hover(),
                                        );
                                        ui.painter().rect(
                                            prev_rect,
                                            CornerRadius::same(4),
                                            pal.surface_3,
                                            Stroke::new(1.0_f32, pal.border_strong),
                                            StrokeKind::Inside,
                                        );
                                        let preview_fs = self
                                            .app_state
                                            .settings
                                            .sub_font_size
                                            .clamp(14.0_f32, 28.0_f32);
                                        let preview_text = "Решено. Я стану музыкантом.";
                                        let clipped = ui.painter().with_clip_rect(prev_rect.shrink(4.0_f32));
                                        let mut mjob = LayoutJob::single_section(
                                            preview_text.to_string(),
                                            TextFormat {
                                                font_id: font_sub(preview_fs),
                                                color: SUB_WHITE,
                                                line_height: Some(preview_fs * 1.24_f32),
                                                ..Default::default()
                                            },
                                        );
                                        mjob.halign = Align::Center;
                                        mjob.wrap.max_width = prev_rect.width() - 28.0;
                                        let text_h = clipped.layout_job(mjob).size().y;
                                        Self::draw_subtitle_core(
                                            &clipped,
                                            prev_rect.center().x,
                                            prev_rect.center().y - text_h * 0.5_f32,
                                            prev_rect.width() - 28.0,
                                            preview_text,
                                            preview_fs,
                                            self.app_state.settings.sub_style,
                                            SUB_WHITE,
                                        );
                                    },
                                );

                                settings_card(
                                    ui,
                                    pal,
                                    "Распознавание речи",
                                    "",
                                    |ui| {
                                        ui.horizontal_wrapped(|ui| {
                                            ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                                            for m in AsrModel::ALL {
                                                if chip_button(
                                                    ui,
                                                    m.label(),
                                                    self.app_state.settings.asr_model == m,
                                                ) {
                                                    self.app_state.settings.asr_model = m;
                                                    changed = true;
                                                }
                                            }
                                        });
                                        if toggle_row(
                                            ui,
                                            "Автоматически генерировать сабы из озвучки (RU / ENG Dub)",
                                            &mut self.app_state.settings.auto_asr_dub,
                                            pal,
                                        ) {
                                            changed = true;
                                        }
                                        let asr_ok = asr::is_asr_installed();
                                        ui.label(
                                            RichText::new(if asr_ok {
                                                "Готово к работе"
                                            } else {
                                                "Не установлено"
                                            })
                                            .size(11.5)
                                            .color(if asr_ok { pal.success } else { pal.muted_dim }),
                                        );
                                    },
                                );
                            }
                            SettingsTab::Integrations => {
                                settings_card(
                                    ui,
                                    pal,
                                    "Discord Rich Presence",
                                    "",
                                    |ui| {
                                        if toggle_row(
                                            ui,
                                            "Включить Discord Rich Presence",
                                            &mut self.app_state.settings.discord_rpc,
                                            pal,
                                        ) {
                                            self.discord.set_enabled(
                                                self.app_state.settings.discord_rpc,
                                                &self.app_state.settings.discord_client_id,
                                            );
                                            changed = true;
                                        }
                                        ui.label(RichText::new(&discord_status).size(11.5).color(pal.muted));
                                        ui.horizontal(|ui| {
                                            ui.label(RichText::new("App ID (необяз.):").size(12.0).color(pal.muted));
                                            if ui
                                                .add(
                                                    egui::TextEdit::singleline(
                                                        &mut self.app_state.settings.discord_client_id,
                                                    )
                                                    .desired_width(220.0),
                                                )
                                                .changed()
                                            {
                                                self.discord.set_enabled(
                                                    self.app_state.settings.discord_rpc,
                                                    &self.app_state.settings.discord_client_id,
                                                );
                                                changed = true;
                                            }
                                        });
                                    },
                                );

                                settings_card(
                                    ui,
                                    pal,
                                    "Синхронизация прогресса",
                                    "",
                                    |ui| {
                                        ui.label(RichText::new("AniList Bearer Token").size(12.0).color(pal.muted));
                                        ui.horizontal(|ui| {
                                            if ui
                                                .add(
                                                    egui::TextEdit::singleline(&mut self.app_state.settings.anilist_token)
                                                        .password(true)
                                                        .desired_width(320.0),
                                                )
                                                .changed()
                                            {
                                                changed = true;
                                            }
                                            if ghost_action_button(ui, "Проверить", pal) {
                                                let tok = self.app_state.settings.anilist_token.clone();
                                                let tx = self.tx.clone();
                                                let ctx_c = ctx.clone();
                                                self.anilist_status = "Проверка...".to_string();
                                                self.rt.spawn(async move {
                                                    let res = sync::verify_anilist_token(&tok).await;
                                                    let _ = tx.send(AppEvent::TokenVerified {
                                                        service: "anilist".to_string(),
                                                        result: res,
                                                    });
                                                    ctx_c.request_repaint();
                                                });
                                            }
                                        });
                                        if !self.anilist_status.is_empty() {
                                            ui.label(RichText::new(&self.anilist_status).size(11.5).color(pal.muted));
                                        }

                                        ui.add_space(4.0);
                                        ui.label(RichText::new("Shikimori Bearer Token").size(12.0).color(pal.muted));
                                        ui.horizontal(|ui| {
                                            if ui
                                                .add(
                                                    egui::TextEdit::singleline(&mut self.app_state.settings.shikimori_token)
                                                        .password(true)
                                                        .desired_width(320.0),
                                                )
                                                .changed()
                                            {
                                                changed = true;
                                            }
                                            if ghost_action_button(ui, "Проверить", pal) {
                                                let tok = self.app_state.settings.shikimori_token.clone();
                                                let tx = self.tx.clone();
                                                let ctx_c = ctx.clone();
                                                self.shikimori_status = "Проверка...".to_string();
                                                self.rt.spawn(async move {
                                                    let res = sync::verify_shikimori_token(&tok).await;
                                                    let _ = tx.send(AppEvent::TokenVerified {
                                                        service: "shikimori".to_string(),
                                                        result: res,
                                                    });
                                                    ctx_c.request_repaint();
                                                });
                                            }
                                        });
                                        if !self.shikimori_status.is_empty() {
                                            ui.label(RichText::new(&self.shikimori_status).size(11.5).color(pal.muted));
                                        }
                                    },
                                );

                                settings_card(
                                    ui,
                                    pal,
                                    "Провайдеры и кэш",
                                    "",
                                    |ui| {
                                        ui.horizontal(|ui| {
                                            let mb = self.cache_bytes as f64 / (1024.0 * 1024.0);
                                            ui.label(
                                                RichText::new(format!("Кэш: {mb:.1} МБ"))
                                                    .font(font_medium(13.0))
                                                    .color(pal.text),
                                            );
                                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                                ui.spacing_mut().item_spacing.x = 6.0;
                                                if ghost_action_button(ui, "Очистить кэш", pal) {
                                                    cache::clear_cache();
                                                    self.images.clear_memory();
                                                    self.cache_bytes = 0;
                                                    self.show_toast("Кэш очищен");
                                                }
                                                if ghost_action_button(ui, "Обновить", pal) {
                                                    self.refresh_health(ctx);
                                                }
                                            });
                                        });
                                        ui.separator();
                                        if self.health_loading {
                                            ui.label(RichText::new("Проверка провайдеров...").color(pal.muted));
                                        } else {
                                            for h in &self.health {
                                                ui.horizontal(|ui| {
                                                    let dot_col = if h.ok { pal.success } else { pal.bad_red };
                                                    ui.label(RichText::new("●").color(dot_col));
                                                    ui.label(RichText::new(&h.name).color(pal.text));
                                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                                        ui.label(
                                                            RichText::new(if h.ok { "Онлайн" } else { "Недоступен" })
                                                                .font(font_bold(12.0))
                                                                .color(dot_col),
                                                        );
                                                    });
                                                });
                                            }
                                        }
                                    },
                                );

                                ui.add_space(12.0);
                                settings_card(
                                    ui,
                                    pal,
                                    "Локальная синхронизация (Wi-Fi / Android)",
                                    "",
                                    |ui| {
                                        let lan_info = self.lan_sync.as_ref().map(|s| {
                                            (
                                                format!("http://{}:{}", s.local_ip, s.port),
                                                s.device_id.clone(),
                                            )
                                        });
                                        if let Some((pc_url, own_id)) = lan_info {
                                            ui.horizontal_wrapped(|ui| {
                                                ui.label(
                                                    RichText::new("Адрес этого ПК:")
                                                        .size(12.5)
                                                        .color(pal.muted),
                                                );
                                                ui.label(
                                                    RichText::new(&pc_url)
                                                        .font(font_bold(13.0))
                                                        .color(pal.accent),
                                                );
                                                if ghost_action_button(ui, "Копировать", pal) {
                                                    ctx.copy_text(pc_url.clone());
                                                    self.show_toast("Адрес скопирован");
                                                }
                                            });
                                            ui.add_space(6.0);
                                            ui.horizontal(|ui| {
                                                if !self.lan_scanning
                                                    && ghost_action_button(ui, "Найти устройства", pal)
                                                {
                                                    self.lan_scanning = true;
                                                    let own_id = own_id.clone();
                                                    let tx = self.tx.clone();
                                                    let ctx_c = ctx.clone();
                                                    std::thread::spawn(move || {
                                                        let peers = lan_sync::discover_peers(&own_id);
                                                        let _ = tx.send(AppEvent::LanPeersFound(peers));
                                                        ctx_c.request_repaint();
                                                    });
                                                } else if self.lan_scanning {
                                                    ui.label(
                                                        RichText::new("Поиск в локальной сети...")
                                                            .size(12.0)
                                                            .color(pal.muted),
                                                    );
                                                }
                                            });
                                            let peers_clone = self.lan_peers.clone();
                                            for peer in peers_clone {
                                                ui.add_space(4.0);
                                                ui.horizontal(|ui| {
                                                    ui.label(
                                                        RichText::new(format!(
                                                            "{} ({}:{})",
                                                            peer.device_name, peer.ip, peer.port
                                                        ))
                                                        .font(font_medium(12.5))
                                                        .color(pal.text),
                                                    );
                                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                                        if ghost_action_button(ui, "Синхронизировать", pal) {
                                                            let base = format!("http://{}:{}", peer.ip, peer.port);
                                                            let payload = lan_sync::SyncPayload::from_state(&self.app_state);
                                                            let tx = self.tx.clone();
                                                            let ctx_c = ctx.clone();
                                                            std::thread::spawn(move || {
                                                                let res = lan_sync::sync_with_peer(&base, &payload);
                                                                let _ = tx.send(AppEvent::LanSyncDone(res));
                                                                ctx_c.request_repaint();
                                                            });
                                                        }
                                                    });
                                                });
                                            }
                                            ui.add_space(8.0);
                                            ui.horizontal(|ui| {
                                                ui.add(
                                                    egui::TextEdit::singleline(&mut self.lan_manual_url)
                                                        .hint_text("http://192.168.x.x:47778")
                                                        .desired_width(210.0),
                                                );
                                                if !self.lan_manual_url.trim().is_empty()
                                                    && ghost_action_button(ui, "Подключить", pal)
                                                {
                                                    let base = self.lan_manual_url.trim().to_string();
                                                    let payload = lan_sync::SyncPayload::from_state(&self.app_state);
                                                    let tx = self.tx.clone();
                                                    let ctx_c = ctx.clone();
                                                    std::thread::spawn(move || {
                                                        let res = lan_sync::sync_with_peer(&base, &payload);
                                                        let _ = tx.send(AppEvent::LanSyncDone(res));
                                                        ctx_c.request_repaint();
                                                    });
                                                }
                                            });
                                        } else {
                                            ui.label(
                                                RichText::new("Сервер локальной синхронизации недоступен")
                                                    .size(12.5)
                                                    .color(pal.muted),
                                            );
                                        }
                                    },
                                );
                            }
                        }
                    });
            });

        if changed {
            save_state(&self.app_state);
        }
        if close_now {
            self.show_settings = false;
        }
    }

    fn draw_toast(&mut self, ctx: &egui::Context) {
        if let Some((msg, at)) = self.toast.clone() {
            let elapsed = at.elapsed().as_secs_f32();
            if elapsed > 2.4 {
                self.toast = None;
                return;
            }
            let alpha = if elapsed < 0.14 {
                elapsed / 0.14
            } else if elapsed > 2.0 {
                (1.0 - (elapsed - 2.0) / 0.4).clamp(0.0, 1.0)
            } else {
                1.0
            };
            ctx.request_repaint_after(std::time::Duration::from_millis(16));
            let pal = Palette::for_theme(self.app_state.settings.theme);
            let screen = ctx.screen_rect();
            let area_pos = Pos2::new(screen.center().x, screen.bottom() - 48.0);
            egui::Area::new(egui::Id::new("toast_overlay"))
                .pivot(Align2::CENTER_CENTER)
                .fixed_pos(area_pos)
                .order(egui::Order::Foreground)
                .show(ctx, |ui| {
                    egui::Frame::NONE
                        .fill(Color32::from_rgba_unmultiplied(
                            pal.surface_2.r(),
                            pal.surface_2.g(),
                            pal.surface_2.b(),
                            (248.0 * alpha) as u8,
                        ))
                        .stroke(Stroke::new(
                            1.0_f32,
                            Color32::from_rgba_unmultiplied(
                                pal.border_strong.r(),
                                pal.border_strong.g(),
                                pal.border_strong.b(),
                                (245.0 * alpha) as u8,
                            ),
                        ))
                        .corner_radius(CornerRadius::same(4))
                        .inner_margin(Margin::symmetric(14, 8))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(msg)
                                    .color(Color32::from_rgba_unmultiplied(
                                        pal.text.r(),
                                        pal.text.g(),
                                        pal.text.b(),
                                        (255.0 * alpha) as u8,
                                    ))
                                    .font(font_medium(12.5)),
                            );
                        });
                });
        }
    }
}

impl eframe::App for AniPlayerApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.drain_events(ctx);
        self.poll_mpris_and_discord(ctx);
        self.images.poll();
        self.translator.poll();
        self.upload_video_frame(ctx);
        self.handle_shortcuts(ctx);
        if self.view == View::Watch {
            self.handle_dropped_files(ctx);
        }

        if self.view == View::Watch {
            let focused = ctx.input(|i| i.focused);
            if self.app_state.settings.auto_pause_unfocused {
                let playing = self.player.status.lock().map(|s| s.is_playing).unwrap_or(false);
                if self.was_focused && !focused && playing {
                    self.player.set_paused(true);
                    self.save_progress(true);
                    self.paused_by_unfocus = true;
                } else if !self.was_focused && focused && self.paused_by_unfocus {
                    self.player.set_paused(false);
                    self.paused_by_unfocus = false;
                }
            }
            self.was_focused = focused;

            let playing = self.player.status.lock().map(|s| s.is_playing).unwrap_or(false);
            if playing && self.last_save.elapsed().as_secs() >= 5 {
                self.save_progress(true);
            }
            self.maybe_prefetch_next_asr(ctx);
        }

        if !self.fullscreen && !(self.mini_player && self.view == View::Watch) {
            self.draw_sidebar(ctx);
            self.draw_topbar(ctx);
        }

        let central_margin = if self.fullscreen || (self.mini_player && self.view == View::Watch) {
            Margin::ZERO
        } else {
            Margin::symmetric(24, 20)
        };
        let central_pal = Palette::for_theme(self.app_state.settings.theme);
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(central_pal.bg).inner_margin(central_margin))
            .show(ctx, |ui| {
                if (self.fullscreen || self.mini_player) && self.view == View::Watch {
                    self.draw_watch_view(ctx, ui);
                } else {
                    egui::ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            let avail = ui.available_width();
                            let inner_w = avail.min(MAX_CONTENT_W);
                            let pad = ((avail - inner_w) * 0.5_f32).max(0.0_f32);
                            ui.horizontal_top(|ui| {
                                if pad > 0.0 {
                                    ui.add_space(pad);
                                }
                                ui.allocate_ui_with_layout(
                                    Vec2::new(inner_w, 0.0),
                                    Layout::top_down(Align::LEFT),
                                    |ui| {
                                        ui.set_width(inner_w);
                                        match self.view {
                                            View::Home => self.draw_home(ctx, ui),
                                            View::Catalog => self.draw_catalog_view(ctx, ui),
                                            View::Library => self.draw_library_view(ctx, ui),
                                            View::History => self.draw_history_view(ctx, ui),
                                            View::Vocab => self.draw_vocab_view(ctx, ui),
                                            View::Downloads => self.draw_downloads_view(ctx, ui),
                                            View::Search => self.draw_search_view(ctx, ui),
                                            View::Watch => self.draw_watch_view(ctx, ui),
                                        }
                                    },
                                );
                            });
                        });
                }
            });

        self.draw_settings_modal(ctx);
        self.draw_toast(ctx);
    }

    fn on_exit(&mut self, gl: Option<&eframe::glow::Context>) {
        if let Some(gl) = gl {
            self.enhancer.destroy(gl);
        }
        self.asr.shutdown();
        self.downloader.cancel_all();
        self.save_progress(true);
        self.player.stop();
    }
}

fn paint_cover_image(ui: &Ui, tex: &TextureHandle, rect: Rect, rounding: CornerRadius) {
    let [tw, th] = tex.size();
    let uv = if tw > 0 && th > 0 && rect.height() > 0.0 {
        let img_aspect = tw as f32 / th as f32;
        let rect_aspect = rect.width() / rect.height();
        if img_aspect > rect_aspect {
            let visible_w = rect_aspect / img_aspect;
            let margin = (1.0 - visible_w) * 0.5;
            Rect::from_min_max(Pos2::new(margin, 0.0), Pos2::new(1.0 - margin, 1.0))
        } else {
            let visible_h = img_aspect / rect_aspect;
            let margin = (1.0 - visible_h) * 0.5;
            Rect::from_min_max(Pos2::new(0.0, margin), Pos2::new(1.0, 1.0 - margin))
        }
    } else {
        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0))
    };
    Image::from_texture(tex)
        .uv(uv)
        .corner_radius(rounding)
        .paint_at(ui, rect);
}

fn skeleton_pulse_color(ctx: &egui::Context) -> Color32 {
    let pal = theme::palette(ctx);
    let t = (((ctx.input(|i| i.time) * 2.6_f64).sin() as f32) * 0.5_f32 + 0.5_f32).clamp(0.0, 1.0);
    ctx.request_repaint_after(std::time::Duration::from_millis(50));
    let lerp = |a: u8, b: u8| -> u8 { (a as f32 + (b as f32 - a as f32) * t).round() as u8 };
    Color32::from_rgb(
        lerp(pal.surface.r(), pal.surface_3.r()),
        lerp(pal.surface.g(), pal.surface_3.g()),
        lerp(pal.surface.b(), pal.surface_3.b()),
    )
}

fn draw_skeleton_grid(ctx: &egui::Context, ui: &mut Ui, count: usize) {
    let pal = theme::palette(ctx);
    let avail = ui.available_width();
    let spacing = 16.0;
    let min_w = 172.0;
    let cols = ((avail + spacing) / (min_w + spacing)).floor().max(1.0) as usize;
    let card_w = ((avail - spacing * (cols as f32 - 1.0)) / cols as f32)
        .floor()
        .max(140.0);
    let poster_h = (card_w * 1.44).round();
    let total_h = poster_h + 64.0;
    let pulse = skeleton_pulse_color(ctx);
    let items: Vec<usize> = (0..count).collect();
    for row in items.chunks(cols) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = spacing;
            for _ in row {
                let (rect, _) = ui.allocate_exact_size(Vec2::new(card_w, total_h), Sense::hover());
                ui.painter().rect_filled(rect, CornerRadius::same(4), pal.surface);
                let pr = Rect::from_min_size(rect.min + Vec2::new(1.0, 1.0), Vec2::new(card_w - 2.0, poster_h));
                ui.painter().rect_filled(pr, CornerRadius { nw: 9, ne: 9, sw: 0, se: 0 }, pulse);
                ui.painter().rect_filled(
                    Rect::from_min_size(Pos2::new(rect.left() + 10.0, pr.bottom() + 14.0), Vec2::new(card_w * 0.72, 12.0)),
                    CornerRadius::same(4),
                    pulse,
                );
                ui.painter().rect_filled(
                    Rect::from_min_size(Pos2::new(rect.left() + 10.0, pr.bottom() + 34.0), Vec2::new(card_w * 0.44, 10.0)),
                    CornerRadius::same(4),
                    pulse,
                );
            }
        });
        ui.add_space(spacing);
    }
}

fn select_item(ui: &mut Ui, selected: bool, label: &str) -> bool {
    let pal = theme::palette(ui.ctx());
    let text = if selected {
        format!("✓  {label}")
    } else {
        label.to_string()
    };
    let fill = if selected { pal.accent } else { Color32::TRANSPARENT };
    let fg = if selected { pal.accent_fg } else { pal.text };
    let font = if selected { font_bold(12.5) } else { FontId::proportional(12.5) };
    let stroke = if selected {
        Stroke::new(1.0_f32, pal.accent)
    } else {
        Stroke::NONE
    };
    let btn = egui::Button::new(RichText::new(text).font(font).color(fg))
        .fill(fill)
        .stroke(stroke)
        .corner_radius(CornerRadius::same(6))
        .min_size(Vec2::new(ui.available_width().max(80.0), 26.0));
    let resp = ui.add(btn);
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp.clicked()
}

fn chip_button(ui: &mut Ui, label: &str, active: bool) -> bool {
    let pal = theme::palette(ui.ctx());
    let fill = if active { pal.accent } else { pal.surface_2 };
    let fg = if active { pal.accent_fg } else { pal.text };
    let stroke = if active { pal.accent } else { pal.border };
    let btn = egui::Button::new(RichText::new(label).font(font_medium(12.0)).color(fg))
        .fill(fill)
        .stroke(Stroke::new(1.0_f32, stroke))
        .corner_radius(CornerRadius::same(4))
        .min_size(Vec2::new(42.0, 28.0));
    let resp = ui.add(btn);
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp.clicked()
}

fn sidebar_nav_item(
    ui: &mut Ui,
    label: &str,
    badge: Option<&str>,
    badge_color: Option<Color32>,
    active: bool,
    pal: Palette,
    draw_icon: impl FnOnce(&Painter, Rect, Color32),
) -> bool {
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 36.0), Sense::click());
    let hovered = resp.hovered();
    if hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let h_t = ui.ctx().animate_bool_with_time(resp.id, hovered, 0.12_f32);
    if active {
        ui.painter().rect(
            rect,
            CornerRadius::same(4),
            pal.surface_2,
            Stroke::new(1.0_f32, pal.border),
            StrokeKind::Inside,
        );
    } else if h_t > 0.02 {
        ui.painter().rect_filled(
            rect,
            CornerRadius::same(4),
            Color32::from_rgba_unmultiplied(
                pal.surface_2.r(),
                pal.surface_2.g(),
                pal.surface_2.b(),
                (185.0 * h_t).round() as u8,
            ),
        );
    }

    let icon_col = if active {
        pal.accent
    } else {
        theme::blend_color(pal.muted, pal.text, h_t)
    };
    let text_col = if active {
        pal.text
    } else {
        theme::blend_color(pal.muted, pal.text, h_t)
    };

    let icon_rect = Rect::from_min_size(
        Pos2::new(rect.left() + 10.0, rect.center().y - 10.0),
        Vec2::new(20.0, 20.0),
    );
    draw_icon(ui.painter(), icon_rect, icon_col);

    ui.painter().text(
        Pos2::new(icon_rect.right() + 10.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        font_medium(13.5),
        text_col,
    );

    if let Some(b) = badge {
        let fg = if badge_color.is_some() {
            if badge_color == Some(pal.warning) {
                Color32::from_rgb(10, 12, 18)
            } else {
                pal.accent_fg
            }
        } else {
            pal.muted
        };
        let bg = badge_color.unwrap_or(pal.surface_3);
        let g = ui.painter().layout_no_wrap(b.to_string(), font_medium(10.0), fg);
        let bw = (g.size().x + 10.0).max(18.0);
        let brect = Rect::from_min_size(
            Pos2::new(rect.right() - bw - 8.0, rect.center().y - 9.0),
            Vec2::new(bw, 18.0),
        );
        ui.painter().rect_filled(brect, CornerRadius::same(3), bg);
        ui.painter().galley(
            Pos2::new(
                brect.center().x - g.size().x * 0.5,
                brect.center().y - g.size().y * 0.5,
            ),
            g,
            fg,
        );
    }

    resp.clicked()
}

fn toggle_row(ui: &mut Ui, label: &str, value: &mut bool, pal: Palette) -> bool {
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 30.0), Sense::click());
    let hov = resp.hovered();
    if hov {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let h_t = ui.ctx().animate_bool_with_time(resp.id.with("hov"), hov, 0.12_f32);
    if h_t > 0.02 {
        ui.painter().rect_filled(
            rect.expand2(Vec2::new(4.0, 0.0)),
            CornerRadius::same(4),
            Color32::from_rgba_unmultiplied(
                pal.surface_2.r(),
                pal.surface_2.g(),
                pal.surface_2.b(),
                (150.0 * h_t).round() as u8,
            ),
        );
    }
    ui.painter().text(
        Pos2::new(rect.left() + 2.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        font_medium(12.5),
        pal.text,
    );
    let sw_w = 34.0_f32;
    let sw_h = 18.0_f32;
    let sw_rect = Rect::from_min_size(
        Pos2::new(rect.right() - sw_w - 2.0, rect.center().y - sw_h * 0.5),
        Vec2::new(sw_w, sw_h),
    );
    let on_t = ui.ctx().animate_bool_with_time(resp.id.with("on"), *value, 0.14_f32);
    let track_col = theme::blend_color(pal.surface_3, pal.accent, on_t);
    let border_col = theme::blend_color(pal.border_strong, pal.accent, on_t);
    ui.painter().rect(
        sw_rect,
        CornerRadius::same(3),
        track_col,
        Stroke::new(1.0_f32, border_col),
        StrokeKind::Inside,
    );
    let knob_x = egui::lerp((sw_rect.left() + 8.0)..=(sw_rect.right() - 8.0), on_t);
    let knob_col = theme::blend_color(pal.muted, pal.accent_fg, on_t);
    let knob_r = Rect::from_center_size(Pos2::new(knob_x, sw_rect.center().y), Vec2::splat(12.0));
    ui.painter().rect_filled(knob_r, CornerRadius::same(2), knob_col);

    if resp.clicked() {
        *value = !*value;
        true
    } else {
        false
    }
}

fn sleek_slider_row(
    ui: &mut Ui,
    label: &str,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    suffix: &str,
    decimals: usize,
    pal: Palette,
) -> bool {
    let min = *range.start();
    let max = *range.end();
    let prev = *value;
    let w = ui.available_width();
    let mut changed = false;

    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 3.0;
        ui.horizontal(|ui| {
            ui.label(RichText::new(label).font(font_medium(12.0)).color(pal.text));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let val_txt = if decimals == 0 {
                    format!("{:.0}{suffix}", *value)
                } else {
                    format!("{:.1}{suffix}", *value)
                };
                ui.label(RichText::new(val_txt).font(font_bold(11.5)).color(pal.accent));
            });
        });

        let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 18.0), Sense::click_and_drag());
        let active = resp.hovered() || resp.dragged();
        if active {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let t = ui.ctx().animate_bool_with_time(resp.id, active, 0.12_f32);
        let th = 4.0_f32 + 2.0_f32 * t;
        let track = Rect::from_center_size(rect.center(), Vec2::new(w, th));
        ui.painter().rect_filled(track, CornerRadius::same(2), pal.surface_3);
        let frac = if (max - min).abs() > f32::EPSILON {
            ((*value - min) / (max - min)).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let fw = track.width() * frac;
        ui.painter().rect_filled(
            Rect::from_min_size(track.min, Vec2::new(fw, th)),
            CornerRadius::same(2),
            pal.accent,
        );
        let knob_c = Pos2::new(track.left() + fw, track.center().y);
        let kr = Rect::from_center_size(knob_c, Vec2::new(8.0, 12.0));
        ui.painter().rect_filled(kr, CornerRadius::same(2), pal.accent);

        if resp.clicked() || resp.dragged() {
            if let Some(p) = resp.interact_pointer_pos() {
                let nf = ((p.x - track.left()) / track.width()).clamp(0.0, 1.0);
                let mut nv = min + nf * (max - min);
                if decimals == 0 {
                    nv = nv.round();
                } else {
                    nv = (nv * 2.0).round() * 0.5;
                }
                *value = nv.clamp(min, max);
                if (*value - prev).abs() > 0.001 {
                    changed = true;
                }
            }
        }
    });
    changed
}

fn pill(ui: &mut Ui, text: &str) {
    let pal = theme::palette(ui.ctx());
    egui::Frame::NONE
        .fill(pal.surface_2)
        .stroke(Stroke::new(1.0_f32, pal.border))
        .corner_radius(CornerRadius::same(3))
        .inner_margin(Margin::symmetric(6, 2))
        .show(ui, |ui| {
            ui.label(RichText::new(text).font(font_medium(10.5)).color(pal.muted));
        });
}

fn section_heading(ui: &mut Ui, title: &str, tag: Option<&str>, pal: Palette) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        ui.label(RichText::new(title).font(font_bold(18.5)).color(pal.text));
        if let Some(t) = tag {
            pill(ui, t);
        }
    });
}

fn hero_play_button(ui: &mut Ui, label: &str, min_w: f32, pal: Palette) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(min_w, 38.0), Sense::click());
    let hovered = resp.hovered();
    if hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let h_t = ui.ctx().animate_bool_with_time(resp.id, hovered, 0.12_f32);
    let fill = theme::blend_color(pal.accent, pal.accent_hover, h_t);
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

fn ghost_action_button(ui: &mut Ui, label: &str, pal: Palette) -> bool {
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font_medium(12.0), pal.muted);
    let size = Vec2::new(galley.size().x + 18.0, 28.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let hov = resp.hovered();
    if hov {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let h_t = ui.ctx().animate_bool_with_time(resp.id, hov, 0.12_f32);
    ui.painter().rect(
        rect,
        CornerRadius::same(4),
        theme::blend_color(pal.surface, pal.surface_2, h_t),
        Stroke::new(1.0_f32, theme::blend_color(pal.border, pal.border_strong, h_t)),
        StrokeKind::Inside,
    );
    ui.painter().galley(
        Pos2::new(
            rect.center().x - galley.size().x * 0.5,
            rect.center().y - galley.size().y * 0.5,
        ),
        galley,
        theme::blend_color(pal.muted, pal.text, h_t),
    );
    resp.clicked()
}

fn empty_state_card(ui: &mut Ui, pal: Palette, title: &str, subtitle: &str) {
    ui.add_space(16.0);
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 4.0;
        ui.label(RichText::new(title).font(font_medium(14.5)).color(pal.text));
        ui.add(egui::Label::new(RichText::new(subtitle).size(12.5).color(pal.muted)).wrap());
    });
}

fn segmented_pill_tab(ui: &mut Ui, label: &str, active: bool, pal: Palette) -> bool {
    let fg = if active { pal.accent_fg } else { pal.muted };
    let galley = ui.painter().layout_no_wrap(label.to_string(), font_medium(11.5), fg);
    let size = Vec2::new(galley.size().x + 18.0, 26.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let hov = resp.hovered();
    if hov {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let h_t = ui.ctx().animate_bool_with_time(resp.id, hov, 0.12_f32);
    if active {
        ui.painter().rect_filled(rect, CornerRadius::same(3), pal.accent);
    } else if h_t > 0.02 {
        ui.painter().rect_filled(
            rect,
            CornerRadius::same(3),
            Color32::from_rgba_unmultiplied(
                pal.surface_2.r(),
                pal.surface_2.g(),
                pal.surface_2.b(),
                (220.0 * h_t).round() as u8,
            ),
        );
    }
    let text_col = if active {
        pal.accent_fg
    } else {
        theme::blend_color(pal.muted, pal.text, h_t)
    };
    ui.painter().galley(
        Pos2::new(
            rect.center().x - galley.size().x * 0.5,
            rect.center().y - galley.size().y * 0.5,
        ),
        galley,
        text_col,
    );
    resp.clicked()
}

fn small_nav_arrow(ui: &mut Ui, glyph: &str, pal: Palette) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(28.0, 28.0), Sense::click());
    let hov = resp.hovered();
    if hov {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    ui.painter().rect(
        rect,
        CornerRadius::same(4),
        if hov { pal.surface_3 } else { pal.surface_2 },
        Stroke::new(1.0_f32, if hov { pal.border_strong } else { pal.border }),
        StrokeKind::Inside,
    );
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        glyph,
        font_bold(15.0),
        if hov { pal.text } else { pal.muted },
    );
    resp.clicked()
}

fn draw_palette_icon(painter: &Painter, rect: Rect, color: Color32) {
    let c = rect.center();
    let r = rect.width().min(rect.height()) * 0.36_f32;
    painter.circle_stroke(c, r, Stroke::new(1.5_f32, color));
    for (ox, oy) in [(-0.36_f32, -0.22_f32), (0.05_f32, -0.40_f32), (0.38_f32, -0.10_f32), (-0.28_f32, 0.28_f32)] {
        painter.circle_filled(Pos2::new(c.x + ox * r, c.y + oy * r), 1.4_f32, color);
    }
}

fn settings_tab_btn(
    ui: &mut Ui,
    label: &str,
    active: bool,
    status_dot: Option<Color32>,
    pal: Palette,
    draw_icon: impl FnOnce(&Painter, Rect, Color32),
) -> bool {
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 36.0), Sense::click());
    let hov = resp.hovered();
    if hov {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if active {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(4), pal.surface_2);
    } else if hov {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(4), pal.surface);
    }
    let ic = if active { pal.accent } else if hov { pal.text } else { pal.muted };
    let tc = if active || hov { pal.text } else { pal.muted };
    let ir = Rect::from_min_size(
        Pos2::new(rect.left() + 10.0, rect.center().y - 9.0),
        Vec2::new(18.0, 18.0),
    );
    draw_icon(ui.painter(), ir, ic);
    ui.painter().text(
        Pos2::new(ir.right() + 9.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        font_medium(13.0),
        tc,
    );
    if let Some(dc) = status_dot {
        ui.painter().circle_filled(Pos2::new(rect.right() - 11.0, rect.center().y), 3.5_f32, dc);
    }
    resp.clicked()
}

fn settings_card(
    ui: &mut Ui,
    pal: Palette,
    title: &str,
    subtitle: &str,
    add_contents: impl FnOnce(&mut Ui),
) {
    egui::Frame::NONE
        .fill(pal.surface)
        .stroke(Stroke::new(1.0_f32, pal.border))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::same(14))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 8.0;
            ui.label(RichText::new(title).font(font_bold(14.0)).color(pal.text));
            if !subtitle.is_empty() {
                ui.add(
                    egui::Label::new(RichText::new(subtitle).size(11.8).color(pal.muted)).wrap(),
                );
            }
            ui.add_space(4.0);
            add_contents(ui);
        });
}

/// Renders an interactive Theme Card with a faithful miniature preview of the AniPlayer app shell.
fn draw_theme_preview_card(
    ui: &mut Ui,
    theme: AppTheme,
    active: bool,
    card_w: f32,
    ui_pal: Palette,
) -> bool {
    let tp = Palette::for_theme(theme);
    let preview_h = 118.0_f32;
    let footer_h = 40.0_f32;
    let total_h = preview_h + footer_h + 16.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(card_w, total_h), Sense::click());
    let hov = resp.hovered();
    if hov {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }

    let outer_stroke = if active {
        Stroke::new(2.0_f32, ui_pal.accent)
    } else if hov {
        Stroke::new(1.0_f32, tp.accent)
    } else {
        Stroke::new(1.0_f32, ui_pal.border)
    };
    ui.painter().rect(
        rect,
        CornerRadius::same(6),
        ui_pal.surface,
        outer_stroke,
        StrokeKind::Inside,
    );

    // Mini App Window Frame painted entirely with the candidate theme's Palette `tp`
    let win = Rect::from_min_size(
        rect.min + Vec2::new(10.0, 10.0),
        Vec2::new(card_w - 20.0, preview_h),
    );
    ui.painter().rect(
        win,
        CornerRadius::same(4),
        tp.bg,
        Stroke::new(1.0_f32, tp.border_strong),
        StrokeKind::Inside,
    );

    // 1. Mini Left Sidebar
    let sb_w = (win.width() * 0.25).round();
    let sb_rect = Rect::from_min_max(
        Pos2::new(win.left() + 1.0, win.top() + 1.0),
        Pos2::new(win.left() + sb_w, win.bottom() - 1.0),
    );
    ui.painter().rect_filled(
        sb_rect,
        CornerRadius {
            nw: 3,
            ne: 0,
            sw: 3,
            se: 0,
        },
        tp.topbar,
    );
    ui.painter().line_segment(
        [Pos2::new(sb_rect.right(), sb_rect.top()), Pos2::new(sb_rect.right(), sb_rect.bottom())],
        Stroke::new(1.0_f32, tp.border),
    );
    let logo_r = Rect::from_min_size(sb_rect.min + Vec2::new(7.0, 7.0), Vec2::new(11.0, 11.0));
    ui.painter().rect_filled(logo_r, CornerRadius::same(2), tp.accent);
    icons::draw_play(ui.painter(), logo_r, tp.accent_fg);
    ui.painter().rect_filled(
        Rect::from_min_size(Pos2::new(logo_r.right() + 5.0, logo_r.top() + 3.0), Vec2::new(sb_w - 30.0, 5.0)),
        CornerRadius::same(1),
        tp.text,
    );
    for row in 0..4 {
        let ry = sb_rect.top() + 26.0 + row as f32 * 13.0;
        let row_r = Rect::from_min_size(Pos2::new(sb_rect.left() + 5.0, ry), Vec2::new(sb_w - 11.0, 10.0));
        if row == 0 {
            ui.painter().rect_filled(row_r, CornerRadius::same(2), tp.surface_2);
        }
        ui.painter().rect_filled(
            Rect::from_min_size(
                Pos2::new(row_r.left() + 6.0, row_r.center().y - 1.5),
                Vec2::new((sb_w - 26.0) * if row % 2 == 0 { 0.82 } else { 0.64 }, 3.0),
            ),
            CornerRadius::same(1),
            if row == 0 { tp.text } else { tp.muted_dim },
        );
    }
    let mini_res = Rect::from_min_max(
        Pos2::new(sb_rect.left() + 5.0, sb_rect.bottom() - 18.0),
        Pos2::new(sb_rect.right() - 6.0, sb_rect.bottom() - 6.0),
    );
    ui.painter().rect_filled(mini_res, CornerRadius::same(2), tp.surface);
    ui.painter().rect_filled(
        Rect::from_min_size(
            Pos2::new(mini_res.left() + 3.0, mini_res.bottom() - 3.0),
            Vec2::new((mini_res.width() - 6.0) * 0.65, 1.5),
        ),
        CornerRadius::same(1),
        tp.accent,
    );

    // 2. Mini Main Canvas
    let main_l = sb_rect.right() + 7.0;
    let main_r = win.right() - 7.0;
    let main_w = (main_r - main_l).max(60.0);

    let search_r = Rect::from_min_size(Pos2::new(main_l, win.top() + 7.0), Vec2::new(main_w * 0.56, 10.0));
    ui.painter().rect(
        search_r,
        CornerRadius::same(2),
        tp.surface,
        Stroke::new(1.0_f32, tp.border),
        StrokeKind::Inside,
    );
    ui.painter().rect_filled(
        Rect::from_min_size(Pos2::new(main_r - 22.0, win.top() + 7.0), Vec2::new(22.0, 10.0)),
        CornerRadius::same(2),
        tp.surface_2,
    );

    let hero_r = Rect::from_min_size(Pos2::new(main_l, win.top() + 23.0), Vec2::new(main_w, 44.0));
    ui.painter().rect(
        hero_r,
        CornerRadius::same(3),
        tp.surface,
        Stroke::new(1.0_f32, tp.border),
        StrokeKind::Inside,
    );
    let art_w = (hero_r.width() * 0.34).round();
    let art_r = Rect::from_min_max(
        Pos2::new(hero_r.right() - art_w, hero_r.top() + 1.0),
        Pos2::new(hero_r.right() - 1.0, hero_r.bottom() - 1.0),
    );
    ui.painter().rect_filled(
        art_r,
        CornerRadius {
            nw: 0,
            ne: 2,
            sw: 0,
            se: 2,
        },
        tp.surface_3,
    );
    ui.painter().rect_filled(
        Rect::from_min_size(Pos2::new(hero_r.left() + 8.0, hero_r.top() + 10.0), Vec2::new(hero_r.width() * 0.44, 5.0)),
        CornerRadius::same(1),
        tp.text,
    );
    ui.painter().rect_filled(
        Rect::from_min_size(Pos2::new(hero_r.left() + 8.0, hero_r.top() + 19.0), Vec2::new(hero_r.width() * 0.30, 3.0)),
        CornerRadius::same(1),
        tp.muted,
    );
    ui.painter().rect_filled(
        Rect::from_min_size(Pos2::new(hero_r.left() + 8.0, hero_r.bottom() - 13.0), Vec2::new(34.0, 8.0)),
        CornerRadius::same(2),
        tp.accent,
    );

    let rail_y = hero_r.bottom() + 7.0;
    let rail_h = (win.bottom() - rail_y - 7.0).max(20.0);
    let p_gap = 5.0_f32;
    let p_w = ((main_w - p_gap * 3.0) / 4.0).floor().max(16.0);
    for idx in 0..4 {
        let px = main_l + idx as f32 * (p_w + p_gap);
        let pr = Rect::from_min_size(Pos2::new(px, rail_y), Vec2::new(p_w, rail_h - 6.0));
        ui.painter().rect(
            pr,
            CornerRadius::same(2),
            if idx % 2 == 0 { tp.surface_2 } else { tp.surface_3 },
            Stroke::new(1.0_f32, if idx == 0 { tp.accent } else { tp.border }),
            StrokeKind::Inside,
        );
        if idx == 0 {
            ui.painter().rect_filled(
                Rect::from_min_size(Pos2::new(pr.left() + 3.0, pr.bottom() - 4.0), Vec2::new((pr.width() - 6.0) * 0.7, 2.0)),
                CornerRadius::same(1),
                tp.accent,
            );
        }
        ui.painter().rect_filled(
            Rect::from_min_size(Pos2::new(px, pr.bottom() + 3.0), Vec2::new(p_w * 0.78, 2.5)),
            CornerRadius::same(1),
            tp.muted,
        );
    }

    // Card Footer: Theme label + active state + subtitle (no duplicate swatch dots — U14)
    let fy = win.bottom() + 14.0;
    ui.painter().text(
        Pos2::new(rect.left() + 10.0, fy),
        Align2::LEFT_CENTER,
        theme.label(),
        font_medium(13.0),
        ui_pal.text,
    );
    if active {
        let b_txt = "Активна";
        let g = ui.painter().layout_no_wrap(b_txt.to_string(), font_medium(10.0), ui_pal.accent_fg);
        let bw = g.size().x + 10.0;
        let br = Rect::from_min_size(Pos2::new(rect.right() - bw - 10.0, fy - 9.0), Vec2::new(bw, 18.0));
        ui.painter().rect_filled(br, CornerRadius::same(3), ui_pal.accent);
        ui.painter().galley(
            Pos2::new(br.center().x - g.size().x * 0.5, br.center().y - g.size().y * 0.5),
            g,
            ui_pal.accent_fg,
        );
    } else if hov {
        ui.painter().text(
            Pos2::new(rect.right() - 10.0, fy),
            Align2::RIGHT_CENTER,
            "Применить",
            font_medium(11.0),
            tp.accent,
        );
    }

    ui.painter().text(
        Pos2::new(rect.left() + 10.0, fy + 17.0),
        Align2::LEFT_CENTER,
        truncate_chars(theme.subtitle(), 34),
        FontId::proportional(11.0),
        ui_pal.muted,
    );

    resp.clicked()
}

fn format_time(sec: f64) -> String {
    let s = sec.max(0.0).floor() as u64;
    let m = s / 60;
    let rem = s % 60;
    format!("{m}:{rem:02}")
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max_chars.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}
