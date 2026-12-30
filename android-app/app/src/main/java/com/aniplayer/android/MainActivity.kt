package com.aniplayer.android

import android.os.Bundle
import android.speech.tts.TextToSpeech
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.BackHandler
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.core.view.WindowCompat
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import coil.compose.AsyncImage
import kotlinx.coroutines.launch
import java.util.Locale

class MainActivity : ComponentActivity() {
    private var tts: TextToSpeech? = null

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge(
            statusBarStyle = SystemBarStyle.dark(android.graphics.Color.TRANSPARENT),
            navigationBarStyle = SystemBarStyle.dark(android.graphics.Color.TRANSPARENT),
        )
        tts = TextToSpeech(this) {}
        setContent {
            AniPlayerAndroidApp(
                onSpeak = { text, lang ->
                    tts?.language = if (lang == "ja") Locale.JAPANESE else Locale.US
                    tts?.speak(text, TextToSpeech.QUEUE_FLUSH, null, "vocab")
                }
            )
        }
    }

    override fun onDestroy() {
        tts?.shutdown()
        super.onDestroy()
    }
}

private data class WatchLaunch(
    val release: AnimeRelease,
    val episode: Int,
    val positionSec: Double,
    val mode: String,
    val offlineFilePath: String? = null,
)

@Composable
fun AniPlayerAndroidApp(onSpeak: (String, String) -> Unit) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()

    var settings by remember { mutableStateOf(SettingsStore.load(context)) }
    val pal = remember(settings.theme) { Palette.forTheme(settings.theme) }
    val act = context as? android.app.Activity
    LaunchedEffect(pal.isLight, act) {
        val win = act?.window ?: return@LaunchedEffect
        val ctrl = WindowCompat.getInsetsController(win, win.decorView)
        ctrl.isAppearanceLightStatusBars = pal.isLight
        ctrl.isAppearanceLightNavigationBars = pal.isLight
    }

    var tab by remember { mutableIntStateOf(0) }
    var state by remember { mutableStateOf(LanSyncManager.loadLocalState(context)) }
    var offlineDownloads by remember { mutableStateOf(HlsMediaHelper.loadDownloads(context)) }
    var latest by remember { mutableStateOf<List<AnimeRelease>>(emptyList()) }
    var loadingHome by remember { mutableStateOf(true) }
    var watchLaunch by remember { mutableStateOf<WatchLaunch?>(null) }
    var searchOpen by remember { mutableStateOf(false) }

    fun updateSettings(next: MobileSettings) {
        settings = next
        SettingsStore.save(context, next)
    }

    fun reloadHome() {
        scope.launch {
            loadingHome = true
            latest = AnimeApi.fetchLatest()
            loadingHome = false
        }
    }

    fun openReleaseItem(
        rel: AnimeRelease,
        ep: Int = 0,
        posSec: Double = 0.0,
        mode: String = settings.defaultMode,
    ) {
        scope.launch {
            val (playable, forcedMode) = AnimeApi.resolvePlayableRelease(rel)
            val hist = state.history.find {
                (playable.id > 0L && it.anilibertyId == playable.id) ||
                    (playable.anizoneSlug != null && it.anizoneSlug == playable.anizoneSlug)
            }
            val startEp = if (ep > 0) ep else (hist?.episode ?: 1)
            val startPos = if (posSec > 0.0) posSec else (if (hist?.episode == startEp) hist.time else 0.0)
            val finalMode = forcedMode ?: mode
            watchLaunch = WatchLaunch(playable, startEp, startPos, finalMode)
        }
    }

    fun openRelease(id: Long, ep: Int = 0, posSec: Double = 0.0, mode: String = settings.defaultMode) {
        openReleaseItem(
            AnimeRelease(id = id, titleRu = "", titleEn = "", posterUrl = null, year = null),
            ep,
            posSec,
            mode,
        )
    }

    LaunchedEffect(Unit) {
        latest = AnimeApi.fetchLatest()
        loadingHome = false
    }

    val colorScheme = if (pal.isLight) {
        lightColorScheme(
            background = pal.bg,
            surface = pal.surface,
            primary = pal.accent,
            onPrimary = pal.accentFg,
            onBackground = pal.text,
            onSurface = pal.text,
        )
    } else {
        darkColorScheme(
            background = pal.bg,
            surface = pal.surface,
            primary = pal.accent,
            onPrimary = pal.accentFg,
            onBackground = pal.text,
            onSurface = pal.text,
        )
    }

    MaterialTheme(colorScheme = colorScheme) {
        val launch = watchLaunch
        if (launch != null) {
            val animeKey = "anilib:${launch.release.id}"
            val curBm = state.bookmarks.find { it.key == animeKey || it.anilibertyId == launch.release.id }?.status
            WatchScreen(
                pal = pal,
                settings = settings,
                onUpdateSettings = { updateSettings(it) },
                release = launch.release,
                initialEpisode = launch.episode,
                initialPositionSec = launch.positionSec,
                initialMode = launch.mode,
                offlineFilePath = launch.offlineFilePath,
                currentBookmarkStatus = curBm,
                onSetBookmark = { newStatus ->
                    val now = System.currentTimeMillis()
                    val rest = state.bookmarks.filterNot { it.key == animeKey || it.anilibertyId == launch.release.id }
                    val nextList = if (newStatus == null) {
                        rest
                    } else {
                        listOf(
                            BookmarkItem(
                                key = animeKey,
                                anilibertyId = launch.release.id,
                                titleRu = launch.release.titleRu,
                                titleEn = launch.release.titleEn,
                                title = launch.release.titleRu,
                                poster = launch.release.posterUrl,
                                status = newStatus,
                                knownEpisodes = launch.release.episodes.size,
                                latestEpisodes = launch.release.episodes.size,
                                updatedAt = now,
                            )
                        ) + rest
                    }
                    state = state.copy(bookmarks = nextList)
                    LanSyncManager.saveLocalState(context, state)
                },
                onSaveProgress = { ep, mode, posSec, durSec ->
                    val now = System.currentTimeMillis()
                    val item = HistoryItem(
                        key = animeKey,
                        anilibertyId = launch.release.id,
                        titleRu = launch.release.titleRu,
                        titleEn = launch.release.titleEn,
                        title = launch.release.titleRu,
                        poster = launch.release.posterUrl,
                        episode = ep,
                        mode = mode,
                        time = posSec,
                        duration = durSec,
                        updatedAt = now,
                    )
                    val nextHist = listOf(item) + state.history.filterNot { it.key == animeKey || it.anilibertyId == launch.release.id }
                    state = state.copy(history = nextHist.take(200))
                    LanSyncManager.saveLocalState(context, state)
                },
                onSaveWordToVocab = { word, tr, ctxSent, ctxTr, ep, tsMs ->
                    val now = System.currentTimeMillis()
                    val wKey = word.lowercase()
                    val existing = state.vocab.find { it.key == wKey }
                    val nextVocab = if (existing != null) {
                        state.vocab.map {
                            if (it.key == wKey) it.copy(
                                translation = it.translation.ifBlank { tr },
                                context = it.context.ifBlank { ctxSent },
                                contextTranslation = it.contextTranslation.ifBlank { ctxTr },
                                lastSeenAt = now,
                            ) else it
                        }
                    } else {
                        listOf(
                            VocabWord(
                                word = word,
                                key = wKey,
                                lang = AnimeApi.detectLang(word),
                                translation = tr,
                                context = ctxSent,
                                contextTranslation = ctxTr,
                                animeTitle = launch.release.titleRu,
                                animeKey = animeKey,
                                episode = ep,
                                timestampMs = tsMs,
                                addedAt = now,
                                dueAt = now,
                            )
                        ) + state.vocab
                    }
                    state = state.copy(vocab = nextVocab)
                    LanSyncManager.saveLocalState(context, state)
                },
                onDownloadsChanged = {
                    offlineDownloads = HlsMediaHelper.loadDownloads(context)
                },
                onBack = { watchLaunch = null },
            )
            return@MaterialTheme
        }

        Scaffold(
            containerColor = pal.bg,
            contentWindowInsets = WindowInsets(0, 0, 0, 0),
            bottomBar = {
                Column(
                    modifier = Modifier
                        .fillMaxWidth()
                        .background(pal.surface)
                        .navigationBarsPadding()
                ) {
                    HorizontalDivider(color = pal.border, thickness = 1.dp)
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .height(58.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        val tabs = listOf(
                            Triple(0, Icons.Default.Home, "Главная"),
                            Triple(1, Icons.Default.Bookmark, "Библиотека"),
                            Triple(2, Icons.Default.School, "Обучение"),
                            Triple(3, Icons.Default.Settings, "Настройки"),
                        )
                        tabs.forEach { (idx, icon, label) ->
                            val selected = tab == idx && !searchOpen
                            Column(
                                modifier = Modifier
                                    .weight(1f)
                                    .fillMaxHeight()
                                    .clickable { tab = idx; searchOpen = false },
                                horizontalAlignment = Alignment.CenterHorizontally,
                                verticalArrangement = Arrangement.Center,
                            ) {
                                Box(
                                    modifier = Modifier
                                        .width(22.dp)
                                        .height(2.dp)
                                        .background(if (selected) pal.accent else Color.Transparent)
                                )
                                Spacer(Modifier.height(5.dp))
                                Icon(
                                    icon,
                                    contentDescription = label,
                                    tint = if (selected) pal.accent else pal.mutedDim,
                                    modifier = Modifier.size(21.dp),
                                )
                                Spacer(Modifier.height(2.dp))
                                Text(
                                    label,
                                    color = if (selected) pal.text else pal.mutedDim,
                                    fontSize = 10.5.sp,
                                    fontWeight = if (selected) FontWeight.SemiBold else FontWeight.Normal,
                                )
                            }
                        }
                    }
                }
            }
        ) { pad ->
            Box(
                modifier = Modifier
                    .fillMaxSize()
                    .padding(bottom = pad.calculateBottomPadding())
                    .background(pal.bg)
            ) {
                if (searchOpen) {
                    BackHandler { searchOpen = false }
                    SearchOverlay(
                        pal = pal,
                        onClose = { searchOpen = false },
                        onOpen = { rel ->
                            searchOpen = false
                            openReleaseItem(rel)
                        },
                    )
                } else {
                    when (tab) {
                        0 -> HomeMobileScreen(
                            pal = pal,
                            loading = loadingHome,
                            releases = latest,
                            history = state.history,
                            onSearchClick = { searchOpen = true },
                            onRetry = { reloadHome() },
                            onOpenRelease = { rel -> openReleaseItem(rel) },
                            onResumeHistory = { h ->
                                val rel = AnimeRelease(
                                    id = h.anilibertyId ?: 0L,
                                    titleRu = h.titleRu ?: h.title,
                                    titleEn = h.titleEn ?: h.title,
                                    posterUrl = h.poster,
                                    year = null,
                                    anizoneSlug = h.anizoneSlug,
                                )
                                openReleaseItem(rel, h.episode, h.time, h.mode)
                            },
                        )
                        1 -> LibraryMobileScreen(
                            pal = pal,
                            bookmarks = state.bookmarks,
                            downloads = offlineDownloads,
                            onOpen = { b ->
                                val rel = AnimeRelease(
                                    id = b.anilibertyId ?: 0L,
                                    titleRu = b.titleRu ?: b.title,
                                    titleEn = b.titleEn ?: b.title,
                                    posterUrl = b.poster,
                                    year = null,
                                    episodesCount = b.latestEpisodes.takeIf { it > 0 },
                                    anizoneSlug = b.anizoneSlug,
                                )
                                openReleaseItem(rel)
                            },
                            onOpenDownload = { d ->
                                val rel = AnimeRelease(
                                    id = d.releaseId,
                                    titleRu = d.title,
                                    titleEn = d.title,
                                    posterUrl = d.poster,
                                    year = null,
                                    episodes = listOf(EpisodeStream(d.episode, null, null, null, null)),
                                )
                                watchLaunch = WatchLaunch(rel, d.episode, 0.0, d.mode, d.filePath)
                            },
                            onDeleteDownload = { d ->
                                offlineDownloads = HlsMediaHelper.deleteDownload(context, d)
                            },
                        )
                        2 -> VocabScreen(
                            pal = pal,
                            vocab = state.vocab,
                            vocabActivity = state.vocabActivity,
                            onSpeak = onSpeak,
                            onUpdateVocab = { next, nextAct ->
                                state = state.copy(vocab = next, vocabActivity = nextAct)
                                LanSyncManager.saveLocalState(context, state)
                            },
                        )
                        3 -> SettingsScreen(
                            pal = pal,
                            settings = settings,
                            onUpdateSettings = { updateSettings(it) },
                            syncState = state,
                            onSynced = { merged, _ ->
                                state = merged
                                LanSyncManager.saveLocalState(context, merged)
                            },
                        )
                    }
                }
            }
        }
    }
}

private fun formatRemainingMin(timeSec: Double, durSec: Double): String {
    if (durSec <= 10.0) return ""
    val remMin = ((durSec - timeSec).coerceAtLeast(0.0) / 60.0).toInt()
    return if (remMin > 0) "осталось $remMin мин" else "почти досмотрено"
}

@Composable
private fun SectionHeader(pal: Palette, title: String, subtitle: String? = null) {
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .padding(horizontal = 16.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.SpaceBetween,
    ) {
        Row(
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Box(
                Modifier
                    .width(3.dp)
                    .height(17.dp)
                    .background(pal.accent)
            )
            Text(
                title,
                color = pal.text,
                fontSize = 16.5.sp,
                fontWeight = FontWeight.Bold,
            )
        }
        if (!subtitle.isNullOrBlank()) {
            Text(subtitle, color = pal.mutedDim, fontSize = 12.sp)
        }
    }
}

@Composable
private fun HomeMobileScreen(
    pal: Palette,
    loading: Boolean,
    releases: List<AnimeRelease>,
    history: List<HistoryItem>,
    onSearchClick: () -> Unit,
    onRetry: () -> Unit,
    onOpenRelease: (AnimeRelease) -> Unit,
    onResumeHistory: (HistoryItem) -> Unit,
) {
    val cardShape = RoundedCornerShape(8.dp)
    val chipShape = RoundedCornerShape(5.dp)
    val heroList = remember(releases) { releases.take(5) }
    var heroIdx by remember(releases) { mutableIntStateOf(0) }
    val hero = heroList.getOrNull(heroIdx) ?: releases.firstOrNull()

    LazyColumn(
        modifier = Modifier.fillMaxSize().background(pal.bg),
        contentPadding = PaddingValues(bottom = 28.dp),
        verticalArrangement = Arrangement.spacedBy(22.dp),
    ) {
        // Full-bleed Cinema Hero matching Desktop DESIGN.md
        if (hero != null) {
            item {
                Box(
                    modifier = Modifier
                        .fillMaxWidth()
                        .height(412.dp)
                        .clickable { onOpenRelease(hero) }
                ) {
                    AsyncImage(
                        model = hero.posterUrl,
                        contentDescription = hero.titleRu,
                        contentScale = ContentScale.Crop,
                        modifier = Modifier.fillMaxSize().background(pal.surface2),
                    )
                    // Deep cinematic scrim (neutral black -> pal.bg)
                    Box(
                        modifier = Modifier
                            .fillMaxSize()
                            .background(
                                Brush.verticalGradient(
                                    0.0f to Color.Black.copy(alpha = 0.62f),
                                    0.32f to Color.Black.copy(alpha = 0.14f),
                                    0.64f to pal.bg.copy(alpha = 0.72f),
                                    0.88f to pal.bg.copy(alpha = 0.96f),
                                    1.0f to pal.bg,
                                )
                            )
                    )

                    // Floating top bar over Hero
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .statusBarsPadding()
                            .padding(horizontal = 16.dp, vertical = 10.dp),
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Row(
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(7.dp),
                        ) {
                            Box(
                                Modifier
                                    .size(8.dp)
                                    .clip(RoundedCornerShape(2.dp))
                                    .background(pal.accent)
                            )
                            Text(
                                "AniPlayer",
                                color = Color.White,
                                fontSize = 19.sp,
                                fontWeight = FontWeight.Bold,
                                letterSpacing = (-0.3).sp,
                            )
                        }
                        Box(
                            Modifier
                                .clip(RoundedCornerShape(7.dp))
                                .background(Color.Black.copy(alpha = 0.52f))
                                .border(1.dp, Color.White.copy(alpha = 0.16f), RoundedCornerShape(7.dp))
                                .clickable(onClick = onSearchClick)
                                .padding(horizontal = 12.dp, vertical = 7.dp)
                        ) {
                            Row(
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(6.dp),
                            ) {
                                Icon(
                                    Icons.Default.Search,
                                    contentDescription = "Поиск",
                                    tint = Color.White.copy(alpha = 0.9f),
                                    modifier = Modifier.size(15.dp),
                                )
                                Text("Поиск", color = Color.White.copy(alpha = 0.92f), fontSize = 12.5.sp)
                            }
                        }
                    }

                    // Bottom Hero content
                    Column(
                        modifier = Modifier
                            .align(Alignment.BottomStart)
                            .fillMaxWidth()
                            .padding(horizontal = 16.dp, vertical = 14.dp),
                        verticalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        Text(
                            hero.titleRu,
                            color = pal.text,
                            fontSize = 23.sp,
                            lineHeight = 27.sp,
                            fontWeight = FontWeight.Bold,
                            maxLines = 2,
                            overflow = TextOverflow.Ellipsis,
                        )
                        val metaLine = listOfNotNull(
                            hero.year?.toString(),
                            hero.type,
                            hero.episodesCount?.let { "$it серий" },
                        ).joinToString("  •  ")
                        if (metaLine.isNotEmpty()) {
                            Text(metaLine, color = pal.muted, fontSize = 12.sp, fontWeight = FontWeight.Medium)
                        }
                        if (hero.genres.isNotEmpty()) {
                            Row(
                                horizontalArrangement = Arrangement.spacedBy(6.dp),
                                modifier = Modifier.horizontalScroll(rememberScrollState()),
                            ) {
                                hero.genres.take(3).forEach { g ->
                                    Box(
                                        Modifier
                                            .clip(chipShape)
                                            .background(pal.surface.copy(alpha = 0.78f))
                                            .border(1.dp, pal.borderStrong, chipShape)
                                            .padding(horizontal = 8.dp, vertical = 3.dp)
                                    ) {
                                        Text(g, color = pal.muted, fontSize = 11.sp)
                                    }
                                }
                            }
                        }
                        if (hero.description.isNotBlank()) {
                            Text(
                                hero.description,
                                color = pal.muted.copy(alpha = 0.9f),
                                fontSize = 12.5.sp,
                                lineHeight = 17.sp,
                                maxLines = 2,
                                overflow = TextOverflow.Ellipsis,
                            )
                        }
                        Spacer(Modifier.height(2.dp))
                        Row(
                            modifier = Modifier.fillMaxWidth(),
                            horizontalArrangement = Arrangement.SpaceBetween,
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Button(
                                onClick = { onOpenRelease(hero) },
                                colors = ButtonDefaults.buttonColors(containerColor = pal.accent),
                                shape = RoundedCornerShape(8.dp),
                                contentPadding = PaddingValues(horizontal = 20.dp, vertical = 10.dp),
                            ) {
                                Icon(
                                    Icons.Default.PlayArrow,
                                    contentDescription = null,
                                    tint = pal.accentFg,
                                    modifier = Modifier.size(18.dp),
                                )
                                Spacer(Modifier.width(6.dp))
                                Text(
                                    "Смотреть",
                                    color = pal.accentFg,
                                    fontSize = 13.5.sp,
                                    fontWeight = FontWeight.SemiBold,
                                )
                            }
                            if (heroList.size > 1) {
                                Row(horizontalArrangement = Arrangement.spacedBy(5.dp)) {
                                    heroList.indices.forEach { i ->
                                        val act = i == heroIdx
                                        Box(
                                            Modifier
                                                .width(if (act) 20.dp else 7.dp)
                                                .height(5.dp)
                                                .clip(RoundedCornerShape(3.dp))
                                                .background(if (act) pal.accent else pal.borderStrong)
                                                .clickable { heroIdx = i }
                                        )
                                    }
                                }
                            }
                        }
                    }
                }
            }
        } else {
            item {
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .statusBarsPadding()
                        .padding(horizontal = 16.dp, vertical = 12.dp),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text("AniPlayer", color = pal.text, fontSize = 21.sp, fontWeight = FontWeight.Bold)
                    IconButton(onClick = onSearchClick) {
                        Icon(Icons.Default.Search, contentDescription = "Поиск", tint = pal.text)
                    }
                }
            }
        }

        // Continue Watching horizontal rail
        if (history.isNotEmpty()) {
            item {
                Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                    SectionHeader(pal, "Продолжить просмотр", "${history.size}")
                    LazyRow(
                        contentPadding = PaddingValues(horizontal = 16.dp),
                        horizontalArrangement = Arrangement.spacedBy(12.dp),
                    ) {
                        items(history.take(12), key = { it.key }) { h ->
                            val frac = if (h.duration > 10.0) (h.time / h.duration).toFloat().coerceIn(0f, 1f) else 0f
                            val remTxt = formatRemainingMin(h.time, h.duration)
                            Column(
                                modifier = Modifier
                                    .width(174.dp)
                                    .clickable { onResumeHistory(h) },
                                verticalArrangement = Arrangement.spacedBy(6.dp),
                            ) {
                                Box(
                                    Modifier
                                        .fillMaxWidth()
                                        .height(98.dp)
                                        .clip(cardShape)
                                        .border(1.dp, pal.border, cardShape)
                                        .background(pal.surface2)
                                ) {
                                    AsyncImage(
                                        model = h.poster,
                                        contentDescription = h.title,
                                        contentScale = ContentScale.Crop,
                                        modifier = Modifier.fillMaxSize(),
                                    )
                                    Box(
                                        Modifier
                                            .fillMaxSize()
                                            .background(Color.Black.copy(alpha = 0.25f))
                                    )
                                    Box(
                                        Modifier
                                            .align(Alignment.Center)
                                            .size(34.dp)
                                            .clip(RoundedCornerShape(17.dp))
                                            .background(Color.Black.copy(alpha = 0.62f))
                                            .border(1.dp, Color.White.copy(alpha = 0.25f), RoundedCornerShape(17.dp)),
                                        contentAlignment = Alignment.Center,
                                    ) {
                                        Icon(
                                            Icons.Default.PlayArrow,
                                            contentDescription = null,
                                            tint = Color.White,
                                            modifier = Modifier.size(20.dp),
                                        )
                                    }
                                    Box(
                                        Modifier
                                            .align(Alignment.BottomEnd)
                                            .padding(end = 6.dp, bottom = 7.dp)
                                            .clip(chipShape)
                                            .background(Color.Black.copy(alpha = 0.72f))
                                            .padding(horizontal = 6.dp, vertical = 2.dp)
                                    ) {
                                        Text("С${h.episode}", color = Color.White, fontSize = 10.sp, fontWeight = FontWeight.SemiBold)
                                    }
                                    Box(
                                        Modifier
                                            .align(Alignment.BottomStart)
                                            .fillMaxWidth()
                                            .height(3.dp)
                                            .background(Color.Black.copy(alpha = 0.65f))
                                    ) {
                                        if (frac > 0.01f) {
                                            Box(
                                                Modifier
                                                    .fillMaxWidth(frac)
                                                    .fillMaxHeight()
                                                    .background(pal.accent)
                                            )
                                        }
                                    }
                                }
                                Text(
                                    h.title,
                                    color = pal.text,
                                    fontSize = 12.8.sp,
                                    fontWeight = FontWeight.SemiBold,
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                )
                                Text(
                                    if (remTxt.isNotEmpty()) "Серия ${h.episode} • $remTxt" else "Серия ${h.episode}",
                                    color = pal.muted,
                                    fontSize = 11.sp,
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                )
                            }
                        }
                    }
                }
            }
        }

        // Latest releases — Desktop-style 2:3 cinema posters with hairline border & episode badge
        item {
            SectionHeader(
                pal,
                "Новинки",
                if (releases.size > 1) "${releases.size} тайтлов" else null,
            )
        }

        if (loading) {
            item {
                Text(
                    "Загрузка каталога...",
                    color = pal.muted,
                    fontSize = 13.sp,
                    modifier = Modifier.padding(horizontal = 16.dp),
                )
            }
        } else if (releases.isEmpty()) {
            item {
                Column(
                    Modifier.padding(horizontal = 16.dp),
                    verticalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    Text("Не удалось загрузить каталог. Проверьте интернет.", color = pal.muted, fontSize = 13.sp)
                    OutlinedButton(onClick = onRetry, shape = cardShape) {
                        Text("Повторить", color = pal.text)
                    }
                }
            }
        } else {
            items(releases.drop(1).chunked(2)) { pair ->
                Row(
                    Modifier.fillMaxWidth().padding(horizontal = 16.dp),
                    horizontalArrangement = Arrangement.spacedBy(12.dp),
                ) {
                    pair.forEach { rel ->
                        Column(
                            modifier = Modifier
                                .weight(1f)
                                .clickable { onOpenRelease(rel) },
                            verticalArrangement = Arrangement.spacedBy(6.dp),
                        ) {
                            Box(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .aspectRatio(2f / 3f)
                                    .clip(cardShape)
                                    .border(1.dp, pal.border, cardShape)
                                    .background(pal.surface2)
                            ) {
                                AsyncImage(
                                    model = rel.posterUrl,
                                    contentDescription = rel.titleRu,
                                    contentScale = ContentScale.Crop,
                                    modifier = Modifier.fillMaxSize(),
                                )
                                rel.episodesCount?.let { eps ->
                                    Box(
                                        Modifier
                                            .align(Alignment.BottomEnd)
                                            .padding(6.dp)
                                            .clip(chipShape)
                                            .background(Color.Black.copy(alpha = 0.74f))
                                            .border(0.5.dp, Color.White.copy(alpha = 0.14f), chipShape)
                                            .padding(horizontal = 6.dp, vertical = 2.dp)
                                    ) {
                                        Text("$eps эп.", color = Color.White, fontSize = 10.sp, fontWeight = FontWeight.Medium)
                                    }
                                }
                            }
                            Text(
                                rel.titleRu,
                                color = pal.text,
                                fontSize = 13.sp,
                                lineHeight = 17.sp,
                                fontWeight = FontWeight.SemiBold,
                                maxLines = 2,
                                overflow = TextOverflow.Ellipsis,
                            )
                            val cardMeta = listOfNotNull(rel.year?.toString(), rel.type).joinToString(" • ")
                            if (cardMeta.isNotEmpty()) {
                                Text(cardMeta, color = pal.mutedDim, fontSize = 11.sp)
                            }
                        }
                    }
                    if (pair.size == 1) {
                        Spacer(Modifier.weight(1f))
                    }
                }
            }
        }
    }
}

@Composable
private fun LibraryMobileScreen(
    pal: Palette,
    bookmarks: List<BookmarkItem>,
    downloads: List<OfflineDownloadItem>,
    onOpen: (BookmarkItem) -> Unit,
    onOpenDownload: (OfflineDownloadItem) -> Unit,
    onDeleteDownload: (OfflineDownloadItem) -> Unit,
) {
    val shape = RoundedCornerShape(4.dp)
    var filter by remember { mutableStateOf<String?>(null) }

    val showDownloads = filter == "__downloads__"
    val filtered = remember(bookmarks, filter) {
        if (filter == null) bookmarks else bookmarks.filter { it.status == filter }
    }

    Column(
        Modifier
            .fillMaxSize()
            .background(pal.bg)
            .statusBarsPadding()
            .padding(16.dp)
    ) {
        Text(
            if (bookmarks.isEmpty()) "Библиотека" else "Библиотека (${bookmarks.size})",
            color = pal.text,
            fontSize = 20.sp,
            fontWeight = FontWeight.Bold,
        )
        Spacer(Modifier.height(12.dp))
        Row(
            Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            listOf(
                null to "Все",
                "watching" to "Смотрю",
                "planned" to "В планах",
                "completed" to "Просмотрено",
                "favorite" to "Избранное",
                "__downloads__" to "Загрузки (${downloads.size})",
            ).forEach { (st, lbl) ->
                val act = filter == st
                Box(
                    Modifier
                        .clip(shape)
                        .background(if (act) pal.accent else pal.surface2)
                        .clickable { filter = st }
                        .padding(horizontal = 12.dp, vertical = 8.dp)
                ) {
                    Text(lbl, color = if (act) pal.accentFg else pal.text, fontSize = 13.sp, fontWeight = FontWeight.Medium)
                }
            }
        }
        Spacer(Modifier.height(16.dp))

        if (showDownloads) {
            if (downloads.isEmpty()) {
                Box(
                    Modifier
                        .fillMaxWidth()
                        .clip(shape)
                        .background(pal.surface)
                        .padding(24.dp)
                ) {
                    Text(
                        "Офлайн-загрузок пока нет. Откройте любую серию и нажмите «Скачать серию».",
                        color = pal.muted,
                        fontSize = 14.sp,
                    )
                }
                return
            }
            LazyColumn(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                items(downloads, key = { it.id }) { d ->
                    val mb = d.sizeBytes / (1024.0 * 1024.0)
                    Row(
                        Modifier
                            .fillMaxWidth()
                            .clip(shape)
                            .background(pal.surface)
                            .border(1.dp, pal.border, shape)
                            .clickable { onOpenDownload(d) }
                            .padding(12.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Column(Modifier.weight(1f)) {
                            Text(d.title, color = pal.text, fontWeight = FontWeight.SemiBold, fontSize = 14.sp)
                            Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                                Text("Серия ${d.episode}", color = pal.muted, fontSize = 12.sp)
                                Text(d.qualityLabel, color = pal.muted, fontSize = 12.sp)
                                Text("${"%.1f".format(mb)} МБ", color = pal.mutedDim, fontSize = 12.sp)
                            }
                        }
                        TextButton(onClick = { onDeleteDownload(d) }) {
                            Text("Удалить", color = pal.mutedDim, fontSize = 12.sp)
                        }
                    }
                }
            }
            return
        }

        if (filtered.isEmpty()) {
            Box(
                Modifier
                    .fillMaxWidth()
                    .clip(shape)
                    .background(pal.surface)
                    .padding(24.dp)
            ) {
                Text(
                    "В этом разделе пока пусто. Откройте любое аниме и добавьте его в библиотеку.",
                    color = pal.muted,
                    fontSize = 14.sp,
                )
            }
            return
        }

        LazyColumn(verticalArrangement = Arrangement.spacedBy(14.dp)) {
            items(filtered.chunked(2)) { pair ->
                Row(
                    Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(12.dp),
                ) {
                    pair.forEach { b ->
                        Column(
                            modifier = Modifier
                                .weight(1f)
                                .clickable { onOpen(b) },
                            verticalArrangement = Arrangement.spacedBy(6.dp),
                        ) {
                            AsyncImage(
                                model = b.poster,
                                contentDescription = b.title,
                                contentScale = ContentScale.Crop,
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .aspectRatio(2f / 3f)
                                    .clip(shape)
                                    .background(pal.surface2),
                            )
                            Text(
                                b.title,
                                color = pal.text,
                                fontSize = 13.sp,
                                fontWeight = FontWeight.Medium,
                                maxLines = 2,
                                overflow = TextOverflow.Ellipsis,
                            )
                            Text(bookmarkLabel(b.status), color = pal.muted, fontSize = 11.5.sp)
                        }
                    }
                    if (pair.size == 1) {
                        Spacer(Modifier.weight(1f))
                    }
                }
            }
        }
    }
}

@Composable
private fun SearchOverlay(
    pal: Palette,
    onClose: () -> Unit,
    onOpen: (AnimeRelease) -> Unit,
) {
    val scope = rememberCoroutineScope()
    val shape = RoundedCornerShape(4.dp)
    var query by remember { mutableStateOf("") }
    var results by remember { mutableStateOf<List<AnimeRelease>>(emptyList()) }

    Column(
        Modifier
            .fillMaxSize()
            .background(pal.bg)
            .statusBarsPadding()
            .imePadding()
            .padding(16.dp)
    ) {
        LaunchedEffect(query) {
            val q = query.trim()
            if (q.length < 2) {
                results = emptyList()
                return@LaunchedEffect
            }
            kotlinx.coroutines.delay(300)
            results = AnimeApi.search(q)
        }
        Row(
            Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            OutlinedTextField(
                value = query,
                onValueChange = { q -> query = q },
                placeholder = { Text("Поиск по всем источникам...") },
                singleLine = true,
                modifier = Modifier.weight(1f),
            )
            TextButton(onClick = onClose) {
                Text("Закрыть", color = pal.muted)
            }
        }
        Spacer(Modifier.height(12.dp))
        LazyColumn(verticalArrangement = Arrangement.spacedBy(10.dp)) {
            items(results, key = { "${it.source}_${it.id}_${it.titleEn}" }) { item ->
                Row(
                    Modifier
                        .fillMaxWidth()
                        .clip(shape)
                        .background(pal.surface)
                        .clickable { onOpen(item) }
                        .padding(10.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    AsyncImage(
                        model = item.posterUrl,
                        contentDescription = null,
                        contentScale = ContentScale.Crop,
                        modifier = Modifier.size(54.dp, 80.dp).clip(shape).background(pal.surface2),
                    )
                    Spacer(Modifier.width(12.dp))
                    Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
                        Text(item.titleRu, color = pal.text, fontWeight = FontWeight.SemiBold, fontSize = 14.sp)
                        if (item.titleEn != item.titleRu) {
                            Text(item.titleEn, color = pal.muted, fontSize = 12.sp)
                        }
                        val srcLabel = when (item.source) {
                            "aniliberty" -> "AniLibria"
                            "anizone" -> "AniZone"
                            "shikimori" -> "Shikimori"
                            "anilist" -> "AniList"
                            else -> item.source
                        }
                        val meta = listOfNotNull(item.year?.toString(), srcLabel).joinToString(" • ")
                        Text(meta, color = pal.mutedDim, fontSize = 11.sp)
                    }
                }
            }
        }
    }
}
