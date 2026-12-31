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

    private fun originOf(referer: String): String? {
        return runCatching {
            val u = URI(referer)
            val scheme = u.scheme ?: return null
            val host = u.host ?: return null
            val port = if (u.port > 0) ":${u.port}" else ""
            "$scheme://$host$port"
        }.getOrNull()
    }

    private fun fetchBytes(url: String, referer: String?, retries: Int = 4): ByteArray {
        var lastErr: Exception? = null
        for (attempt in 1..retries) {
            if (Thread.currentThread().isInterrupted) throw InterruptedException("Cancelled")
            try {
                // Respect shared cooldown if another worker recently hit HTTP 429
                val waitMs = rateLimitUntilMs.get() - System.currentTimeMillis()
                if (waitMs > 0L) {
                    Thread.sleep(waitMs.coerceAtMost(15_000L))
                }
                val b = Request.Builder().url(url).header("User-Agent", UA)
                if (!referer.isNullOrBlank()) {
                    b.header("Referer", referer)
                    originOf(referer)?.let { b.header("Origin", it) }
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
                // Permanent 4xx errors should fail fast without wasting 4-5 retry sleeps
                if (code in 400..499 && code != 408 && code != 429) {
                    throw IllegalStateException("HTTP $code")
                }
                lastErr = IllegalStateException("HTTP $code")
                if (attempt < retries) Thread.sleep(450L * attempt)
            } catch (ie: InterruptedException) {
                Thread.currentThread().interrupt()
                throw ie
            } catch (e: IllegalStateException) {
                if (e.message?.startsWith("HTTP 4") == true && e.message != "HTTP 408" && e.message != "HTTP 429") {
                    throw e
                }
                lastErr = e
                if (attempt < retries) Thread.sleep(450L * attempt)
            } catch (e: Exception) {
                lastErr = e
                if (attempt < retries) Thread.sleep(450L * attempt)
            }
        }
        throw (lastErr ?: IllegalStateException("Ошибка сети"))
    }

    private data class ParsedHlsPlaylist(
        val initMapUrl: String?,
        val segments: List<Triple<String, ByteArray?, ByteArray?>>,
    )

    private fun parseHlsPlaylist(
        hlsUrl: String,
        referer: String?,
        preferLowestBandwidth: Boolean,
        preferAudioLang: String?,
    ): ParsedHlsPlaylist {
        var playlistUrl = hlsUrl
        var text = String(fetchBytes(playlistUrl, referer), Charsets.UTF_8)

        // 1. If master playlist and we want audio (for Whisper ASR), prefer separate TYPE=AUDIO URI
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
                        "en" -> a.lang.startsWith("en") || a.name.contains("eng")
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
            val bwRe = Regex("""(?<![A-Z-])BANDWIDTH=(\d+)""")
            var i = 0
            while (i < lines.size) {
                val l = lines[i].trim()
                if (l.startsWith("#EXT-X-STREAM-INF")) {
                    val bw = bwRe.find(l)?.groupValues?.get(1)?.toLongOrNull() ?: 0L
                    var j = i + 1
                    while (j < lines.size && (lines[j].isBlank() || lines[j].trim().startsWith("#"))) j++
                    val nextUrl = lines.getOrNull(j)?.trim().orEmpty()
                    if (nextUrl.isNotEmpty()) {
                        variants.add(bw to resolveUrl(playlistUrl, nextUrl))
                    }
                    i = j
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
        var seq = 0L

        for (rawLine in text.lines()) {
            val line = rawLine.trim()
            if (line.startsWith("#EXT-X-MEDIA-SEQUENCE:")) {
                seq = line.substringAfter(":").trim().toLongOrNull() ?: 0L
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
                    this[8] = ((seq ushr 56) and 0xFF).toByte()
                    this[9] = ((seq ushr 48) and 0xFF).toByte()
                    this[10] = ((seq ushr 40) and 0xFF).toByte()
                    this[11] = ((seq ushr 32) and 0xFF).toByte()
                    this[12] = ((seq ushr 24) and 0xFF).toByte()
                    this[13] = ((seq ushr 16) and 0xFF).toByte()
                    this[14] = ((seq ushr 8) and 0xFF).toByte()
                    this[15] = (seq and 0xFF).toByte()
                }
                segments.add(Triple(segUrl, currentKey, if (currentKey != null) iv else null))
                seq++
            }
        }

        if (segments.isEmpty()) error("Сегменты HLS не найдены")
        return ParsedHlsPlaylist(initMapUrl = initMapUrl, segments = segments)
    }

    private suspend fun downloadParsedSlice(
        parsed: ParsedHlsPlaylist,
        referer: String?,
        destFile: File,
        startSegIdx: Int,
        endSegIdxExclusive: Int,
        onProgress: (Float) -> Unit,
    ): File = withContext(Dispatchers.IO) {
        val sliceStart = startSegIdx.coerceIn(0, parsed.segments.size)
        val sliceEnd = endSegIdxExclusive.coerceIn(sliceStart, parsed.segments.size)
        val targetSegs = parsed.segments.subList(sliceStart, sliceEnd)
        if (targetSegs.isEmpty()) error("Пустой диапазон сегментов HLS")
        val actualDest = if (parsed.initMapUrl != null && destFile.extension.equals("ts", true)) {
            File(destFile.parentFile, "${destFile.nameWithoutExtension}.mp4")
        } else {
            destFile
        }
        actualDest.parentFile?.mkdirs()
        val tmp = File(actualDest.parentFile, "${actualDest.name}.${System.nanoTime()}.part")
        try {
            FileOutputStream(tmp).use { out ->
                if (parsed.initMapUrl != null) {
                    val initBytes = fetchBytes(parsed.initMapUrl, referer)
                    if (initBytes.isNotEmpty()) out.write(initBytes)
                }
                val sem = Semaphore(5)
                val doneCount = AtomicInteger(0)
                val totalSegs = targetSegs.size
                val windowSize = 10
                var startIdx = 0
                while (startIdx < totalSegs) {
                    coroutineContext.ensureActive()
                    val endIdx = minOf(startIdx + windowSize, totalSegs)
                    val batch = coroutineScope {
                        (startIdx until endIdx).map { idx ->
                            val (segUrl, key, iv) = targetSegs[idx]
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

    /**
     * Downloads an HLS stream (or a slice of segments [startSegIdx, endSegIdxExclusive)) into a local file.
     * Supports master playlist, separate TYPE=AUDIO tracks, fMP4 EXT-X-MAP init segments, and AES-128.
     */
    suspend fun downloadHlsToTs(
        hlsUrl: String,
        referer: String?,
        destFile: File,
        preferLowestBandwidth: Boolean = false,
        preferAudioLang: String? = null,
        startSegIdx: Int = 0,
        endSegIdxExclusive: Int = Int.MAX_VALUE,
        onTotalSegments: ((Int) -> Unit)? = null,
        onProgress: (Float) -> Unit,
    ): Result<File> = withContext(Dispatchers.IO) {
        try {
            val parsed = parseHlsPlaylist(hlsUrl, referer, preferLowestBandwidth, preferAudioLang)
            onTotalSegments?.invoke(parsed.segments.size)
            Result.success(downloadParsedSlice(parsed, referer, destFile, startSegIdx, endSegIdxExclusive, onProgress))
        } catch (ce: kotlinx.coroutines.CancellationException) {
            throw ce
        } catch (t: Throwable) {
            Result.failure(t)
        }
    }

    private const val SRT_CACHE_TTL_MS = 24L * 3600_000L // 24 hours
    private val CACHE_KEY_RE = Regex("""^(-?\d+)_ep(\d+)_""")

    private fun asrCacheDir(context: Context): File =
        File(context.filesDir, "asr_srt_cache").apply { mkdirs() }

    private fun asrCacheFile(context: Context, cacheKey: String): File {
        val safe = cacheKey.replace(Regex("[^a-zA-Z0-9._-]"), "_")
        return File(asrCacheDir(context), "$safe.srt")
    }

    /**
     * Cleans up cached SRT files:
     * 1) Deletes any SRT older than 24 hours.
     * 2) For the same anime releaseId, deletes episodes that are >= 3 episodes away
     *    (e.g. when generating ep 8, ep 5 and earlier are automatically removed).
     */
    fun pruneAsrCache(context: Context, currentCacheKey: String? = null) {
        val now = System.currentTimeMillis()
        val curMatch = currentCacheKey?.let { CACHE_KEY_RE.find(it) }
        val curReleaseId = curMatch?.groupValues?.get(1)
        val curEp = curMatch?.groupValues?.get(2)?.toIntOrNull()

        val files = asrCacheDir(context).listFiles() ?: return
        for (f in files) {
            if (!f.isFile) continue
            val ageMs = now - f.lastModified()
            if (ageMs > SRT_CACHE_TTL_MS) {
                f.delete()
                continue
            }
            if (curReleaseId != null && curEp != null) {
                val m = CACHE_KEY_RE.find(f.nameWithoutExtension)
                if (m != null && m.groupValues[1] == curReleaseId) {
                    val fEp = m.groupValues[2].toIntOrNull()
                    if (fEp != null && kotlin.math.abs(curEp - fEp) >= 3) {
                        f.delete()
                    }
                }
            }
        }
    }

    fun loadCachedAsr(context: Context, cacheKey: String): List<SubtitleCue>? {
        pruneAsrCache(context, cacheKey)
        val f = asrCacheFile(context, cacheKey)
        if (!f.exists() || f.length() < 10L) return null
        return runCatching {
            val cues = AnimeApi.parseSrtOrVtt(f.readText())
            if (cues.isNotEmpty()) {
                f.setLastModified(System.currentTimeMillis())
                cues
            } else null
        }.getOrNull()
    }

    fun saveCachedAsr(context: Context, cacheKey: String, srt: String) {
        if (srt.isBlank()) return
        pruneAsrCache(context, cacheKey)
        runCatching {
            val dest = asrCacheFile(context, cacheKey)
            val tmp = File(dest.parentFile, "${dest.name}.${System.nanoTime()}.tmp")
            tmp.writeText(srt)
            if (!tmp.renameTo(dest)) {
                tmp.copyTo(dest, overwrite = true)
                tmp.delete()
            }
        }
    }

    fun deleteCachedAsr(context: Context, cacheKey: String) {
        runCatching { asrCacheFile(context, cacheKey).delete() }
    }

    /**
     * 2-Stage Streaming HLS ASR:
     *  - Stage 1: downloads & transcribes the first ~14 segments (~60-90s) immediately so subtitles appear in seconds.
     *  - Stage 2: downloads & transcribes the remaining episode in the background with exact sample-aligned timestamps.
     *  - Persists full SRT to disk with 24h TTL + >=3-episode-distance eviction.
     */
    suspend fun transcribeHlsEpisode(
        context: Context,
        hlsUrl: String,
        referer: String?,
        preferAudioLang: String? = null,
        langOverride: String? = null,
        translateToEn: Boolean = false,
        cacheKey: String? = null,
        forceRefresh: Boolean = false,
        onPartialCues: ((List<SubtitleCue>) -> Unit)? = null,
        onStatus: (String) -> Unit,
    ): Result<List<SubtitleCue>> {
        if (forceRefresh && cacheKey != null) {
            deleteCachedAsr(context, cacheKey)
        } else if (!forceRefresh && cacheKey != null) {
            loadCachedAsr(context, cacheKey)?.let { cached ->
                onStatus("ИИ-субтитры загружены из кэша (${cached.size} реплик)")
                return Result.success(cached)
            }
        }
        val tag = "${hlsUrl.hashCode()}_${System.nanoTime()}"
        val file1 = File(context.cacheDir, "asr_s1_$tag.ts")
        val file2 = File(context.cacheDir, "asr_s2_$tag.ts")
        var actual1: File? = null
        var actual2: File? = null
        val firstStageSegs = 14
        return try {
            onStatus("Быстрый старт: загрузка начала серии...")
            // Parse HLS playlist ONCE so signed CDN tokens never expire or drift between Stage 1 and Stage 2
            val parsed = withContext(Dispatchers.IO) {
                parseHlsPlaylist(hlsUrl, referer, preferLowestBandwidth = true, preferAudioLang = preferAudioLang)
            }
            val totalSegs = parsed.segments.size
            actual1 = downloadParsedSlice(
                parsed = parsed,
                referer = referer,
                destFile = file1,
                startSegIdx = 0,
                endSegIdxExclusive = firstStageSegs,
                onProgress = { p -> onStatus("Загрузка начала аудио: ${(p * 100).toInt()}%") },
            )

            var stage1Samples = 0L
            val stage1EndPct = if (totalSegs > firstStageSegs) {
                ((firstStageSegs.toFloat() / totalSegs.toFloat()) * 100f).toInt().coerceIn(5, 35)
            } else 100

            val srt1 = WhisperModelManager.transcribeLocalFile(
                context = context,
                mediaFilePath = actual1.absolutePath,
                langOverride = langOverride ?: preferAudioLang,
                translateToEn = translateToEn,
                baseOffsetMs = 0L,
                startCueIndex = 1,
                progressStartPct = 0,
                progressEndPct = stage1EndPct,
                onDecodedSamples = { stage1Samples = it },
                onStatus = onStatus,
                onPartialSrt = if (onPartialCues != null) { partial ->
                    onPartialCues(AnimeApi.parseSrtOrVtt(partial))
                } else null,
            ).getOrThrow()

            actual1.delete()
            file1.delete()

            val combinedSrt = StringBuilder(srt1)
            val cues1 = AnimeApi.parseSrtOrVtt(srt1)
            if (cues1.isNotEmpty()) {
                onPartialCues?.invoke(cues1)
            }

            if (totalSegs > firstStageSegs) {
                onStatus("Загрузка остальной части аудио...")
                actual2 = downloadParsedSlice(
                    parsed = parsed,
                    referer = referer,
                    destFile = file2,
                    startSegIdx = firstStageSegs,
                    endSegIdxExclusive = Int.MAX_VALUE,
                    onProgress = { p -> onStatus("Загрузка аудио: ${(p * 100).toInt()}%") },
                )

                val offsetMs2 = (stage1Samples * 1000L) / AudioDecoder.TARGET_RATE
                val nextIdx = (cues1.size + 1).coerceAtLeast(1)
                val srt2 = WhisperModelManager.transcribeLocalFile(
                    context = context,
                    mediaFilePath = actual2.absolutePath,
                    langOverride = langOverride ?: preferAudioLang,
                    translateToEn = translateToEn,
                    baseOffsetMs = offsetMs2,
                    startCueIndex = nextIdx,
                    progressStartPct = stage1EndPct,
                    progressEndPct = 100,
                    onStatus = onStatus,
                    onPartialSrt = if (onPartialCues != null) { partial2 ->
                        val c2 = AnimeApi.parseSrtOrVtt(partial2)
                        onPartialCues(cues1 + c2)
                    } else null,
                ).getOrThrow()
                if (combinedSrt.isNotEmpty() && !combinedSrt.endsWith("\n\n")) combinedSrt.append("\n\n")
                combinedSrt.append(srt2)
            }

            val finalSrt = combinedSrt.toString()
            val finalCues = AnimeApi.parseSrtOrVtt(finalSrt)
            if (finalCues.isEmpty()) error("Речь не распознана")
            if (cacheKey != null) saveCachedAsr(context, cacheKey, finalSrt)
            Result.success(finalCues)
        } catch (ce: kotlinx.coroutines.CancellationException) {
            throw ce
        } catch (e: Exception) {
            Result.failure(e)
        } finally {
            actual1?.delete()
            actual2?.delete()
            file1.delete()
            file2.delete()
        }
    }
}
