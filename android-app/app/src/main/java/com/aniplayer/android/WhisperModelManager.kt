package com.aniplayer.android

import android.content.Context
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.isActive
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import okhttp3.Request
import java.io.File
import java.io.FileOutputStream
import kotlin.coroutines.coroutineContext

data class ModelDownloadUiState(
    val downloadingId: String? = null,
    val progress: Float = 0f,
    val statusText: String? = null,
    val isError: Boolean = false,
    val downloadedIds: Set<String> = emptySet(),
    val version: Int = 0,
)

data class WhisperModelSpec(
    val id: String,
    val name: String,
    val fileName: String,
    val sizeMb: Int,
    val note: String,
    val url: String,
)

object WhisperModelManager {
    private const val PREFS = "aniplayer_whisper_prefs"
    private const val KEY_ACTIVE_MODEL = "active_model_id"
    private const val KEY_ASR_LANG = "asr_lang"

    val MODELS: List<WhisperModelSpec> = listOf(
        WhisperModelSpec(
            id = "tiny_q8",
            name = "Tiny (Q8_0 · KleidiAI)",
            fileName = "ggml-tiny-q8_0.bin",
            sizeMb = 43,
            note = "Рекомендуется: ARM64 KleidiAI SME2/I8MM — максимальная скорость на телефоне",
            url = "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-tiny-q8_0.bin",
        ),
        WhisperModelSpec(
            id = "base_q8",
            name = "Base (Q8_0 · Баланс)",
            fileName = "ggml-base-q8_0.bin",
            sizeMb = 82,
            note = "Лучший баланс для Pixel / Snapdragon: KleidiAI + высокая точность",
            url = "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-base-q8_0.bin",
        ),
        WhisperModelSpec(
            id = "small_q8",
            name = "Small (Q8_0 · Точная)",
            fileName = "ggml-small-q8_0.bin",
            sizeMb = 264,
            note = "Высокая точность речи с ускорением KleidiAI ARM64",
            url = "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-small-q8_0.bin",
        ),
        WhisperModelSpec(
            id = "turbo_q8",
            name = "Large-v3 Turbo (Q8_0)",
            fileName = "ggml-large-v3-turbo-q8_0.bin",
            sizeMb = 874,
            note = "Максимальное качество с KleidiAI для флагманов (8+ ГБ ОЗУ)",
            url = "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-large-v3-turbo-q8_0.bin",
        ),
        WhisperModelSpec(
            id = "tiny",
            name = "Tiny (FP16)",
            fileName = "ggml-tiny.bin",
            sizeMb = 75,
            note = "FP16 с llamafile NEON GEMM (без квантования)",
            url = "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-tiny.bin",
        ),
        WhisperModelSpec(
            id = "base",
            name = "Base (FP16)",
            fileName = "ggml-base.bin",
            sizeMb = 142,
            note = "FP16 с llamafile NEON GEMM",
            url = "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-base.bin",
        ),
        WhisperModelSpec(
            id = "small",
            name = "Small (FP16)",
            fileName = "ggml-small.bin",
            sizeMb = 466,
            note = "Полная точность Small FP16",
            url = "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-small.bin",
        ),
    )

    private val http = SharedHttp.withReadTimeout(120)

    // Serialize all native Whisper inference and reuse the loaded KleidiAI-repacked context
    // across Stage 1 -> Stage 2 -> next episode (zero reload / repack overhead).
    private val transcribeMutex = Mutex()
    @OptIn(ExperimentalCoroutinesApi::class)
    private val asrDispatcher = Dispatchers.IO.limitedParallelism(1)
    private var cachedCtxPtr: Long = 0L
    @Volatile
    private var cachedModelPath: String? = null
    @Volatile
    private var invalidateCachedCtx: Boolean = false

    /**
     * Frees the cached native whisper_context* immediately if no transcription is currently holding transcribeMutex.
     * Called from MainActivity.onTrimMemory() and deleteModel() so large models (264-874 MB) don't cause LMK kills.
     */
    fun releaseCachedContextIfIdle() {
        if (transcribeMutex.tryLock()) {
            try {
                if (cachedCtxPtr != 0L) {
                    WhisperNative.nativeFreeContext(cachedCtxPtr)
                    cachedCtxPtr = 0L
                    cachedModelPath = null
                }
                invalidateCachedCtx = false
            } finally {
                transcribeMutex.unlock()
            }
        } else {
            invalidateCachedCtx = true
        }
    }

    /**
     * Cleans up orphaned legacy Q5 models, removed Silero VAD model, and stale PCM temp files on startup.
     */
    fun cleanupLegacyModels(context: Context) {
        runCatching {
            val dir = modelsDir(context)
            val legacyNames = listOf(
                "ggml-tiny-q5_1.bin", "ggml-tiny-q5_1.bin.part",
                "ggml-base-q5_1.bin", "ggml-base-q5_1.bin.part",
                "ggml-small-q5_1.bin", "ggml-small-q5_1.bin.part",
                "ggml-large-v3-turbo-q5_0.bin", "ggml-large-v3-turbo-q5_0.bin.part",
                "ggml-silero-v6.2.0.bin", "ggml-silero-v6.2.0.bin.part",
            )
            for (name in legacyNames) {
                File(dir, name).takeIf { it.exists() }?.delete()
            }
            val now = System.currentTimeMillis()
            context.cacheDir.listFiles()?.forEach { f ->
                if (f.isFile && (f.name.startsWith("asr_pcm_") || f.name.startsWith("asr_s1_") || f.name.startsWith("asr_s2_"))) {
                    if (now - f.lastModified() > 3600_000L) f.delete()
                }
            }
        }
    }

    fun refreshDownloadedIds(context: Context): Set<String> {
        val ids = MODELS.filter { isDownloaded(context, it) }.map { it.id }.toSet()
        if (_downloadState.value.downloadedIds != ids) {
            _downloadState.value = _downloadState.value.copy(downloadedIds = ids)
        }
        return ids
    }

    fun modelsDir(context: Context): File =
        File(context.filesDir, "whisper_models").apply { mkdirs() }

    fun modelFile(context: Context, spec: WhisperModelSpec): File =
        File(modelsDir(context), spec.fileName)

    fun isDownloaded(context: Context, spec: WhisperModelSpec): Boolean {
        val f = modelFile(context, spec)
        return f.exists() && f.length() > 10 * 1024 * 1024
    }

    fun getActiveModelId(context: Context): String {
        val saved = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
            .getString(KEY_ACTIVE_MODEL, "tiny_q8") ?: "tiny_q8"
        return if (MODELS.any { it.id == saved }) saved else "tiny_q8"
    }

    fun setActiveModelId(context: Context, id: String) {
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
            .edit().putString(KEY_ACTIVE_MODEL, id).apply()
    }

    fun getAsrLang(context: Context): String =
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
            .getString(KEY_ASR_LANG, "auto") ?: "auto"

    fun setAsrLang(context: Context, lang: String) {
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
            .edit().putString(KEY_ASR_LANG, lang).apply()
    }

    fun activeDownloadedModel(context: Context): WhisperModelSpec? {
        val activeId = getActiveModelId(context)
        val selected = MODELS.find { it.id == activeId }
        if (selected != null && isDownloaded(context, selected)) return selected
        return MODELS.firstOrNull { isDownloaded(context, it) }
    }

    private val _downloadState = MutableStateFlow(ModelDownloadUiState())
    val downloadState: StateFlow<ModelDownloadUiState> = _downloadState.asStateFlow()

    fun startBackgroundDownload(context: Context, spec: WhisperModelSpec) {
        if (_downloadState.value.downloadingId != null) return
        _downloadState.value = _downloadState.value.copy(
            downloadingId = spec.id,
            progress = 0f,
            statusText = "Загрузка ${spec.name} в фоне...",
            isError = false,
        )
        runCatching {
            ModelDownloadService.start(context, spec.id)
        }.onFailure { err ->
            android.util.Log.e("AniPlayerModelDL", "Failed to start ModelDownloadService", err)
            _downloadState.value = _downloadState.value.copy(
                downloadingId = null,
                progress = 0f,
                statusText = "Ошибка запуска загрузки: ${err.message}",
                isError = true,
            )
        }
    }

    fun cancelBackgroundDownload(context: Context) {
        ModelDownloadService.cancel(context)
    }

    fun markCancelled() {
        _downloadState.value = _downloadState.value.copy(
            downloadingId = null,
            progress = 0f,
            statusText = "Загрузка приостановлена (можно докачать позже)",
        )
    }

    fun deleteModel(context: Context, spec: WhisperModelSpec): Boolean {
        val f = modelFile(context, spec)
        if (cachedModelPath == f.absolutePath) {
            releaseCachedContextIfIdle()
        }
        val tmp = File(modelsDir(context), "${spec.fileName}.part")
        tmp.delete()
        val ok = f.delete()
        val ids = MODELS.filter { isDownloaded(context, it) }.map { it.id }.toSet()
        // If deleted model was active, automatically point KEY_ACTIVE_MODEL to the first remaining downloaded model
        if (getActiveModelId(context) == spec.id) {
            val nextActive = MODELS.firstOrNull { it.id in ids }?.id ?: "tiny_q8"
            setActiveModelId(context, nextActive)
        }
        _downloadState.value = _downloadState.value.copy(
            statusText = "Удалена ${spec.name}",
            isError = false,
            downloadedIds = ids,
            version = _downloadState.value.version + 1,
        )
        return ok
    }

    /**
     * Resumable HTTP Range download running inside ModelDownloadService so leaving Settings
     * or minimizing the app NEVER cancels or loses download progress.
     */
    suspend fun runResumableDownload(
        context: Context,
        spec: WhisperModelSpec,
        onProgress: (Float) -> Unit,
    ): Result<File> = withContext(Dispatchers.IO) {
        runCatching {
            val dest = modelFile(context, spec)
            val tmp = File(modelsDir(context), "${spec.fileName}.part")
            val minValidBytes = 10L * 1024L * 1024L

            var attempt = 0
            var finished = false
            var lastErr: Exception? = null

            while (attempt < 3 && !finished && coroutineContext.isActive) {
                attempt++
                try {
                    val existingBytes = if (tmp.exists()) tmp.length() else 0L
                    val reqBuilder = Request.Builder()
                        .url(spec.url)
                        .header("User-Agent", "AniPlayerAndroid/1.0")
                    if (existingBytes > 0L) {
                        reqBuilder.header("Range", "bytes=$existingBytes-")
                    }
                    http.newCall(reqBuilder.build()).execute().use { resp ->
                        // HTTP 416 means .part already has the full file on disk!
                        if (resp.code == 416 && existingBytes >= minValidBytes) {
                            finished = true
                            return@use
                        }
                        if (!resp.isSuccessful && resp.code != 206) {
                            error("HTTP ${resp.code}")
                        }
                        val isResume = resp.code == 206 && existingBytes > 0L
                        val body = resp.body ?: error("Пустой ответ сервера")
                        val contentLen = body.contentLength()
                        val total = if (contentLen > 0L) {
                            if (isResume) existingBytes + contentLen else contentLen
                        } else {
                            spec.sizeMb.toLong() * 1024L * 1024L
                        }
                        var readTotal = if (isResume) existingBytes else 0L
                        var lastUiEmitMs = 0L
                        val buf = ByteArray(64 * 1024)
                        body.byteStream().use { input ->
                            FileOutputStream(tmp, isResume).use { out ->
                                while (coroutineContext.isActive) {
                                    val n = input.read(buf)
                                    if (n < 0) break
                                    out.write(buf, 0, n)
                                    readTotal += n
                                    val now = System.currentTimeMillis()
                                    if (now - lastUiEmitMs >= 150L) {
                                        lastUiEmitMs = now
                                        val pct = (readTotal.toFloat() / total.toFloat()).coerceIn(0f, 0.99f)
                                        _downloadState.value = _downloadState.value.copy(
                                            downloadingId = spec.id,
                                            progress = pct,
                                            isError = false,
                                        )
                                        onProgress(pct)
                                    }
                                }
                                out.flush()
                            }
                        }
                        if (!coroutineContext.isActive) error("Загрузка отменена")
                        if (contentLen > 0L && readTotal < total) {
                            error("Обрыв соединения (${readTotal / (1024 * 1024)}/${total / (1024 * 1024)} МБ)")
                        }
                        finished = true
                    }
                } catch (e: Exception) {
                    lastErr = e
                    if (!coroutineContext.isActive) throw e
                }
            }

            if (!finished) {
                throw (lastErr ?: IllegalStateException("Не удалось скачать модель"))
            }
            if (!tmp.exists() || tmp.length() < minValidBytes) {
                error("Файл модели повреждён или неполный (${tmp.length() / (1024 * 1024)} МБ)")
            }
            if (dest.exists()) dest.delete()
            if (!tmp.renameTo(dest)) {
                tmp.copyTo(dest, overwrite = true)
                tmp.delete()
            }
            setActiveModelId(context, spec.id)
            onProgress(1f)
            val ids = MODELS.filter { isDownloaded(context, it) }.map { it.id }.toSet()
            _downloadState.value = ModelDownloadUiState(
                downloadingId = null,
                progress = 1f,
                statusText = "Модель ${spec.name} скачана и выбрана",
                isError = false,
                downloadedIds = ids,
                version = _downloadState.value.version + 1,
            )
            dest
        }.onFailure { err ->
            val ids = MODELS.filter { isDownloaded(context, it) }.map { it.id }.toSet()
            if (_downloadState.value.downloadingId == spec.id) {
                _downloadState.value = _downloadState.value.copy(
                    downloadingId = null,
                    statusText = "Ошибка загрузки: ${err.message}",
                    isError = true,
                    downloadedIds = ids,
                )
            }
        }
    }

    /**
     * Transcribes a local media file on-device using the active downloaded whisper.cpp GGML model.
     * Uses KleidiAI + llamafile + flash_attn + native Silero VAD + cached native context.
     */
    suspend fun transcribeLocalFile(
        context: Context,
        mediaFilePath: String,
        langOverride: String? = null,
        translateToEn: Boolean = false,
        baseOffsetMs: Long = 0L,
        startCueIndex: Int = 1,
        progressStartPct: Int = 0,
        progressEndPct: Int = 100,
        onDecodedSamples: ((Long) -> Unit)? = null,
        onStatus: (String) -> Unit,
        onPartialSrt: ((String) -> Unit)? = null,
    ): Result<String> = withContext(asrDispatcher) {
        val pcmFile = File(context.cacheDir, "asr_pcm_${mediaFilePath.hashCode()}_${System.nanoTime()}.raw")
        try {
            if (!WhisperNative.isLoaded) {
                error("Нативный движок whisper_jni не загружен в сборке")
            }
            val spec = activeDownloadedModel(context)
                ?: error("Сначала скачайте модель Whisper в Настройках")

            onStatus("Декодирование аудио...")
            val totalSamples = AudioDecoder.decodeTo16kMonoPcm16File(
                filePath = mediaFilePath,
                outPcmFile = pcmFile,
                isCancelled = { !coroutineContext.isActive },
                onProgress = { p -> onStatus("Декодирование аудио: ${(p * 100).toInt()}%") },
            )
            coroutineContext.ensureActive()
            if (totalSamples <= 0L) error("Аудиодорожка не найдена")
            onDecodedSamples?.invoke(totalSamples)

            val modelPath = modelFile(context, spec).absolutePath

            val srtResult = transcribeMutex.withLock {
                coroutineContext.ensureActive()
                WhisperNative.nativeResetCancel()
                val prevPrio = runCatching {
                    android.os.Process.getThreadPriority(android.os.Process.myTid())
                }.getOrDefault(android.os.Process.THREAD_PRIORITY_DEFAULT)
                runCatching {
                    android.os.Process.setThreadPriority(android.os.Process.THREAD_PRIORITY_MORE_FAVORABLE)
                }
                try {
                    if (invalidateCachedCtx || (cachedCtxPtr != 0L && cachedModelPath != modelPath)) {
                        if (cachedCtxPtr != 0L) {
                            WhisperNative.nativeFreeContext(cachedCtxPtr)
                            cachedCtxPtr = 0L
                            cachedModelPath = null
                        }
                        invalidateCachedCtx = false
                    }
                    if (cachedCtxPtr == 0L) {
                        onStatus("Загрузка модели ${spec.name}...")
                        val ptr = WhisperNative.nativeInitContext(modelPath)
                        if (ptr == 0L) error("Не удалось инициализировать модель ${spec.name}")
                        cachedCtxPtr = ptr
                        cachedModelPath = modelPath
                    }
                    val ctxPtr = cachedCtxPtr
                    val configuredLang = getAsrLang(context)
                    val lang = if (configuredLang == "auto" && !langOverride.isNullOrBlank()) {
                        langOverride
                    } else {
                        configuredLang
                    }
                    // Exact BIG+MID performance core count (prevents LITTLE-core barrier stalls on 1+3+4 / 2+6 SoCs)
                    val threads = WhisperNative.perfCoreCount()
                    val chunkSamples = AudioDecoder.TARGET_RATE * 30
                    val rawBuf = ByteArray(chunkSamples * 2)
                    val reusableFloat = FloatArray(chunkSamples)
                    val fullSrt = StringBuilder()
                    var processedSamples = 0L
                    var cueIdx = startCueIndex.coerceAtLeast(1)
                    var speedLabel = ""

                    pcmFile.inputStream().buffered(65_536).use { inp ->
                        while (processedSamples < totalSamples && coroutineContext.isActive) {
                            val toReadSamples = minOf(chunkSamples.toLong(), totalSamples - processedSamples).toInt()
                            val toReadBytes = toReadSamples * 2
                            var readBytes = 0
                            while (readBytes < toReadBytes) {
                                val r = inp.read(rawBuf, readBytes, toReadBytes - readBytes)
                                if (r <= 0) break
                                readBytes += r
                            }
                            val gotSamples = readBytes / 2
                            if (gotSamples <= 0) break

                            val pcmFloat = if (gotSamples == chunkSamples) reusableFloat else FloatArray(gotSamples)
                            // Compute max RMS across 1-second sub-windows so short quiet dialogue is NEVER skipped!
                            val subWin = AudioDecoder.TARGET_RATE
                            var maxSubRms = 0.0
                            var subSumSq = 0.0
                            var subCount = 0
                            for (i in 0 until gotSamples) {
                                val lo = rawBuf[i * 2].toInt() and 0xFF
                                val hi = rawBuf[i * 2 + 1].toInt()
                                val v = ((hi shl 8) or lo) / 32768f
                                pcmFloat[i] = v
                                subSumSq += (v * v).toDouble()
                                subCount++
                                if (subCount >= subWin || i == gotSamples - 1) {
                                    val r = kotlin.math.sqrt(subSumSq / subCount.toDouble())
                                    if (r > maxSubRms) maxSubRms = r
                                    subSumSq = 0.0
                                    subCount = 0
                                }
                            }
                            val offsetMs = baseOffsetMs + (processedSamples * 1000L) / AudioDecoder.TARGET_RATE
                            val frac = (processedSamples.toFloat() / totalSamples.toFloat()).coerceIn(0f, 1f)
                            val pct = (progressStartPct + (progressEndPct - progressStartPct) * frac).toInt().coerceIn(0, 99)
                            runCatching { onStatus("Распознавание (${spec.name}): $pct%$speedLabel") }

                            // Skip only truly silent chunks (max 1s sub-window RMS < 0.005)
                            if (maxSubRms >= 0.005) {
                                val t0 = System.nanoTime()
                                val chunkSrt = WhisperNative.transcribeChunk(
                                    ctxPtr = ctxPtr,
                                    samples = pcmFloat,
                                    offsetMs = offsetMs,
                                    startIndex = cueIdx,
                                    lang = lang,
                                    threads = threads,
                                    translateToEn = translateToEn,
                                )
                                if (!coroutineContext.isActive) break
                                val chunkSec = ((System.nanoTime() - t0) / 1_000_000_000.0).coerceAtLeast(0.05)
                                val audioSec = gotSamples.toDouble() / AudioDecoder.TARGET_RATE.toDouble()
                                val rtf = audioSec / chunkSec
                                val remAudioSec = (totalSamples - processedSamples - gotSamples).coerceAtLeast(0L).toDouble() / AudioDecoder.TARGET_RATE.toDouble()
                                val etaSec = (remAudioSec / rtf.coerceAtLeast(0.1)).toInt()
                                val timings = runCatching { WhisperNative.nativeGetLastTimings(ctxPtr) }.getOrDefault("")
                                val tPart = if (timings.isNotBlank()) " · ${threads}t · $timings" else " · ${threads}t"
                                speedLabel = if (etaSec >= 5) " · ${"%.1f".format(rtf)}× · ~${etaSec}с$tPart" else " · ${"%.1f".format(rtf)}×$tPart"
                                if (chunkSrt.isNotBlank()) {
                                    fullSrt.append(chunkSrt)
                                    cueIdx += chunkSrt.split("\n\n").count { it.isNotBlank() }
                                    runCatching { onPartialSrt?.invoke(fullSrt.toString()) }
                                }
                            }
                            processedSamples += gotSamples
                        }
                    }

                    coroutineContext.ensureActive()
                    fullSrt.toString()
                } finally {
                    runCatching { android.os.Process.setThreadPriority(prevPrio) }
                }
            }
            Result.success(srtResult)
        } catch (ce: kotlinx.coroutines.CancellationException) {
            throw ce
        } catch (t: Throwable) {
            Result.failure(t)
        } finally {
            runCatching { pcmFile.delete() }
        }
    }
}
