package com.aniplayer.android

import android.content.Context
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import okhttp3.OkHttpClient
import okhttp3.Request
import java.io.File
import java.io.FileOutputStream
import java.util.concurrent.TimeUnit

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

    private val http = OkHttpClient.Builder()
        .connectTimeout(15, TimeUnit.SECONDS)
        .readTimeout(60, TimeUnit.SECONDS)
        .followRedirects(true)
        .build()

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

    fun deleteModel(context: Context, spec: WhisperModelSpec): Boolean {
        val f = modelFile(context, spec)
        val tmp = File(modelsDir(context), "${spec.fileName}.part")
        tmp.delete()
        return f.delete()
    }

    suspend fun downloadModel(
        context: Context,
        spec: WhisperModelSpec,
        onProgress: (Float) -> Unit,
    ): Result<File> = withContext(Dispatchers.IO) {
        runCatching {
            val dest = modelFile(context, spec)
            val tmp = File(modelsDir(context), "${spec.fileName}.part")
            val req = Request.Builder().url(spec.url).build()
            http.newCall(req).execute().use { resp ->
                if (!resp.isSuccessful) error("HTTP ${resp.code}")
                val body = resp.body ?: error("Empty body")
                val total = body.contentLength().takeIf { it > 0 }
                    ?: (spec.sizeMb.toLong() * 1024L * 1024L)
                var readTotal = 0L
                val buf = ByteArray(64 * 1024)
                body.byteStream().use { input ->
                    FileOutputStream(tmp).use { out ->
                        while (true) {
                            val n = input.read(buf)
                            if (n < 0) break
                            out.write(buf, 0, n)
                            readTotal += n
                            onProgress((readTotal.toFloat() / total.toFloat()).coerceIn(0f, 0.99f))
                        }
                    }
                }
            }
            if (dest.exists()) dest.delete()
            if (!tmp.renameTo(dest)) error("Не удалось сохранить модель")
            setActiveModelId(context, spec.id)
            onProgress(1f)
            dest
        }
    }

    /**
     * Transcribes a local media file on-device using the active downloaded whisper.cpp GGML model.
     */
    suspend fun transcribeLocalFile(
        context: Context,
        mediaFilePath: String,
        onStatus: (String) -> Unit,
    ): Result<String> = withContext(Dispatchers.Default) {
        runCatching {
            if (!WhisperNative.isLoaded) {
                error("Нативный движок whisper_jni не загружен в сборке")
            }
            val spec = activeDownloadedModel(context)
                ?: error("Сначала скачайте модель Whisper в Настройках")
            onStatus("Декодирование аудио...")
            val pcm = AudioDecoder.decodeTo16kMono(mediaFilePath)
            if (pcm.isEmpty()) error("Аудиодорожка не найдена")

            onStatus("Загрузка модели ${spec.name}...")
            val ctxPtr = WhisperNative.nativeInitContext(modelFile(context, spec).absolutePath)
            if (ctxPtr == 0L) error("Не удалось инициализировать модель ${spec.name}")

            try {
                onStatus("Распознавание речи (${spec.name})...")
                val lang = getAsrLang(context)
                val threads = (Runtime.getRuntime().availableProcessors() / 2).coerceIn(2, 6)
                val srt = WhisperNative.nativeTranscribePcm(ctxPtr, pcm, lang, threads)
                if (srt.isBlank()) error("Речь не распознана")
                srt
            } finally {
                WhisperNative.nativeFreeContext(ctxPtr)
            }
        }
    }
}
