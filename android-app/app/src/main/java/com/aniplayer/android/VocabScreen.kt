package com.aniplayer.android

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.VolumeUp
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlin.math.min

private enum class MobilePracticeMode(val label: String) {
    Flashcards("Карточки"),
    Choice("Выбор"),
    Listening("Аудирование"),
    Typing("Правописание"),
}

@Composable
fun VocabScreen(
    pal: Palette,
    vocab: List<VocabWord>,
    onSpeak: (String, String) -> Unit,
    onUpdateVocab: (List<VocabWord>) -> Unit,
) {
    val shape = RoundedCornerShape(4.dp)
    var subTab by remember { mutableIntStateOf(0) } // 0 = Тренировка, 1 = Мой словарь
    var langScope by remember { mutableIntStateOf(0) } // 0 = Английский, 1 = Японский (ONLY EN/JP)
    var activeMode by remember { mutableStateOf<MobilePracticeMode?>(null) }

    val enCount = vocab.count { it.lang != "ja" }
    val jaCount = vocab.count { it.lang == "ja" }

    LaunchedEffect(enCount, jaCount) {
        if (langScope == 0 && enCount == 0 && jaCount > 0) langScope = 1
        if (langScope == 1 && jaCount == 0 && enCount > 0) langScope = 0
    }

    val scoped = remember(vocab, langScope) {
        vocab.filter { if (langScope == 1) it.lang == "ja" else it.lang != "ja" }
    }

    if (activeMode != null) {
        ActiveMobileSession(
            pal = pal,
            mode = activeMode!!,
            scoped = scoped,
            allVocab = vocab,
            onSpeak = onSpeak,
            onUpdateVocab = onUpdateVocab,
            onExit = { activeMode = null },
        )
        return
    }

    Column(
        Modifier
            .fillMaxSize()
            .background(pal.bg)
            .padding(16.dp)
    ) {
        // Header + segmented tab switcher (Тренировка / Мой словарь)
        Row(
            Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text("Обучение", color = pal.text, fontSize = 20.sp, fontWeight = FontWeight.Bold)
            Row(
                Modifier
                    .clip(shape)
                    .background(pal.surface)
                    .border(1.dp, pal.border, shape)
                    .padding(3.dp),
                horizontalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                listOf("Тренировка", "Словарь (${vocab.size})").forEachIndexed { i, lbl ->
                    val act = subTab == i
                    Box(
                        Modifier
                            .clip(shape)
                            .background(if (act) pal.accent else pal.surface)
                            .clickable { subTab = i }
                            .padding(horizontal = 10.dp, vertical = 6.dp)
                    ) {
                        Text(
                            lbl,
                            color = if (act) pal.accentFg else pal.muted,
                            fontSize = 12.sp,
                            fontWeight = FontWeight.Medium,
                        )
                    }
                }
            }
        }

        Spacer(Modifier.height(16.dp))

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
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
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

            Spacer(Modifier.height(16.dp))

            val now = System.currentTimeMillis()
            val dueCount = scoped.count { it.dueAt <= now }
            val masteredCount = scoped.count { it.level >= 5 }

            Column(
                Modifier
                    .fillMaxWidth()
                    .clip(shape)
                    .background(pal.surface)
                    .border(1.dp, pal.border, shape)
                    .padding(16.dp),
                verticalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                Row(horizontalArrangement = Arrangement.spacedBy(20.dp)) {
                    StatInline(pal, scoped.size.toString(), "всего", pal.text)
                    StatInline(pal, dueCount.toString(), "к повторению", if (dueCount > 0) pal.warning else pal.text)
                    StatInline(pal, masteredCount.toString(), "выучено", if (masteredCount > 0) pal.success else pal.text)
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
                        "Начать тренировку ($roundN)",
                        color = pal.accentFg,
                        fontWeight = FontWeight.SemiBold,
                    )
                }

                // 2x2 practice modes grid (no nested borders)
                val modes = MobilePracticeMode.entries
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    modes.chunked(2).forEach { row ->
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
                                        .padding(14.dp)
                                ) {
                                    Text(
                                        m.label,
                                        color = pal.text,
                                        fontSize = 14.sp,
                                        fontWeight = FontWeight.Medium,
                                    )
                                }
                            }
                        }
                    }
                }
            }
        } else {
            DictionaryMobileTab(pal, vocab, onSpeak, onUpdateVocab)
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

@Composable
private fun ActiveMobileSession(
    pal: Palette,
    mode: MobilePracticeMode,
    scoped: List<VocabWord>,
    allVocab: List<VocabWord>,
    onSpeak: (String, String) -> Unit,
    onUpdateVocab: (List<VocabWord>) -> Unit,
    onExit: () -> Unit,
) {
    val shape = RoundedCornerShape(4.dp)
    val now = System.currentTimeMillis()
    val queue = remember(scoped, mode) {
        scoped.sortedWith(compareBy<VocabWord> { it.dueAt > now }.thenBy { it.dueAt }).take(10)
    }
    var pos by remember { mutableIntStateOf(0) }
    var correct by remember { mutableIntStateOf(0) }
    var revealed by remember { mutableStateOf(false) }
    var typed by remember { mutableStateOf("") }
    var feedback by remember { mutableStateOf<Pair<Boolean, String>?>(null) }

    fun rateWord(word: VocabWord, quality: Int) {
        val t = System.currentTimeMillis()
        val ok = quality > 0
        if (ok) correct++
        val nextLevel = when (quality) {
            0 -> (word.level - 1).coerceAtLeast(0)
            1 -> word.level.coerceAtLeast(1)
            2 -> (word.level + 1).coerceAtMost(5)
            else -> (word.level + 2).coerceAtMost(5)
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
        onUpdateVocab(updated)
        pos++
        revealed = false
        typed = ""
        feedback = null
    }

    Column(
        Modifier
            .fillMaxSize()
            .background(pal.bg)
            .padding(16.dp)
    ) {
        Row(
            Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(mode.label, color = pal.text, fontSize = 18.sp, fontWeight = FontWeight.Bold)
            TextButton(onClick = onExit) {
                Text("Завершить", color = pal.muted)
            }
        }
        LinearProgressIndicator(
            progress = { if (queue.isEmpty()) 1f else min(pos, queue.size).toFloat() / queue.size.toFloat() },
            modifier = Modifier.fillMaxWidth().height(4.dp),
            color = pal.accent,
            trackColor = pal.surface3,
        )
        Spacer(Modifier.height(16.dp))

        if (pos >= queue.size) {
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
                Text("Верно $correct из ${queue.size}", color = pal.text, fontSize = 26.sp, fontWeight = FontWeight.Bold)
                Button(
                    onClick = onExit,
                    colors = ButtonDefaults.buttonColors(containerColor = pal.accent),
                    shape = shape,
                ) {
                    Text("К тренировкам", color = pal.accentFg)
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
                .fillMaxWidth()
                .clip(shape)
                .background(pal.surface)
                .border(1.dp, pal.border, shape)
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
                )
                IconButton(onClick = { onSpeak(w.word, w.lang) }) {
                    Icon(Icons.Default.VolumeUp, contentDescription = "Произнести", tint = pal.text)
                }
            }

            when (mode) {
                MobilePracticeMode.Flashcards -> {
                    Text(w.word, color = pal.text, fontSize = 30.sp, fontWeight = FontWeight.Bold)
                    if (w.context.isNotBlank()) {
                        Text(w.context, color = pal.muted, fontSize = 14.sp)
                    }
                    if (!revealed) {
                        Button(
                            onClick = {
                                revealed = true
                                onSpeak(w.word, w.lang)
                            },
                            colors = ButtonDefaults.buttonColors(containerColor = pal.accent),
                            shape = shape,
                            modifier = Modifier.fillMaxWidth().height(44.dp),
                        ) { Text("Показать перевод", color = pal.accentFg) }
                    } else {
                        HorizontalDivider(color = pal.border)
                        Text(
                            w.translation.ifBlank { "Нет перевода" },
                            color = pal.text,
                            fontSize = 20.sp,
                            fontWeight = FontWeight.SemiBold,
                        )
                        if (w.contextTranslation.isNotBlank()) {
                            Text(w.contextTranslation, color = pal.muted, fontSize = 13.sp)
                        }
                        Row(
                            Modifier.fillMaxWidth(),
                            horizontalArrangement = Arrangement.spacedBy(6.dp),
                        ) {
                            listOf(
                                Triple(0, "Снова", pal.badRed),
                                Triple(1, "Трудно", pal.warning),
                                Triple(2, "Хорошо", pal.accent),
                                Triple(3, "Легко", pal.success),
                            ).forEach { (q, lbl, col) ->
                                Box(
                                    contentAlignment = Alignment.Center,
                                    modifier = Modifier
                                        .weight(1f)
                                        .height(42.dp)
                                        .clip(shape)
                                        .background(pal.surface2)
                                        .border(1.dp, col, shape)
                                        .clickable { rateWord(w, q) }
                                ) {
                                    Text(lbl, color = col, fontSize = 12.sp, fontWeight = FontWeight.Medium)
                                }
                            }
                        }
                    }
                }

                MobilePracticeMode.Choice -> {
                    val options = remember(w.key, scoped) {
                        val others = scoped.filter { it.key != w.key && it.translation.isNotBlank() }
                            .shuffled().take(3).map { it.translation }
                        (others + w.translation.ifBlank { w.word }).shuffled()
                    }
                    Text(w.word, color = pal.text, fontSize = 28.sp, fontWeight = FontWeight.Bold)
                    options.forEach { opt ->
                        val isCorrect = opt == w.translation
                        Box(
                            Modifier
                                .fillMaxWidth()
                                .clip(shape)
                                .background(pal.surface2)
                                .border(
                                    1.dp,
                                    when {
                                        feedback == null -> pal.border
                                        isCorrect -> pal.success
                                        else -> pal.border
                                    },
                                    shape,
                                )
                                .clickable(enabled = feedback == null) {
                                    feedback = isCorrect to w.translation
                                }
                                .padding(14.dp)
                        ) {
                            Text(opt, color = pal.text, fontSize = 15.sp)
                        }
                    }
                }

                MobilePracticeMode.Listening, MobilePracticeMode.Typing -> {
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
                        modifier = Modifier.fillMaxWidth(),
                    )
                    if (feedback == null) {
                        Button(
                            onClick = {
                                val ok = typed.trim().equals(w.word.trim(), ignoreCase = true)
                                feedback = ok to w.word
                            },
                            colors = ButtonDefaults.buttonColors(containerColor = pal.accent),
                            shape = shape,
                            modifier = Modifier.fillMaxWidth(),
                        ) { Text("Проверить", color = pal.accentFg) }
                    }
                }
            }

            if (feedback != null) {
                val (ok, corr) = feedback!!
                Text(
                    if (ok) "Верно" else "Правильно: $corr",
                    color = if (ok) pal.success else pal.badRed,
                    fontWeight = FontWeight.SemiBold,
                )
                Button(
                    onClick = { rateWord(w, if (ok) 2 else 0) },
                    colors = ButtonDefaults.buttonColors(containerColor = pal.accent),
                    shape = shape,
                    modifier = Modifier.fillMaxWidth(),
                ) { Text("Дальше", color = pal.accentFg) }
            }
        }
    }
}

@Composable
private fun DictionaryMobileTab(
    pal: Palette,
    vocab: List<VocabWord>,
    onSpeak: (String, String) -> Unit,
    onUpdateVocab: (List<VocabWord>) -> Unit,
) {
    val shape = RoundedCornerShape(4.dp)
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
                            onUpdateVocab(listOf(item) + vocab.filterNot { it.key == item.key })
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

        LazyColumn(verticalArrangement = Arrangement.spacedBy(8.dp)) {
            items(filtered, key = { it.key.ifBlank { it.word } }) { w ->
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
                    TextButton(onClick = { onUpdateVocab(vocab.filterNot { it.key == w.key }) }) {
                        Text("Удалить", color = pal.mutedDim, fontSize = 12.sp)
                    }
                }
            }
        }
    }
}
