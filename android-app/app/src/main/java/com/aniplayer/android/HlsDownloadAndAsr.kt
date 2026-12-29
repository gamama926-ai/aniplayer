package com.aniplayer.android

import android.content.Context
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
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
    private val http = OkHttpClient.Builder()
        .connectTimeout(12, TimeUnit.SECONDS)
        .readTimeout(25, TimeUnit.SECONDS)
        .followRedirects(true)
        .build()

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

    private fun fetchBytes(url: String, referer: String?): ByteArray {
        val b = Request.Builder().url(url).header("User-Agent", UA)
        if (!referer.isNullOrBlank()) b.header("Referer", referer)
        return http.newCall(b.build()).execute().use { resp ->
            if (!resp.isSuccessful) error("HTTP ${resp.code}")
            resp.body?.bytes() ?: ByteArray(0)
        }
    }

    /**
     * Downloads an HLS stream (handling master playlist & optional AES-128 segments) into a single local .ts file.
     * Used both for offline episode saving and for local Whisper speech recognition.
     */
    suspend fun downloadHlsToTs(
        hlsUrl: String,
        referer: String?,
        destFile: File,
        preferLowestBandwidth: Boolean = false,
        onProgress: (Float) -> Unit,
    ): Result<File> = withContext(Dispatchers.IO) {
        runCatching {
            var playlistUrl = hlsUrl
            var text = String(fetchBytes(playlistUrl, referer), Charsets.UTF_8)

            // If master playlist, pick best or lowest-bandwidth media variant
            if (text.contains("#EXT-X-STREAM-INF")) {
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

            // Parse segments and optional AES-128 key
            var currentKey: ByteArray? = null
            var currentIv: ByteArray? = null
            val segments = mutableListOf<Triple<String, ByteArray?, ByteArray?>>()
            var seq = 0

            for (rawLine in text.lines()) {
                val line = rawLine.trim()
                if (line.startsWith("#EXT-X-MEDIA-SEQUENCE:")) {
                    seq = line.substringAfter(":").trim().toIntOrNull() ?: 0
                } else if (line.startsWith("#EXT-X-KEY:") && line.contains("METHOD=AES-128")) {
                    val keyUri = Regex("""URI="([^"]+)"""").find(line)?.groupValues?.get(1)
                    if (keyUri != null) {
                        currentKey = fetchBytes(resolveUrl(playlistUrl, keyUri), referer)
                    }
                    val ivHex = Regex("""IV=0x([0-9a-fA-F]+)""").find(line)?.groupValues?.get(1)
                    currentIv = ivHex?.let { hex ->
                        val padded = hex.padStart(32, '0').takeLast(32)
                        ByteArray(16) { idx -> padded.substring(idx * 2, idx * 2 + 2).toInt(16).toByte() }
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
            destFile.parentFile?.mkdirs()
            val tmp = File(destFile.parentFile, "${destFile.name}.part")
            FileOutputStream(tmp).use { out ->
                segments.forEachIndexed { idx, (segUrl, key, iv) ->
                    var data = fetchBytes(segUrl, referer)
                    if (key != null && iv != null && data.isNotEmpty()) {
                        val cipher = Cipher.getInstance("AES/CBC/PKCS5Padding")
                        cipher.init(Cipher.DECRYPT_MODE, SecretKeySpec(key, "AES"), IvParameterSpec(iv))
                        data = cipher.doFinal(data)
                    }
                    out.write(data)
                    onProgress(((idx + 1).toFloat() / segments.size.toFloat()).coerceIn(0f, 0.99f))
                }
            }
            if (destFile.exists()) destFile.delete()
            tmp.renameTo(destFile)
            onProgress(1f)
            destFile
        }
    }

    /**
     * Downloads lowest-bandwidth HLS audio of the current episode and transcribes it on-device via whisper.cpp.
     */
    suspend fun transcribeHlsEpisode(
        context: Context,
        hlsUrl: String,
        referer: String?,
        onStatus: (String) -> Unit,
    ): Result<List<SubtitleCue>> {
        val tmpFile = File(context.cacheDir, "asr_ep_${hlsUrl.hashCode()}.ts")
        return try {
            onStatus("Загрузка аудио серии...")
            downloadHlsToTs(
                hlsUrl = hlsUrl,
                referer = referer,
                destFile = tmpFile,
                preferLowestBandwidth = true,
                onProgress = { p -> onStatus("Загрузка аудио: ${(p * 100).toInt()}%") },
            ).getOrThrow()

            val srt = WhisperModelManager.transcribeLocalFile(
                context = context,
                mediaFilePath = tmpFile.absolutePath,
                onStatus = onStatus,
            ).getOrThrow()
            Result.success(AnimeApi.parseSrtOrVtt(srt))
        } catch (e: Exception) {
            Result.failure(e)
        } finally {
            tmpFile.delete()
        }
    }
}
