package com.aniplayer.android

import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.*
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import java.net.URLEncoder
import java.util.concurrent.TimeUnit

data class AniZoneStream(
    val masterUrl: String,
    val referer: String,
    val subtitles: List<SubTrack>,
    val hasEngAudio: Boolean = true,
)

object AniZoneApi {
    private const val BASE = "https://anizone.to"
    const val REFERER = "https://anizone.to/"
    private const val UA = "Mozilla/5.0 (Linux; Android 15) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0 Mobile Safari/537.36"

    private val json = Json { ignoreUnknownKeys = true }
    private val http = SharedHttp.client

    private val reItems = Regex("""items:\s*JSON\.parse\('((?:\\.|[^'\\])*)'\)""")
    private val rePlayer = Regex("""vidstackPlayer\(JSON\.parse\('((?:\\.|[^'\\])*)'\)\)""")

    suspend fun search(query: String): List<AnimeRelease> = withContext(Dispatchers.IO) {
        val q = query.trim()
        if (q.isEmpty()) return@withContext emptyList()
        runCatching {
            val url = "$BASE/anime?search=${URLEncoder.encode(q, "UTF-8")}"
            val req = Request.Builder().url(url).header("User-Agent", UA).build()
            val html = http.newCall(req).execute().use { it.body?.string().orEmpty() }
            val m = reItems.find(html) ?: return@runCatching emptyList()
            val decoded = decodeJsSingleQuotedJson(m.groupValues[1]) ?: return@runCatching emptyList()
            val arr = json.parseToJsonElement(decoded).jsonArray
            arr.mapNotNull { el ->
                val obj = el.jsonObject
                val slug = obj["slug"]?.jsonPrimitive?.contentOrNull?.takeIf { it.isNotBlank() } ?: return@mapNotNull null
                val title = obj["main_title"]?.jsonPrimitive?.contentOrNull?.takeIf { it.isNotBlank() } ?: slug
                val poster = obj["poster"]?.jsonPrimitive?.contentOrNull
                val epCount = obj["episodes_count"]?.jsonPrimitive?.intOrNull
                    ?: obj["total_episodes"]?.jsonPrimitive?.intOrNull
                val year = obj["year"]?.jsonPrimitive?.intOrNull
                AnimeRelease(
                    id = -slug.hashCode().toLong().let { if (it == 0L) 1L else kotlin.math.abs(it) },
                    titleRu = title,
                    titleEn = title,
                    posterUrl = poster,
                    year = year,
                    episodesCount = epCount,
                    anizoneSlug = slug,
                    source = "anizone",
                )
            }
        }.getOrDefault(emptyList())
    }

    private fun decodeJsSingleQuotedJson(literal: String): String? {
        val sb = StringBuilder(literal.length + 2)
        sb.append('"')
        var i = 0
        while (i < literal.length) {
            val c = literal[i]
            if (c == '\\' && i + 1 < literal.length) {
                val next = literal[i + 1]
                if (next == '\'') {
                    sb.append('\'')
                } else {
                    sb.append('\\').append(next)
                }
                i += 2
            } else if (c == '"') {
                sb.append("\\\"")
                i++
            } else {
                sb.append(c)
                i++
            }
        }
        sb.append('"')
        return runCatching { json.decodeFromString<String>(sb.toString()) }.getOrNull()
    }

    suspend fun findSlug(titleEn: String, titleRu: String): String? = withContext(Dispatchers.IO) {
        val q = titleEn.ifBlank { titleRu }.trim()
        if (q.isEmpty()) return@withContext null
        runCatching {
            val url = "$BASE/anime?search=${URLEncoder.encode(q, "UTF-8")}"
            val req = Request.Builder().url(url).header("User-Agent", UA).build()
            val html = http.newCall(req).execute().use { it.body?.string().orEmpty() }
            val m = reItems.find(html) ?: return@runCatching null
            val decoded = decodeJsSingleQuotedJson(m.groupValues[1]) ?: return@runCatching null
            val arr = json.parseToJsonElement(decoded).jsonArray
            val qLow = q.lowercase()
            val best = arr.firstOrNull { el ->
                val obj = el.jsonObject
                val mt = obj["main_title"]?.jsonPrimitive?.contentOrNull?.lowercase().orEmpty()
                mt == qLow || mt.contains(qLow) || qLow.contains(mt)
            } ?: arr.firstOrNull()
            best?.jsonObject?.get("slug")?.jsonPrimitive?.contentOrNull
        }.getOrNull()
    }

    suspend fun getStream(slug: String, episode: Int): Result<AniZoneStream> = withContext(Dispatchers.IO) {
        runCatching {
            val url = "$BASE/anime/${URLEncoder.encode(slug, "UTF-8")}/$episode"
            val req = Request.Builder().url(url).header("User-Agent", UA).build()
            val html = http.newCall(req).execute().use { it.body?.string().orEmpty() }
            val m = rePlayer.find(html) ?: error("Поток AniZone не найден для серии $episode")
            val decoded = decodeJsSingleQuotedJson(m.groupValues[1]) ?: error("Ошибка декодирования плеера")
            val obj = json.parseToJsonElement(decoded).jsonObject
            val src = obj["src"]?.jsonPrimitive?.contentOrNull?.takeIf { it.isNotBlank() }
                ?: error("Пустая ссылка master.m3u8")
            val subs = obj["subtitles"]?.jsonArray?.mapNotNull { el ->
                val s = el.jsonObject
                val file = s["file"]?.jsonPrimitive?.contentOrNull?.takeIf { it.isNotBlank() } ?: return@mapNotNull null
                val lang = s["language"]?.jsonPrimitive?.contentOrNull.orEmpty()
                val title = s["title"]?.jsonPrimitive?.contentOrNull?.takeIf { it.isNotBlank() }
                    ?: lang.ifBlank { "Subtitles" }
                SubTrack(label = title, lang = lang, url = file)
            } ?: emptyList()
            AniZoneStream(masterUrl = src, referer = REFERER, subtitles = subs)
        }
    }

    suspend fun fetchSubtitlesWithReferer(url: String, referer: String = REFERER): List<SubtitleCue> =
        withContext(Dispatchers.IO) {
            runCatching {
                val req = Request.Builder()
                    .url(url)
                    .header("User-Agent", UA)
                    .header("Referer", referer)
                    .build()
                http.newCall(req).execute().use { resp ->
                    val text = resp.body?.string().orEmpty()
                    AnimeApi.parseSrtOrVtt(text)
                }
            }.getOrDefault(emptyList())
        }
}

object IntegrationsApi {
    private const val ANILIST_ENDPOINT = "https://graphql.anilist.co"
    private const val SHIKIMORI_BASE = "https://shikimori.io/api"
    private const val SHIKI_UA = "AniPlayerMobile/1.0"
    private val json = Json { ignoreUnknownKeys = true }
    private val http = SharedHttp.client

    suspend fun verifyAniList(token: String): Result<String> = withContext(Dispatchers.IO) {
        val tok = token.trim()
        if (tok.isEmpty()) return@withContext Result.failure(IllegalArgumentException("Токен пуст"))
        runCatching {
            val payload = """{"query":"query { Viewer { name } }"}"""
                .toRequestBody("application/json".toMediaType())
            val req = Request.Builder()
                .url(ANILIST_ENDPOINT)
                .header("Authorization", "Bearer $tok")
                .post(payload)
                .build()
            http.newCall(req).execute().use { resp ->
                if (!resp.isSuccessful) error("HTTP ${resp.code}")
                val txt = resp.body?.string().orEmpty()
                val root = json.parseToJsonElement(txt).jsonObject
                root["data"]?.jsonObject?.get("Viewer")?.jsonObject?.get("name")?.jsonPrimitive?.contentOrNull
                    ?: error("Неверный токен AniList")
            }
        }
    }

    suspend fun verifyShikimori(token: String): Result<String> = withContext(Dispatchers.IO) {
        val tok = token.trim()
        if (tok.isEmpty()) return@withContext Result.failure(IllegalArgumentException("Токен пуст"))
        runCatching {
            val req = Request.Builder()
                .url("$SHIKIMORI_BASE/users/whoami")
                .header("User-Agent", SHIKI_UA)
                .header("Authorization", "Bearer $tok")
                .build()
            http.newCall(req).execute().use { resp ->
                if (!resp.isSuccessful) error("HTTP ${resp.code}")
                val txt = resp.body?.string().orEmpty()
                val root = json.parseToJsonElement(txt).jsonObject
                root["nickname"]?.jsonPrimitive?.contentOrNull ?: error("Неверный токен Shikimori")
            }
        }
    }
}
