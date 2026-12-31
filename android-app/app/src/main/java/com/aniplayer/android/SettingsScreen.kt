package com.aniplayer.android

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.launch

@OptIn(ExperimentalLayoutApi::class)
@Composable
fun SettingsScreen(
    pal: Palette,
    settings: MobileSettings,
    onUpdateSettings: (MobileSettings) -> Unit,
    syncState: SyncPayload,
    onSynced: (SyncPayload, String) -> Unit,
) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val shape = RoundedCornerShape(14.dp)
    val chipShape = RoundedCornerShape(10.dp)

    var section by remember { mutableIntStateOf(0) } // 0 = Оформление, 1 = Плеер, 2 = Whisper, 3 = Синхронизация

    // ENG proxy live health state (debounced to avoid hammering network on every keystroke)
    var proxyStatus by remember { mutableStateOf<ProxyCheckResult?>(null) }
    var proxyChecking by remember { mutableStateOf(false) }
    LaunchedEffect(settings.engProxyUrl) {
        if (settings.engProxyUrl.isNotBlank()) {
            kotlinx.coroutines.delay(550)
            proxyChecking = true
            try {
                proxyStatus = EngProxyApi.checkHealth(settings.engProxyUrl)
            } finally {
                proxyChecking = false
            }
        } else {
            proxyChecking = false
            proxyStatus = null
        }
    }

    // Whisper states (backed by process-wide Foreground Service StateFlow — never lost on tab switch or minimize!)
    val dlState by WhisperModelManager.downloadState.collectAsState()
    LaunchedEffect(Unit) { WhisperModelManager.refreshDownloadedIds(context) }
    var activeModelId by remember(dlState.version) {
        mutableStateOf(WhisperModelManager.getActiveModelId(context))
    }
    var asrLang by remember { mutableStateOf(WhisperModelManager.getAsrLang(context)) }
    var localWhisperMsg by remember { mutableStateOf<String?>(null) }

    // LAN Sync & Integrations states (hoisted out of LazyColumn items so scroll never wipes them)
    var peers by remember { mutableStateOf<List<PeerInfo>>(emptyList()) }
    var scanning by remember { mutableStateOf(false) }
    var manualUrl by remember { mutableStateOf("") }
    var syncNotice by remember { mutableStateOf<Pair<Boolean, String>?>(null) } // isError to msg
    var alStatus by remember { mutableStateOf<String?>(null) }
    var shStatus by remember { mutableStateOf<String?>(null) }

    val config = androidx.compose.ui.platform.LocalConfiguration.current
    val themeCols = when {
        config.screenWidthDp >= 840 -> 4
        config.screenWidthDp >= 520 -> 3
        else -> 2
    }
    val navBottomPad = WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()

    Column(
        Modifier
            .fillMaxSize()
            .statusBarsPadding()
            .imePadding()
            .padding(start = 16.dp, end = 16.dp, top = 16.dp)
    ) {
        Row(
            Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Box(Modifier.width(3.dp).height(19.dp).background(pal.accent))
                Text("Настройки", color = pal.text, fontSize = 20.sp, fontWeight = FontWeight.Bold)
            }
            if (proxyStatus?.ok == true) {
                Box(
                    Modifier
                        .clip(chipShape)
                        .background(pal.success.copy(alpha = 0.14f))
                        .border(1.dp, pal.success.copy(alpha = 0.45f), chipShape)
                        .padding(horizontal = 8.dp, vertical = 3.dp)
                ) {
                    Text("● Работает по прокси", color = pal.success, fontSize = 11.sp, fontWeight = FontWeight.SemiBold)
                }
            }
        }
        Spacer(Modifier.height(12.dp))

        // Clean section switcher
        FlowRow(
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            listOf("Темы", "Плеер и сабы", "Whisper", "Wi-Fi синхр.").forEachIndexed { idx, lbl ->
                val act = section == idx
                Box(
                    Modifier
                        .clip(shape)
                        .background(if (act) pal.accent else pal.surface2)
                        .border(1.dp, if (act) pal.accent else pal.border, shape)
                        .clickable { section = idx }
                        .padding(horizontal = 12.dp, vertical = 8.dp)
                ) {
                    Text(
                        lbl,
                        color = if (act) pal.accentFg else pal.text,
                        fontSize = 13.sp,
                        fontWeight = FontWeight.Medium,
                    )
                }
            }
        }

        Spacer(Modifier.height(16.dp))

        when (section) {
            // 1. Themes (all 12 PC themes — SoundCloud Visual style with glowing color swatch circles)
            0 -> {
                LazyColumn(
                    verticalArrangement = Arrangement.spacedBy(10.dp),
                    contentPadding = PaddingValues(bottom = 116.dp + navBottomPad),
                ) {
                    items(AppTheme.entries.chunked(themeCols)) { row ->
                        Row(
                            Modifier.fillMaxWidth(),
                            horizontalArrangement = Arrangement.spacedBy(10.dp),
                        ) {
                            row.forEach { t ->
                                val preview = Palette.forTheme(t)
                                val active = settings.theme == t
                                Column(
                                    Modifier
                                        .weight(1f)
                                        .pressScale { onUpdateSettings(settings.copy(theme = t)) }
                                        .glassSurface(
                                            pal = preview,
                                            shape = shape,
                                            alpha = 0.88f,
                                            accentGlow = active,
                                        )
                                        .padding(12.dp),
                                    verticalArrangement = Arrangement.spacedBy(8.dp),
                                ) {
                                    Row(
                                        Modifier.fillMaxWidth(),
                                        horizontalArrangement = Arrangement.SpaceBetween,
                                        verticalAlignment = Alignment.CenterVertically,
                                    ) {
                                        Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                                            Box(
                                                Modifier
                                                    .size(16.dp)
                                                    .clip(androidx.compose.foundation.shape.CircleShape)
                                                    .background(preview.accent)
                                            )
                                            Box(
                                                Modifier
                                                    .size(16.dp)
                                                    .clip(androidx.compose.foundation.shape.CircleShape)
                                                    .background(preview.bg)
                                                    .border(1.dp, preview.borderStrong, androidx.compose.foundation.shape.CircleShape)
                                            )
                                        }
                                        if (active) {
                                            Text("Активна", color = preview.accent, fontSize = 10.5.sp, fontWeight = FontWeight.Bold)
                                        }
                                    }
                                    Text(
                                        t.label,
                                        color = preview.text,
                                        fontSize = 13.5.sp,
                                        fontWeight = FontWeight.SemiBold,
                                        maxLines = 1,
                                        overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis,
                                    )
                                }
                            }
                            repeat((themeCols - row.size).coerceAtLeast(0)) { Spacer(Modifier.weight(1f)) }
                        }
                    }
                }
            }

            // 2. Player & Subtitles settings
            1 -> {
                LazyColumn(
                    verticalArrangement = Arrangement.spacedBy(12.dp),
                    contentPadding = PaddingValues(bottom = 116.dp + navBottomPad),
                ) {
                    item {
                        Column(
                            Modifier
                                .fillMaxWidth()
                                .clip(shape)
                                .background(pal.surface)
                                .border(1.dp, pal.border, shape)
                                .padding(14.dp),
                            verticalArrangement = Arrangement.spacedBy(12.dp),
                        ) {
                            Text("Озвучка по умолчанию", color = pal.text, fontWeight = FontWeight.SemiBold, fontSize = 14.sp)
                            FlowRow(
                                horizontalArrangement = Arrangement.spacedBy(8.dp),
                                verticalArrangement = Arrangement.spacedBy(8.dp),
                            ) {
                                listOf(
                                    "ru_dub" to "RU Дубляж",
                                    "eng_dub" to "ENG Dub",
                                    "eng_sub" to "Оригинал",
                                ).forEach { (id, lbl) ->
                                    val act = settings.defaultMode == id
                                    Box(
                                        Modifier
                                            .clip(shape)
                                            .background(if (act) pal.accent else pal.surface2)
                                            .clickable { onUpdateSettings(settings.copy(defaultMode = id)) }
                                            .padding(horizontal = 10.dp, vertical = 8.dp)
                                    ) {
                                        Text(lbl, color = if (act) pal.accentFg else pal.text, fontSize = 12.sp)
                                    }
                                }
                            }

                            HorizontalDivider(color = pal.border)

                            Row(
                                Modifier.fillMaxWidth(),
                                horizontalArrangement = Arrangement.SpaceBetween,
                                verticalAlignment = Alignment.CenterVertically,
                            ) {
                                Text(
                                    "Автопереход к следующей серии",
                                    color = pal.text,
                                    fontSize = 14.sp,
                                    modifier = Modifier.weight(1f).padding(end = 8.dp),
                                )
                                Switch(
                                    checked = settings.autoNext,
                                    onCheckedChange = { onUpdateSettings(settings.copy(autoNext = it)) },
                                )
                            }

                            Row(
                                Modifier.fillMaxWidth(),
                                horizontalArrangement = Arrangement.SpaceBetween,
                                verticalAlignment = Alignment.CenterVertically,
                            ) {
                                Text(
                                    "Автопропуск OP и ED",
                                    color = pal.text,
                                    fontSize = 14.sp,
                                    modifier = Modifier.weight(1f).padding(end = 8.dp),
                                )
                                Switch(
                                    checked = settings.autoSkipOpEd,
                                    onCheckedChange = { onUpdateSettings(settings.copy(autoSkipOpEd = it)) },
                                )
                            }

                            Row(
                                Modifier.fillMaxWidth(),
                                horizontalArrangement = Arrangement.SpaceBetween,
                                verticalAlignment = Alignment.CenterVertically,
                            ) {
                                Column(Modifier.weight(1f).padding(end = 8.dp)) {
                                    Text("Субтитры ИИ (Whisper) заранее", color = pal.text, fontSize = 14.sp)
                                    Text(
                                        "Автоматически выбирать дорожку Whisper при открытии серии",
                                        color = pal.muted,
                                        fontSize = 12.sp,
                                    )
                                }
                                Switch(
                                    checked = settings.preferAiSubtitles,
                                    onCheckedChange = { onUpdateSettings(settings.copy(preferAiSubtitles = it)) },
                                )
                            }

                            HorizontalDivider(color = pal.border)

                            Column {
                                Text(
                                    "Размер субтитров: ${settings.subFontSizeSp.toInt()} sp",
                                    color = pal.text,
                                    fontSize = 14.sp,
                                )
                                Slider(
                                    value = settings.subFontSizeSp,
                                    onValueChange = { onUpdateSettings(settings.copy(subFontSizeSp = it)) },
                                    valueRange = 14f..30f,
                                )
                            }

                            HorizontalDivider(color = pal.border)

                            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                                Row(
                                    Modifier.fillMaxWidth(),
                                    horizontalArrangement = Arrangement.SpaceBetween,
                                    verticalAlignment = Alignment.CenterVertically,
                                ) {
                                    Text(
                                        "Резервный ENG Dub прокси",
                                        color = pal.text,
                                        fontWeight = FontWeight.SemiBold,
                                        fontSize = 14.sp,
                                        modifier = Modifier.weight(1f).padding(end = 8.dp),
                                    )
                                    val st = proxyStatus
                                    val badgeColor = when {
                                        proxyChecking -> pal.warning
                                        st?.ok == true -> pal.success
                                        settings.engProxyUrl.isNotBlank() && st != null -> pal.badRed
                                        else -> pal.muted
                                    }
                                    val badgeText = when {
                                        proxyChecking -> "Проверка..."
                                        st?.ok == true -> "● Работает по прокси"
                                        settings.engProxyUrl.isNotBlank() && st != null -> "● Недоступен"
                                        else -> "Прямой режим"
                                    }
                                    Box(
                                        Modifier
                                            .clip(chipShape)
                                            .background(badgeColor.copy(alpha = 0.14f))
                                            .border(1.dp, badgeColor.copy(alpha = 0.4f), chipShape)
                                            .padding(horizontal = 8.dp, vertical = 3.dp)
                                    ) {
                                        Text(badgeText, color = badgeColor, fontSize = 11.sp, fontWeight = FontWeight.SemiBold)
                                    }
                                }
                                proxyStatus?.let { st ->
                                    Text(
                                        st.message,
                                        color = if (st.ok) pal.success else pal.badRed,
                                        fontSize = 12.sp,
                                    )
                                } ?: Text(
                                    "Поддерживаются Anivexa, HiAnime/AniWatch, Kuhi и AllAnime прокси (можно несколько URL через запятую)",
                                    color = pal.muted,
                                    fontSize = 12.sp,
                                )
                                OutlinedTextField(
                                    value = settings.engProxyUrl,
                                    onValueChange = { onUpdateSettings(settings.copy(engProxyUrl = it)) },
                                    placeholder = { Text("http://192.168.1.x:4044, https://hianime.vercel.app") },
                                    singleLine = true,
                                    modifier = Modifier.fillMaxWidth(),
                                )
                                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                                    Button(
                                        onClick = {
                                            scope.launch {
                                                proxyChecking = true
                                                proxyStatus = EngProxyApi.checkHealth(settings.engProxyUrl)
                                                proxyChecking = false
                                            }
                                        },
                                        enabled = !proxyChecking && settings.engProxyUrl.isNotBlank(),
                                        colors = ButtonDefaults.buttonColors(containerColor = pal.accent),
                                        shape = chipShape,
                                    ) {
                                        Text("Проверить", color = pal.accentFg, fontSize = 12.sp)
                                    }
                                    OutlinedButton(
                                        onClick = {
                                            scope.launch {
                                                proxyChecking = true
                                                val foundPeers = LanSyncManager.discoverPeers()
                                                val hosts = (foundPeers.map { it.ip } + "10.0.2.2").distinct()
                                                val candidates = buildList {
                                                    for (h in hosts) {
                                                        for (port in EngProxyApi.COMMON_PORTS) {
                                                            add("http://$h:$port")
                                                        }
                                                    }
                                                }
                                                val hits = mutableListOf<String>()
                                                for (cand in candidates) {
                                                    val res = EngProxyApi.checkHealth(cand)
                                                    if (res.ok) hits.add(cand)
                                                }
                                                if (hits.isNotEmpty()) {
                                                    val joined = hits.joinToString(", ")
                                                    onUpdateSettings(settings.copy(engProxyUrl = joined))
                                                } else {
                                                    proxyStatus = ProxyCheckResult(
                                                        false,
                                                        "Прокси в Wi-Fi не найден (порты 4044/3030/3000/4000/8000)",
                                                    )
                                                }
                                                proxyChecking = false
                                            }
                                        },
                                        enabled = !proxyChecking,
                                        shape = chipShape,
                                    ) {
                                        Text("Найти в Wi-Fi", color = pal.text, fontSize = 12.sp)
                                    }
                                }
                            }
                        }
                    }
                }
            }

            // 3. Whisper on-device models
            2 -> {
                LazyColumn(
                    verticalArrangement = Arrangement.spacedBy(10.dp),
                    contentPadding = PaddingValues(bottom = 116.dp + navBottomPad),
                ) {
                    item {
                        Text(
                            if (WhisperNative.isLoaded) {
                                "Движок whisper.cpp активен на устройстве"
                            } else {
                                "Движок whisper.cpp загрузится в сборке с NDK"
                            },
                            color = if (WhisperNative.isLoaded) pal.success else pal.muted,
                            fontSize = 12.sp,
                        )
                        Spacer(Modifier.height(8.dp))
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            listOf("auto" to "Авто", "en" to "EN", "ja" to "JP", "ru" to "RU").forEach { (code, lbl) ->
                                val act = asrLang == code
                                Box(
                                    Modifier
                                        .clip(shape)
                                        .background(if (act) pal.accent else pal.surface2)
                                        .clickable {
                                            asrLang = code
                                            WhisperModelManager.setAsrLang(context, code)
                                        }
                                        .padding(horizontal = 12.dp, vertical = 6.dp)
                                ) {
                                    Text(lbl, color = if (act) pal.accentFg else pal.text, fontSize = 12.sp)
                                }
                            }
                        }
                        val shownMsg = localWhisperMsg ?: dlState.statusText
                        val shownIsErr = if (localWhisperMsg != null) false else dlState.isError
                        if (shownMsg != null) {
                            Spacer(Modifier.height(6.dp))
                            Text(
                                shownMsg,
                                color = if (shownIsErr) pal.badRed else pal.success,
                                fontSize = 12.sp,
                            )
                        }
                    }

                    items(WhisperModelManager.MODELS, key = { it.id }) { spec ->
                        val downloaded = spec.id in dlState.downloadedIds
                        val isActive = downloaded && activeModelId == spec.id
                        val isDownloading = dlState.downloadingId == spec.id

                        Column(
                            Modifier
                                .fillMaxWidth()
                                .clip(shape)
                                .background(pal.surface)
                                .border(1.dp, if (isActive) pal.accent else pal.border, shape)
                                .padding(14.dp),
                            verticalArrangement = Arrangement.spacedBy(6.dp),
                        ) {
                            Row(
                                Modifier.fillMaxWidth(),
                                horizontalArrangement = Arrangement.SpaceBetween,
                            ) {
                                Text(
                                    spec.name,
                                    color = pal.text,
                                    fontWeight = FontWeight.SemiBold,
                                    fontSize = 15.sp,
                                    modifier = Modifier.weight(1f).padding(end = 8.dp),
                                )
                                Text(
                                    if (isActive) "Активна" else "${spec.sizeMb} МБ",
                                    color = if (isActive) pal.success else pal.muted,
                                    fontSize = 12.sp,
                                )
                            }
                            Text(spec.note, color = pal.muted, fontSize = 12.sp)
                            if (isDownloading) {
                                LinearProgressIndicator(
                                    progress = { dlState.progress },
                                    modifier = Modifier.fillMaxWidth(),
                                    color = pal.accent,
                                    trackColor = pal.surface3,
                                )
                                Row(
                                    Modifier.fillMaxWidth(),
                                    horizontalArrangement = Arrangement.SpaceBetween,
                                    verticalAlignment = Alignment.CenterVertically,
                                ) {
                                    Text("Загрузка в фоне: ${(dlState.progress * 100).toInt()}%", color = pal.muted, fontSize = 12.sp)
                                    TextButton(onClick = { WhisperModelManager.cancelBackgroundDownload(context) }) {
                                        Text("Пауза", color = pal.mutedDim, fontSize = 12.sp)
                                    }
                                }
                            } else {
                                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                                    if (!downloaded) {
                                        Button(
                                            onClick = {
                                                localWhisperMsg = null
                                                WhisperModelManager.startBackgroundDownload(context, spec)
                                            },
                                            enabled = dlState.downloadingId == null,
                                            colors = ButtonDefaults.buttonColors(containerColor = pal.accent),
                                            shape = shape,
                                        ) { Text("Скачать (${spec.sizeMb} МБ)", color = pal.accentFg) }
                                    } else {
                                        if (!isActive) {
                                            Button(
                                                onClick = {
                                                    WhisperModelManager.setActiveModelId(context, spec.id)
                                                    activeModelId = spec.id
                                                    localWhisperMsg = "Выбрана ${spec.name}"
                                                },
                                                colors = ButtonDefaults.buttonColors(containerColor = pal.accent),
                                                shape = shape,
                                            ) { Text("Выбрать", color = pal.accentFg) }
                                        }
                                        OutlinedButton(
                                            onClick = {
                                                localWhisperMsg = null
                                                WhisperModelManager.deleteModel(context, spec)
                                                activeModelId = WhisperModelManager.getActiveModelId(context)
                                            },
                                            shape = shape,
                                        ) { Text("Удалить", color = pal.muted) }
                                    }
                                }
                            }
                        }
                    }
                }
            }

            // 4. Wi-Fi LAN Sync
            3 -> {
                LazyColumn(
                    verticalArrangement = Arrangement.spacedBy(12.dp),
                    contentPadding = PaddingValues(bottom = 116.dp + navBottomPad),
                ) {
                    item {
                        Column(
                            Modifier
                                .fillMaxWidth()
                                .clip(shape)
                                .background(pal.surface)
                                .border(1.dp, pal.border, shape)
                                .padding(14.dp),
                            verticalArrangement = Arrangement.spacedBy(10.dp),
                        ) {
                            Text(
                                "Слов: ${syncState.vocab.size}   История: ${syncState.history.size}   Библиотека: ${syncState.bookmarks.size}",
                                color = pal.muted,
                                fontSize = 13.sp,
                            )
                            Button(
                                onClick = {
                                    scanning = true
                                    scope.launch {
                                        peers = LanSyncManager.discoverPeers()
                                        scanning = false
                                        if (peers.isEmpty()) {
                                            syncNotice = true to "ПК в локальной сети не найден"
                                        }
                                    }
                                },
                                enabled = !scanning,
                                colors = ButtonDefaults.buttonColors(containerColor = pal.accent),
                                shape = shape,
                            ) {
                                Text(if (scanning) "Поиск..." else "Найти ПК в Wi-Fi сети", color = pal.accentFg)
                            }
                            syncNotice?.let { (isErr, notice) ->
                                Text(notice, color = if (isErr) pal.badRed else pal.success, fontSize = 12.sp)
                            }
                            peers.forEach { p ->
                                Row(
                                    Modifier
                                        .fillMaxWidth()
                                        .clip(shape)
                                        .background(pal.surface2)
                                        .padding(12.dp),
                                    horizontalArrangement = Arrangement.SpaceBetween,
                                    verticalAlignment = Alignment.CenterVertically,
                                ) {
                                    Column(Modifier.weight(1f).padding(end = 8.dp)) {
                                        Text(
                                            p.deviceName,
                                            color = pal.text,
                                            fontWeight = FontWeight.Medium,
                                            maxLines = 1,
                                            overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis,
                                        )
                                        Text("${p.ip}:${p.port}", color = pal.muted, fontSize = 12.sp)
                                    }
                                    Button(
                                        onClick = {
                                            scope.launch {
                                                val res = LanSyncManager.syncWithPeer(
                                                    context,
                                                    "http://${p.ip}:${p.port}",
                                                    syncState,
                                                )
                                                res.onSuccess { merged ->
                                                    val msg = "Синхронизировано с ${p.deviceName}"
                                                    syncNotice = false to msg
                                                    onSynced(merged, msg)
                                                }.onFailure { err ->
                                                    syncNotice = true to "Ошибка: ${err.message}"
                                                }
                                            }
                                        },
                                        colors = ButtonDefaults.buttonColors(containerColor = pal.accent),
                                        shape = shape,
                                    ) { Text("Синхр.", color = pal.accentFg) }
                                }
                            }
                            HorizontalDivider(color = pal.border)
                            OutlinedTextField(
                                value = manualUrl,
                                onValueChange = { manualUrl = it },
                                placeholder = { Text("http://192.168.1.x:47778") },
                                singleLine = true,
                                modifier = Modifier.fillMaxWidth(),
                            )
                            OutlinedButton(
                                onClick = {
                                    if (manualUrl.isNotBlank()) {
                                        scope.launch {
                                            val res = LanSyncManager.syncWithPeer(context, manualUrl, syncState)
                                            res.onSuccess { merged ->
                                                val msg = "Синхронизация завершена"
                                                syncNotice = false to msg
                                                onSynced(merged, msg)
                                            }.onFailure { err ->
                                                syncNotice = true to "Ошибка: ${err.message}"
                                            }
                                        }
                                    }
                                },
                                shape = shape,
                            ) { Text("Подключить вручную", color = pal.text) }
                        }
                    }

                    // AniList & Shikimori Integrations
                    item {
                        Column(
                            Modifier
                                .fillMaxWidth()
                                .clip(shape)
                                .background(pal.surface)
                                .border(1.dp, pal.border, shape)
                                .padding(14.dp),
                            verticalArrangement = Arrangement.spacedBy(10.dp),
                        ) {
                            Text("AniList и Shikimori", color = pal.text, fontWeight = FontWeight.SemiBold, fontSize = 15.sp)
                            OutlinedTextField(
                                value = settings.anilistToken,
                                onValueChange = { onUpdateSettings(settings.copy(anilistToken = it)) },
                                placeholder = { Text("AniList Bearer Token") },
                                singleLine = true,
                                modifier = Modifier.fillMaxWidth(),
                            )
                            Row(
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(8.dp),
                            ) {
                                OutlinedButton(
                                    onClick = {
                                        scope.launch {
                                            alStatus = IntegrationsApi.verifyAniList(settings.anilistToken)
                                                .fold({ "Подключено: $it" }, { "Ошибка: ${it.message}" })
                                        }
                                    },
                                    shape = shape,
                                ) { Text("Проверить AniList", color = pal.text, fontSize = 12.sp) }
                                alStatus?.let { Text(it, color = pal.muted, fontSize = 12.sp, modifier = Modifier.weight(1f)) }
                            }
                            HorizontalDivider(color = pal.border)
                            OutlinedTextField(
                                value = settings.shikimoriToken,
                                onValueChange = { onUpdateSettings(settings.copy(shikimoriToken = it)) },
                                placeholder = { Text("Shikimori Bearer Token") },
                                singleLine = true,
                                modifier = Modifier.fillMaxWidth(),
                            )
                            Row(
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(8.dp),
                            ) {
                                OutlinedButton(
                                    onClick = {
                                        scope.launch {
                                            shStatus = IntegrationsApi.verifyShikimori(settings.shikimoriToken)
                                                .fold({ "Подключено: $it" }, { "Ошибка: ${it.message}" })
                                        }
                                    },
                                    shape = shape,
                                ) { Text("Проверить Shikimori", color = pal.text, fontSize = 12.sp) }
                                shStatus?.let { Text(it, color = pal.muted, fontSize = 12.sp, modifier = Modifier.weight(1f)) }
                            }
                        }
                    }
                }
            }
        }
    }
}
