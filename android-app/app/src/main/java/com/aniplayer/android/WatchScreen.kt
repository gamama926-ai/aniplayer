package com.aniplayer.android

import android.app.Activity
import android.app.PictureInPictureParams
import android.content.Context
import android.content.pm.ActivityInfo
import android.media.AudioManager
import android.util.Rational
import android.view.WindowManager
import androidx.activity.compose.BackHandler
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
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
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.filled.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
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
    val scope = rememberCoroutineScope()

    var currentEpNum by remember(release.id) { mutableIntStateOf(initialEpisode.coerceAtLeast(1)) }
    val currentEp = remember(release, currentEpNum) {
        release.episodes.find { it.number == currentEpNum } ?: release.episodes.firstOrNull()
    }
    var audioMode by remember { mutableStateOf(initialMode.ifBlank { settings.defaultMode }) }
    var selectedQuality by remember(currentEp) {
        mutableStateOf(currentEp?.availableQualities()?.firstOrNull()?.first)
    }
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
    var asrRunning by remember { mutableStateOf(false) }
    var asrStatus by remember { mutableStateOf<String?>(null) }
    var asrJob by remember { mutableStateOf<kotlinx.coroutines.Job?>(null) }
    var loadedMediaUrl by remember { mutableStateOf<String?>(null) }
    var preloadedNextEp by remember(release.id) { mutableStateOf<Pair<Int, AniZoneStream>?>(null) }
    var preloadingNextNum by remember(release.id) { mutableIntStateOf(-1) }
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

    // Resolve AniZone stream + subtitles when ENG Dub or Original is selected (with EngProxyApi fallback)
    val needsEngStream = offlineFilePath == null && audioMode != "ru_dub"
    LaunchedEffect(release.id, currentEpNum, needsEngStream, settings.engProxyUrl) {
        if (offlineFilePath != null) return@LaunchedEffect
        if (!needsEngStream) {
            anizoneStream = null
            streamViaProxy = false
            subTracks = emptyList()
            selectedSubIdx = -1
            streamNotice = null
            return@LaunchedEffect
        }
        // Instant hit from background next-episode preload!
        val pre = preloadedNextEp
        if (pre != null && pre.first == currentEpNum) {
            val st = pre.second
            anizoneStream = st
            subTracks = st.subtitles
            streamNotice = null
            preloadedNextEp = null
            if (!aiSubSelected) {
                val defIdx = st.subtitles.indexOfFirst {
                    it.lang.startsWith("en", true) || it.label.contains("eng", true)
                }.takeIf { it >= 0 } ?: if (st.subtitles.isNotEmpty()) 0 else -1
                selectedSubIdx = defIdx
                if (defIdx >= 0) {
                    st.subtitles[defIdx].url?.let { u ->
                        subCues = AniZoneApi.fetchSubtitlesWithReferer(u, st.referer.ifBlank { AniZoneApi.REFERER })
                    }
                }
            }
            return@LaunchedEffect
        }
        streamNotice = "Поиск ENG/Оригинал потока (KAA)..."
        val kaaRes = KaaDirectApi.getStream(
            titleEn = release.titleEn,
            titleRu = release.titleRu,
            year = release.year,
            episode = currentEpNum,
            wantDub = audioMode == "eng_dub",
        )

        var usedProxy = false
        val finalRes = if (kaaRes.isSuccess) {
            kaaRes
        } else {
            streamNotice = "KAA не нашёл — пробую AniZone..."
            val slug = anizoneSlug ?: AniZoneApi.findSlug(release.titleEn, release.titleRu).also { anizoneSlug = it }
            val azRes = if (slug != null) {
                AniZoneApi.getStream(slug, currentEpNum)
            } else {
                kaaRes
            }
            if (azRes.isSuccess) {
                azRes
            } else if (settings.engProxyUrl.isNotBlank()) {
                usedProxy = true
                streamNotice = "Поиск через ENG-прокси..."
                EngProxyApi.getStream(
                    proxyBaseUrl = settings.engProxyUrl,
                    titleEn = release.titleEn,
                    titleRu = release.titleRu,
                    episode = currentEpNum,
                    wantDub = audioMode == "eng_dub",
                )
            } else {
                kaaRes
            }
        }

        finalRes.onSuccess { st ->
            anizoneStream = st
            streamViaProxy = usedProxy
            subTracks = st.subtitles
            streamNotice = if (audioMode == "eng_dub" && !st.hasEngAudio) {
                "У этого тайтла нет ENG Dub — включён Оригинал"
            } else {
                null
            }
            if (!aiSubSelected) {
                val defIdx = st.subtitles.indexOfFirst {
                    it.lang.startsWith("en", true) || it.label.contains("eng", true)
                }.takeIf { it >= 0 } ?: if (st.subtitles.isNotEmpty()) 0 else -1
                selectedSubIdx = defIdx
                if (defIdx >= 0) {
                    st.subtitles[defIdx].url?.let { u ->
                        subCues = AniZoneApi.fetchSubtitlesWithReferer(u, st.referer.ifBlank { AniZoneApi.REFERER })
                    }
                }
            }
        }.onFailure { err ->
            anizoneStream = null
            streamNotice = err.message
        }
    }

    // Active playback URL (offline file, AniZone HLS, or AniLibria HLS)
    val activeUrl: String? = when {
        offlineFilePath != null -> offlineFilePath
        audioMode != "ru_dub" -> anizoneStream?.masterUrl
        else -> currentEp?.urlForQuality(selectedQuality)
    }
    var asrLangPref by remember { mutableStateOf(WhisperModelManager.getAsrLang(context)) }
    val effectiveAsrLang = if (asrLangPref == "auto") {
        when (audioMode) {
            "eng_dub" -> "en"
            "eng_sub" -> "ja"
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
    val activeReferer: String? = if (offlineFilePath == null && audioMode != "ru_dub") anizoneStream?.referer else null
    val asrCacheKey = "${release.id}_ep${currentEpNum}_${audioMode}_${effectiveAsrLang}_${if (settings.whisperTranslateToEn) "tr" else "orig"}"
    var appliedInitialSeek by remember(release.id, currentEpNum) { mutableStateOf(false) }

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
        // Cancel any previous in-flight transcription immediately when switching dub/language/episode
        asrJob?.cancel()
        asrJob = null
        asrRunning = false

        if (!forceRefresh) {
            val cached = HlsMediaHelper.loadCachedAsr(context, asrCacheKey)
            if (cached != null) {
                aiSubCues = cached
                subCues = cached
                subEnabled = true
                asrCompletedKey = asrCacheKey
                asrStatus = "ИИ Whisper ($asrLangBadge): ${cached.size} реплик (кэш)"
                return
            }
        }
        asrRunning = true
        asrStatus = "Запуск Whisper (${activeModel.name}, $asrLangBadge)..."
        val targetKey = asrCacheKey
        val ref = activeReferer
        val offline = offlineFilePath
        val prefAudio = when (audioMode) {
            "eng_dub" -> "en"
            "eng_sub" -> "ja"
            else -> "ru"
        }
        val expectedLang = effectiveAsrLang
        val translateToEn = settings.whisperTranslateToEn
        asrJob = scope.launch {
            val onPartial: (List<SubtitleCue>) -> Unit = { partial ->
                if (partial.isNotEmpty() && asrCacheKey == targetKey) {
                    aiSubCues = partial
                    if (aiSubSelected) {
                        subCues = partial
                        subEnabled = true
                    }
                }
            }
            val res = if (offline != null) {
                WhisperModelManager.transcribeLocalFile(
                    context = context,
                    mediaFilePath = offline,
                    langOverride = expectedLang,
                    translateToEn = translateToEn,
                    onStatus = { st -> if (asrCacheKey == targetKey) asrStatus = st },
                    onPartialSrt = { srt -> onPartial(AnimeApi.parseSrtOrVtt(srt)) },
                ).map { srt ->
                    HlsMediaHelper.saveCachedAsr(context, targetKey, srt)
                    AnimeApi.parseSrtOrVtt(srt)
                }
            } else {
                HlsMediaHelper.transcribeHlsEpisode(
                    context = context,
                    hlsUrl = url,
                    referer = ref,
                    preferAudioLang = prefAudio,
                    langOverride = expectedLang,
                    translateToEn = translateToEn,
                    cacheKey = if (forceRefresh) null else targetKey,
                    onPartialCues = onPartial,
                ) { st ->
                    if (asrCacheKey == targetKey) asrStatus = st
                }
            }
            if (asrCacheKey != targetKey) return@launch
            asrRunning = false
            res.onSuccess { cues ->
                aiSubCues = cues
                asrCompletedKey = targetKey
                if (aiSubSelected) {
                    subCues = cues
                    subEnabled = true
                }
                asrStatus = "ИИ Whisper ($asrLangBadge): ${cues.size} реплик"
            }.onFailure { err ->
                if (err !is kotlinx.coroutines.CancellationException) {
                    asrStatus = "Ошибка: ${err.message}"
                }
            }
        }
    }

    // Automatically re-transcribe immediately whenever AI track, stream URL, dub mode, language, or translate flag changes
    LaunchedEffect(aiSubSelected, activeUrl, activeReferer, asrCacheKey, offlineFilePath) {
        if (!aiSubSelected) {
            asrJob?.cancel()
            asrRunning = false
            return@LaunchedEffect
        }
        val url = activeUrl ?: return@LaunchedEffect
        if (url.isBlank()) return@LaunchedEffect
        if (asrCompletedKey == asrCacheKey && aiSubCues.isNotEmpty()) {
            subCues = aiSubCues
            subEnabled = true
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
    LaunchedEffect(player, currentEp, subCues, subEnabled, settings.subOffsetMs, settings.autoSkipOpEd) {
        var tick = 0
        while (true) {
            val posMs = player.currentPosition.coerceAtLeast(0L)
            val durMs = player.duration.coerceAtLeast(0L)
            currentPosSec = posMs / 1000.0
            if (durMs > 0L) durationSec = durMs / 1000.0

            if (subEnabled && subCues.isNotEmpty()) {
                val adj = posMs + settings.subOffsetMs
                activeSubText = subCues.firstOrNull { adj in it.startMs..it.endMs }?.text.orEmpty()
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

            // Save progress every 5 seconds
            if (tick % 20 == 0 && currentEp != null && currentPosSec > 2.0) {
                onSaveProgress(currentEp.number, audioMode, currentPosSec, durationSec)
            }
            tick++
            delay(250)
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
            asrJob?.cancel()
            if (currentEp != null) {
                onSaveProgress(currentEp.number, audioMode, player.currentPosition / 1000.0, durationSec)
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

    // Background next-episode preload ~75s before end (just like Desktop!)
    LaunchedEffect(currentPosSec, durationSec, currentEpNum, audioMode, anizoneSlug, settings.engProxyUrl) {
        if (offlineFilePath != null || audioMode == "ru_dub") return@LaunchedEffect
        val nextNum = currentEpNum + 1
        if (durationSec > 120.0 && (durationSec - currentPosSec) <= 75.0 &&
            preloadingNextNum != nextNum && preloadedNextEp?.first != nextNum &&
            release.episodes.any { it.number == nextNum }
        ) {
            preloadingNextNum = nextNum
            val slug = anizoneSlug
            val res = if (slug != null) {
                AniZoneApi.getStream(slug, nextNum)
            } else {
                Result.failure(IllegalStateException("no slug"))
            }
            val finalPre = if (res.isSuccess) {
                res
            } else if (settings.engProxyUrl.isNotBlank()) {
                EngProxyApi.getStream(settings.engProxyUrl, release.titleEn, release.titleRu, nextNum, audioMode == "eng_dub")
            } else {
                res
            }
            finalPre.onSuccess { st -> preloadedNextEp = nextNum to st }
        }
    }

    val shape = RoundedCornerShape(7.dp)

    Column(
        modifier = Modifier
            .fillMaxSize()
            .background(pal.bg)
    ) {
        // Top bar (hidden in fullscreen and Picture-in-Picture, padded below status bar in portrait)
        val hideChrome = isFullscreen || isInPip
        if (!hideChrome) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .background(pal.surface)
                    .statusBarsPadding()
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
                        )
                    }
                }
                TextButton(onClick = { showBookmarkMenu = true }) {
                    Text(
                        bookmarkLabel(currentBookmarkStatus),
                        color = if (currentBookmarkStatus != null) pal.accent else pal.muted,
                        fontSize = 13.sp,
                        fontWeight = FontWeight.Medium,
                    )
                }
            }
        }

        // Video player container + clickable subtitle overlay + OP/ED skip + fullscreen button
        Box(
            modifier = if (hideChrome) {
                Modifier.fillMaxSize().background(Color.Black)
            } else {
                Modifier.fillMaxWidth().aspectRatio(16f / 9f).background(Color.Black)
            }
        ) {
            var playerViewRef by remember { mutableStateOf<PlayerView?>(null) }
            AndroidView(
                factory = { ctx ->
                    PlayerView(ctx).apply {
                        this.player = player
                        useController = true
                        playerViewRef = this
                    }
                },
                modifier = Modifier.fillMaxSize(),
            )

            // Mobile video gestures: single-tap toggles PlayerView controls, double-tap (±10s), vertical drag (brightness/volume)
            val audioMgr = remember(context) { context.getSystemService(Context.AUDIO_SERVICE) as? AudioManager }
            Box(
                modifier = Modifier
                    .fillMaxSize()
                    .pointerInput(player) {
                        detectTapGestures(
                            onTap = {
                                val pv = playerViewRef
                                if (pv != null) {
                                    if (pv.isControllerFullyVisible) pv.hideController() else pv.showController()
                                }
                            },
                            onDoubleTap = { offset ->
                                val deltaMs = if (offset.x < size.width / 2f) -10_000L else 10_000L
                                val nextPos = (player.currentPosition + deltaMs).coerceAtLeast(0L)
                                player.seekTo(nextPos)
                                gestureHud = if (deltaMs < 0) "« −10 с" else "+10 с »"
                            },
                        )
                    }
                    .pointerInput(activity, audioMgr) {
                        var isLeft = true
                        var dragAcc = 0f
                        detectVerticalDragGestures(
                            onDragStart = { start ->
                                isLeft = start.x < size.width / 2f
                                dragAcc = 0f
                            },
                            onVerticalDrag = { _, dragAmount ->
                                dragAcc += -dragAmount
                                if (kotlin.math.abs(dragAcc) < 18f) return@detectVerticalDragGestures
                                val stepSign = if (dragAcc > 0f) 1 else -1
                                dragAcc = 0f
                                if (isLeft) {
                                    val win = activity?.window ?: return@detectVerticalDragGestures
                                    val lp = win.attributes
                                    val cur = if (lp.screenBrightness < 0f) 0.5f else lp.screenBrightness
                                    val next = (cur + stepSign * 0.06f).coerceIn(0.05f, 1.0f)
                                    lp.screenBrightness = next
                                    win.attributes = lp
                                    gestureHud = "Яркость ${(next * 100).toInt()}%"
                                } else if (audioMgr != null) {
                                    val maxVol = audioMgr.getStreamMaxVolume(AudioManager.STREAM_MUSIC).coerceAtLeast(1)
                                    val curVol = audioMgr.getStreamVolume(AudioManager.STREAM_MUSIC)
                                    val nextVol = (curVol + stepSign).coerceIn(0, maxVol)
                                    audioMgr.setStreamVolume(AudioManager.STREAM_MUSIC, nextVol, 0)
                                    gestureHud = "Громкость ${(nextVol * 100) / maxVol}%"
                                }
                            },
                        )
                    }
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
                    .padding(8.dp),
                horizontalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                if (activity != null) {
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

            // Skip OP/ED button
            if (skipTargetSec != null) {
                Button(
                    onClick = { player.seekTo((skipTargetSec.second * 1000.0).toLong()) },
                    colors = ButtonDefaults.buttonColors(containerColor = pal.surface.copy(alpha = 0.9f)),
                    shape = shape,
                    modifier = Modifier
                        .align(Alignment.BottomEnd)
                        .padding(end = 12.dp, bottom = 56.dp),
                ) {
                    Text(skipTargetSec.first, color = pal.text, fontSize = 12.sp)
                }
            }

            // Compact floating toast pill inside video (e.g. after triple-tap save)
            val toastMsg = floatingToast
            if (toastMsg != null) {
                Box(
                    modifier = Modifier
                        .align(Alignment.TopCenter)
                        .padding(top = 12.dp)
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
                    )
                }
            }

            // Floating word + full sentence translation popover INSIDE the video frame (long-press on word)
            val activeTappedWord = tappedWord
            if (activeTappedWord != null) {
                Column(
                    modifier = Modifier
                        .align(Alignment.BottomCenter)
                        .padding(
                            start = 12.dp,
                            end = 12.dp,
                            bottom = if (isFullscreen) 72.dp else 44.dp,
                        )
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
                Box(
                    modifier = Modifier
                        .align(Alignment.BottomCenter)
                        .padding(
                            start = 12.dp,
                            end = 12.dp,
                            bottom = if (isFullscreen) 24.dp else 10.dp,
                        )
                        .then(
                            if (settings.subBgStyle == 1) {
                                Modifier
                                    .clip(shape)
                                    .background(Color.Black.copy(alpha = 0.72f))
                                    .padding(horizontal = 10.dp, vertical = 6.dp)
                            } else {
                                Modifier
                            }
                        )
                ) {
                    FlowRow(
                        horizontalArrangement = Arrangement.spacedBy(4.dp, Alignment.CenterHorizontally),
                        verticalArrangement = Arrangement.spacedBy(2.dp),
                    ) {
                        activeSubText.split(Regex("\\s+")).forEach { rawTok ->
                            val clean = rawTok.trim { !it.isLetterOrDigit() && it != '\'' && it != '-' }
                            Text(
                                text = rawTok,
                                color = Color.White,
                                fontSize = settings.subFontSizeSp.sp,
                                fontWeight = FontWeight.Medium,
                                textAlign = TextAlign.Center,
                                modifier = Modifier.pointerInput(clean, activeSubText) {
                                    if (clean.isEmpty()) return@pointerInput
                                    detectTapGestures(
                                        onLongPress = {
                                            player.pause()
                                            val sentenceNow = activeSubText
                                            tappedWord = clean
                                            tappedWordTr = null
                                            tappedSentenceTr = null
                                            tappedContext = sentenceNow
                                            scope.launch {
                                                tappedWordTr = AnimeApi.translateWord(clean)
                                                tappedSentenceTr = AnimeApi.translateWord(sentenceNow)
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
                                                floatingToast = "Добавлено в словарь: $clean"
                                                scope.launch {
                                                    val wTr = AnimeApi.translateWord(clean)
                                                    val sTr = AnimeApi.translateWord(sentenceNow)
                                                    onSaveWordToVocab(clean, wTr, sentenceNow, sTr, epNow, tsNow)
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

        // Everything below player (only in portrait / normal mode)
        if (!isFullscreen) {
            LazyColumn(
                modifier = Modifier.fillMaxSize(),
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
                                                val res = HlsMediaHelper.downloadHlsToTs(
                                                    hlsUrl = urlToDl,
                                                    referer = refToDl,
                                                    destFile = dest,
                                                    onProgress = { p -> dlProgress = p },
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
                                                        val res = HlsMediaHelper.downloadHlsToTs(
                                                            hlsUrl = epUrl,
                                                            referer = null,
                                                            destFile = dest,
                                                            onProgress = { p ->
                                                                dlProgress = ((i + p) / nextBatch.size.toFloat()).coerceIn(0.01f, 0.99f)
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
    }

    // Bookmark status bottom sheet
    if (showBookmarkMenu) {
        ModalBottomSheet(
            onDismissRequest = { showBookmarkMenu = false },
            containerColor = pal.surface,
        ) {
            Column(
                Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 12.dp),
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
                Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 12.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Text("Качество видео", color = pal.text, fontSize = 16.sp, fontWeight = FontWeight.SemiBold)
                val quals = if (audioMode == "ru_dub") {
                    currentEp?.availableQualities()?.map { it.first }.orEmpty()
                } else {
                    listOf(1080, 720, 480)
                }
                if (quals.isEmpty()) {
                    Text("Для этой серии доступно только авто-качество", color = pal.muted, fontSize = 13.sp)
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
                        asrRunning -> "ИИ Whisper • $asrLangBadge • ..."
                        aiSubCues.isNotEmpty() -> "ИИ Whisper • $asrLangBadge (${aiSubCues.size})"
                        else -> "ИИ Whisper • $asrLangBadge"
                    }
                    Box(
                        Modifier
                            .clip(shape)
                            .background(if (aiSubSelected) pal.accent else pal.surface2)
                            .clickable {
                                aiSubSelected = true
                                selectedSubIdx = -1
                                subEnabled = true
                                if (aiSubCues.isNotEmpty()) {
                                    subCues = aiSubCues
                                } else {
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
                        Text("Язык ИИ-субтитров (Whisper)", color = pal.text, fontSize = 13.sp, fontWeight = FontWeight.SemiBold)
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
                                aiSubSelected = true
                                selectedSubIdx = -1
                                subEnabled = true
                                runWhisperAsr(forceRefresh = false)
                            }
                        },
                    )
                }

                HorizontalDivider(color = pal.border)
                if (activeModel != null) {
                    if (activeUrl != null) {
                        Button(
                            onClick = {
                                aiSubSelected = true
                                selectedSubIdx = -1
                                subEnabled = true
                                runWhisperAsr(forceRefresh = aiSubCues.isNotEmpty())
                            },
                            enabled = !asrRunning,
                            colors = ButtonDefaults.buttonColors(containerColor = pal.accent),
                            shape = shape,
                            modifier = Modifier.fillMaxWidth(),
                        ) {
                            Text(
                                when {
                                    asrRunning -> "Распознавание..."
                                    aiSubCues.isNotEmpty() -> "Перераспознать (${activeModel.name})"
                                    else -> "Распознать речь (${activeModel.name})"
                                },
                                color = pal.accentFg,
                            )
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
