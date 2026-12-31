package com.aniplayer.android

import android.content.Context
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.isActive
import kotlinx.coroutines.withContext
import okhttp3.OkHttpClient
import okhttp3.Request
import java.io.File
import java.io.FileOutputStream
import java.util.concurrent.TimeUnit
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
            id = "tiny",
            name = "Tiny",
            fileName = "ggml-tiny.bin",
            sizeMb = 75,
            note = "Максимальная скорость, базовое качество",
            url = "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-tiny.bin",
        ),
        WhisperModelSpec(
            id = "base",
            name = "Base",
            fileName = "ggml-base.bin",
            sizeMb = 142,
            note = "Быстрая модель для простых диалогов",
            url = "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-base.bin",
        ),
        WhisperModelSpec(
            id = "small_q5",
            name = "Small (Q5_1)",
            fileName = "ggml-small-q5_1.bin",
            sizeMb = 190,
            note = "Рекомендуется для телефонов: точность + скорость",
            url = "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-small-q5_1.bin",
        ),
        WhisperModelSpec(
            id = "small",
            name = "Small (FP16)",
            fileName = "ggml-small.bin",
            sizeMb = 466,
            note = "Полная точность Small без квантования",
            url = "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-small.bin",
        ),
        WhisperModelSpec(
            id = "turbo_q5",
            name = "Large-v3 Turbo (Q5_0)",
            fileName = "ggml-large-v3-turbo-q5_0.bin",
            sizeMb = 574,
            note = "Максимальное качество для флагманов (Pixel / Snapdragon)",
            url = "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-large-v3-turbo-q5_0.bin",
        ),
    )

    private val http = SharedHttp.withReadTimeout(120)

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

    fun getActiveModelId(context: Context): String =
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
            .getString(KEY_ACTIVE_MODEL, "small_q5") ?: "small_q5"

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
        )
        ModelDownloadService.start(context, spec.id)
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
        val tmp = File(modelsDir(context), "${spec.fileName}.part")
        tmp.delete()
        val ok = f.delete()
        val ids = MODELS.filter { isDownloaded(context, it) }.map { it.id }.toSet()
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
                        val buf = ByteArray(64 * 1024)
                        body.byteStream().use { input ->
                            FileOutputStream(tmp, isResume).use { out ->
                                while (coroutineContext.isActive) {
                                    val n = input.read(buf)
                                    if (n < 0) break
                                    out.write(buf, 0, n)
                                    readTotal += n
                                    val pct = (readTotal.toFloat() / total.toFloat()).coerceIn(0f, 0.99f)
                                    _downloadState.value = _downloadState.value.copy(
                                        downloadingId = spec.id,
                                        progress = pct,
                                        isError = false,
                                    )
                                    onProgress(pct)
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
     * Streams 16kHz PCM16 via disk + 45s chunks so RAM stays minimal on ARM Android devices.
     */
    suspend fun transcribeLocalFile(
        context: Context,
        mediaFilePath: String,
        langOverride: String? = null,
        translateToEn: Boolean = false,
        onStatus: (String) -> Unit,
        onPartialSrt: ((String) -> Unit)? = null,
    ): Result<String> = withContext(Dispatchers.Default) {
        val pcmFile = File(context.cacheDir, "asr_pcm_${mediaFilePath.hashCode()}_${System.currentTimeMillis()}.raw")
        runCatching {
            if (!WhisperNative.isLoaded) {
                error("Нативный движок whisper_jni не загружен в сборке")
            }
            val spec = activeDownloadedModel(context)
                ?: error("Сначала скачайте модель Whisper в Настройках")

            onStatus("Декодирование аудио...")
            val totalSamples = AudioDecoder.decodeTo16kMonoPcm16File(
                filePath = mediaFilePath,
                outPcmFile = pcmFile,
                onProgress = { p -> onStatus("Декодирование аудио: ${(p * 100).toInt()}%") },
            )
            if (totalSamples <= 0L) error("Аудиодорожка не найдена")

            onStatus("Загрузка модели ${spec.name}...")
            val ctxPtr = WhisperNative.nativeInitContext(modelFile(context, spec).absolutePath)
            if (ctxPtr == 0L) error("Не удалось инициализировать модель ${spec.name}")

            try {
                val configuredLang = getAsrLang(context)
                val lang = if (configuredLang == "auto" && !langOverride.isNullOrBlank()) {
                    langOverride
                } else {
                    configuredLang
                }
                // Optimal thread count for 8-core ARM big.LITTLE CPUs (leaves 2 cores for ExoPlayer + UI)
                val cores = Runtime.getRuntime().availableProcessors()
                val threads = (cores - 2).coerceIn(4, 6).coerceAtMost(cores.coerceAtLeast(1))
                // Exact 30s Whisper encoder window (eliminates wasted 2nd encoder pass of 45s chunks = +33% faster!)
                val chunkSamples = AudioDecoder.TARGET_RATE * 30 // 30s (~1.9 MB reusable float buffer)
                val rawBuf = ByteArray(chunkSamples * 2)
                val reusableFloat = FloatArray(chunkSamples)
                val fullSrt = StringBuilder()
                var processedSamples = 0L
                var cueIdx = 1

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
                        var sumSq = 0.0
                        for (i in 0 until gotSamples) {
                            val lo = rawBuf[i * 2].toInt() and 0xFF
                            val hi = rawBuf[i * 2 + 1].toInt()
                            val v = ((hi shl 8) or lo) / 32768f
                            pcmFloat[i] = v
                            sumSq += (v * v).toDouble()
                        }
                        val rms = kotlin.math.sqrt(sumSq / gotSamples.toDouble())
                        val offsetMs = (processedSamples * 1000L) / AudioDecoder.TARGET_RATE
                        val pct = ((processedSamples.toFloat() / totalSamples.toFloat()) * 100f).toInt().coerceIn(0, 99)
                        runCatching { onStatus("Распознавание (${spec.name}): $pct%") }

                        // Skip pure-silence chunks (saves encoder passes on quiet credits/pauses)
                        if (rms >= 0.0025) {
                            val chunkSrt = runCatching {
                                WhisperNative.transcribeChunk(
                                    ctxPtr = ctxPtr,
                                    samples = pcmFloat,
                                    offsetMs = offsetMs,
                                    startIndex = cueIdx,
                                    lang = lang,
                                    translateToEn = translateToEn,
                                    threads = threads,
                                )
                            }.getOrDefault("")
                            if (chunkSrt.isNotBlank()) {
                                fullSrt.append(chunkSrt)
                                cueIdx += chunkSrt.split("\n\n").count { it.isNotBlank() }
                                runCatching { onPartialSrt?.invoke(fullSrt.toString()) }
                            }
                        }
                        processedSamples += gotSamples
                    }
                }

                if (!coroutineContext.isActive) error("Распознавание отменено")
                val result = fullSrt.toString()
                if (result.isBlank()) error("Речь не распознана")
                result
            } finally {
                WhisperNative.nativeFreeContext(ctxPtr)
            }
        }.also {
            runCatching { pcmFile.delete() }
        }
    }
}
