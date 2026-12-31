package com.aniplayer.android

import android.content.Context
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.isActive
import kotlinx.coroutines.sync.Semaphore
import kotlinx.coroutines.sync.withPermit
import kotlinx.coroutines.withContext
import java.util.concurrent.atomic.AtomicInteger
import java.util.concurrent.atomic.AtomicLong
import kotlinx.serialization.Serializable
import kotlinx.serialization.encodeToString
import kotlinx.serialization.json.Json
import okhttp3.OkHttpClient
import okhttp3.Request
import java.io.File
import java.io.FileOutputStream
import java.net.URI
import java.util.concurrent.TimeUnit
import javax.crypto.Cipher
import javax.crypto.spec.IvParameterSpec
import javax.crypto.spec.SecretKeySpec

@Serializable
data class OfflineDownloadItem(
    val id: String,
    val releaseId: Long,
    val title: String,
    val poster: String? = null,
    val episode: Int,
    val mode: String,
    val qualityLabel: String,
    val filePath: String,
    val sizeBytes: Long = 0L,
    val createdAt: Long = 0L,
)

object HlsMediaHelper {
    private const val UA = "Mozilla/5.0 (Linux; Android 15) AppleWebKit/537.36 Chrome/131.0 Mobile Safari/537.36"
    private val json = Json { ignoreUnknownKeys = true; encodeDefaults = true }
    private val http = SharedHttp.withReadTimeout(25)

    fun downloadsDir(context: Context): File =
        File(context.filesDir, "offline_downloads").apply { mkdirs() }

    private fun indexFile(context: Context): File =
        File(context.filesDir, "offline_downloads.json")

    fun loadDownloads(context: Context): List<OfflineDownloadItem> {
        val f = indexFile(context)
        if (!f.exists()) return emptyList()
        return runCatching {
            json.decodeFromString<List<OfflineDownloadItem>>(f.readText())
                .filter { File(it.filePath).exists() }
        }.getOrDefault(emptyList())
    }

    fun saveDownloads(context: Context, list: List<OfflineDownloadItem>) {
        runCatching { indexFile(context).writeText(json.encodeToString(list)) }
    }

    fun deleteDownload(context: Context, item: OfflineDownloadItem): List<OfflineDownloadItem> {
        File(item.filePath).delete()
        val next = loadDownloads(context).filterNot { it.id == item.id }
        saveDownloads(context, next)
        return next
    }

    private fun resolveUrl(base: String, rel: String): String {
        if (rel.startsWith("http://") || rel.startsWith("https://")) return rel
        return runCatching { URI(base).resolve(rel).toString() }.getOrDefault(rel)
    }

    private val rateLimitUntilMs = AtomicLong(0L)

    private fun fetchBytes(url: String, referer: String?, retries: Int = 5): ByteArray {
        var lastErr: Exception? = null
        for (attempt in 1..retries) {
            try {
                // Respect shared cooldown if another worker recently hit HTTP 429
                val waitMs = rateLimitUntilMs.get() - System.currentTimeMillis()
                if (waitMs > 0L) {
                    Thread.sleep(waitMs.coerceAtMost(15_000L))
                }
                val b = Request.Builder().url(url).header("User-Agent", UA)
                if (!referer.isNullOrBlank()) {
                    b.header("Referer", referer)
                    b.header("Origin", referer.trimEnd('/'))
                }
                val (code, retryAfterHeader, bytes) = http.newCall(b.build()).execute().use { resp ->
                    Triple(
                        resp.code,
                        resp.header("Retry-After"),
                        if (resp.isSuccessful) (resp.body?.bytes() ?: ByteArray(0)) else null,
                    )
                }
                if (bytes != null) return bytes
                if (code == 429 || code == 503) {
                    val retrySec = retryAfterHeader?.trim()?.toLongOrNull()?.coerceIn(1L, 15L)
                    val backoffMs = if (retrySec != null) {
                        retrySec * 1000L
                    } else {
                        (1200L * attempt).coerceAtMost(8000L)
                    }
                    val targetUntil = System.currentTimeMillis() + backoffMs
                    rateLimitUntilMs.updateAndGet { prev -> maxOf(prev, targetUntil) }
                    lastErr = IllegalStateException("HTTP $code")
                    if (attempt < retries) {
                        Thread.sleep(backoffMs)
                        continue
                    }
                }
                error("HTTP $code")
            } catch (e: Exception) {
                lastErr = e
                if (attempt < retries) Thread.sleep(450L * attempt)
            }
        }
        throw (lastErr ?: IllegalStateException("Ошибка сети"))
    }

    /**
     * Downloads an HLS stream (handling master playlist, separate TYPE=AUDIO tracks,
     * fMP4 EXT-X-MAP init segments, and AES-128 segments) into a local file.
     */
    suspend fun downloadHlsToTs(
        hlsUrl: String,
        referer: String?,
        destFile: File,
        preferLowestBandwidth: Boolean = false,
        preferAudioLang: String? = null,
        onProgress: (Float) -> Unit,
    ): Result<File> = withContext(Dispatchers.IO) {
        runCatching {
            var playlistUrl = hlsUrl
            var text = String(fetchBytes(playlistUrl, referer), Charsets.UTF_8)

            // 1. If master playlist and we want audio (for Whisper ASR), prefer separate TYPE=AUDIO URI!
            var pickedAudioOnly = false
            if (preferLowestBandwidth && text.contains("#EXT-X-MEDIA:") && text.contains("TYPE=AUDIO")) {
                data class AudioVariant(val uri: String, val lang: String, val name: String, val isDef: Boolean)
                val audioList = mutableListOf<AudioVariant>()
                val reUri = Regex("""URI="([^"]+)"""")
                val reLang = Regex("""LANGUAGE="([^"]*)"""")
                val reName = Regex("""NAME="([^"]*)"""")
                val reDef = Regex("""DEFAULT=(YES|NO)""", RegexOption.IGNORE_CASE)
                for (raw in text.lines()) {
                    val l = raw.trim()
                    if (l.startsWith("#EXT-X-MEDIA:") && l.contains("TYPE=AUDIO")) {
                        val u = reUri.find(l)?.groupValues?.get(1) ?: continue
                        val lang = reLang.find(l)?.groupValues?.get(1)?.lowercase().orEmpty()
                        val name = reName.find(l)?.groupValues?.get(1)?.lowercase().orEmpty()
                        val isDef = reDef.find(l)?.groupValues?.get(1)?.equals("YES", true) == true
                        audioList.add(AudioVariant(resolveUrl(playlistUrl, u), lang, name, isDef))
                    }
                }
                if (audioList.isNotEmpty()) {
                    val want = preferAudioLang?.lowercase().orEmpty()
                    val chosen = audioList.firstOrNull { a ->
                        when (want) {
                            "en" -> a.lang.startsWith("en") || a.name.contains("eng") || a.name.contains("dub")
                            "ja" -> a.lang.startsWith("ja") || a.lang.startsWith("jp") || a.name.contains("jap") || a.name.contains("orig")
                            "ru" -> a.lang.startsWith("ru") || a.name.contains("rus")
                            else -> want.isNotEmpty() && (a.lang.startsWith(want) || a.name.contains(want))
                        }
                    } ?: audioList.firstOrNull { it.isDef } ?: audioList.first()
                    playlistUrl = chosen.uri
                    text = String(fetchBytes(playlistUrl, referer), Charsets.UTF_8)
                    pickedAudioOnly = true
                }
            }

            // 2. Otherwise if master playlist, pick best or lowest-bandwidth media variant
            if (!pickedAudioOnly && text.contains("#EXT-X-STREAM-INF")) {
                val variants = mutableListOf<Pair<Long, String>>()
                val lines = text.lines()
                var i = 0
                while (i < lines.size) {
                    val l = lines[i].trim()
                    if (l.startsWith("#EXT-X-STREAM-INF")) {
                        val bw = Regex("""BANDWIDTH=(\d+)""").find(l)?.groupValues?.get(1)?.toLongOrNull() ?: 0L
                        val nextUrl = lines.getOrNull(i + 1)?.trim().orEmpty()
                        if (nextUrl.isNotEmpty() && !nextUrl.startsWith("#")) {
                            variants.add(bw to resolveUrl(playlistUrl, nextUrl))
                        }
                    }
                    i++
                }
                val picked = if (preferLowestBandwidth) {
                    variants.minByOrNull { it.first }?.second
                } else {
                    variants.maxByOrNull { it.first }?.second
                }
                if (picked != null) {
                    playlistUrl = picked
                    text = String(fetchBytes(playlistUrl, referer), Charsets.UTF_8)
                }
            }

            // 3. Parse EXT-X-MAP (fMP4 init segment), segments, and optional AES-128 key
            var initMapUrl: String? = null
            var currentKey: ByteArray? = null
            var currentIv: ByteArray? = null
            val segments = mutableListOf<Triple<String, ByteArray?, ByteArray?>>()
            var seq = 0

            for (rawLine in text.lines()) {
                val line = rawLine.trim()
                if (line.startsWith("#EXT-X-MEDIA-SEQUENCE:")) {
                    seq = line.substringAfter(":").trim().toIntOrNull() ?: 0
                } else if (line.startsWith("#EXT-X-MAP:")) {
                    val mapUri = Regex("""URI="([^"]+)"""").find(line)?.groupValues?.get(1)
                    if (mapUri != null && initMapUrl == null) {
                        initMapUrl = resolveUrl(playlistUrl, mapUri)
                    }
                } else if (line.startsWith("#EXT-X-KEY:")) {
                    if (line.contains("METHOD=NONE", ignoreCase = true)) {
                        currentKey = null
                        currentIv = null
                    } else if (line.contains("METHOD=AES-128", ignoreCase = true)) {
                        val keyUri = Regex("""URI="([^"]+)"""").find(line)?.groupValues?.get(1)
                        if (keyUri != null) {
                            currentKey = fetchBytes(resolveUrl(playlistUrl, keyUri), referer)
                        }
                        val ivHex = Regex("""IV=0x([0-9a-fA-F]+)""").find(line)?.groupValues?.get(1)
                        currentIv = ivHex?.let { hex ->
                            val padded = hex.padStart(32, '0').takeLast(32)
                            ByteArray(16) { idx -> padded.substring(idx * 2, idx * 2 + 2).toInt(16).toByte() }
                        }
                    }
                } else if (line.isNotEmpty() && !line.startsWith("#")) {
                    val segUrl = resolveUrl(playlistUrl, line)
                    val iv = currentIv ?: ByteArray(16).apply {
                        this[12] = ((seq shr 24) and 0xFF).toByte()
                        this[13] = ((seq shr 16) and 0xFF).toByte()
                        this[14] = ((seq shr 8) and 0xFF).toByte()
                        this[15] = (seq and 0xFF).toByte()
                    }
                    segments.add(Triple(segUrl, currentKey, if (currentKey != null) iv else null))
                    seq++
                }
            }

            if (segments.isEmpty()) error("Сегменты HLS не найдены")
            // If fMP4 init map is present, use .mp4 extension so Android MediaExtractor parses fMP4 cleanly
            val actualDest = if (initMapUrl != null && destFile.extension.equals("ts", true)) {
                File(destFile.parentFile, "${destFile.nameWithoutExtension}.mp4")
            } else {
                destFile
            }
            actualDest.parentFile?.mkdirs()
            val tmp = File(actualDest.parentFile, "${actualDest.name}.${System.nanoTime()}.part")
            try {
            FileOutputStream(tmp).use { out ->
                if (initMapUrl != null) {
                    val initBytes = fetchBytes(initMapUrl, referer)
                    if (initBytes.isNotEmpty()) out.write(initBytes)
                }
                // Parallel sliding-window HLS segment download (3 concurrent connections + 429 backoff, ordered write)
                val sem = Semaphore(3)
                val doneCount = AtomicInteger(0)
                val totalSegs = segments.size
                val windowSize = 9
                var startIdx = 0
                while (startIdx < totalSegs) {
                    coroutineContext.ensureActive()
                    val endIdx = minOf(startIdx + windowSize, totalSegs)
                    val batch = coroutineScope {
                        (startIdx until endIdx).map { idx ->
                            val (segUrl, key, iv) = segments[idx]
                            async(Dispatchers.IO) {
                                sem.withPermit {
                                    coroutineContext.ensureActive()
                                    var data = fetchBytes(segUrl, referer)
                                    if (key != null && iv != null && data.isNotEmpty()) {
                                        val cipher = Cipher.getInstance("AES/CBC/PKCS5Padding")
                                        cipher.init(Cipher.DECRYPT_MODE, SecretKeySpec(key, "AES"), IvParameterSpec(iv))
                                        data = cipher.doFinal(data)
                                    }
                                    val done = doneCount.incrementAndGet()
                                    onProgress((done.toFloat() / totalSegs.toFloat()).coerceIn(0f, 0.99f))
                                    data
                                }
                            }
                        }.awaitAll()
                    }
                    for (data in batch) {
                        if (data.isNotEmpty()) out.write(data)
                    }
                    startIdx = endIdx
                }
                out.flush()
            }
            if (actualDest.exists()) actualDest.delete()
            if (!tmp.renameTo(actualDest)) {
                tmp.copyTo(actualDest, overwrite = true)
                tmp.delete()
            }
            onProgress(1f)
            actualDest
            } catch (t: Throwable) {
                tmp.delete()
                throw t
            }
        }
    }

    private fun asrCacheFile(context: Context, cacheKey: String): File {
        val dir = File(context.cacheDir, "asr_srt_cache").apply { mkdirs() }
        val safe = cacheKey.replace(Regex("[^a-zA-Z0-9._-]"), "_")
        return File(dir, "$safe.srt")
    }

    fun loadCachedAsr(context: Context, cacheKey: String): List<SubtitleCue>? {
        val f = asrCacheFile(context, cacheKey)
        if (!f.exists() || f.length() < 10L) return null
        return runCatching {
            val cues = AnimeApi.parseSrtOrVtt(f.readText())
            cues.takeIf { it.isNotEmpty() }
        }.getOrNull()
    }

    fun saveCachedAsr(context: Context, cacheKey: String, srt: String) {
        if (srt.isBlank()) return
        runCatching { asrCacheFile(context, cacheKey).writeText(srt) }
    }

    /**
     * Downloads audio-only (or lowest-bandwidth) HLS stream of the current episode and transcribes it on-device via whisper.cpp.
     */
    suspend fun transcribeHlsEpisode(
        context: Context,
        hlsUrl: String,
        referer: String?,
        preferAudioLang: String? = null,
        langOverride: String? = null,
        translateToEn: Boolean = false,
        cacheKey: String? = null,
        onPartialCues: ((List<SubtitleCue>) -> Unit)? = null,
        onStatus: (String) -> Unit,
    ): Result<List<SubtitleCue>> {
        if (cacheKey != null) {
            loadCachedAsr(context, cacheKey)?.let { cached ->
                onStatus("ИИ-субтитры загружены из кэша (${cached.size} реплик)")
                return Result.success(cached)
            }
        }
        val baseFile = File(context.cacheDir, "asr_ep_${hlsUrl.hashCode()}_${System.nanoTime()}.ts")
        var downloadedFile: File? = null
        return try {
            onStatus("Загрузка аудио серии...")
            val actual = downloadHlsToTs(
                hlsUrl = hlsUrl,
                referer = referer,
                destFile = baseFile,
                preferLowestBandwidth = true,
                preferAudioLang = preferAudioLang,
                onProgress = { p -> onStatus("Загрузка аудио: ${(p * 100).toInt()}%") },
            ).getOrThrow()
            downloadedFile = actual

            val srt = WhisperModelManager.transcribeLocalFile(
                context = context,
                mediaFilePath = actual.absolutePath,
                langOverride = langOverride ?: preferAudioLang,
                translateToEn = translateToEn,
                onStatus = onStatus,
                onPartialSrt = if (onPartialCues != null) { partial ->
                    onPartialCues(AnimeApi.parseSrtOrVtt(partial))
                } else null,
            ).getOrThrow()
            if (cacheKey != null) saveCachedAsr(context, cacheKey, srt)
            Result.success(AnimeApi.parseSrtOrVtt(srt))
        } catch (e: Exception) {
            Result.failure(e)
        } finally {
            downloadedFile?.delete()
            baseFile.delete()
        }
    }
}
