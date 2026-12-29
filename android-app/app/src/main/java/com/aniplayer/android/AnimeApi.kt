package com.aniplayer.android

import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.doubleOrNull
import kotlinx.serialization.json.intOrNull
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.longOrNull
import okhttp3.OkHttpClient
import okhttp3.Request
import java.net.URLEncoder
import java.util.concurrent.TimeUnit

object AnimeApi {
    private const val ANILIBERTY_BASE = "https://aniliberty.top"
    private val json = Json { ignoreUnknownKeys = true }
    private val http = OkHttpClient.Builder()
        .connectTimeout(10, TimeUnit.SECONDS)
        .readTimeout(15, TimeUnit.SECONDS)
        .build()

    private fun parseRelease(obj: JsonObject): AnimeRelease {
        val id = obj["id"]?.jsonPrimitive?.longOrNull ?: 0L
        val nameObj = obj["name"]?.jsonObject
        val titleRu = nameObj?.get("main")?.jsonPrimitive?.contentOrNull ?: "Без названия"
        val titleEn = nameObj?.get("english")?.jsonPrimitive?.contentOrNull ?: titleRu
        val posterPath = obj["poster"]?.jsonObject?.get("src")?.jsonPrimitive?.contentOrNull
        val posterUrl = posterPath?.let { if (it.startsWith("http")) it else "$ANILIBERTY_BASE$it" }
        val year = obj["year"]?.jsonPrimitive?.intOrNull
        val type = obj["type"]?.jsonObject?.get("description")?.jsonPrimitive?.contentOrNull
        val desc = obj["description"]?.jsonPrimitive?.contentOrNull?.trim().orEmpty()
        val genres = obj["genres"]?.jsonArray?.mapNotNull {
            it.jsonObject["name"]?.jsonPrimitive?.contentOrNull
        } ?: emptyList()
        val epTotal = obj["episodes_total"]?.jsonPrimitive?.intOrNull

        val eps = obj["episodes"]?.jsonArray?.mapNotNull { el ->
            val e = el.jsonObject
            val num = e["ordinal"]?.jsonPrimitive?.intOrNull ?: return@mapNotNull null
            val op = e["opening"]?.jsonObject
            val ed = e["ending"]?.jsonObject
            EpisodeStream(
                number = num,
                name = e["name"]?.jsonPrimitive?.contentOrNull,
                hls1080 = e["hls_1080"]?.jsonPrimitive?.contentOrNull,
                hls720 = e["hls_720"]?.jsonPrimitive?.contentOrNull,
                hls480 = e["hls_480"]?.jsonPrimitive?.contentOrNull,
                openingStartSec = op?.get("start")?.jsonPrimitive?.doubleOrNull,
                openingStopSec = op?.get("stop")?.jsonPrimitive?.doubleOrNull,
                endingStartSec = ed?.get("start")?.jsonPrimitive?.doubleOrNull,
                endingStopSec = ed?.get("stop")?.jsonPrimitive?.doubleOrNull,
            )
        } ?: emptyList()

        return AnimeRelease(
            id = id,
            titleRu = titleRu,
            titleEn = titleEn,
            posterUrl = posterUrl,
            year = year,
            type = type,
            description = desc,
            genres = genres,
            episodesCount = epTotal ?: eps.size.takeIf { it > 0 },
            episodes = eps,
        )
    }

    suspend fun fetchLatest(): List<AnimeRelease> = withContext(Dispatchers.IO) {
        runCatching {
            val req = Request.Builder()
                .url("$ANILIBERTY_BASE/api/v1/anime/releases/latest?limit=28")
                .build()
            http.newCall(req).execute().use { resp ->
                val text = resp.body?.string() ?: return@use emptyList()
                json.parseToJsonElement(text).jsonArray.map { parseRelease(it.jsonObject) }
            }
        }.getOrDefault(emptyList())
    }

    suspend fun search(query: String): List<AnimeRelease> = withContext(Dispatchers.IO) {
        if (query.isBlank()) return@withContext emptyList()
        runCatching {
            val enc = URLEncoder.encode(query.trim(), "UTF-8")
            val req = Request.Builder()
                .url("$ANILIBERTY_BASE/api/v1/app/search/releases?query=$enc")
                .build()
            http.newCall(req).execute().use { resp ->
                val text = resp.body?.string() ?: return@use emptyList()
                json.parseToJsonElement(text).jsonArray.map { parseRelease(it.jsonObject) }
            }
        }.getOrDefault(emptyList())
    }

    suspend fun fetchReleaseDetails(id: Long): AnimeRelease? = withContext(Dispatchers.IO) {
        runCatching {
            val req = Request.Builder()
                .url("$ANILIBERTY_BASE/api/v1/anime/releases/$id")
                .build()
            http.newCall(req).execute().use { resp ->
                val text = resp.body?.string() ?: return@use null
                parseRelease(json.parseToJsonElement(text).jsonObject)
            }
        }.getOrNull()
    }

    suspend fun fetchSubtitles(url: String): List<SubtitleCue> = withContext(Dispatchers.IO) {
        runCatching {
            val req = Request.Builder().url(url).build()
            http.newCall(req).execute().use { resp ->
                val text = resp.body?.string() ?: return@use emptyList()
                parseSrtOrVtt(text)
            }
        }.getOrDefault(emptyList())
    }

    fun parseSrtOrVtt(raw: String): List<SubtitleCue> {
        val out = mutableListOf<SubtitleCue>()
        val blocks = raw.replace("\r\n", "\n").split("\n\n")
        for (b in blocks) {
            val lines = b.lines().map { it.trim() }.filter { it.isNotEmpty() }
            val timeIdx = lines.indexOfFirst { it.contains("-->") }
            if (timeIdx < 0) continue
            val parts = lines[timeIdx].split("-->")
            if (parts.size < 2) continue
            val start = parseTimestampMs(parts[0].trim()) ?: continue
            val end = parseTimestampMs(parts[1].trim().split(" ").first()) ?: continue
            val txt = lines.drop(timeIdx + 1)
                .joinToString("\n")
                .replace(Regex("<[^>]+>"), "")
                .trim()
            if (txt.isNotEmpty()) {
                out.add(SubtitleCue(start, end, txt))
            }
        }
        return out
    }

    private fun parseTimestampMs(s: String): Long? {
        val norm = s.replace(',', '.')
        val parts = norm.split(":")
        return try {
            when (parts.size) {
                3 -> {
                    val h = parts[0].toLong()
                    val m = parts[1].toLong()
                    val sec = parts[2].toDouble()
                    h * 3600_000L + m * 60_000L + (sec * 1000.0).toLong()
                }
                2 -> {
                    val m = parts[0].toLong()
                    val sec = parts[1].toDouble()
                    m * 60_000L + (sec * 1000.0).toLong()
                }
                else -> null
            }
        } catch (_: Exception) {
            null
        }
    }

    /**
     * Quick word translation (EN/JP -> RU) for clickable subtitles.
     */
    suspend fun translateWord(word: String): String = withContext(Dispatchers.IO) {
        val clean = word.trim()
        if (clean.isEmpty()) return@withContext ""
        runCatching {
            val enc = URLEncoder.encode(clean, "UTF-8")
            val url = "https://translate.googleapis.com/translate_a/single?client=gtx&sl=auto&tl=ru&dt=t&q=$enc"
            val req = Request.Builder().url(url).header("User-Agent", "Mozilla/5.0").build()
            http.newCall(req).execute().use { resp ->
                val text = resp.body?.string() ?: return@use ""
                val arr = json.parseToJsonElement(text).jsonArray
                arr[0].jsonArray.mapNotNull { seg ->
                    seg.jsonArray[0].jsonPrimitive.contentOrNull
                }.joinToString("").trim()
            }
        }.getOrDefault("")
    }

    fun detectLang(word: String): String {
        return if (word.any { c -> c in '\u3040'..'\u30FF' || c in '\u4E00'..'\u9FFF' }) "ja" else "en"
    }
}
