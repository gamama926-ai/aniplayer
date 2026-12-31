package com.aniplayer.android

import android.app.Activity
import android.app.PictureInPictureParams
import android.content.Context
import android.content.pm.ActivityInfo
import android.content.pm.PackageManager
import android.content.res.Configuration
import android.media.AudioManager
import android.os.Handler
import android.os.Looper
import android.util.Rational
import android.view.GestureDetector
import android.view.MotionEvent
import android.view.WindowManager
import androidx.activity.compose.BackHandler
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.detectVerticalDragGestures
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.collectAsState
import kotlinx.coroutines.async
import kotlinx.coroutines.coroutineScope
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.filled.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shadow
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.media3.common.MediaItem
import androidx.media3.common.PlaybackParameters
import androidx.media3.common.Player
import androidx.media3.common.TrackSelectionParameters
import androidx.media3.datasource.DefaultHttpDataSource
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.exoplayer.hls.HlsMediaSource
import androidx.media3.ui.PlayerView
import java.io.File
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

@OptIn(
    ExperimentalLayoutApi::class,
    ExperimentalMaterial3Api::class,
    androidx.media3.common.util.UnstableApi::class,
)
@Composable
fun WatchScreen(
    pal: Palette,
    settings: MobileSettings,
    onUpdateSettings: (MobileSettings) -> Unit,
    release: AnimeRelease,
    initialEpisode: Int,
    initialPositionSec: Double,
    initialMode: String,
    offlineFilePath: String? = null,
    currentBookmarkStatus: String?,
    onSetBookmark: (String?) -> Unit,
    onSaveProgress: (episode: Int, mode: String, posSec: Double, durSec: Double) -> Unit,
    onSaveWordToVocab: (word: String, translation: String, context: String, contextTr: String, ep: Int, tsMs: Long) -> Unit,
    onDownloadsChanged: () -> Unit = {},
    onBack: () -> Unit,
) {
    val context = LocalContext.current
    val activity = context as? Activity
    val config = androidx.compose.ui.platform.LocalConfiguration.current
    val isInPip = remember(config, activity) { activity?.isInPictureInPictureMode == true }
    val supportsPip = remember(context) {
        context.packageManager.hasSystemFeature(PackageManager.FEATURE_PICTURE_IN_PICTURE)
    }
    val lifecycleOwner = LocalLifecycleOwner.current
    val scope = rememberCoroutineScope()

    var currentEpNum by remember(release.id) { mutableIntStateOf(initialEpisode.coerceAtLeast(1)) }
    val currentEp = remember(release, currentEpNum) {
        release.episodes.find { it.number == currentEpNum } ?: release.episodes.firstOrNull()
    }
    var audioMode by remember { mutableStateOf(initialMode.ifBlank { settings.defaultMode }) }
    var selectedQuality by remember(currentEp, audioMode) {
        mutableStateOf(if (audioMode == "ru_dub") currentEp?.availableQualities()?.firstOrNull()?.first else null)
    }
    var hlsVideoQualities by remember(release.id, currentEpNum, audioMode) { mutableStateOf<List<Int>>(emptyList()) }
    var epRangeIdx by remember(release.id) { mutableIntStateOf(0) }
    var playbackSpeed by remember { mutableFloatStateOf(1.0f) }
    var isFullscreen by remember { mutableStateOf(false) }

    // Keep screen awake while watching & toggle immersive system bars in fullscreen
    DisposableEffect(activity) {
        activity?.window?.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        onDispose {
            activity?.window?.clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        }
    }

    LaunchedEffect(isFullscreen, activity) {
        val win = activity?.window ?: return@LaunchedEffect
        val controller = WindowCompat.getInsetsController(win, win.decorView)
        if (isFullscreen) {
            controller.systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
            controller.hide(WindowInsetsCompat.Type.systemBars())
        } else {
            controller.show(WindowInsetsCompat.Type.systemBars())
        }
    }

    // Subtitles, AniZone stream, Whisper ASR & offline download states
    var subEnabled by remember { mutableStateOf(true) }
    var subTracks by remember { mutableStateOf<List<SubTrack>>(emptyList()) }
    var selectedSubIdx by remember { mutableIntStateOf(-1) }
    var aiSubSelected by remember { mutableStateOf(settings.preferAiSubtitles) }
    var aiSubCues by remember(release.id, currentEpNum, audioMode) { mutableStateOf<List<SubtitleCue>>(emptyList()) }
    var asrCompletedKey by remember { mutableStateOf<String?>(null) }
    var subCues by remember { mutableStateOf<List<SubtitleCue>>(emptyList()) }
    var activeSubText by remember { mutableStateOf("") }
    var anizoneSlug by remember(release.id) { mutableStateOf(release.anizoneSlug) }
    var anizoneStream by remember { mutableStateOf<AniZoneStream?>(null) }
    var streamNotice by remember { mutableStateOf<String?>(null) }
    val asrBgState by AsrSessionManager.state.collectAsState()
    var asrRunning by remember { mutableStateOf(false) }
    var asrStatus by remember { mutableStateOf<String?>(null) }
    var loadedMediaUrl by remember { mutableStateOf<String?>(null) }
    var preloadedNextEp by remember(release.id, audioMode) { mutableStateOf<Pair<Int, AniZoneStream>?>(null) }
    var preloadingNextNum by remember(release.id, audioMode) { mutableIntStateOf(-1) }
    var streamViaProxy by remember { mutableStateOf(false) }
    var playerErrorMsg by remember { mutableStateOf<String?>(null) }
    var gestureHud by remember { mutableStateOf<String?>(null) }
    LaunchedEffect(gestureHud) {
        if (gestureHud != null) {
            delay(1100)
            gestureHud = null
        }
    }
    var dlProgress by remember { mutableStateOf<Float?>(null) }
    var dlStatus by remember { mutableStateOf<String?>(null) }
    var currentPosSec by remember { mutableDoubleStateOf(initialPositionSec) }
    var durationSec by remember { mutableDoubleStateOf(0.0) }
    var showSubSheet by remember { mutableStateOf(false) }
    var showQualitySheet by remember { mutableStateOf(false) }
    var showBookmarkMenu by remember { mutableStateOf(false) }
    var descExpanded by remember { mutableStateOf(false) }
    var tappedWord by remember { mutableStateOf<String?>(null) }
    var tappedWordTr by remember { mutableStateOf<String?>(null) }
    var tappedSentenceTr by remember { mutableStateOf<String?>(null) }
    var tappedContext by remember { mutableStateOf("") }
    var floatingToast by remember { mutableStateOf<String?>(null) }
    var lastTapWord by remember { mutableStateOf("") }
    var lastTapTimeMs by remember { mutableLongStateOf(0L) }
    var tapCount by remember { mutableIntStateOf(0) }

    LaunchedEffect(floatingToast) {
        if (floatingToast != null) {
            delay(2200)
            floatingToast = null
        }
    }

    val player = remember { ExoPlayer.Builder(context).build() }
    val latestEp by rememberUpdatedState(currentEp)
    val latestSaveProgress by rememberUpdatedState(onSaveProgress)
    val latestAudioMode by rememberUpdatedState(audioMode)

    // Pause playback & save progress when user backgrounds the app (unless in PiP mode)
    DisposableEffect(lifecycleOwner, player, activity) {
        val observer = LifecycleEventObserver { _, event ->
            if (event == Lifecycle.Event.ON_STOP && activity?.isInPictureInPictureMode != true) {
                player.pause()
                val ep = latestEp
                if (ep != null && player.currentPosition > 2000L) {
                    latestSaveProgress(ep.number, latestAudioMode, player.currentPosition / 1000.0, durationSec)
                }
            }
        }
        lifecycleOwner.lifecycle.addObserver(observer)
        onDispose { lifecycleOwner.lifecycle.removeObserver(observer) }
    }

    // Proper Android Back gesture: exit fullscreen first, then save progress & leave watch screen
    BackHandler {
        if (isFullscreen) {
            isFullscreen = false
            activity?.requestedOrientation = ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED
        } else {
            if (currentEp != null) {
                onSaveProgress(currentEp.number, audioMode, player.currentPosition / 1000.0, durationSec)
            }
            onBack()
        }
    }

    // Resolve external stream (KAA -> ENG Proxy -> AniZone) when ENG/Original is selected OR when RU Dub episode is missing on AniLibria!
    val ruUrlForCurrentEp = currentEp?.urlForQuality(selectedQuality)
    val needsExternalStream = offlineFilePath == null && (audioMode != "ru_dub" || ruUrlForCurrentEp == null)
    var streamResolving by remember(release.id, currentEpNum, audioMode) { mutableStateOf(needsExternalStream) }
    LaunchedEffect(release.id, currentEpNum, needsExternalStream, audioMode, settings.engProxyUrl) {
        if (offlineFilePath != null) {
            streamResolving = false
            return@LaunchedEffect
        }
        if (!needsExternalStream) {
            streamResolving = false
            anizoneStream = null
            streamViaProxy = false
            subTracks = emptyList()
            selectedSubIdx = -1
            if (!aiSubSelected) subCues = emptyList()
            streamNotice = null
            return@LaunchedEffect
        }
        // Instant hit from background next-episode preload!
        val pre = preloadedNextEp
        if (pre != null && pre.first == currentEpNum) {
            val st = pre.second
            anizoneStream = st
            streamResolving = false
            subTracks = st.subtitles
            streamNotice = if (audioMode == "ru_dub") "На AniLibria нет серии $currentEpNum — включён резервный поток (KAA)" else null
            preloadedNextEp = null
            if (!aiSubSelected) {
                val defIdx = st.subtitles.indexOfFirst {
                    it.lang.startsWith("en", true) || it.label.contains("eng", true)
                }.takeIf { it >= 0 } ?: if (st.subtitles.isNotEmpty()) 0 else -1
                selectedSubIdx = defIdx
                if (defIdx >= 0) {
                    st.subtitles[defIdx].url?.let { u ->
                        val cues = AniZoneApi.fetchSubtitlesWithReferer(u, st.referer.ifBlank { AniZoneApi.REFERER })
                        if (!aiSubSelected && selectedSubIdx == defIdx) subCues = cues
                    }
                } else {
                    subCues = emptyList()
                }
            }
            return@LaunchedEffect
        }
        // Clear previous episode/mode stream immediately & mark resolving so ASR NEVER transcribes RU fallback mid-lookup!
        streamResolving = true
        anizoneStream = null
        streamViaProxy = false
        subTracks = emptyList()
        selectedSubIdx = -1
        if (!aiSubSelected) subCues = emptyList()
        streamNotice = if (audioMode == "ru_dub") {
            "На AniLibria нет серии $currentEpNum — ищу на KAA..."
        } else {
            "Поиск ENG/Оригинал потока (KAA)..."
        }
        val wantDubNow = audioMode == "eng_dub"
        val kaaRes = KaaDirectApi.getStream(
            titleEn = release.titleEn,
            titleRu = release.titleRu,
            year = release.year,
            episode = currentEpNum,
            wantDub = wantDubNow,
        )

        val kaaStream = kaaRes.getOrNull()
        val kaaMatchesRequested = kaaStream != null && (!wantDubNow || kaaStream.hasEngAudio)

        var usedProxy = false
        val finalRes: Result<AniZoneStream> = if (kaaMatchesRequested) {
            kaaRes
        } else {
            // 1. First search ALL configured ENG proxies strictly for the selected audio (ENG Dub or Original)
            var proxyHit: Result<AniZoneStream>? = null
            if (settings.engProxyUrl.isNotBlank()) {
                streamNotice = if (wantDubNow && kaaStream != null) {
                    "На KAA нет ENG Dub — ищу ENG Dub на всех прокси..."
                } else {
                    "На KAA нет серии $currentEpNum — ищу на всех прокси..."
                }
                val strictRes = EngProxyApi.getStream(
                    proxyBaseUrl = settings.engProxyUrl,
                    titleEn = release.titleEn,
                    titleRu = release.titleRu,
                    episode = currentEpNum,
                    wantDub = wantDubNow,
                    strictAudio = true,
                    year = release.year,
                )
                if (strictRes.isSuccess) {
                    usedProxy = true
                    proxyHit = strictRes
                }
            }
            // 2. If still not found strictly, try AniZone (only if slug known)
            val azHit: Result<AniZoneStream>? = if (proxyHit == null && !anizoneSlug.isNullOrBlank()) {
                streamNotice = "Пробую AniZone..."
                AniZoneApi.getStream(anizoneSlug!!, currentEpNum).takeIf { it.isSuccess }
            } else null

            // 3. Only AFTER checking KAA + ALL proxies for the selected audio, fall back to KAA Original or proxy non-strict
            when {
                proxyHit != null -> proxyHit
                azHit != null -> azHit
                kaaStream != null -> Result.success(kaaStream)
                settings.engProxyUrl.isNotBlank() -> {
                    val looseRes = EngProxyApi.getStream(
                        proxyBaseUrl = settings.engProxyUrl,
                        titleEn = release.titleEn,
                        titleRu = release.titleRu,
                        episode = currentEpNum,
                        wantDub = wantDubNow,
                        strictAudio = false,
                        year = release.year,
                    )
                    if (looseRes.isSuccess) {
                        usedProxy = true
                        looseRes
                    } else {
                        kaaRes
                    }
                }
                else -> kaaRes
            }
        }

        finalRes.onSuccess { st ->
            anizoneStream = st
            streamViaProxy = usedProxy
            subTracks = st.subtitles
            streamNotice = when {
                audioMode == "ru_dub" -> "На AniLibria нет серии $currentEpNum — включён резервный поток (${if (usedProxy) "Прокси" else "KAA"})"
                audioMode == "eng_dub" && !st.hasEngAudio -> "ENG Dub не найден на KAA и прокси — включён Оригинал"
                else -> null
            }
            if (!aiSubSelected) {
                val defIdx = st.subtitles.indexOfFirst {
                    it.lang.startsWith("en", true) || it.label.contains("eng", true)
                }.takeIf { it >= 0 } ?: if (st.subtitles.isNotEmpty()) 0 else -1
                selectedSubIdx = defIdx
                if (defIdx >= 0) {
                    st.subtitles[defIdx].url?.let { u ->
                        val cues = AniZoneApi.fetchSubtitlesWithReferer(u, st.referer.ifBlank { AniZoneApi.REFERER })
                        if (!aiSubSelected && selectedSubIdx == defIdx) subCues = cues
                    }
                } else {
                    subCues = emptyList()
                }
            }
            streamResolving = false
        }.onFailure { err ->
            anizoneStream = null
            streamResolving = false
            streamNotice = if (audioMode != "ru_dub" && ruUrlForCurrentEp != null) {
                "Серия $currentEpNum не найдена на KAA — включён резервный поток (AniLibria)"
            } else {
                err.message
            }
        }
    }

    // Background subtitle track loader: runs after stream resolution finishes so it never races or gets wiped
    LaunchedEffect(release.id, currentEpNum, settings.engProxyUrl, anizoneStream, streamResolving) {
        if (offlineFilePath != null || streamResolving || settings.engProxyUrl.isBlank()) return@LaunchedEffect
        if (subTracks.isNotEmpty()) return@LaunchedEffect
        val fetched = EngProxyApi.fetchSubtitlesForEpisode(
            proxyBaseUrl = settings.engProxyUrl,
            titleEn = release.titleEn,
            titleRu = release.titleRu,
            episode = currentEpNum,
            year = release.year,
        )
        if (fetched.isNotEmpty() && subTracks.isEmpty()) {
            subTracks = fetched
            if (!aiSubSelected && selectedSubIdx < 0 && audioMode != "ru_dub") {
                val defIdx = fetched.indexOfFirst {
                    it.lang.startsWith("en", true) || it.label.contains("eng", true)
                }.takeIf { it >= 0 } ?: 0
                selectedSubIdx = defIdx
                fetched[defIdx].url?.let { u ->
                    val cues = AniZoneApi.fetchSubtitlesWithReferer(u, anizoneStream?.referer?.ifBlank { AniZoneApi.REFERER } ?: AniZoneApi.REFERER)
                    if (!aiSubSelected && selectedSubIdx == defIdx) subCues = cues
                }
            }
        }
    }

    // Active playback URL: NEVER fall back to RU Dub while an ENG/JP external stream is still resolving!
    val usingExternalStream = offlineFilePath == null && anizoneStream != null && (audioMode != "ru_dub" || ruUrlForCurrentEp == null)
    val activeUrl: String? = when {
        offlineFilePath != null -> offlineFilePath
        streamResolving -> null
        usingExternalStream -> anizoneStream?.masterUrl
        else -> ruUrlForCurrentEp
    }
    var asrLangPref by remember { mutableStateOf(WhisperModelManager.getAsrLang(context)) }
    val effectiveAsrLang = if (asrLangPref == "auto") {
        when {
            usingExternalStream && audioMode == "eng_dub" -> "en"
            usingExternalStream && audioMode == "eng_sub" -> "ja"
            !usingExternalStream && offlineFilePath == null -> "ru"
            audioMode == "eng_dub" -> "en"
            audioMode == "eng_sub" -> "ja"
            else -> "ru"
        }
    } else {
        asrLangPref
    }
    val asrLangBadge = remember(effectiveAsrLang, settings.whisperTranslateToEn) {
        val src = when (effectiveAsrLang) {
            "en" -> "EN"
            "ja" -> "JP"
            "ru" -> "RU"
            else -> "AUTO"
        }
        if (settings.whisperTranslateToEn && effectiveAsrLang != "en") "$src → EN" else src
    }
    val activeReferer: String? = if (usingExternalStream) anizoneStream?.referer else null
    val activeModelIdForCache = WhisperModelManager.activeDownloadedModel(context)?.id ?: "none"
    val asrCacheKey = "${release.id}_ep${currentEpNum}_${audioMode}_${effectiveAsrLang}_${if (settings.whisperTranslateToEn) "tr" else "orig"}_${activeModelIdForCache}"
    var appliedInitialSeek by remember(release.id, currentEpNum) { mutableStateOf(false) }

    // Sync live UI state from background AsrForegroundService (survives app minimize / PiP / rotation)
    LaunchedEffect(asrBgState, asrCacheKey, aiSubSelected) {
        if (asrBgState.cacheKey == asrCacheKey) {
            asrRunning = asrBgState.running
            asrStatus = asrBgState.statusText
            if (asrBgState.cues.isNotEmpty()) {
                aiSubCues = asrBgState.cues
                if (aiSubSelected) {
                    subCues = asrBgState.cues
                    subEnabled = true
                }
            }
            if (asrBgState.completedKey == asrCacheKey) {
                asrCompletedKey = asrCacheKey
            }
        } else {
            asrRunning = false
            asrStatus = null
        }
    }

    fun runWhisperAsr(forceRefresh: Boolean = false) {
        val activeModel = WhisperModelManager.activeDownloadedModel(context)
        val url = activeUrl
        if (activeModel == null) {
            asrStatus = "Сначала скачайте модель Whisper в Настройках"
            return
        }
        if (url == null) {
            asrStatus = "Ожидание потока серии для ИИ-субтитров..."
            return
        }
        // If background Foreground Service is already transcribing this exact episode/lang, just keep syncing
        val bg = AsrSessionManager.state.value
        if (!forceRefresh && bg.running && bg.cacheKey == asrCacheKey) {
            asrRunning = true
            asrStatus = bg.statusText
            return
        }

        if (!forceRefresh) {
            val cached = HlsMediaHelper.loadCachedAsr(context, asrCacheKey)
            if (cached != null) {
                asrRunning = false
                aiSubCues = cached
                subCues = cached
                subEnabled = true
                asrCompletedKey = asrCacheKey
                asrStatus = "ИИ Whisper ($asrLangBadge): ${cached.size} реплик (кэш)"
                return
            }
        }
        val prefAudio = when (audioMode) {
            "eng_dub" -> "en"
            "eng_sub" -> "ja"
            else -> "ru"
        }
        asrRunning = true
        asrStatus = "Запуск Whisper (${activeModel.name}, $asrLangBadge)..."
        AsrSessionManager.start(
            context = context,
            req = AsrRequest(
                cacheKey = asrCacheKey,
                modelName = activeModel.name,
                langBadge = asrLangBadge,
                offlineFilePath = offlineFilePath,
                hlsUrl = url,
                referer = activeReferer,
                preferAudioLang = prefAudio,
                expectedLang = effectiveAsrLang,
                translateToEn = settings.whisperTranslateToEn,
                forceRefresh = forceRefresh,
            ),
        )
    }

    // Automatically re-transcribe immediately whenever AI track, stream URL, dub mode, language, or translate flag changes
    LaunchedEffect(aiSubSelected, activeUrl, activeReferer, asrCacheKey, offlineFilePath) {
        if (!aiSubSelected) {
            return@LaunchedEffect
        }
        val url = activeUrl ?: return@LaunchedEffect
        if (url.isBlank()) return@LaunchedEffect
        if (asrCompletedKey == asrCacheKey && aiSubCues.isNotEmpty()) {
            subCues = aiSubCues
            subEnabled = true
            return@LaunchedEffect
        }
        val bg = AsrSessionManager.state.value
        if (bg.running && bg.cacheKey == asrCacheKey) {
            if (bg.cues.isNotEmpty()) {
                aiSubCues = bg.cues
                subCues = bg.cues
                subEnabled = true
            }
            return@LaunchedEffect
        }
        subCues = emptyList()
        runWhisperAsr(forceRefresh = false)
    }

    // Instant audio track switch when toggling ENG Dub <-> Original on the SAME multi-audio stream!
    LaunchedEffect(audioMode, loadedMediaUrl) {
        if (loadedMediaUrl == null) return@LaunchedEffect
        if (audioMode == "eng_dub") {
            player.trackSelectionParameters = player.trackSelectionParameters.buildUpon()
                .setPreferredAudioLanguages("en", "eng")
                .build()
            player.playWhenReady = true
        } else if (audioMode == "eng_sub") {
            player.trackSelectionParameters = player.trackSelectionParameters.buildUpon()
                .setPreferredAudioLanguages("ja", "jpn", "jp")
                .build()
            player.playWhenReady = true
        }
    }

    LaunchedEffect(activeUrl, activeReferer) {
        val url = activeUrl
        if (url == null) {
            // Pause old audio immediately while resolving the newly selected dub source
            player.pause()
            return@LaunchedEffect
        }
        if (url == loadedMediaUrl) return@LaunchedEffect
        val keepPos = if (appliedInitialSeek) {
            player.currentPosition.coerceAtLeast(0L)
        } else if (currentEpNum == initialEpisode) {
            (initialPositionSec * 1000.0).toLong().coerceAtLeast(0L)
        } else {
            0L
        }
        appliedInitialSeek = true
        loadedMediaUrl = url
        playerErrorMsg = null

        if (activeReferer != null) {
            val origin = activeReferer.trimEnd('/')
            val factory = DefaultHttpDataSource.Factory()
                .setUserAgent("Mozilla/5.0 (Linux; Android 14) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0 Mobile Safari/537.36")
                .setAllowCrossProtocolRedirects(true)
                .setDefaultRequestProperties(
                    buildMap {
                        if (activeReferer.isNotBlank()) {
                            put("Referer", activeReferer)
                            put("Origin", origin)
                        }
                    }
                )
            val mediaSource = HlsMediaSource.Factory(factory)
                .createMediaSource(MediaItem.fromUri(url))
            player.setMediaSource(mediaSource)
            val prefLangs = if (audioMode == "eng_dub") arrayOf("en", "eng") else arrayOf("ja", "jpn", "jp")
            player.trackSelectionParameters = TrackSelectionParameters.Builder(context)
                .setPreferredAudioLanguages(*prefLangs)
                .build()
        } else {
            val item = if (offlineFilePath != null) {
                MediaItem.fromUri(android.net.Uri.fromFile(File(url)))
            } else {
                MediaItem.fromUri(url)
            }
            player.trackSelectionParameters = TrackSelectionParameters.Builder(context).build()
            player.setMediaItem(item)
        }
        player.prepare()
        if (keepPos > 1000L) {
            player.seekTo(keepPos)
        }
        player.playbackParameters = PlaybackParameters(playbackSpeed)
        player.playWhenReady = true
    }

    LaunchedEffect(playbackSpeed) {
        player.playbackParameters = PlaybackParameters(playbackSpeed)
    }

    // Track position, active subtitle cue, auto-skip OP/ED, and periodic progress save
    val latestSubCues by rememberUpdatedState(subCues)
    val latestSubEnabled by rememberUpdatedState(subEnabled)
    LaunchedEffect(player, currentEp, settings.subOffsetMs, settings.autoSkipOpEd) {
        var tick = 0
        while (true) {
            val posMs = player.currentPosition.coerceAtLeast(0L)
            val durMs = player.duration.coerceAtLeast(0L)
            currentPosSec = posMs / 1000.0
            if (durMs > 0L) durationSec = durMs / 1000.0

            val cuesNow = latestSubCues
            if (latestSubEnabled && cuesNow.isNotEmpty()) {
                val adj = posMs + settings.subOffsetMs
                activeSubText = cuesNow
                    .filter { adj in it.startMs..it.endMs }
                    .take(2)
                    .joinToString("\n") { it.text }
            } else {
                activeSubText = ""
            }

            // Auto-skip OP/ED if enabled
            if (settings.autoSkipOpEd && player.isPlaying && currentEp != null) {
                val opS = currentEp.openingStartSec
                val opE = currentEp.openingStopSec
                if (opS != null && opE != null && currentPosSec >= opS && currentPosSec < opE - 1.5) {
                    player.seekTo((opE * 1000.0).toLong())
                }
                val edS = currentEp.endingStartSec
                val edE = currentEp.endingStopSec
                if (edS != null && edE != null && currentPosSec >= edS && currentPosSec < edE - 1.5) {
                    player.seekTo((edE * 1000.0).toLong())
                }
            }

            // Save progress every 5 seconds (50 ticks * 100ms)
            if (tick % 50 == 0 && currentEp != null && currentPosSec > 2.0) {
                latestSaveProgress(currentEp.number, latestAudioMode, currentPosSec, durationSec)
            }
            tick++
            delay(100)
        }
    }

    // Auto-next episode on playback end + surface playback errors visibly instead of silent black screen
    DisposableEffect(player, settings.autoNext, release, currentEpNum) {
        val listener = object : Player.Listener {
            override fun onPlaybackStateChanged(playbackState: Int) {
                if (playbackState == Player.STATE_READY) {
                    playerErrorMsg = null
                } else if (playbackState == Player.STATE_ENDED && settings.autoNext) {
                    val nextEp = release.episodes.find { it.number == currentEpNum + 1 }
                    if (nextEp != null) {
                        currentEpNum = nextEp.number
                    }
                }
            }

            override fun onTracksChanged(tracks: androidx.media3.common.Tracks) {
                val heights = LinkedHashSet<Int>()
                for (group in tracks.groups) {
                    if (group.type == androidx.media3.common.C.TRACK_TYPE_VIDEO) {
                        for (i in 0 until group.length) {
                            val h = group.getTrackFormat(i).height
                            if (h > 0) heights.add(h)
                        }
                    }
                }
                if (heights.isNotEmpty()) {
                    hlsVideoQualities = heights.sortedDescending()
                }
            }

            override fun onPlayerError(error: androidx.media3.common.PlaybackException) {
                val causeMsg = error.cause?.message ?: error.errorCodeName
                playerErrorMsg = "Ошибка воспроизведения: $causeMsg"
            }
        }
        player.addListener(listener)
        onDispose { player.removeListener(listener) }
    }

    DisposableEffect(Unit) {
        onDispose {
            // Do NOT cancel AsrForegroundService on dispose/minimize so background transcription keeps running!
            val ep = latestEp
            if (ep != null) {
                latestSaveProgress(ep.number, latestAudioMode, player.currentPosition / 1000.0, durationSec)
            }
            activity?.window?.let { win ->
                val lp = win.attributes
                if (lp.screenBrightness >= 0f) {
                    lp.screenBrightness = WindowManager.LayoutParams.BRIGHTNESS_OVERRIDE_NONE
                    win.attributes = lp
                }
                WindowCompat.getInsetsController(win, win.decorView)
                    .show(WindowInsetsCompat.Type.systemBars())
            }
            activity?.requestedOrientation = ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED
            player.release()
        }
    }

    // Skip OP/ED button visibility
    val skipTargetSec: Pair<String, Double>? = remember(currentEp, currentPosSec) {
        val ep = currentEp ?: return@remember null
        val opS = ep.openingStartSec
        val opE = ep.openingStopSec
        if (opS != null && opE != null && currentPosSec >= opS && currentPosSec < opE - 1.5) {
            return@remember "Пропустить опенинг" to opE
        }
        val edS = ep.endingStartSec
        val edE = ep.endingStopSec
        if (edS != null && edE != null && currentPosSec >= edS && currentPosSec < edE - 1.5) {
            return@remember "Пропустить эндинг" to edE
        }
        null
    }

    // Background next-episode preload ~75s before end (derived boolean avoids 100ms cancellation!)
    val nearEpisodeEnd = durationSec > 120.0 && (durationSec - currentPosSec) <= 75.0
    LaunchedEffect(nearEpisodeEnd, currentEpNum, audioMode, settings.engProxyUrl) {
        if (!nearEpisodeEnd || offlineFilePath != null || audioMode == "ru_dub") return@LaunchedEffect
        val nextNum = currentEpNum + 1
        if (preloadingNextNum != nextNum && preloadedNextEp?.first != nextNum &&
            release.episodes.any { it.number == nextNum }
        ) {
            preloadingNextNum = nextNum
            val kaaPre = KaaDirectApi.getStream(
                titleEn = release.titleEn,
                titleRu = release.titleRu,
                year = release.year,
                episode = nextNum,
                wantDub = audioMode == "eng_dub",
            )
            val finalPre = if (kaaPre.isSuccess) {
                kaaPre
            } else if (settings.engProxyUrl.isNotBlank()) {
                EngProxyApi.getStream(
                    proxyBaseUrl = settings.engProxyUrl,
                    titleEn = release.titleEn,
                    titleRu = release.titleRu,
                    episode = nextNum,
                    wantDub = audioMode == "eng_dub",
                    year = release.year,
                )
            } else {
                kaaPre
            }
            finalPre.onSuccess { st -> preloadedNextEp = nextNum to st }
        }
    }

    val shape = RoundedCornerShape(7.dp)
    val hideChrome = isFullscreen || isInPip
    val isLandscapeSplit = !hideChrome && (
        config.orientation == Configuration.ORIENTATION_LANDSCAPE ||
            config.screenWidthDp > config.screenHeightDp
        )

    @Composable
    fun VideoPlayerBox(boxModifier: Modifier) {
        Box(modifier = boxModifier) {
            val audioMgr = remember(context) { context.getSystemService(Context.AUDIO_SERVICE) as? AudioManager }
            AndroidView(
                factory = { ctx ->
                    PlayerView(ctx).apply {
                        this.player = player
                        useController = true
                        var startX = 0f
                        var startY = 0f
                        var lastY = 0f
                        var verticalDragging = false
                        val gd = GestureDetector(
                            ctx,
                            object : GestureDetector.SimpleOnGestureListener() {
                                override fun onDoubleTap(e: MotionEvent): Boolean {
                                    val w = width.coerceAtLeast(1)
                                    val deltaMs = if (e.x < w / 2f) -10_000L else 10_000L
                                    val nextPos = (player.currentPosition + deltaMs).coerceAtLeast(0L)
                                    player.seekTo(nextPos)
                                    gestureHud = if (deltaMs < 0) "« −10 с" else "+10 с »"
                                    return true
                                }
                            }
                        )
                        // Native touch listener: returns false on normal taps so Pause/Play/Seekbar always work!
                        setOnTouchListener { v, event ->
                            if (gd.onTouchEvent(event)) return@setOnTouchListener true
                            when (event.actionMasked) {
                                MotionEvent.ACTION_DOWN -> {
                                    startX = event.x
                                    startY = event.y
                                    lastY = event.y
                                    verticalDragging = false
                                    false
                                }
                                MotionEvent.ACTION_MOVE -> {
                                    val dx = kotlin.math.abs(event.x - startX)
                                    val dyTotal = kotlin.math.abs(event.y - startY)
                                    if (!verticalDragging && dyTotal > 32f && dyTotal > dx * 1.5f) {
                                        verticalDragging = true
                                    }
                                    if (verticalDragging) {
                                        val stepDy = lastY - event.y
                                        if (kotlin.math.abs(stepDy) >= 24f) {
                                            val sign = if (stepDy > 0f) 1 else -1
                                            lastY = event.y
                                            val isLeft = startX < v.width / 2f
                                            if (isLeft) {
                                                val win = activity?.window
                                                if (win != null) {
                                                    val lp = win.attributes
                                                    val cur = if (lp.screenBrightness < 0f) 0.5f else lp.screenBrightness
                                                    val next = (cur + sign * 0.06f).coerceIn(0.05f, 1.0f)
                                                    lp.screenBrightness = next
                                                    win.attributes = lp
                                                    gestureHud = "Яркость ${(next * 100).toInt()}%"
                                                }
                                            } else if (audioMgr != null) {
                                                val maxVol = audioMgr.getStreamMaxVolume(AudioManager.STREAM_MUSIC).coerceAtLeast(1)
                                                val curVol = audioMgr.getStreamVolume(AudioManager.STREAM_MUSIC)
                                                val nextVol = (curVol + sign).coerceIn(0, maxVol)
                                                audioMgr.setStreamVolume(AudioManager.STREAM_MUSIC, nextVol, 0)
                                                gestureHud = "Громкость ${(nextVol * 100) / maxVol}%"
                                            }
                                        }
                                        true
                                    } else {
                                        false
                                    }
                                }
                                MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> {
                                    val wasDrag = verticalDragging
                                    verticalDragging = false
                                    wasDrag
                                }
                                else -> false
                            }
                        }
                    }
                },
                modifier = Modifier.fillMaxSize(),
            )

            // Gesture HUD pill (brightness / volume / ±10s)
            gestureHud?.let { hud ->
                Box(
                    modifier = Modifier
                        .align(Alignment.Center)
                        .clip(shape)
                        .background(Color.Black.copy(alpha = 0.72f))
                        .border(1.dp, Color.White.copy(alpha = 0.16f), shape)
                        .padding(horizontal = 14.dp, vertical = 8.dp)
                ) {
                    Text(hud, color = Color.White, fontSize = 14.sp, fontWeight = FontWeight.SemiBold)
                }
            }

            // Top-right video overlay buttons: Picture-in-Picture + Fullscreen (hidden in PiP)
            if (!isInPip) Row(
                modifier = Modifier
                    .align(Alignment.TopEnd)
                    .then(if (isFullscreen) Modifier.displayCutoutPadding() else Modifier)
                    .padding(8.dp),
                horizontalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                if (activity != null && supportsPip) {
                    IconButton(
                        onClick = {
                            runCatching {
                                val params = PictureInPictureParams.Builder()
                                    .setAspectRatio(Rational(16, 9))
                                    .build()
                                activity.enterPictureInPictureMode(params)
                            }
                        },
                        modifier = Modifier
                            .size(36.dp)
                            .clip(shape)
                            .background(Color.Black.copy(alpha = 0.55f)),
                    ) {
                        Icon(
                            Icons.Default.PictureInPictureAlt,
                            contentDescription = "Картинка в картинке",
                            tint = Color.White,
                            modifier = Modifier.size(18.dp),
                        )
                    }
                }
                IconButton(
                    onClick = {
                        isFullscreen = !isFullscreen
                        activity?.requestedOrientation = if (isFullscreen) {
                            ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE
                        } else {
                            ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED
                        }
                    },
                    modifier = Modifier
                        .size(36.dp)
                        .clip(shape)
                        .background(Color.Black.copy(alpha = 0.55f)),
                ) {
                    Icon(
                        if (isFullscreen) Icons.Default.FullscreenExit else Icons.Default.Fullscreen,
                        contentDescription = "Полный экран",
                        tint = Color.White,
                    )
                }
            }

            // Skip OP/ED button (hidden in PiP)
            if (skipTargetSec != null && !isInPip) {
                Button(
                    onClick = { player.seekTo((skipTargetSec.second * 1000.0).toLong()) },
                    colors = ButtonDefaults.buttonColors(containerColor = pal.surface.copy(alpha = 0.9f)),
                    shape = shape,
                    modifier = Modifier
                        .align(Alignment.BottomEnd)
                        .then(if (isFullscreen) Modifier.displayCutoutPadding() else Modifier)
                        .padding(end = 12.dp, bottom = 56.dp),
                ) {
                    Text(skipTargetSec.first, color = pal.text, fontSize = 12.sp)
                }
            }

            // Compact floating toast pill inside video (e.g. after triple-tap save)
            val toastMsg = floatingToast
            if (toastMsg != null && !isInPip) {
                Box(
                    modifier = Modifier
                        .align(Alignment.TopCenter)
                        .then(if (isFullscreen) Modifier.displayCutoutPadding() else Modifier)
                        .padding(top = 12.dp, start = 12.dp, end = 92.dp)
                        .widthIn(max = 260.dp)
                        .clip(shape)
                        .background(pal.surface.copy(alpha = 0.94f))
                        .border(1.dp, pal.success, shape)
                        .padding(horizontal = 12.dp, vertical = 6.dp)
                ) {
                    Text(
                        toastMsg,
                        color = pal.text,
                        fontSize = 12.sp,
                        fontWeight = FontWeight.Medium,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }

            // Unified bottom stack: translation popover ALWAYS sits cleanly ABOVE subtitles (never overlaps!)
            Column(
                modifier = Modifier
                    .align(Alignment.BottomCenter)
                    .fillMaxWidth()
                    .then(if (isFullscreen) Modifier.displayCutoutPadding() else Modifier)
                    .padding(
                        start = 12.dp,
                        end = 12.dp,
                        bottom = if (isInPip) 6.dp else if (isFullscreen) 24.dp else 10.dp,
                    ),
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                // Floating word + full sentence translation popover INSIDE the video frame (long-press on word)
                val activeTappedWord = tappedWord
                if (activeTappedWord != null && !isInPip) {
                    Column(
                        modifier = Modifier
                            .widthIn(max = 370.dp)
                            .clip(shape)
                            .background(pal.surface.copy(alpha = 0.96f))
                            .border(1.dp, pal.borderStrong, shape)
                            .padding(horizontal = 12.dp, vertical = 8.dp),
                        verticalArrangement = Arrangement.spacedBy(4.dp),
                    ) {
                        Row(
                            Modifier.fillMaxWidth(),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            Column(Modifier.weight(1f)) {
                                Text(
                                    activeTappedWord,
                                    color = pal.text,
                                    fontSize = 14.sp,
                                    fontWeight = FontWeight.Bold,
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                )
                                Text(
                                    tappedWordTr ?: "Перевод...",
                                    color = pal.accent,
                                    fontSize = 12.5.sp,
                                    fontWeight = FontWeight.Medium,
                                    maxLines = 2,
                                    overflow = TextOverflow.Ellipsis,
                                )
                            }
                            Box(
                                Modifier
                                    .clip(shape)
                                    .background(pal.accent)
                                    .clickable {
                                        onSaveWordToVocab(
                                            activeTappedWord,
                                            tappedWordTr.orEmpty(),
                                            tappedContext,
                                            tappedSentenceTr.orEmpty(),
                                            currentEp?.number ?: 1,
                                            (currentPosSec * 1000.0).toLong(),
                                        )
                                        floatingToast = "Добавлено в словарь: $activeTappedWord"
                                    }
                                    .padding(horizontal = 10.dp, vertical = 6.dp)
                            ) {
                                Text("В словарь", color = pal.accentFg, fontSize = 12.sp, fontWeight = FontWeight.SemiBold)
                            }
                            Box(
                                Modifier
                                    .clip(shape)
                                    .background(pal.surface2)
                                    .clickable {
                                        tappedWord = null
                                        player.play()
                                    }
                                    .padding(horizontal = 8.dp, vertical = 6.dp)
                            ) {
                                Text("✕", color = pal.muted, fontSize = 12.sp)
                            }
                        }
                        val sentTr = tappedSentenceTr
                        if (!sentTr.isNullOrBlank()) {
                            HorizontalDivider(color = pal.border)
                            Text(
                                sentTr,
                                color = pal.muted,
                                fontSize = 12.sp,
                                maxLines = 2,
                                overflow = TextOverflow.Ellipsis,
                            )
                        }
                    }
                }

                // Interactive clickable subtitle overlay (long-press = translate word + sentence, triple-tap = save to vocab)
                if (activeSubText.isNotBlank()) {
                    val subSizeSp = if (isInPip) {
                        (settings.subFontSizeSp * 0.65f).coerceIn(10f, 13f)
                    } else if (!isFullscreen) {
                        settings.subFontSizeSp.coerceAtMost(20f)
                    } else {
                        settings.subFontSizeSp
                    }
                    val subShadowStyle = TextStyle(
                        shadow = Shadow(
                            color = Color.Black.copy(alpha = 0.92f),
                            offset = Offset(1.5f, 1.5f),
                            blurRadius = 4f,
                        )
                    )
                    Box(
                        modifier = Modifier
                            .then(
                                if (settings.subBgStyle == 1) {
                                    Modifier
                                        .clip(shape)
                                        .background(Color.Black.copy(alpha = 0.72f))
                                        .padding(horizontal = 10.dp, vertical = 5.dp)
                                } else {
                                    Modifier.padding(horizontal = 6.dp, vertical = 2.dp)
                                }
                            )
                    ) {
                        val tokens = remember(activeSubText) {
                            val hasCjk = activeSubText.any { c -> c in '\u3040'..'\u30FF' || c in '\u4E00'..'\u9FFF' }
                            if (hasCjk && !activeSubText.contains(' ')) {
                                activeSubText.split(Regex("(?<=[。、！？!?\\n])")).filter { it.isNotBlank() }
                            } else {
                                activeSubText.split(Regex("\\s+")).filter { it.isNotBlank() }
                            }
                        }
                        FlowRow(
                            horizontalArrangement = Arrangement.spacedBy(4.dp, Alignment.CenterHorizontally),
                            verticalArrangement = Arrangement.spacedBy(2.dp),
                        ) {
                            tokens.forEach { rawTok ->
                                val clean = rawTok.trim { !it.isLetterOrDigit() && it != '\'' && it != '-' }.trim('\'', '-')
                                Text(
                                    text = rawTok,
                                    color = Color.White,
                                    fontSize = subSizeSp.sp,
                                    fontWeight = FontWeight.Medium,
                                    textAlign = TextAlign.Center,
                                    style = subShadowStyle,
                                    modifier = Modifier.pointerInput(clean, activeSubText, isInPip) {
                                        if (clean.isEmpty() || isInPip) return@pointerInput
                                        detectTapGestures(
                                            onLongPress = {
                                                player.pause()
                                                val sentenceNow = activeSubText
                                                tappedWord = clean
                                                tappedWordTr = null
                                                tappedSentenceTr = null
                                                tappedContext = sentenceNow
                                                scope.launch {
                                                    val (wTr, sTr) = coroutineScope {
                                                        val d1 = async { AnimeApi.translateWord(clean) }
                                                        val d2 = async { AnimeApi.translateWord(sentenceNow) }
                                                        d1.await() to d2.await()
                                                    }
                                                    // Guard against stale async completion overwriting a newer long-press
                                                    if (tappedWord == clean && tappedContext == sentenceNow) {
                                                        tappedWordTr = wTr.ifBlank { "Не удалось перевести" }
                                                        tappedSentenceTr = sTr
                                                    }
                                                }
                                            },
                                            onTap = {
                                                val nowMs = System.currentTimeMillis()
                                                if (lastTapWord == clean && (nowMs - lastTapTimeMs) <= 550L) {
                                                    tapCount += 1
                                                } else {
                                                    lastTapWord = clean
                                                    tapCount = 1
                                                }
                                                lastTapTimeMs = nowMs
                                                if (tapCount >= 3) {
                                                    tapCount = 0
                                                    val sentenceNow = activeSubText
                                                    val epNow = currentEp?.number ?: 1
                                                    val tsNow = (currentPosSec * 1000.0).toLong()
                                                    scope.launch {
                                                        val (wTr, sTr) = coroutineScope {
                                                            val d1 = async { AnimeApi.translateWord(clean) }
                                                            val d2 = async { AnimeApi.translateWord(sentenceNow) }
                                                            d1.await() to d2.await()
                                                        }
                                                        onSaveWordToVocab(clean, wTr, sentenceNow, sTr, epNow, tsNow)
                                                        floatingToast = if (wTr.isNotBlank()) "В словарь: $clean — $wTr" else "Добавлено в словарь: $clean"
                                                    }
                                                }
                                            },
                                        )
                                    }
                                )
                            }
                        }
                    }
                }
            }
        }
    }

    @Composable
    fun WatchDetailsPane(paneModifier: Modifier) {
        LazyColumn(
            modifier = paneModifier.navigationBarsPadding(),
            contentPadding = PaddingValues(16.dp),
            verticalArrangement = Arrangement.spacedBy(16.dp),
        ) {
                // Player controls bar: Audio mode, Quality, Speed, Subtitles
                item {
                    Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                        // Unified segmented audio track (RU | ENG | Оригинал)
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .clip(shape)
                                .background(pal.surface)
                                .border(1.dp, pal.border, shape)
                                .padding(3.dp),
                            horizontalArrangement = Arrangement.spacedBy(4.dp),
                        ) {
                            listOf(
                                "ru_dub" to "RU Дубляж",
                                "eng_dub" to "ENG Dub",
                                "eng_sub" to "Оригинал",
                            ).forEach { (id, lbl) ->
                                val active = audioMode == id
                                Box(
                                    contentAlignment = Alignment.Center,
                                    modifier = Modifier
                                        .weight(1f)
                                        .clip(shape)
                                        .background(if (active) pal.accent else pal.surface)
                                        .clickable { audioMode = id }
                                        .padding(vertical = 8.dp)
                                ) {
                                    Text(
                                        lbl,
                                        color = if (active) pal.accentFg else pal.muted,
                                        fontSize = 12.5.sp,
                                        fontWeight = FontWeight.Medium,
                                        maxLines = 1,
                                        overflow = TextOverflow.Ellipsis,
                                    )
                                }
                            }
                        }

                        // Quality, Speed, Subtitles, Prev/Next buttons
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .horizontalScroll(rememberScrollState()),
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            ActionChip(
                                pal = pal,
                                label = selectedQuality?.let { "${it}p" } ?: "Качество",
                                onClick = { showQualitySheet = true },
                            )
                            ActionChip(
                                pal = pal,
                                label = "Субтитры",
                                onClick = { showSubSheet = true },
                            )
                            ActionChip(
                                pal = pal,
                                label = "${playbackSpeed}x",
                                onClick = {
                                    val speeds = listOf(0.75f, 1.0f, 1.25f, 1.5f, 2.0f)
                                    val nextIdx = (speeds.indexOf(playbackSpeed) + 1) % speeds.size
                                    playbackSpeed = speeds[nextIdx]
                                },
                            )
                            if (release.episodes.any { it.number == currentEpNum - 1 }) {
                                ActionChip(
                                    pal = pal,
                                    label = "Пред. серия",
                                    onClick = { currentEpNum -= 1 },
                                )
                            }
                            if (release.episodes.any { it.number == currentEpNum + 1 }) {
                                ActionChip(
                                    pal = pal,
                                    label = "След. серия",
                                    onClick = { currentEpNum += 1 },
                                )
                            }
                            if (offlineFilePath == null && activeUrl != null) {
                                ActionChip(
                                    pal = pal,
                                    label = dlProgress?.let { "Загрузка ${(it * 100).toInt()}%" } ?: "Скачать серию",
                                    onClick = {
                                        if (dlProgress == null) {
                                            val urlToDl = activeUrl
                                            val refToDl = activeReferer
                                            val epNum = currentEp?.number ?: currentEpNum
                                            val qLbl = selectedQuality?.let { "${it}p" } ?: "Авто"
                                            dlProgress = 0.01f
                                            dlStatus = null
                                            scope.launch {
                                                val id = "${release.id}_${audioMode}_ep${epNum}_${System.currentTimeMillis()}"
                                                val dest = File(HlsMediaHelper.downloadsDir(context), "$id.ts")
                                                val mainHandler = Handler(Looper.getMainLooper())
                                                val res = HlsMediaHelper.downloadHlsToTs(
                                                    hlsUrl = urlToDl,
                                                    referer = refToDl,
                                                    destFile = dest,
                                                    onProgress = { p -> mainHandler.post { dlProgress = p } },
                                                )
                                                dlProgress = null
                                                res.onSuccess { f ->
                                                    val list = HlsMediaHelper.loadDownloads(context).toMutableList()
                                                    list.add(
                                                        0,
                                                        OfflineDownloadItem(
                                                            id = id,
                                                            releaseId = release.id,
                                                            title = release.titleRu,
                                                            poster = release.posterUrl,
                                                            episode = epNum,
                                                            mode = audioMode,
                                                            qualityLabel = qLbl,
                                                            filePath = f.absolutePath,
                                                            sizeBytes = f.length(),
                                                            createdAt = System.currentTimeMillis(),
                                                        )
                                                    )
                                                    HlsMediaHelper.saveDownloads(context, list)
                                                    onDownloadsChanged()
                                                    dlStatus = "Серия $epNum сохранена офлайн"
                                                }.onFailure { err ->
                                                    dlStatus = "Ошибка загрузки: ${err.message}"
                                                }
                                            }
                                        }
                                    },
                                )
                                // Batch download next 3 episodes in sequence
                                val nextBatch = release.episodes.filter { it.number >= currentEpNum }.take(3)
                                if (nextBatch.size > 1 && audioMode == "ru_dub") {
                                    ActionChip(
                                        pal = pal,
                                        label = "Скачать +${nextBatch.size}",
                                        onClick = {
                                            if (dlProgress == null) {
                                                val qSel = selectedQuality
                                                val qLbl = qSel?.let { "${it}p" } ?: "Авто"
                                                dlProgress = 0.01f
                                                scope.launch {
                                                    var saved = 0
                                                    for ((i, epItem) in nextBatch.withIndex()) {
                                                        val epUrl = epItem.urlForQuality(qSel) ?: continue
                                                        dlStatus = "Пакетная загрузка: серия ${epItem.number} (${i + 1}/${nextBatch.size})"
                                                        val id = "${release.id}_${audioMode}_ep${epItem.number}_${System.currentTimeMillis()}"
                                                        val dest = File(HlsMediaHelper.downloadsDir(context), "$id.ts")
                                                        val mainHandler = Handler(Looper.getMainLooper())
                                                        val res = HlsMediaHelper.downloadHlsToTs(
                                                            hlsUrl = epUrl,
                                                            referer = null,
                                                            destFile = dest,
                                                            onProgress = { p ->
                                                                val totalP = ((i + p) / nextBatch.size.toFloat()).coerceIn(0.01f, 0.99f)
                                                                mainHandler.post { dlProgress = totalP }
                                                            },
                                                        )
                                                        res.onSuccess { f ->
                                                            saved++
                                                            val list = HlsMediaHelper.loadDownloads(context).toMutableList()
                                                            list.add(
                                                                0,
                                                                OfflineDownloadItem(
                                                                    id = id,
                                                                    releaseId = release.id,
                                                                    title = release.titleRu,
                                                                    poster = release.posterUrl,
                                                                    episode = epItem.number,
                                                                    mode = audioMode,
                                                                    qualityLabel = qLbl,
                                                                    filePath = f.absolutePath,
                                                                    sizeBytes = f.length(),
                                                                    createdAt = System.currentTimeMillis(),
                                                                )
                                                            )
                                                            HlsMediaHelper.saveDownloads(context, list)
                                                            onDownloadsChanged()
                                                        }
                                                    }
                                                    dlProgress = null
                                                    dlStatus = "Сохранено офлайн: $saved из ${nextBatch.size} серий"
                                                }
                                            }
                                        },
                                    )
                                }
                            }
                        }
                        playerErrorMsg?.let { errTxt ->
                            Row(
                                Modifier
                                    .fillMaxWidth()
                                    .clip(shape)
                                    .background(pal.badRed.copy(alpha = 0.14f))
                                    .border(1.dp, pal.badRed.copy(alpha = 0.4f), shape)
                                    .padding(horizontal = 10.dp, vertical = 8.dp),
                                horizontalArrangement = Arrangement.SpaceBetween,
                                verticalAlignment = Alignment.CenterVertically,
                            ) {
                                Text(errTxt, color = pal.badRed, fontSize = 12.sp, modifier = Modifier.weight(1f))
                                TextButton(onClick = {
                                    playerErrorMsg = null
                                    player.prepare()
                                    player.playWhenReady = true
                                }) {
                                    Text("Повтор", color = pal.accent, fontSize = 12.sp)
                                }
                            }
                        }
                        streamNotice?.let { Text(it, color = pal.warning, fontSize = 12.sp) }
                        val liveAsr = asrStatus
                        if (asrRunning && liveAsr != null) {
                            Text(liveAsr, color = pal.accent, fontSize = 12.sp)
                        }
                        dlStatus?.let { Text(it, color = pal.success, fontSize = 12.sp) }
                    }
                }

                // Episodes grid (with 50-episode range tabs for long-running anime)
                item {
                    val epChunks = remember(release.episodes) { release.episodes.chunked(50) }
                    val safeChunkIdx = epRangeIdx.coerceIn(0, (epChunks.size - 1).coerceAtLeast(0))
                    val visibleEps = epChunks.getOrNull(safeChunkIdx).orEmpty()

                    Column(
                        Modifier
                            .fillMaxWidth()
                            .clip(shape)
                            .background(pal.surface)
                            .border(1.dp, pal.border, shape)
                            .padding(12.dp),
                        verticalArrangement = Arrangement.spacedBy(10.dp),
                    ) {
                        Text(
                            "Серии (${release.episodes.size})",
                            color = pal.text,
                            fontSize = 15.sp,
                            fontWeight = FontWeight.SemiBold,
                        )
                        if (epChunks.size > 1) {
                            Row(
                                Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()),
                                horizontalArrangement = Arrangement.spacedBy(6.dp),
                            ) {
                                epChunks.forEachIndexed { idx, chunk ->
                                    val first = chunk.first().number
                                    val last = chunk.last().number
                                    val act = idx == safeChunkIdx
                                    Box(
                                        Modifier
                                            .clip(shape)
                                            .background(if (act) pal.accent else pal.surface2)
                                            .clickable { epRangeIdx = idx }
                                            .padding(horizontal = 10.dp, vertical = 6.dp)
                                    ) {
                                        Text(
                                            "$first-$last",
                                            color = if (act) pal.accentFg else pal.muted,
                                            fontSize = 12.sp,
                                            fontWeight = FontWeight.Medium,
                                        )
                                    }
                                }
                            }
                        }
                        FlowRow(
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                            verticalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            visibleEps.forEach { ep ->
                                val active = ep.number == currentEp?.number
                                Box(
                                    contentAlignment = Alignment.Center,
                                    modifier = Modifier
                                        .widthIn(min = 52.dp)
                                        .height(38.dp)
                                        .clip(shape)
                                        .background(if (active) pal.accent else pal.surface2)
                                        .clickable {
                                            if (currentEp != null) {
                                                onSaveProgress(currentEp.number, audioMode, currentPosSec, durationSec)
                                            }
                                            appliedInitialSeek = false
                                            currentEpNum = ep.number
                                        }
                                        .padding(horizontal = 10.dp)
                                ) {
                                    Text(
                                        "${ep.number}",
                                        color = if (active) pal.accentFg else pal.text,
                                        fontSize = 13.sp,
                                        fontWeight = FontWeight.Medium,
                                    )
                                }
                            }
                        }
                    }
                }

                // Description, metadata and genres
                item {
                    Column(
                        Modifier
                            .fillMaxWidth()
                            .clip(shape)
                            .background(pal.surface)
                            .border(1.dp, pal.border, shape)
                            .padding(14.dp),
                        verticalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        Text(
                            release.titleRu,
                            color = pal.text,
                            fontSize = 16.sp,
                            fontWeight = FontWeight.SemiBold,
                        )
                        if (release.titleEn.isNotBlank() && release.titleEn != release.titleRu) {
                            Text(release.titleEn, color = pal.muted, fontSize = 13.sp)
                        }
                        Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                            release.year?.let { Text("$it", color = pal.muted, fontSize = 12.sp) }
                            release.type?.let { Text(it, color = pal.muted, fontSize = 12.sp) }
                            release.episodesCount?.let { Text("$it серий", color = pal.muted, fontSize = 12.sp) }
                        }
                        if (release.genres.isNotEmpty()) {
                            FlowRow(
                                horizontalArrangement = Arrangement.spacedBy(6.dp),
                                verticalArrangement = Arrangement.spacedBy(6.dp),
                            ) {
                                release.genres.forEach { g ->
                                    Box(
                                        Modifier
                                            .clip(shape)
                                            .background(pal.surface2)
                                            .padding(horizontal = 8.dp, vertical = 4.dp)
                                    ) {
                                        Text(g, color = pal.muted, fontSize = 11.sp)
                                    }
                                }
                            }
                        }
                        if (release.description.isNotBlank()) {
                            Text(
                                release.description,
                                color = pal.muted,
                                fontSize = 13.sp,
                                lineHeight = 19.sp,
                                maxLines = if (descExpanded) Int.MAX_VALUE else 4,
                                overflow = TextOverflow.Ellipsis,
                            )
                            if (release.description.length > 180) {
                                Text(
                                    if (descExpanded) "Свернуть" else "Показать полностью",
                                    color = pal.accent,
                                    fontSize = 12.sp,
                                    fontWeight = FontWeight.Medium,
                                    modifier = Modifier.clickable { descExpanded = !descExpanded },
                                )
                            }
                        }
                    }
                }
            }
        }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .background(pal.bg)
    ) {
        // Top bar (hidden in fullscreen and Picture-in-Picture, padded for status bar & cutouts)
        if (!hideChrome) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .background(pal.surface)
                    .statusBarsPadding()
                    .displayCutoutPadding()
                    .padding(horizontal = 8.dp, vertical = 6.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                IconButton(onClick = {
                    if (currentEp != null) {
                        onSaveProgress(currentEp.number, audioMode, currentPosSec, durationSec)
                    }
                    onBack()
                }) {
                    Icon(Icons.AutoMirrored.Filled.ArrowBack, contentDescription = "Назад", tint = pal.text)
                }
                Column(Modifier.weight(1f)) {
                    Text(
                        release.titleRu,
                        color = pal.text,
                        fontSize = 15.sp,
                        fontWeight = FontWeight.SemiBold,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    if (currentEp != null) {
                        val subMeta = if (streamViaProxy) "Серия ${currentEp.number} • через прокси" else "Серия ${currentEp.number}"
                        Text(
                            subMeta,
                            color = if (streamViaProxy) pal.success else pal.muted,
                            fontSize = 12.sp,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                }
                TextButton(onClick = { showBookmarkMenu = true }) {
                    Text(
                        bookmarkLabel(currentBookmarkStatus),
                        color = if (currentBookmarkStatus != null) pal.accent else pal.muted,
                        fontSize = 13.sp,
                        fontWeight = FontWeight.Medium,
                        maxLines = 1,
                    )
                }
            }
        }

        if (hideChrome) {
            VideoPlayerBox(Modifier.fillMaxSize().background(Color.Black))
        } else if (isLandscapeSplit) {
            // Side-by-side 2-pane layout for landscape phones, foldables & tablets
            Row(
                modifier = Modifier
                    .weight(1f)
                    .fillMaxWidth()
                    .displayCutoutPadding()
            ) {
                VideoPlayerBox(
                    Modifier
                        .weight(1.35f)
                        .fillMaxHeight()
                        .background(Color.Black)
                )
                WatchDetailsPane(
                    Modifier
                        .weight(1f)
                        .fillMaxHeight()
                )
            }
        } else {
            VideoPlayerBox(
                Modifier
                    .fillMaxWidth()
                    .aspectRatio(16f / 9f)
                    .background(Color.Black)
            )
            WatchDetailsPane(Modifier.weight(1f).fillMaxWidth())
        }
    }

    // Bookmark status bottom sheet
    if (showBookmarkMenu) {
        ModalBottomSheet(
            onDismissRequest = { showBookmarkMenu = false },
            containerColor = pal.surface,
        ) {
            Column(
                Modifier
                    .fillMaxWidth()
                    .verticalScroll(rememberScrollState())
                    .navigationBarsPadding()
                    .padding(horizontal = 16.dp, vertical = 12.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Text("Статус в библиотеке", color = pal.text, fontSize = 16.sp, fontWeight = FontWeight.SemiBold)
                listOf(
                    "watching" to "Смотрю",
                    "planned" to "В планах",
                    "completed" to "Просмотрено",
                    "favorite" to "Избранное",
                ).forEach { (id, lbl) ->
                    val active = currentBookmarkStatus == id
                    Row(
                        Modifier
                            .fillMaxWidth()
                            .clip(shape)
                            .background(if (active) pal.accent else pal.surface2)
                            .clickable {
                                onSetBookmark(id)
                                showBookmarkMenu = false
                                floatingToast = "Библиотека: $lbl"
                            }
                            .padding(horizontal = 14.dp, vertical = 12.dp),
                        horizontalArrangement = Arrangement.SpaceBetween,
                    ) {
                        Text(lbl, color = if (active) pal.accentFg else pal.text, fontWeight = FontWeight.Medium)
                        if (active) {
                            Text("Выбрано", color = pal.accentFg, fontSize = 12.sp)
                        }
                    }
                }
                if (currentBookmarkStatus != null) {
                    HorizontalDivider(color = pal.border)
                    Box(
                        Modifier
                            .fillMaxWidth()
                            .clip(shape)
                            .background(pal.surface2)
                            .clickable {
                                onSetBookmark(null)
                                showBookmarkMenu = false
                                floatingToast = "Убрано из библиотеки"
                            }
                            .padding(horizontal = 14.dp, vertical = 12.dp)
                    ) {
                        Text("Убрать из библиотеки", color = pal.badRed, fontWeight = FontWeight.Medium)
                    }
                }
                Spacer(Modifier.height(16.dp))
            }
        }
    }

    // Quality selection bottom sheet
    if (showQualitySheet) {
        ModalBottomSheet(
            onDismissRequest = { showQualitySheet = false },
            containerColor = pal.surface,
        ) {
            Column(
                Modifier
                    .fillMaxWidth()
                    .verticalScroll(rememberScrollState())
                    .navigationBarsPadding()
                    .padding(horizontal = 16.dp, vertical = 12.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Text("Качество видео", color = pal.text, fontSize = 16.sp, fontWeight = FontWeight.SemiBold)
                val quals = if (audioMode == "ru_dub") {
                    currentEp?.availableQualities()?.map { it.first }.orEmpty()
                } else {
                    hlsVideoQualities
                }
                if (audioMode != "ru_dub") {
                    val isAuto = selectedQuality == null
                    Row(
                        Modifier
                            .fillMaxWidth()
                            .clip(shape)
                            .background(if (isAuto) pal.accent else pal.surface2)
                            .clickable {
                                selectedQuality = null
                                player.trackSelectionParameters = player.trackSelectionParameters.buildUpon()
                                    .clearVideoSizeConstraints()
                                    .build()
                                showQualitySheet = false
                            }
                            .padding(horizontal = 14.dp, vertical = 12.dp),
                        horizontalArrangement = Arrangement.SpaceBetween,
                    ) {
                        Text("Авто", color = if (isAuto) pal.accentFg else pal.text, fontWeight = FontWeight.Medium)
                        if (isAuto) {
                            Text("Выбрано", color = pal.accentFg, fontSize = 12.sp)
                        }
                    }
                }
                if (quals.isEmpty()) {
                    Text(
                        if (audioMode == "ru_dub") "Для этой серии доступно только авто-качество"
                        else "Доступные качества появятся после загрузки потока",
                        color = pal.muted,
                        fontSize = 13.sp,
                    )
                } else {
                    quals.forEach { q ->
                        val active = selectedQuality == q
                        Row(
                            Modifier
                                .fillMaxWidth()
                                .clip(shape)
                                .background(if (active) pal.accent else pal.surface2)
                                .clickable {
                                    selectedQuality = q
                                    if (audioMode != "ru_dub") {
                                        player.trackSelectionParameters = player.trackSelectionParameters.buildUpon()
                                            .setMaxVideoSize(Int.MAX_VALUE, q)
                                            .setMinVideoSize(0, (q - 40).coerceAtLeast(0))
                                            .build()
                                    }
                                    showQualitySheet = false
                                }
                                .padding(horizontal = 14.dp, vertical = 12.dp),
                            horizontalArrangement = Arrangement.SpaceBetween,
                        ) {
                            Text("${q}p", color = if (active) pal.accentFg else pal.text, fontWeight = FontWeight.Medium)
                            if (active) {
                                Text("Выбрано", color = pal.accentFg, fontSize = 12.sp)
                            }
                        }
                    }
                }
                Spacer(Modifier.height(16.dp))
            }
        }
    }

    // Subtitles & styling bottom sheet
    if (showSubSheet) {
        ModalBottomSheet(
            onDismissRequest = { showSubSheet = false },
            containerColor = pal.surface,
        ) {
            Column(
                Modifier
                    .fillMaxWidth()
                    .verticalScroll(rememberScrollState())
                    .navigationBarsPadding()
                    .padding(horizontal = 16.dp, vertical = 12.dp),
                verticalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                Text("Субтитры", color = pal.text, fontSize = 16.sp, fontWeight = FontWeight.SemiBold)

                Row(
                    Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text("Показывать субтитры", color = pal.text, fontSize = 14.sp)
                    Switch(checked = subEnabled, onCheckedChange = { subEnabled = it })
                }

                Column {
                    Text(
                        "Размер шрифта: ${settings.subFontSizeSp.toInt()} sp",
                        color = pal.muted,
                        fontSize = 13.sp,
                    )
                    Slider(
                        value = settings.subFontSizeSp,
                        onValueChange = { onUpdateSettings(settings.copy(subFontSizeSp = it)) },
                        valueRange = 14f..30f,
                    )
                }

                Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    Text("Стиль фона", color = pal.muted, fontSize = 13.sp)
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        listOf(1 to "Подложка", 0 to "Без фона").forEach { (st, lbl) ->
                            val active = settings.subBgStyle == st
                            Box(
                                Modifier
                                    .clip(shape)
                                    .background(if (active) pal.accent else pal.surface2)
                                    .clickable { onUpdateSettings(settings.copy(subBgStyle = st)) }
                                    .padding(horizontal = 12.dp, vertical = 8.dp)
                            ) {
                                Text(lbl, color = if (active) pal.accentFg else pal.text, fontSize = 13.sp)
                            }
                        }
                    }
                }

                Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    Text(
                        "Сдвиг тайминга: ${settings.subOffsetMs / 1000.0} с",
                        color = pal.muted,
                        fontSize = 13.sp,
                    )
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        ActionChip(pal, "-0.5с") {
                            onUpdateSettings(settings.copy(subOffsetMs = settings.subOffsetMs - 500L))
                        }
                        ActionChip(pal, "Сброс") {
                            onUpdateSettings(settings.copy(subOffsetMs = 0L))
                        }
                        ActionChip(pal, "+0.5с") {
                            onUpdateSettings(settings.copy(subOffsetMs = settings.subOffsetMs + 500L))
                        }
                    }
                }

                val activeModel = WhisperModelManager.activeDownloadedModel(context)
                HorizontalDivider(color = pal.border)
                Text("Дорожки субтитров", color = pal.muted, fontSize = 13.sp)
                FlowRow(
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    // AI Whisper subtitle track is ALWAYS selectable (even in advance before stream loads)
                    val aiLabel = when {
                        activeModel == null -> "ИИ Whisper (нет модели)"
                        asrRunning && aiSubCues.isNotEmpty() -> "ИИ Whisper • $asrLangBadge (${aiSubCues.size})..."
                        asrRunning -> "ИИ Whisper • $asrLangBadge • ..."
                        aiSubCues.isNotEmpty() -> "ИИ Whisper • $asrLangBadge (${aiSubCues.size})"
                        else -> "ИИ Whisper • $asrLangBadge"
                    }
                    Box(
                        Modifier
                            .clip(shape)
                            .background(if (aiSubSelected) pal.accent else pal.surface2)
                            .clickable {
                                val wasSelected = aiSubSelected
                                aiSubSelected = true
                                selectedSubIdx = -1
                                subEnabled = true
                                if (aiSubCues.isNotEmpty()) {
                                    subCues = aiSubCues
                                } else if (wasSelected && !asrRunning) {
                                    runWhisperAsr(forceRefresh = false)
                                }
                            }
                            .padding(horizontal = 10.dp, vertical = 6.dp)
                    ) {
                        Text(aiLabel, color = if (aiSubSelected) pal.accentFg else pal.text, fontSize = 12.sp)
                    }

                    subTracks.forEachIndexed { idx, track ->
                        val act = !aiSubSelected && selectedSubIdx == idx
                        Box(
                            Modifier
                                .clip(shape)
                                .background(if (act) pal.accent else pal.surface2)
                                .clickable {
                                    aiSubSelected = false
                                    selectedSubIdx = idx
                                    subEnabled = true
                                    track.url?.let { u ->
                                        scope.launch {
                                            subCues = AniZoneApi.fetchSubtitlesWithReferer(u, activeReferer ?: AniZoneApi.REFERER)
                                        }
                                    }
                                }
                                .padding(horizontal = 10.dp, vertical = 6.dp)
                        ) {
                            Text(track.label, color = if (act) pal.accentFg else pal.text, fontSize = 12.sp)
                        }
                    }
                }

                // Clear, explicit Whisper language & translation controls right inside Subtitles sheet
                Column(
                    modifier = Modifier
                        .fillMaxWidth()
                        .clip(shape)
                        .background(pal.surface2)
                        .border(1.dp, pal.border, shape)
                        .padding(12.dp),
                    verticalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    val autoHint = when (audioMode) {
                        "eng_dub" -> "EN"
                        "eng_sub" -> "JP"
                        else -> "RU"
                    }
                    Row(
                        Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Text(
                            "Язык ИИ-субтитров (Whisper)",
                            color = pal.text,
                            fontSize = 13.sp,
                            fontWeight = FontWeight.SemiBold,
                            modifier = Modifier.weight(1f).padding(end = 8.dp),
                        )
                        Box(
                            Modifier
                                .clip(shape)
                                .background(pal.accent.copy(alpha = 0.16f))
                                .border(1.dp, pal.accent.copy(alpha = 0.45f), shape)
                                .padding(horizontal = 8.dp, vertical = 2.dp)
                        ) {
                            Text(asrLangBadge, color = pal.accent, fontSize = 11.sp, fontWeight = FontWeight.Bold)
                        }
                    }
                    FlowRow(
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                        verticalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        listOf(
                            "auto" to "Авто ($autoHint)",
                            "en" to "Английский (EN)",
                            "ru" to "Русский (RU)",
                            "ja" to "Японский (JP)",
                        ).forEach { (code, lbl) ->
                            val act = asrLangPref == code
                            Box(
                                Modifier
                                    .clip(shape)
                                    .background(if (act) pal.accent else pal.surface)
                                    .border(1.dp, if (act) pal.accent else pal.border, shape)
                                    .clickable {
                                        asrLangPref = code
                                        WhisperModelManager.setAsrLang(context, code)
                                        asrCompletedKey = null
                                        aiSubCues = emptyList()
                                    }
                                    .padding(horizontal = 10.dp, vertical = 6.dp)
                            ) {
                                Text(lbl, color = if (act) pal.accentFg else pal.text, fontSize = 12.sp)
                            }
                        }
                    }
                    Row(
                        Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Column(Modifier.weight(1f).padding(end = 8.dp)) {
                            Text("Переводить речь в английский", color = pal.text, fontSize = 13.sp)
                            Text("Из JP/RU озвучки делать EN субтитры", color = pal.muted, fontSize = 11.sp)
                        }
                        Switch(
                            checked = settings.whisperTranslateToEn,
                            onCheckedChange = { tr ->
                                onUpdateSettings(settings.copy(whisperTranslateToEn = tr))
                                asrCompletedKey = null
                                aiSubCues = emptyList()
                            },
                        )
                    }
                }

                Row(
                    Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Column(Modifier.weight(1f).padding(end = 8.dp)) {
                        Text("Выбирать ИИ Whisper заранее", color = pal.text, fontSize = 13.sp)
                        Text("Автоматически включать для всех серий", color = pal.muted, fontSize = 11.sp)
                    }
                    Switch(
                        checked = settings.preferAiSubtitles,
                        onCheckedChange = { enabled ->
                            onUpdateSettings(settings.copy(preferAiSubtitles = enabled))
                            if (enabled) {
                                val wasSelected = aiSubSelected
                                aiSubSelected = true
                                selectedSubIdx = -1
                                subEnabled = true
                                if (wasSelected && !asrRunning) {
                                    runWhisperAsr(forceRefresh = false)
                                }
                            }
                        },
                    )
                }

                HorizontalDivider(color = pal.border)
                if (activeModel != null) {
                    if (activeUrl != null) {
                        Row(
                            Modifier.fillMaxWidth(),
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Button(
                                onClick = {
                                    val isRerun = aiSubCues.isNotEmpty() || asrCompletedKey == asrCacheKey
                                    val wasSelected = aiSubSelected
                                    aiSubSelected = true
                                    selectedSubIdx = -1
                                    subEnabled = true
                                    // Always trigger on explicit Перераспознать; avoid double-trigger only on fresh false -> true
                                    if (wasSelected || isRerun) {
                                        runWhisperAsr(forceRefresh = isRerun)
                                    }
                                },
                                enabled = !asrRunning,
                                colors = ButtonDefaults.buttonColors(
                                    containerColor = if (asrRunning) pal.surface3 else pal.accent,
                                    contentColor = if (asrRunning) pal.muted else pal.accentFg,
                                    disabledContainerColor = pal.surface3,
                                    disabledContentColor = pal.muted,
                                ),
                                shape = shape,
                                modifier = Modifier.weight(1f),
                            ) {
                                if (asrRunning) {
                                    CircularProgressIndicator(
                                        modifier = Modifier.size(15.dp),
                                        strokeWidth = 2.dp,
                                        color = pal.muted,
                                    )
                                    Spacer(Modifier.width(8.dp))
                                }
                                Text(
                                    when {
                                        asrRunning -> "Распознавание..."
                                        asrCompletedKey == asrCacheKey && aiSubCues.isNotEmpty() -> "Перераспознать (${activeModel.name})"
                                        else -> "Распознать речь (${activeModel.name})"
                                    },
                                    color = if (asrRunning) pal.muted else pal.accentFg,
                                )
                            }
                            if (asrRunning || asrBgState.running) {
                                OutlinedButton(
                                    onClick = { AsrSessionManager.cancel(context) },
                                    shape = shape,
                                    border = androidx.compose.foundation.BorderStroke(1.dp, pal.badRed.copy(alpha = 0.6f)),
                                ) {
                                    Text("Стоп", color = pal.badRed, fontSize = 12.sp)
                                }
                            }
                        }
                    }
                    asrStatus?.let { Text(it, color = if (it.startsWith("Ошибка")) pal.badRed else pal.muted, fontSize = 12.sp) }
                } else {
                    Text(
                        "Модель Whisper не скачана (скачайте в Настройках → Whisper)",
                        color = pal.mutedDim,
                        fontSize = 12.sp,
                    )
                }
                Spacer(Modifier.height(16.dp))
            }
        }
    }
}

@Composable
private fun ActionChip(pal: Palette, label: String, onClick: () -> Unit) {
    val shape = RoundedCornerShape(7.dp)
    Box(
        modifier = Modifier
            .clip(shape)
            .background(pal.surface2)
            .border(1.dp, pal.border, shape)
            .clickable(onClick = onClick)
            .padding(horizontal = 12.dp, vertical = 8.dp)
    ) {
        Text(label, color = pal.text, fontSize = 13.sp, fontWeight = FontWeight.Medium)
    }
}

fun bookmarkLabel(status: String?): String = when (status) {
    "watching" -> "Смотрю"
    "planned" -> "В планах"
    "completed" -> "Просмотрено"
    "favorite" -> "Избранное"
    else -> "В библиотеку"
}
