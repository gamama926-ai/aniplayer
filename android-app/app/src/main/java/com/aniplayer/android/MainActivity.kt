package com.aniplayer.android

import android.os.Bundle
import android.speech.tts.TextToSpeech
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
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

    var tab by remember { mutableIntStateOf(0) } // 0 = Главная, 1 = Библиотека, 2 = Обучение, 3 = Настройки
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

    fun openRelease(id: Long, ep: Int = 1, posSec: Double = 0.0, mode: String = settings.defaultMode) {
        scope.launch {
            val full = AnimeApi.fetchReleaseDetails(id) ?: return@launch
            val hist = state.history.find { it.anilibertyId == id }
            val startEp = if (ep > 0) ep else (hist?.episode ?: 1)
            val startPos = if (posSec > 0.0) posSec else (if (hist?.episode == startEp) hist.time else 0.0)
            watchLaunch = WatchLaunch(full, startEp, startPos, mode)
        }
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
                onUpdateSettings = ::updateSettings,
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
                onSaveWordToVocab = { word, tr, ctxSent, ep, tsMs ->
                    val now = System.currentTimeMillis()
                    val wKey = word.lowercase()
                    val existing = state.vocab.find { it.key == wKey }
                    val nextVocab = if (existing != null) {
                        state.vocab.map {
                            if (it.key == wKey) it.copy(
                                translation = it.translation.ifBlank { tr },
                                context = it.context.ifBlank { ctxSent },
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
            bottomBar = {
                NavigationBar(
                    containerColor = pal.surface,
                    tonalElevation = 0.dp,
                ) {
                    NavigationBarItem(
                        selected = tab == 0,
                        onClick = { tab = 0; searchOpen = false },
                        icon = { Icon(Icons.Default.Home, contentDescription = null) },
                        label = { Text("Главная", fontSize = 11.sp) },
                        colors = NavigationBarItemDefaults.colors(
                            selectedIconColor = pal.accent,
                            selectedTextColor = pal.accent,
                            unselectedIconColor = pal.muted,
                            unselectedTextColor = pal.muted,
                            indicatorColor = pal.surface2,
                        ),
                    )
                    NavigationBarItem(
                        selected = tab == 1,
                        onClick = { tab = 1; searchOpen = false },
                        icon = { Icon(Icons.Default.Bookmark, contentDescription = null) },
                        label = { Text("Библиотека", fontSize = 11.sp) },
                        colors = NavigationBarItemDefaults.colors(
                            selectedIconColor = pal.accent,
                            selectedTextColor = pal.accent,
                            unselectedIconColor = pal.muted,
                            unselectedTextColor = pal.muted,
                            indicatorColor = pal.surface2,
                        ),
                    )
                    NavigationBarItem(
                        selected = tab == 2,
                        onClick = { tab = 2; searchOpen = false },
                        icon = { Icon(Icons.Default.School, contentDescription = null) },
                        label = { Text("Обучение", fontSize = 11.sp) },
                        colors = NavigationBarItemDefaults.colors(
                            selectedIconColor = pal.accent,
                            selectedTextColor = pal.accent,
                            unselectedIconColor = pal.muted,
                            unselectedTextColor = pal.muted,
                            indicatorColor = pal.surface2,
                        ),
                    )
                    NavigationBarItem(
                        selected = tab == 3,
                        onClick = { tab = 3; searchOpen = false },
                        icon = { Icon(Icons.Default.Settings, contentDescription = null) },
                        label = { Text("Настройки", fontSize = 11.sp) },
                        colors = NavigationBarItemDefaults.colors(
                            selectedIconColor = pal.accent,
                            selectedTextColor = pal.accent,
                            unselectedIconColor = pal.muted,
                            unselectedTextColor = pal.muted,
                            indicatorColor = pal.surface2,
                        ),
                    )
                }
            }
        ) { pad ->
            Box(
                modifier = Modifier
                    .fillMaxSize()
                    .padding(pad)
                    .background(pal.bg)
            ) {
                if (searchOpen) {
                    SearchOverlay(
                        pal = pal,
                        onClose = { searchOpen = false },
                        onOpen = { rel ->
                            searchOpen = false
                            openRelease(rel.id)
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
                            onOpenRelease = { rel -> openRelease(rel.id) },
                            onResumeHistory = { h ->
                                val id = h.anilibertyId ?: return@HomeMobileScreen
                                openRelease(id, h.episode, h.time, h.mode)
                            },
                        )
                        1 -> LibraryMobileScreen(
                            pal = pal,
                            bookmarks = state.bookmarks,
                            downloads = offlineDownloads,
                            onOpen = { b ->
                                val id = b.anilibertyId ?: return@LibraryMobileScreen
                                openRelease(id)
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
                            onUpdateSettings = ::updateSettings,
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

@Composable
private fun HomeMobileScreen(
    pal: Palette,
    loading: Boolean,
    releases: List<AnimeRelease>,
    history: List<HistoryItem>,
    onSearchClick: () -> Unit,
    onOpenRelease: (AnimeRelease) -> Unit,
    onResumeHistory: (HistoryItem) -> Unit,
) {
    val shape = RoundedCornerShape(4.dp)

    LazyColumn(
        modifier = Modifier.fillMaxSize().background(pal.bg),
        contentPadding = PaddingValues(16.dp),
        verticalArrangement = Arrangement.spacedBy(20.dp),
    ) {
        // Top header with Search button
        item {
            Row(
                Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text("AniPlayer", color = pal.text, fontSize = 22.sp, fontWeight = FontWeight.Bold)
                Box(
                    Modifier
                        .clip(shape)
                        .background(pal.surface)
                        .border(1.dp, pal.border, shape)
                        .clickable(onClick = onSearchClick)
                        .padding(horizontal = 12.dp, vertical = 8.dp)
                ) {
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                        Icon(Icons.Default.Search, contentDescription = "Поиск", tint = pal.muted, modifier = Modifier.size(16.dp))
                        Text("Поиск", color = pal.muted, fontSize = 13.sp)
                    }
                }
            }
        }

        // Hero spotlight card
        val hero = releases.firstOrNull()
        if (hero != null) {
            item {
                Row(
                    Modifier
                        .fillMaxWidth()
                        .clip(shape)
                        .background(pal.surface)
                        .border(1.dp, pal.border, shape)
                        .clickable { onOpenRelease(hero) }
                        .padding(12.dp),
                    horizontalArrangement = Arrangement.spacedBy(12.dp),
                ) {
                    AsyncImage(
                        model = hero.posterUrl,
                        contentDescription = hero.titleRu,
                        contentScale = ContentScale.Crop,
                        modifier = Modifier.width(104.dp).height(148.dp).clip(shape),
                    )
                    Column(
                        Modifier.weight(1f).height(148.dp),
                        verticalArrangement = Arrangement.SpaceBetween,
                    ) {
                        Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                            Text(
                                hero.titleRu,
                                color = pal.text,
                                fontSize = 16.sp,
                                fontWeight = FontWeight.Bold,
                                maxLines = 2,
                                overflow = TextOverflow.Ellipsis,
                            )
                            val meta = listOfNotNull(hero.year?.toString(), hero.type).joinToString("  ")
                            if (meta.isNotEmpty()) {
                                Text(meta, color = pal.muted, fontSize = 12.sp)
                            }
                            if (hero.description.isNotBlank()) {
                                Text(
                                    hero.description,
                                    color = pal.muted,
                                    fontSize = 12.sp,
                                    maxLines = 2,
                                    overflow = TextOverflow.Ellipsis,
                                )
                            }
                        }
                        Button(
                            onClick = { onOpenRelease(hero) },
                            colors = ButtonDefaults.buttonColors(containerColor = pal.accent),
                            shape = shape,
                            contentPadding = PaddingValues(horizontal = 16.dp, vertical = 8.dp),
                        ) {
                            Text("Смотреть", color = pal.accentFg, fontSize = 13.sp, fontWeight = FontWeight.SemiBold)
                        }
                    }
                }
            }
        }

        // Continue Watching horizontal rail (from synced or local history)
        if (history.isNotEmpty()) {
            item {
                Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    Text(
                        "Продолжить просмотр",
                        color = pal.text,
                        fontSize = 16.sp,
                        fontWeight = FontWeight.SemiBold,
                    )
                    LazyRow(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                        items(history.take(12), key = { it.key }) { h ->
                            val frac = if (h.duration > 10.0) (h.time / h.duration).toFloat().coerceIn(0f, 1f) else 0f
                            Column(
                                Modifier
                                    .width(142.dp)
                                    .clip(shape)
                                    .background(pal.surface)
                                    .border(1.dp, pal.border, shape)
                                    .clickable { onResumeHistory(h) }
                            ) {
                                Box(Modifier.fillMaxWidth().height(92.dp).background(pal.surface2)) {
                                    AsyncImage(
                                        model = h.poster,
                                        contentDescription = h.title,
                                        contentScale = ContentScale.Crop,
                                        modifier = Modifier.fillMaxSize(),
                                    )
                                    if (frac > 0.01f) {
                                        Box(
                                            Modifier
                                                .align(Alignment.BottomStart)
                                                .fillMaxWidth()
                                                .height(3.dp)
                                                .background(Color.Black.copy(alpha = 0.6f))
                                        ) {
                                            Box(
                                                Modifier
                                                    .fillMaxWidth(frac)
                                                    .fillMaxHeight()
                                                    .background(pal.accent)
                                            )
                                        }
                                    }
                                }
                                Column(Modifier.padding(8.dp), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                                    Text(
                                        h.title,
                                        color = pal.text,
                                        fontSize = 12.sp,
                                        fontWeight = FontWeight.Medium,
                                        maxLines = 1,
                                        overflow = TextOverflow.Ellipsis,
                                    )
                                    Text(
                                        "Серия ${h.episode}",
                                        color = pal.muted,
                                        fontSize = 11.sp,
                                    )
                                }
                            }
                        }
                    }
                }
            }
        }

        // Latest releases 2-column grid
        item {
            Text("Новинки", color = pal.text, fontSize = 16.sp, fontWeight = FontWeight.SemiBold)
        }

        if (loading) {
            item {
                Text("Загрузка каталога...", color = pal.muted, fontSize = 13.sp)
            }
        } else {
            items(releases.drop(1).chunked(2)) { pair ->
                Row(
                    Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    pair.forEach { rel ->
                        Column(
                            Modifier
                                .weight(1f)
                                .clip(shape)
                                .background(pal.surface)
                                .border(1.dp, pal.border, shape)
                                .clickable { onOpenRelease(rel) }
                        ) {
                            AsyncImage(
                                model = rel.posterUrl,
                                contentDescription = rel.titleRu,
                                contentScale = ContentScale.Crop,
                                modifier = Modifier.fillMaxWidth().height(210.dp).background(pal.surface2),
                            )
                            Column(Modifier.padding(8.dp), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                                Text(
                                    rel.titleRu,
                                    color = pal.text,
                                    fontSize = 13.sp,
                                    fontWeight = FontWeight.Medium,
                                    maxLines = 2,
                                    overflow = TextOverflow.Ellipsis,
                                )
                                rel.year?.let {
                                    Text("$it", color = pal.mutedDim, fontSize = 11.sp)
                                }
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

    Column(Modifier.fillMaxSize().background(pal.bg).padding(16.dp)) {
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
                        .border(1.dp, if (act) pal.accent else pal.border, shape)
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
                            Text(
                                "Серия ${d.episode}   ${d.qualityLabel}   ${"%.1f".format(mb)} МБ",
                                color = pal.muted,
                                fontSize = 12.sp,
                            )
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

        LazyColumn(verticalArrangement = Arrangement.spacedBy(10.dp)) {
            items(filtered.chunked(2)) { pair ->
                Row(
                    Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    pair.forEach { b ->
                        Column(
                            Modifier
                                .weight(1f)
                                .clip(shape)
                                .background(pal.surface)
                                .border(1.dp, pal.border, shape)
                                .clickable { onOpen(b) }
                        ) {
                            AsyncImage(
                                model = b.poster,
                                contentDescription = b.title,
                                contentScale = ContentScale.Crop,
                                modifier = Modifier.fillMaxWidth().height(200.dp).background(pal.surface2),
                            )
                            Column(Modifier.padding(8.dp), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                                Text(
                                    b.title,
                                    color = pal.text,
                                    fontSize = 13.sp,
                                    fontWeight = FontWeight.Medium,
                                    maxLines = 2,
                                    overflow = TextOverflow.Ellipsis,
                                )
                                Text(bookmarkLabel(b.status), color = pal.muted, fontSize = 11.sp)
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
private fun SearchOverlay(
    pal: Palette,
    onClose: () -> Unit,
    onOpen: (AnimeRelease) -> Unit,
) {
    val scope = rememberCoroutineScope()
    val shape = RoundedCornerShape(4.dp)
    var query by remember { mutableStateOf("") }
    var results by remember { mutableStateOf<List<AnimeRelease>>(emptyList()) }

    Column(Modifier.fillMaxSize().background(pal.bg).padding(16.dp)) {
        Row(
            Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            OutlinedTextField(
                value = query,
                onValueChange = { q ->
                    query = q
                    scope.launch { results = AnimeApi.search(q) }
                },
                placeholder = { Text("Поиск аниме...") },
                singleLine = true,
                modifier = Modifier.weight(1f),
            )
            TextButton(onClick = onClose) {
                Text("Закрыть", color = pal.muted)
            }
        }
        Spacer(Modifier.height(12.dp))
        LazyColumn(verticalArrangement = Arrangement.spacedBy(8.dp)) {
            items(results, key = { it.id }) { item ->
                Row(
                    Modifier
                        .fillMaxWidth()
                        .clip(shape)
                        .background(pal.surface)
                        .border(1.dp, pal.border, shape)
                        .clickable { onOpen(item) }
                        .padding(10.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    AsyncImage(
                        model = item.posterUrl,
                        contentDescription = null,
                        contentScale = ContentScale.Crop,
                        modifier = Modifier.size(54.dp, 76.dp).clip(shape),
                    )
                    Spacer(Modifier.width(12.dp))
                    Column {
                        Text(item.titleRu, color = pal.text, fontWeight = FontWeight.SemiBold, fontSize = 14.sp)
                        if (item.titleEn != item.titleRu) {
                            Text(item.titleEn, color = pal.muted, fontSize = 12.sp)
                        }
                        item.year?.let {
                            Text("$it", color = pal.mutedDim, fontSize = 11.sp)
                        }
                    }
                }
            }
        }
    }
}
