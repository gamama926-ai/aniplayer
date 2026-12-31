package com.aniplayer.android

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.VolumeUp
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.delay
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import kotlin.math.min

private enum class MobilePracticeMode(val label: String) {
    Flashcards("Карточки"),
    Cloze("В контексте"),
    Listening("Аудирование"),
    SentenceBuild("Сборка фразы"),
    Typing("Правописание"),
    Choice("Выбор"),
    MatchPairs("Пары"),
    Sprint60("Спринт 60с"),
}

private fun todayDayKey(): String =
    SimpleDateFormat("yyyy-MM-dd", Locale.US).format(Date())

private fun recentDayKeys(days: Int = 14): List<String> {
    val fmt = SimpleDateFormat("yyyy-MM-dd", Locale.US)
    val now = System.currentTimeMillis()
    return (days - 1 downTo 0).map { d -> fmt.format(Date(now - d * 86_400_000L)) }
}

private fun damerauDistance(a: String, b: String): Int {
    val s1 = a.lowercase().trim()
    val s2 = b.lowercase().trim()
    val n = s1.length
    val m = s2.length
    if (n == 0) return m
    if (m == 0) return n
    val dp = Array(n + 1) { IntArray(m + 1) }
    for (i in 0..n) dp[i][0] = i
    for (j in 0..m) dp[0][j] = j
    for (i in 1..n) {
        for (j in 1..m) {
            val cost = if (s1[i - 1] == s2[j - 1]) 0 else 1
            var v = minOf(dp[i - 1][j] + 1, dp[i][j - 1] + 1, dp[i - 1][j - 1] + cost)
            if (i > 1 && j > 1 && s1[i - 1] == s2[j - 2] && s1[i - 2] == s2[j - 1]) {
                v = min(v, dp[i - 2][j - 2] + 1)
            }
            dp[i][j] = v
        }
    }
    return dp[n][m]
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
fun VocabScreen(
    pal: Palette,
    vocab: List<VocabWord>,
    vocabActivity: Map<String, Int>,
    onSpeak: (String, String) -> Unit,
    onSessionActiveChanged: (Boolean) -> Unit = {},
    onUpdateVocab: (List<VocabWord>, Map<String, Int>) -> Unit,
) {
    val shape = RoundedCornerShape(12.dp)
    var subTab by remember { mutableIntStateOf(0) }
    var langScope by remember { mutableIntStateOf(0) } // ONLY 0 = EN, 1 = JP
    var activeMode by remember { mutableStateOf<MobilePracticeMode?>(null) }

    LaunchedEffect(activeMode) {
        onSessionActiveChanged(activeMode != null)
    }
    DisposableEffect(Unit) {
        onDispose { onSessionActiveChanged(false) }
    }

    val enCount = vocab.count { it.lang != "ja" }
    val jaCount = vocab.count { it.lang == "ja" }

    LaunchedEffect(enCount, jaCount) {
        if (langScope == 0 && enCount == 0 && jaCount > 0) langScope = 1
        if (langScope == 1 && jaCount == 0 && enCount > 0) langScope = 0
    }

    val scoped = remember(vocab, langScope) {
        vocab.filter { if (langScope == 1) it.lang == "ja" else it.lang != "ja" }
    }

    val curMode = activeMode
    if (curMode != null) {
        ActiveMobileSession(
            pal = pal,
            mode = curMode,
            scoped = scoped,
            allVocab = vocab,
            vocabActivity = vocabActivity,
            onSpeak = onSpeak,
            onUpdateVocab = onUpdateVocab,
            onExit = { activeMode = null },
        )
        return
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
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Box(Modifier.width(3.dp).height(19.dp).background(pal.accent))
            Text("Обучение", color = pal.text, fontSize = 20.sp, fontWeight = FontWeight.Bold)
        }
        Spacer(Modifier.height(10.dp))
        Row(
            Modifier
                .fillMaxWidth()
                .clip(shape)
                .background(pal.surface)
                .border(1.dp, pal.border, shape)
                .padding(3.dp),
            horizontalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            listOf("Тренировка", "Словарь (${vocab.size})").forEachIndexed { i, lbl ->
                val act = subTab == i
                Box(
                    contentAlignment = Alignment.Center,
                    modifier = Modifier
                        .weight(1f)
                        .clip(RoundedCornerShape(9.dp))
                        .background(if (act) pal.accent else pal.surface)
                        .clickable { subTab = i }
                        .padding(horizontal = 10.dp, vertical = 7.dp)
                ) {
                    Text(
                        lbl,
                        color = if (act) pal.accentFg else pal.muted,
                        fontSize = 13.sp,
                        fontWeight = FontWeight.Medium,
                        maxLines = 1,
                    )
                }
            }
        }

        Spacer(Modifier.height(14.dp))

        if (subTab == 0) {
            if (vocab.isEmpty()) {
                Box(
                    Modifier
                        .fillMaxWidth()
                        .clip(shape)
                        .background(pal.surface)
                        .padding(24.dp)
                ) {
                    Text(
                        "Словарь пока пуст. Нажмите на слово в субтитрах или синхронизируйтесь с ПК в Настройках.",
                        color = pal.muted,
                        fontSize = 14.sp,
                    )
                }
                return
            }

            // ONLY EN / JP language toggle
            FlowRow(
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                listOf("Английский ($enCount)", "Японский ($jaCount)").forEachIndexed { idx, lbl ->
                    val act = langScope == idx
                    Box(
                        Modifier
                            .clip(shape)
                            .background(if (act) pal.accent else pal.surface2)
                            .border(1.dp, if (act) pal.accent else pal.border, shape)
                            .clickable { langScope = idx }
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

            Spacer(Modifier.height(14.dp))

            val now = System.currentTimeMillis()
            val dueCount = scoped.count { it.dueAt <= now }
            val masteredCount = scoped.count { it.level >= 5 }
            val todayCnt = vocabActivity[todayDayKey()] ?: 0
            val days = remember { recentDayKeys(14) }

            LazyColumn(
                verticalArrangement = Arrangement.spacedBy(12.dp),
                contentPadding = PaddingValues(bottom = 112.dp + navBottomPad),
            ) {
                item {
                    Column(
                        Modifier
                            .fillMaxWidth()
                            .clip(shape)
                            .background(pal.surface)
                            .border(1.dp, pal.border, shape)
                            .padding(16.dp),
                        verticalArrangement = Arrangement.spacedBy(14.dp),
                    ) {
                        FlowRow(
                            horizontalArrangement = Arrangement.spacedBy(18.dp),
                            verticalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            StatInline(pal, scoped.size.toString(), "всего", pal.text)
                            StatInline(pal, dueCount.toString(), "к повторению", if (dueCount > 0) pal.warning else pal.text)
                            StatInline(pal, masteredCount.toString(), "выучено", if (masteredCount > 0) pal.success else pal.text)
                        }

                        // 14-day activity strip (responsive width — never overflows on 320-360dp phones)
                        Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                            Text("Сегодня: $todayCnt / 20", color = pal.muted, fontSize = 12.sp)
                            Row(
                                Modifier.fillMaxWidth(),
                                horizontalArrangement = Arrangement.spacedBy(4.dp),
                            ) {
                                days.forEach { d ->
                                    val c = vocabActivity[d] ?: 0
                                    val col = when {
                                        c == 0 -> pal.surface2
                                        c < 7 -> pal.success.copy(alpha = 0.35f)
                                        c < 20 -> pal.success.copy(alpha = 0.68f)
                                        else -> pal.success
                                    }
                                    Box(
                                        Modifier
                                            .weight(1f)
                                            .height(11.dp)
                                            .clip(RoundedCornerShape(3.dp))
                                            .background(col)
                                    )
                                }
                            }
                        }

                        val roundN = dueCount.coerceAtLeast(1).coerceAtMost(scoped.size).coerceAtMost(10)
                        Button(
                            onClick = { if (scoped.isNotEmpty()) activeMode = MobilePracticeMode.Flashcards },
                            enabled = scoped.isNotEmpty(),
                            colors = ButtonDefaults.buttonColors(containerColor = pal.accent),
                            shape = shape,
                            modifier = Modifier.fillMaxWidth().height(44.dp),
                        ) {
                            Text(
                                "Умная сессия ($roundN)",
                                color = pal.accentFg,
                                fontWeight = FontWeight.SemiBold,
                            )
                        }

                        // All 8 practice modes in 2x4 grid (no nested borders)
                        Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                            MobilePracticeMode.entries.chunked(2).forEach { row ->
                                Row(
                                    Modifier.fillMaxWidth(),
                                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                                ) {
                                    row.forEach { m ->
                                        Box(
                                            Modifier
                                                .weight(1f)
                                                .clip(shape)
                                                .background(pal.surface2)
                                                .clickable(enabled = scoped.isNotEmpty()) { activeMode = m }
                                                .padding(12.dp)
                                        ) {
                                            Text(
                                                m.label,
                                                color = pal.text,
                                                fontSize = 13.sp,
                                                fontWeight = FontWeight.Medium,
                                            )
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        } else {
            DictionaryMobileTab(pal, vocab, vocabActivity, onSpeak, onUpdateVocab)
        }
    }
}

@Composable
private fun StatInline(pal: Palette, value: String, label: String, color: androidx.compose.ui.graphics.Color) {
    Row(verticalAlignment = Alignment.Bottom, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
        Text(value, color = color, fontSize = 18.sp, fontWeight = FontWeight.Bold)
        Text(label, color = pal.muted, fontSize = 12.sp)
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun ActiveMobileSession(
    pal: Palette,
    mode: MobilePracticeMode,
    scoped: List<VocabWord>,
    allVocab: List<VocabWord>,
    vocabActivity: Map<String, Int>,
    onSpeak: (String, String) -> Unit,
    onUpdateVocab: (List<VocabWord>, Map<String, Int>) -> Unit,
    onExit: () -> Unit,
) {
    val shape = RoundedCornerShape(12.dp)
    val focusRequester = remember { FocusRequester() }
    BackHandler { onExit() }
    val now = remember(mode) { System.currentTimeMillis() }
    // Freeze session queue at session start so recordReview() never re-sorts/skips words or reshuffles MatchPairs mid-game!
    val queue = remember(mode) {
        val base = scoped.sortedWith(compareBy<VocabWord> { it.dueAt > now }.thenBy { it.dueAt })
        when (mode) {
            MobilePracticeMode.Cloze, MobilePracticeMode.SentenceBuild -> {
                val withCtx = base.filter { it.context.trim().contains(" ") }
                (if (withCtx.isNotEmpty()) withCtx else base).take(10)
            }
            MobilePracticeMode.Sprint60 -> base.take(30)
            else -> base.take(10)
        }
    }

    var pos by remember { mutableIntStateOf(0) }
    var correct by remember { mutableIntStateOf(0) }
    var revealed by remember { mutableStateOf(false) }
    var typed by remember { mutableStateOf("") }
    var feedback by remember { mutableStateOf<Pair<Boolean, String>?>(null) }
    var sprintRem by remember { mutableIntStateOf(60) }

    // MatchPairs state
    var selLeft by remember { mutableStateOf<Int?>(null) }
    var matchedKeys by remember { mutableStateOf<Set<String>>(emptySet()) }

    // SentenceBuild state
    var pickedTiles by remember { mutableStateOf<List<Int>>(emptyList()) }

    if (mode == MobilePracticeMode.Sprint60) {
        LaunchedEffect(Unit) {
            while (sprintRem > 0 && pos < queue.size) {
                delay(1000)
                sprintRem--
            }
        }
    }

    fun recordReview(word: VocabWord, quality: Int, advance: Boolean = true) {
        val t = System.currentTimeMillis()
        val ok = quality > 0
        if (ok) correct++
        val cur = allVocab.find { it.key == word.key } ?: word
        val nextLevel = when (quality) {
            0 -> (cur.level - 1).coerceAtLeast(0)
            1 -> cur.level.coerceAtLeast(1)
            2 -> (cur.level + 1).coerceAtMost(5)
            else -> (cur.level + 2).coerceAtMost(5)
        }
        val nextIntervalMs = when (quality) {
            0 -> 10 * 60_000L
            1 -> 12 * 3600_000L
            2 -> (nextLevel.coerceAtLeast(1) * 2L) * 86_400_000L
            else -> (nextLevel.coerceAtLeast(1) * 4L) * 86_400_000L
        }
        val updated = allVocab.map {
            if (it.key == word.key) it.copy(
                correct = it.correct + if (ok) 1 else 0,
                wrong = it.wrong + if (ok) 0 else 1,
                level = nextLevel,
                dueAt = t + nextIntervalMs,
                intervalMs = nextIntervalMs,
                lastSeenAt = t,
            ) else it
        }
        val dk = todayDayKey()
        val nextAct = vocabActivity.toMutableMap().apply { put(dk, (get(dk) ?: 0) + 1) }
        onUpdateVocab(updated, nextAct)
        if (advance) {
            pos++
            revealed = false
            typed = ""
            feedback = null
            pickedTiles = emptyList()
        }
    }

    val finished = pos >= queue.size || (mode == MobilePracticeMode.Sprint60 && sprintRem <= 0)

    Column(
        Modifier
            .fillMaxSize()
            .background(pal.bg)
            .statusBarsPadding()
            .navigationBarsPadding()
            .imePadding()
            .padding(16.dp)
    ) {
        Row(
            Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Row(horizontalArrangement = Arrangement.spacedBy(10.dp), verticalAlignment = Alignment.CenterVertically) {
                Text(mode.label, color = pal.text, fontSize = 18.sp, fontWeight = FontWeight.Bold)
                if (mode == MobilePracticeMode.Sprint60 && !finished) {
                    Text(
                        "${sprintRem}с",
                        color = if (sprintRem <= 10) pal.badRed else pal.warning,
                        fontWeight = FontWeight.Bold,
                    )
                }
            }
            TextButton(onClick = onExit) {
                Text("Завершить", color = pal.muted)
            }
        }
        LinearProgressIndicator(
            progress = {
                if (mode == MobilePracticeMode.Sprint60) sprintRem / 60f
                else if (queue.isEmpty()) 1f
                else min(pos, queue.size).toFloat() / queue.size.toFloat()
            },
            modifier = Modifier.fillMaxWidth().height(4.dp),
            color = pal.accent,
            trackColor = pal.surface3,
        )
        Spacer(Modifier.height(16.dp))

        if (finished) {
            Column(
                Modifier
                    .fillMaxWidth()
                    .clip(shape)
                    .background(pal.surface)
                    .border(1.dp, pal.border, shape)
                    .padding(24.dp),
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                Text("Раунд завершён", color = pal.muted, fontSize = 14.sp)
                Text("Верно: $correct", color = pal.text, fontSize = 26.sp, fontWeight = FontWeight.Bold)
                Button(
                    onClick = onExit,
                    colors = ButtonDefaults.buttonColors(containerColor = pal.accent),
                    shape = shape,
                ) { Text("К тренировкам", color = pal.accentFg) }
            }
            return
        }

        // MatchPairs mode
        if (mode == MobilePracticeMode.MatchPairs) {
            val board = remember(queue) { queue.filter { it.translation.isNotBlank() }.take(5) }
            val shuffledRight = remember(board) { board.shuffled() }
            if (board.size < 2) {
                Text("Нужно минимум 2 слова с переводом", color = pal.muted)
                return
            }
            Row(
                Modifier
                    .weight(1f)
                    .fillMaxWidth()
                    .verticalScroll(rememberScrollState()),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    board.forEachIndexed { idx, w ->
                        val done = w.key in matchedKeys
                        val sel = selLeft == idx
                        Box(
                            Modifier
                                .fillMaxWidth()
                                .clip(shape)
                                .background(if (sel) pal.accent else pal.surface)
                                .border(1.dp, if (done) pal.success else pal.border, shape)
                                .clickable(enabled = !done) { selLeft = idx }
                                .padding(12.dp)
                        ) {
                            Text(
                                w.word,
                                color = if (done) pal.success else if (sel) pal.accentFg else pal.text,
                                fontWeight = FontWeight.Medium,
                            )
                        }
                    }
                }
                Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    shuffledRight.forEach { w ->
                        val done = w.key in matchedKeys
                        Box(
                            Modifier
                                .fillMaxWidth()
                                .clip(shape)
                                .background(pal.surface)
                                .border(1.dp, if (done) pal.success else pal.border, shape)
                                .clickable(enabled = !done && selLeft != null) {
                                    val leftIdx = selLeft ?: return@clickable
                                    val leftWord = board.getOrNull(leftIdx) ?: return@clickable
                                    if (leftWord.key == w.key) {
                                        matchedKeys = matchedKeys + w.key
                                        recordReview(leftWord, 2, advance = false)
                                        if (matchedKeys.size >= board.size) {
                                            pos = queue.size
                                        }
                                    } else {
                                        recordReview(leftWord, 0, advance = false)
                                    }
                                    selLeft = null
                                }
                                .padding(12.dp)
                        ) {
                            Text(w.translation, color = if (done) pal.success else pal.text, fontSize = 13.sp)
                        }
                    }
                }
            }
            return
        }

        val w = queue[pos]
        LaunchedEffect(pos, mode) {
            if (mode == MobilePracticeMode.Listening) {
                onSpeak(w.word, w.lang)
            }
        }

        Column(
            Modifier
                .weight(1f)
                .fillMaxWidth()
                .clip(shape)
                .background(pal.surface)
                .border(1.dp, pal.border, shape)
                .verticalScroll(rememberScrollState())
                .padding(20.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Row(
                Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    if (w.animeTitle.isNotBlank()) "${w.animeTitle}, серия ${w.episode}" else "${pos + 1} / ${queue.size}",
                    color = pal.muted,
                    fontSize = 12.sp,
                    maxLines = 1,
                    overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f).padding(end = 8.dp),
                )
                IconButton(onClick = { onSpeak(w.word, w.lang) }) {
                    Icon(Icons.Default.VolumeUp, contentDescription = "Произнести", tint = pal.text)
                }
            }

            when (mode) {
                MobilePracticeMode.Flashcards -> {
                    Text(w.word, color = pal.text, fontSize = 30.sp, fontWeight = FontWeight.Bold)
                    if (w.context.isNotBlank()) {
                        HighlightedContextText(w.context, w.word, pal)
                    }
                    if (!revealed) {
                        Button(
                            onClick = { revealed = true; onSpeak(w.word, w.lang) },
                            colors = ButtonDefaults.buttonColors(containerColor = pal.accent),
                            shape = shape,
                            modifier = Modifier.fillMaxWidth().height(44.dp),
                        ) { Text("Показать перевод", color = pal.accentFg) }
                    } else {
                        HorizontalDivider(color = pal.border)
                        Text(w.translation.ifBlank { "Нет перевода" }, color = pal.text, fontSize = 20.sp, fontWeight = FontWeight.SemiBold)
                        if (w.contextTranslation.isNotBlank()) Text(w.contextTranslation, color = pal.muted, fontSize = 13.sp)
                        val goodDays = (w.level + 1).coerceAtMost(5).coerceAtLeast(1) * 2
                        val easyDays = (w.level + 2).coerceAtMost(5).coerceAtLeast(1) * 4
                        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                            listOf(
                                Triple(0, "Снова\n10м", pal.badRed),
                                Triple(1, "Трудно\n12ч", pal.warning),
                                Triple(2, "Хорошо\n${goodDays}д", pal.accent),
                                Triple(3, "Легко\n${easyDays}д", pal.success),
                            ).forEach { (q, lbl, col) ->
                                Box(
                                    contentAlignment = Alignment.Center,
                                    modifier = Modifier
                                        .weight(1f)
                                        .heightIn(min = 48.dp)
                                        .clip(shape)
                                        .background(pal.surface2)
                                        .border(1.dp, col, shape)
                                        .clickable { recordReview(w, q) }
                                        .padding(horizontal = 2.dp, vertical = 6.dp)
                                ) {
                                    Text(
                                        lbl,
                                        color = col,
                                        fontSize = 11.5.sp,
                                        lineHeight = 14.sp,
                                        fontWeight = FontWeight.Medium,
                                        textAlign = androidx.compose.ui.text.style.TextAlign.Center,
                                    )
                                }
                            }
                        }
                    }
                }

                MobilePracticeMode.Choice, MobilePracticeMode.Sprint60 -> {
                    val expected = w.translation.ifBlank { w.word }
                    val options = remember(w.key, mode) {
                        val others = scoped.filter { it.key != w.key && it.translation.isNotBlank() && it.translation != expected }
                            .shuffled().take(3).map { it.translation }
                        (others + expected).shuffled()
                    }
                    Text(w.word, color = pal.text, fontSize = 28.sp, fontWeight = FontWeight.Bold)
                    options.forEach { opt ->
                        val isCorrect = opt == expected
                        Box(
                            Modifier
                                .fillMaxWidth()
                                .clip(shape)
                                .background(pal.surface2)
                                .border(1.dp, if (feedback != null && isCorrect) pal.success else pal.border, shape)
                                .clickable(enabled = feedback == null) {
                                    if (mode == MobilePracticeMode.Sprint60) {
                                        recordReview(w, if (isCorrect) 2 else 0)
                                    } else {
                                        feedback = isCorrect to expected
                                    }
                                }
                                .padding(14.dp)
                        ) { Text(opt, color = pal.text, fontSize = 15.sp) }
                    }
                }

                MobilePracticeMode.Cloze -> {
                    val masked = remember(w.context, w.word) {
                        if (w.context.isBlank()) "____"
                        else w.context.replace(Regex(Regex.escape(w.word), RegexOption.IGNORE_CASE), "____")
                    }
                    val options = remember(w.key, scoped) {
                        val others = scoped.filter { it.key != w.key }.shuffled().take(3).map { it.word }
                        (others + w.word).shuffled()
                    }
                    Text(masked, color = pal.text, fontSize = 18.sp, fontWeight = FontWeight.SemiBold)
                    if (w.translation.isNotBlank()) Text("Значение: ${w.translation}", color = pal.muted, fontSize = 13.sp)
                    options.forEach { opt ->
                        val isCorrect = opt.equals(w.word, ignoreCase = true)
                        Box(
                            Modifier
                                .fillMaxWidth()
                                .clip(shape)
                                .background(pal.surface2)
                                .border(1.dp, if (feedback != null && isCorrect) pal.success else pal.border, shape)
                                .clickable(enabled = feedback == null) { feedback = isCorrect to w.word }
                                .padding(14.dp)
                        ) { Text(opt, color = pal.text, fontSize = 15.sp) }
                    }
                }

                MobilePracticeMode.SentenceBuild -> {
                    val targetTokens = remember(w.context, w.word) {
                        val src = w.context.ifBlank { w.word }
                        src.split(Regex("\\s+")).filter { it.isNotBlank() }.take(10)
                    }
                    val pool = remember(targetTokens) { targetTokens.shuffled() }
                    Text(
                        w.contextTranslation.ifBlank { "${w.word}: ${w.translation}" },
                        color = pal.text,
                        fontSize = 16.sp,
                        fontWeight = FontWeight.SemiBold,
                    )
                    // Assembled area
                    Box(
                        Modifier
                            .fillMaxWidth()
                            .defaultMinSize(minHeight = 46.dp)
                            .clip(shape)
                            .background(pal.bg)
                            .border(1.dp, pal.border, shape)
                            .padding(8.dp)
                    ) {
                        FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                            pickedTiles.forEachIndexed { idx, poolIdx ->
                                Box(
                                    Modifier
                                        .clip(shape)
                                        .background(pal.accent)
                                        .clickable(enabled = feedback == null) {
                                            pickedTiles = pickedTiles.toMutableList().apply { removeAt(idx) }
                                        }
                                        .padding(horizontal = 10.dp, vertical = 6.dp)
                                ) { Text(pool[poolIdx], color = pal.accentFg, fontSize = 13.sp) }
                            }
                        }
                    }
                    // Pool
                    FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                        pool.forEachIndexed { poolIdx, tok ->
                            if (poolIdx !in pickedTiles) {
                                Box(
                                    Modifier
                                        .clip(shape)
                                        .background(pal.surface2)
                                        .clickable(enabled = feedback == null) { pickedTiles = pickedTiles + poolIdx }
                                        .padding(horizontal = 10.dp, vertical = 6.dp)
                                ) { Text(tok, color = pal.text, fontSize = 13.sp) }
                            }
                        }
                    }
                    if (feedback == null && pickedTiles.size == targetTokens.size) {
                        Button(
                            onClick = {
                                val built = pickedTiles.map { pool[it] }
                                val ok = built.joinToString(" ").equals(targetTokens.joinToString(" "), ignoreCase = true)
                                feedback = ok to targetTokens.joinToString(" ")
                            },
                            colors = ButtonDefaults.buttonColors(containerColor = pal.accent),
                            shape = shape,
                            modifier = Modifier.fillMaxWidth(),
                        ) { Text("Проверить", color = pal.accentFg) }
                    }
                }

                MobilePracticeMode.Listening, MobilePracticeMode.Typing -> {
                    LaunchedEffect(pos, mode) {
                        runCatching { focusRequester.requestFocus() }
                    }
                    fun submitTyped() {
                        val dist = damerauDistance(typed, w.word)
                        val ok = dist == 0 || (w.word.length >= 5 && dist <= 1)
                        feedback = ok to w.word
                    }
                    if (mode == MobilePracticeMode.Listening) {
                        Button(
                            onClick = { onSpeak(w.word, w.lang) },
                            colors = ButtonDefaults.buttonColors(containerColor = pal.surface2),
                            shape = shape,
                        ) { Text("Повторить звук", color = pal.text) }
                    } else {
                        Text(w.translation.ifBlank { w.word }, color = pal.text, fontSize = 22.sp, fontWeight = FontWeight.Bold)
                    }
                    OutlinedTextField(
                        value = typed,
                        onValueChange = { typed = it },
                        singleLine = true,
                        enabled = feedback == null,
                        placeholder = { Text("Введите слово") },
                        keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done),
                        keyboardActions = KeyboardActions(onDone = { if (feedback == null) submitTyped() }),
                        modifier = Modifier.fillMaxWidth().focusRequester(focusRequester),
                    )
                    if (feedback == null) {
                        Button(
                            onClick = { submitTyped() },
                            colors = ButtonDefaults.buttonColors(containerColor = pal.accent),
                            shape = shape,
                            modifier = Modifier.fillMaxWidth(),
                        ) { Text("Проверить", color = pal.accentFg) }
                    }
                }

                MobilePracticeMode.MatchPairs -> {}
            }

            val fb = feedback
            if (fb != null) {
                val (ok, corr) = fb
                Text(
                    if (ok) "Верно" else "Правильно: $corr",
                    color = if (ok) pal.success else pal.badRed,
                    fontWeight = FontWeight.SemiBold,
                )
                Button(
                    onClick = { recordReview(w, if (ok) 2 else 0) },
                    colors = ButtonDefaults.buttonColors(containerColor = pal.accent),
                    shape = shape,
                    modifier = Modifier.fillMaxWidth(),
                ) { Text("Дальше", color = pal.accentFg) }
            }
        }
    }
}

@Composable
private fun HighlightedContextText(sentence: String, word: String, pal: Palette) {
    val idx = sentence.indexOf(word, ignoreCase = true)
    if (idx < 0 || word.isBlank()) {
        Text(sentence, color = pal.muted, fontSize = 14.sp)
        return
    }
    val annotated = buildAnnotatedString {
        append(sentence.substring(0, idx))
        withStyle(SpanStyle(color = pal.accent, fontWeight = FontWeight.Bold)) {
            append(sentence.substring(idx, (idx + word.length).coerceAtMost(sentence.length)))
        }
        append(sentence.substring((idx + word.length).coerceAtMost(sentence.length)))
    }
    Text(annotated, color = pal.muted, fontSize = 14.sp)
}

@Composable
private fun DictionaryMobileTab(
    pal: Palette,
    vocab: List<VocabWord>,
    vocabActivity: Map<String, Int>,
    onSpeak: (String, String) -> Unit,
    onUpdateVocab: (List<VocabWord>, Map<String, Int>) -> Unit,
) {
    val shape = RoundedCornerShape(12.dp)
    val navBottomPad = WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()
    var search by remember { mutableStateOf("") }
    var addOpen by remember { mutableStateOf(false) }
    var newWord by remember { mutableStateOf("") }
    var newTr by remember { mutableStateOf("") }

    Column(Modifier.fillMaxSize(), verticalArrangement = Arrangement.spacedBy(10.dp)) {
        Row(
            Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            OutlinedTextField(
                value = search,
                onValueChange = { search = it },
                placeholder = { Text("Поиск слова...") },
                singleLine = true,
                modifier = Modifier.weight(1f),
            )
            Box(
                Modifier
                    .clip(shape)
                    .background(if (addOpen) pal.accent else pal.surface2)
                    .border(1.dp, pal.border, shape)
                    .clickable { addOpen = !addOpen }
                    .padding(horizontal = 12.dp, vertical = 14.dp)
            ) {
                Text(if (addOpen) "Скрыть" else "+ Слово", color = if (addOpen) pal.accentFg else pal.text, fontSize = 13.sp)
            }
        }

        if (addOpen) {
            Column(
                Modifier
                    .fillMaxWidth()
                    .clip(shape)
                    .background(pal.surface)
                    .border(1.dp, pal.border, shape)
                    .padding(12.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                OutlinedTextField(
                    value = newWord,
                    onValueChange = { newWord = it },
                    placeholder = { Text("Слово (EN или JP)") },
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth(),
                )
                OutlinedTextField(
                    value = newTr,
                    onValueChange = { newTr = it },
                    placeholder = { Text("Перевод") },
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth(),
                )
                Button(
                    onClick = {
                        val w = newWord.trim()
                        if (w.isNotEmpty()) {
                            val now = System.currentTimeMillis()
                            val item = VocabWord(
                                word = w,
                                key = w.lowercase(),
                                lang = AnimeApi.detectLang(w),
                                translation = newTr.trim(),
                                addedAt = now,
                                dueAt = now,
                            )
                            onUpdateVocab(listOf(item) + vocab.filterNot { it.key == item.key }, vocabActivity)
                            newWord = ""
                            newTr = ""
                            addOpen = false
                        }
                    },
                    colors = ButtonDefaults.buttonColors(containerColor = pal.accent),
                    shape = shape,
                ) { Text("Добавить", color = pal.accentFg) }
            }
        }

        val filtered = remember(vocab, search) {
            val q = search.trim().lowercase()
            if (q.isEmpty()) vocab else vocab.filter {
                it.word.lowercase().contains(q) || it.translation.lowercase().contains(q)
            }
        }

        LazyColumn(
            verticalArrangement = Arrangement.spacedBy(8.dp),
            contentPadding = PaddingValues(bottom = 112.dp + navBottomPad),
        ) {
            itemsIndexed(filtered, key = { idx, w -> "${idx}_${w.key.ifBlank { w.word }}" }) { _, w ->
                Row(
                    Modifier
                        .fillMaxWidth()
                        .clip(shape)
                        .background(pal.surface)
                        .border(1.dp, pal.border, shape)
                        .padding(12.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    IconButton(onClick = { onSpeak(w.word, w.lang) }) {
                        Icon(Icons.Default.VolumeUp, contentDescription = "Произнести", tint = pal.muted)
                    }
                    Column(Modifier.weight(1f)) {
                        Text(w.word, color = pal.text, fontWeight = FontWeight.SemiBold, fontSize = 15.sp)
                        if (w.translation.isNotBlank()) {
                            Text(w.translation, color = pal.muted, fontSize = 13.sp)
                        }
                    }
                    TextButton(onClick = { onUpdateVocab(vocab.filterNot { it.key == w.key }, vocabActivity) }) {
                        Text("Удалить", color = pal.mutedDim, fontSize = 12.sp)
                    }
                }
            }
        }
    }
}
