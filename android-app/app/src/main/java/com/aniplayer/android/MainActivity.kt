package com.aniplayer.android

import android.os.Bundle
import android.speech.tts.TextToSpeech
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.lazy.items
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
import androidx.compose.ui.viewinterop.AndroidView
import androidx.media3.common.MediaItem
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.ui.PlayerView
import coil.compose.AsyncImage
import kotlinx.coroutines.launch
import java.util.Locale

private val BgDark = Color(0xFF0F1115)
private val SurfaceDark = Color(0xFF161920)
private val Surface2 = Color(0xFF1F242E)
private val BorderCol = Color(0xFF2A303D)
private val TextMain = Color(0xFFEEF1F7)
private val TextMuted = Color(0xFF929BAB)
private val Accent = Color(0xFFE5484D)
private val Success = Color(0xFF30A46C)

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

@Composable
fun AniPlayerAndroidApp(onSpeak: (String, String) -> Unit) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()

    var tab by remember { mutableIntStateOf(0) }
    var state by remember { mutableStateOf(LanSyncManager.loadLocalState(context)) }
    var latest by remember { mutableStateOf<List<AnimeRelease>>(emptyList()) }
    var activeRelease by remember { mutableStateOf<AnimeRelease?>(null) }
    var activeEpisode by remember { mutableStateOf<EpisodeStream?>(null) }
    var statusMsg by remember { mutableStateOf<String?>(null) }

    LaunchedEffect(Unit) {
        latest = AnimeApi.fetchLatest()
    }

    MaterialTheme(
        colorScheme = darkColorScheme(
            background = BgDark,
            surface = SurfaceDark,
            primary = Accent,
            onBackground = TextMain,
            onSurface = TextMain,
        )
    ) {
        if (activeRelease != null) {
            WatchScreen(
                release = activeRelease!!,
                episode = activeEpisode,
                onSelectEpisode = { ep ->
                    activeEpisode = ep
                    val now = System.currentTimeMillis()
                    val key = "anilib:${activeRelease!!.id}"
                    val updated = HistoryItem(
                        key = key,
                        anilibertyId = activeRelease!!.id,
                        titleRu = activeRelease!!.titleRu,
                        titleEn = activeRelease!!.titleEn,
                        title = activeRelease!!.titleRu,
                        poster = activeRelease!!.posterUrl,
                        episode = ep.number,
                        mode = "ru_dub",
                        updatedAt = now,
                    )
                    val nextHist = listOf(updated) + state.history.filterNot { it.key == key }
                    state = state.copy(history = nextHist.take(200))
                    LanSyncManager.saveLocalState(context, state)
                },
                onBack = {
                    activeRelease = null
                    activeEpisode = null
                }
            )
            return@MaterialTheme
        }

        Scaffold(
            containerColor = BgDark,
            bottomBar = {
                NavigationBar(containerColor = SurfaceDark) {
                    NavigationBarItem(
                        selected = tab == 0,
                        onClick = { tab = 0 },
                        icon = { Icon(Icons.Default.Home, contentDescription = null) },
                        label = { Text("Главная") }
                    )
                    NavigationBarItem(
                        selected = tab == 1,
                        onClick = { tab = 1 },
                        icon = { Icon(Icons.Default.Search, contentDescription = null) },
                        label = { Text("Поиск") }
                    )
                    NavigationBarItem(
                        selected = tab == 2,
                        onClick = { tab = 2 },
                        icon = { Icon(Icons.Default.School, contentDescription = null) },
                        label = { Text("Обучение") }
                    )
                    NavigationBarItem(
                        selected = tab == 3,
                        onClick = { tab = 3 },
                        icon = { Icon(Icons.Default.Sync, contentDescription = null) },
                        label = { Text("Синхр.") }
                    )
                    NavigationBarItem(
                        selected = tab == 4,
                        onClick = { tab = 4 },
                        icon = { Icon(Icons.Default.Settings, contentDescription = null) },
                        label = { Text("Настройки") }
                    )
                }
            }
        ) { pad ->
            Box(
                modifier = Modifier
                    .fillMaxSize()
                    .padding(pad)
                    .background(BgDark)
            ) {
                when (tab) {
                    0 -> HomeGridScreen(
                        releases = latest,
                        history = state.history,
                        onOpen = { rel ->
                            scope.launch {
                                val full = AnimeApi.fetchReleaseDetails(rel.id) ?: rel
                                activeRelease = full
                                activeEpisode = full.episodes.firstOrNull()
                            }
                        }
                    )
                    1 -> SearchScreen(
                        onOpen = { rel ->
                            scope.launch {
                                val full = AnimeApi.fetchReleaseDetails(rel.id) ?: rel
                                activeRelease = full
                                activeEpisode = full.episodes.firstOrNull()
                            }
                        }
                    )
                    2 -> VocabMobileScreen(
                        vocab = state.vocab,
                        onSpeak = onSpeak,
                        onUpdateVocab = { updated ->
                            state = state.copy(vocab = updated)
                            LanSyncManager.saveLocalState(context, state)
                        }
                    )
                    3 -> LanSyncScreen(
                        state = state,
                        statusMsg = statusMsg,
                        onSynced = { merged, msg ->
                            state = merged
                            statusMsg = msg
                        }
                    )
                    4 -> SettingsScreen()
                }
            }
        }
    }
}

@Composable
private fun HomeGridScreen(
    releases: List<AnimeRelease>,
    history: List<HistoryItem>,
    onOpen: (AnimeRelease) -> Unit,
) {
    Column(Modifier.fillMaxSize().padding(14.dp)) {
        Text("AniPlayer", color = TextMain, fontSize = 22.sp, fontWeight = FontWeight.Bold)
        if (history.isNotEmpty()) {
            Spacer(Modifier.height(8.dp))
            Text(
                "Последнее: ${history.first().title}, серия ${history.first().episode}",
                color = TextMuted,
                fontSize = 13.sp,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
        Spacer(Modifier.height(12.dp))
        LazyVerticalGrid(
            columns = GridCells.Adaptive(148.dp),
            horizontalArrangement = Arrangement.spacedBy(10.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            items(releases) { item ->
                Column(
                    Modifier
                        .clip(RoundedCornerShape(4.dp))
                        .background(SurfaceDark)
                        .border(1.dp, BorderCol, RoundedCornerShape(4.dp))
                        .clickable { onOpen(item) }
                ) {
                    AsyncImage(
                        model = item.posterUrl,
                        contentDescription = item.titleRu,
                        contentScale = ContentScale.Crop,
                        modifier = Modifier.fillMaxWidth().height(200.dp),
                    )
                    Text(
                        item.titleRu,
                        color = TextMain,
                        fontSize = 13.sp,
                        fontWeight = FontWeight.Medium,
                        maxLines = 2,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.padding(8.dp),
                    )
                }
            }
        }
    }
}

@Composable
private fun SearchScreen(onOpen: (AnimeRelease) -> Unit) {
    val scope = rememberCoroutineScope()
    var query by remember { mutableStateOf("") }
    var results by remember { mutableStateOf<List<AnimeRelease>>(emptyList()) }

    Column(Modifier.fillMaxSize().padding(14.dp)) {
        OutlinedTextField(
            value = query,
            onValueChange = { q ->
                query = q
                scope.launch { results = AnimeApi.search(q) }
            },
            placeholder = { Text("Поиск аниме...") },
            singleLine = true,
            modifier = Modifier.fillMaxWidth(),
        )
        Spacer(Modifier.height(12.dp))
        LazyColumn(verticalArrangement = Arrangement.spacedBy(8.dp)) {
            items(results) { item ->
                Row(
                    Modifier
                        .fillMaxWidth()
                        .clip(RoundedCornerShape(4.dp))
                        .background(SurfaceDark)
                        .border(1.dp, BorderCol, RoundedCornerShape(4.dp))
                        .clickable { onOpen(item) }
                        .padding(10.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    AsyncImage(
                        model = item.posterUrl,
                        contentDescription = null,
                        contentScale = ContentScale.Crop,
                        modifier = Modifier.size(54.dp, 76.dp).clip(RoundedCornerShape(4.dp)),
                    )
                    Spacer(Modifier.width(12.dp))
                    Column {
                        Text(item.titleRu, color = TextMain, fontWeight = FontWeight.SemiBold)
                        Text(item.titleEn, color = TextMuted, fontSize = 12.sp)
                    }
                }
            }
        }
    }
}

@Composable
private fun VocabMobileScreen(
    vocab: List<VocabWord>,
    onSpeak: (String, String) -> Unit,
    onUpdateVocab: (List<VocabWord>) -> Unit,
) {
    var langScope by remember { mutableIntStateOf(0) } // 0 = EN, 1 = JP only
    var idx by remember { mutableIntStateOf(0) }
    var revealed by remember { mutableStateOf(false) }

    val enCount = vocab.count { it.lang != "ja" }
    val jaCount = vocab.count { it.lang == "ja" }
    val scoped = remember(vocab, langScope) {
        vocab.filter { if (langScope == 1) it.lang == "ja" else it.lang != "ja" }
            .sortedBy { it.dueAt }
    }

    Column(Modifier.fillMaxSize().padding(16.dp)) {
        Text("Обучение", color = TextMain, fontSize = 22.sp, fontWeight = FontWeight.Bold)
        Spacer(Modifier.height(12.dp))
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            FilterChip(
                selected = langScope == 0,
                onClick = { langScope = 0; idx = 0; revealed = false },
                label = { Text("Английский ($enCount)") }
            )
            FilterChip(
                selected = langScope == 1,
                onClick = { langScope = 1; idx = 0; revealed = false },
                label = { Text("Японский ($jaCount)") }
            )
        }
        Spacer(Modifier.height(16.dp))

        if (scoped.isEmpty()) {
            Box(
                Modifier
                    .fillMaxWidth()
                    .clip(RoundedCornerShape(4.dp))
                    .background(SurfaceDark)
                    .padding(24.dp)
            ) {
                Text(
                    "Нет слов для выбранного языка. Синхронизируйтесь с ПК во вкладке «Синхр.».",
                    color = TextMuted,
                )
            }
            return
        }

        val current = scoped[idx % scoped.size]
        Column(
            Modifier
                .fillMaxWidth()
                .clip(RoundedCornerShape(4.dp))
                .background(SurfaceDark)
                .border(1.dp, BorderCol, RoundedCornerShape(4.dp))
                .padding(20.dp)
        ) {
            Row(
                Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    if (current.animeTitle.isNotBlank()) "${current.animeTitle}, серия ${current.episode}" else current.lang.uppercase(),
                    color = TextMuted,
                    fontSize = 12.sp,
                )
                IconButton(onClick = { onSpeak(current.word, current.lang) }) {
                    Icon(Icons.Default.VolumeUp, contentDescription = "Произнести", tint = TextMain)
                }
            }
            Spacer(Modifier.height(12.dp))
            Text(current.word, color = TextMain, fontSize = 30.sp, fontWeight = FontWeight.Bold)
            if (current.context.isNotBlank()) {
                Spacer(Modifier.height(8.dp))
                Text(current.context, color = TextMuted, fontSize = 14.sp)
            }
            Spacer(Modifier.height(20.dp))

            if (!revealed) {
                Button(
                    onClick = {
                        revealed = true
                        onSpeak(current.word, current.lang)
                    },
                    shape = RoundedCornerShape(4.dp),
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Text("Показать перевод")
                }
            } else {
                HorizontalDivider(color = BorderCol)
                Spacer(Modifier.height(12.dp))
                Text(
                    current.translation.ifBlank { "Нет перевода" },
                    color = TextMain,
                    fontSize = 20.sp,
                    fontWeight = FontWeight.SemiBold,
                )
                if (current.contextTranslation.isNotBlank()) {
                    Spacer(Modifier.height(6.dp))
                    Text(current.contextTranslation, color = TextMuted, fontSize = 13.sp)
                }
                Spacer(Modifier.height(18.dp))
                Row(
                    Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    OutlinedButton(
                        onClick = {
                            val now = System.currentTimeMillis()
                            val next = vocab.map {
                                if (it.key == current.key) it.copy(
                                    wrong = it.wrong + 1,
                                    level = (it.level - 1).coerceAtLeast(0),
                                    dueAt = now + 10 * 60_000L,
                                    lastSeenAt = now,
                                ) else it
                            }
                            onUpdateVocab(next)
                            idx++
                            revealed = false
                        },
                        shape = RoundedCornerShape(4.dp),
                        modifier = Modifier.weight(1f),
                    ) { Text("Снова") }
                    Button(
                        onClick = {
                            val now = System.currentTimeMillis()
                            val next = vocab.map {
                                if (it.key == current.key) it.copy(
                                    correct = it.correct + 1,
                                    level = (it.level + 1).coerceAtMost(5),
                                    dueAt = now + (it.level + 1).coerceAtLeast(1) * 86_400_000L,
                                    lastSeenAt = now,
                                ) else it
                            }
                            onUpdateVocab(next)
                            idx++
                            revealed = false
                        },
                        colors = ButtonDefaults.buttonColors(containerColor = Success),
                        shape = RoundedCornerShape(4.dp),
                        modifier = Modifier.weight(1f),
                    ) { Text("Хорошо") }
                }
            }
        }
    }
}

@Composable
private fun LanSyncScreen(
    state: SyncPayload,
    statusMsg: String?,
    onSynced: (SyncPayload, String) -> Unit,
) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var peers by remember { mutableStateOf<List<PeerInfo>>(emptyList()) }
    var scanning by remember { mutableStateOf(false) }
    var manualUrl by remember { mutableStateOf("") }

    Column(Modifier.fillMaxSize().padding(16.dp)) {
        Text("Синхронизация по Wi-Fi", color = TextMain, fontSize = 22.sp, fontWeight = FontWeight.Bold)
        Spacer(Modifier.height(8.dp))
        Text(
            "Слов: ${state.vocab.size}   История: ${state.history.size}   Закладки: ${state.bookmarks.size}",
            color = TextMuted,
            fontSize = 13.sp,
        )
        Spacer(Modifier.height(14.dp))
        Button(
            onClick = {
                scanning = true
                scope.launch {
                    peers = LanSyncManager.discoverPeers()
                    scanning = false
                }
            },
            enabled = !scanning,
            shape = RoundedCornerShape(4.dp),
        ) {
            Text(if (scanning) "Поиск ПК в сети..." else "Найти ПК в локальной сети")
        }

        if (statusMsg != null) {
            Spacer(Modifier.height(10.dp))
            Text(statusMsg, color = Success, fontSize = 13.sp)
        }

        Spacer(Modifier.height(14.dp))
        peers.forEach { p ->
            Row(
                Modifier
                    .fillMaxWidth()
                    .padding(vertical = 4.dp)
                    .clip(RoundedCornerShape(4.dp))
                    .background(SurfaceDark)
                    .border(1.dp, BorderCol, RoundedCornerShape(4.dp))
                    .padding(12.dp),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Column {
                    Text(p.deviceName, color = TextMain, fontWeight = FontWeight.SemiBold)
                    Text("${p.ip}:${p.port}", color = TextMuted, fontSize = 12.sp)
                }
                Button(
                    onClick = {
                        scope.launch {
                            val res = LanSyncManager.syncWithPeer(
                                context,
                                "http://${p.ip}:${p.port}",
                                state,
                            )
                            res.onSuccess { merged ->
                                onSynced(merged, "Синхронизировано с ${p.deviceName}")
                            }.onFailure { err ->
                                onSynced(state, "Ошибка: ${err.message}")
                            }
                        }
                    },
                    shape = RoundedCornerShape(4.dp),
                ) { Text("Синхр.") }
            }
        }

        Spacer(Modifier.height(18.dp))
        OutlinedTextField(
            value = manualUrl,
            onValueChange = { manualUrl = it },
            placeholder = { Text("http://192.168.1.x:47778") },
            singleLine = true,
            modifier = Modifier.fillMaxWidth(),
        )
        Spacer(Modifier.height(8.dp))
        OutlinedButton(
            onClick = {
                if (manualUrl.isNotBlank()) {
                    scope.launch {
                        val res = LanSyncManager.syncWithPeer(context, manualUrl, state)
                        res.onSuccess { merged ->
                            onSynced(merged, "Синхронизация завершена")
                        }.onFailure { err ->
                            onSynced(state, "Ошибка: ${err.message}")
                        }
                    }
                }
            },
            shape = RoundedCornerShape(4.dp),
        ) { Text("Подключить вручную") }
    }
}

@Composable
private fun WatchScreen(
    release: AnimeRelease,
    episode: EpisodeStream?,
    onSelectEpisode: (EpisodeStream) -> Unit,
    onBack: () -> Unit,
) {
    val context = LocalContext.current
    val player = remember { ExoPlayer.Builder(context).build() }

    LaunchedEffect(episode?.bestUrl()) {
        val url = episode?.bestUrl() ?: return@LaunchedEffect
        player.setMediaItem(MediaItem.fromUri(url))
        player.prepare()
        player.playWhenReady = true
    }

    DisposableEffect(Unit) {
        onDispose { player.release() }
    }

    Column(Modifier.fillMaxSize().background(BgDark)) {
        Row(
            Modifier.fillMaxWidth().padding(8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            IconButton(onClick = onBack) {
                Icon(Icons.Default.ArrowBack, contentDescription = "Назад", tint = TextMain)
            }
            Text(
                release.titleRu,
                color = TextMain,
                fontWeight = FontWeight.SemiBold,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
        AndroidView(
            factory = { ctx -> PlayerView(ctx).apply { this.player = player } },
            modifier = Modifier.fillMaxWidth().aspectRatio(16f / 9f),
        )
        Spacer(Modifier.height(12.dp))
        Text(
            "Серии (${release.episodes.size})",
            color = TextMain,
            fontWeight = FontWeight.Bold,
            modifier = Modifier.padding(horizontal = 14.dp),
        )
        val activeModel = remember { WhisperModelManager.activeDownloadedModel(context) }
        Text(
            if (activeModel != null) {
                "ИИ-субтитры на устройстве: ${activeModel.name}"
            } else {
                "ИИ-субтитры: скачайте модель Whisper в Настройках"
            },
            color = TextMuted,
            fontSize = 12.sp,
            modifier = Modifier.padding(horizontal = 14.dp, vertical = 4.dp),
        )
        Spacer(Modifier.height(8.dp))
        LazyVerticalGrid(
            columns = GridCells.Adaptive(72.dp),
            contentPadding = PaddingValues(14.dp),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            items(release.episodes) { ep ->
                val active = ep.number == episode?.number
                Box(
                    contentAlignment = Alignment.Center,
                    modifier = Modifier
                        .height(42.dp)
                        .clip(RoundedCornerShape(4.dp))
                        .background(if (active) Accent else Surface2)
                        .clickable { onSelectEpisode(ep) }
                ) {
                    Text(
                        "${ep.number}",
                        color = if (active) Color.White else TextMain,
                        fontWeight = FontWeight.Medium,
                    )
                }
            }
        }
    }
}

@Composable
private fun SettingsScreen() {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()

    var activeModelId by remember { mutableStateOf(WhisperModelManager.getActiveModelId(context)) }
    var asrLang by remember { mutableStateOf(WhisperModelManager.getAsrLang(context)) }
    var refreshTick by remember { mutableIntStateOf(0) }
    var downloadingId by remember { mutableStateOf<String?>(null) }
    var downloadProgress by remember { mutableFloatStateOf(0f) }
    var statusText by remember { mutableStateOf<String?>(null) }

    LazyColumn(
        modifier = Modifier.fillMaxSize().padding(16.dp),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        item {
            Text("Настройки", color = TextMain, fontSize = 22.sp, fontWeight = FontWeight.Bold)
            Spacer(Modifier.height(4.dp))
            Text(
                if (WhisperNative.isLoaded) {
                    "Движок whisper.cpp готов (локально на телефоне)"
                } else {
                    "Нативная библиотека whisper.cpp будет активна в релизной сборке APK"
                },
                color = if (WhisperNative.isLoaded) Success else TextMuted,
                fontSize = 12.sp,
            )
            Spacer(Modifier.height(12.dp))
            Text("Язык распознавания речи", color = TextMain, fontWeight = FontWeight.SemiBold, fontSize = 14.sp)
            Spacer(Modifier.height(6.dp))
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                listOf("auto" to "Авто", "en" to "EN", "ja" to "JP", "ru" to "RU").forEach { (code, lbl) ->
                    FilterChip(
                        selected = asrLang == code,
                        onClick = {
                            asrLang = code
                            WhisperModelManager.setAsrLang(context, code)
                        },
                        label = { Text(lbl) },
                    )
                }
            }
            Spacer(Modifier.height(14.dp))
            Text("Модели Whisper (на устройстве)", color = TextMain, fontWeight = FontWeight.SemiBold, fontSize = 15.sp)
            if (statusText != null) {
                Spacer(Modifier.height(6.dp))
                Text(statusText!!, color = Success, fontSize = 12.sp)
            }
        }

        items(WhisperModelManager.MODELS, key = { "${it.id}_$refreshTick" }) { spec ->
            val downloaded = WhisperModelManager.isDownloaded(context, spec)
            val isActive = downloaded && activeModelId == spec.id
            val isDownloading = downloadingId == spec.id

            Column(
                Modifier
                    .fillMaxWidth()
                    .clip(RoundedCornerShape(4.dp))
                    .background(SurfaceDark)
                    .border(
                        1.dp,
                        if (isActive) Accent else BorderCol,
                        RoundedCornerShape(4.dp),
                    )
                    .padding(14.dp)
            ) {
                Row(
                    Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Column(Modifier.weight(1f)) {
                        Text(spec.name, color = TextMain, fontWeight = FontWeight.SemiBold, fontSize = 15.sp)
                        Text("${spec.sizeMb} МБ", color = TextMuted, fontSize = 12.sp)
                    }
                    if (isActive) {
                        Text("Активна", color = Success, fontWeight = FontWeight.SemiBold, fontSize = 12.sp)
                    }
                }
                Spacer(Modifier.height(4.dp))
                Text(spec.note, color = TextMuted, fontSize = 12.sp)

                if (isDownloading) {
                    Spacer(Modifier.height(10.dp))
                    LinearProgressIndicator(
                        progress = { downloadProgress },
                        modifier = Modifier.fillMaxWidth(),
                        color = Accent,
                        trackColor = Surface2,
                    )
                    Spacer(Modifier.height(4.dp))
                    Text(
                        "Скачивание: ${(downloadProgress * 100).toInt()}%",
                        color = TextMuted,
                        fontSize = 12.sp,
                    )
                } else {
                    Spacer(Modifier.height(10.dp))
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        if (!downloaded) {
                            Button(
                                onClick = {
                                    if (downloadingId != null) return@Button
                                    downloadingId = spec.id
                                    downloadProgress = 0f
                                    statusText = null
                                    scope.launch {
                                        val res = WhisperModelManager.downloadModel(context, spec) { p ->
                                            downloadProgress = p
                                        }
                                        downloadingId = null
                                        res.onSuccess {
                                            activeModelId = spec.id
                                            refreshTick++
                                            statusText = "Модель ${spec.name} скачана и выбрана"
                                        }.onFailure { err ->
                                            statusText = "Ошибка загрузки: ${err.message}"
                                        }
                                    }
                                },
                                enabled = downloadingId == null,
                                shape = RoundedCornerShape(4.dp),
                            ) {
                                Text("Скачать (${spec.sizeMb} МБ)")
                            }
                        } else {
                            if (!isActive) {
                                Button(
                                    onClick = {
                                        WhisperModelManager.setActiveModelId(context, spec.id)
                                        activeModelId = spec.id
                                        statusText = "Выбрана модель ${spec.name}"
                                    },
                                    shape = RoundedCornerShape(4.dp),
                                ) { Text("Выбрать") }
                            }
                            OutlinedButton(
                                onClick = {
                                    WhisperModelManager.deleteModel(context, spec)
                                    refreshTick++
                                    statusText = "Модель ${spec.name} удалена"
                                },
                                shape = RoundedCornerShape(4.dp),
                            ) { Text("Удалить") }
                        }
                    }
                }
            }
        }
    }
}
