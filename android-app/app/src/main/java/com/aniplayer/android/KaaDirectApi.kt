package com.aniplayer.android

import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.*
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody

/**
 * Direct KickAssAnime (kaa.al) client for ENG Dub + Original Japanese multi-audio HLS streams.
 * Works directly on Android with zero proxy, zero Cloudflare, and returns clean #EXTM3U playlists
 * containing both English ("eng") and Japanese ("jpn") audio tracks.
 */
object KaaDirectApi {
    private const val BASE = "https://kaa.al"
    private const val HLS_BASE = "https://hls.krussdomi.com/manifest"
    const val REFERER = "https://krussdomi.com/"
    private const val UA = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36"

    private val json = Json { ignoreUnknownKeys = true }
    private val http = SharedHttp.client

    private data class KaaCandidate(
        val slug: String,
        val title: String,
        val titleEn: String,
        val year: Int?,
        val type: String,
        val locales: List<String>,
        val posterUrl: String?,
        val episodeCount: Int?,
    )

    private fun fsearchRaw(query: String): List<KaaCandidate> {
        val q = query.trim()
        if (q.length < 2) return emptyList()
        return runCatching {
            val escaped = q.replace("\\", "\\\\").replace("\"", "\\\"")
            val body = """{"page":1,"query":"$escaped"}""".toRequestBody("application/json".toMediaType())
            val req = Request.Builder()
                .url("$BASE/api/fsearch")
                .header("User-Agent", UA)
                .header("Accept", "application/json")
                .post(body)
                .build()
            http.newCall(req).execute().use { resp ->
                if (!resp.isSuccessful) return@use emptyList()
                val root = json.parseToJsonElement(resp.body?.string().orEmpty()).jsonObject
                val arr = root["result"]?.jsonArray ?: return@use emptyList()
                arr.mapNotNull { el ->
                    val o = el.jsonObject
                    val slug = o["slug"]?.jsonPrimitive?.contentOrNull?.takeIf { it.isNotBlank() } ?: return@mapNotNull null
                    val title = o["title"]?.jsonPrimitive?.contentOrNull.orEmpty()
                    val titleEn = o["title_en"]?.jsonPrimitive?.contentOrNull?.takeIf { it.isNotBlank() } ?: title
                    val year = o["year"]?.jsonPrimitive?.intOrNull
                    val type = o["type"]?.jsonPrimitive?.contentOrNull.orEmpty()
                    val locales = o["locales"]?.jsonArray?.mapNotNull { it.jsonPrimitive.contentOrNull } ?: emptyList()
                    val epCount = o["episode_count"]?.jsonPrimitive?.intOrNull
                    val posterObj = o["poster"]?.jsonObject
                    val hq = posterObj?.get("hq")?.jsonPrimitive?.contentOrNull
                        ?: posterObj?.get("sm")?.jsonPrimitive?.contentOrNull
                    val posterUrl = hq?.let { "$BASE/image/poster/$it.webp" }
                    KaaCandidate(slug, title, titleEn, year, type, locales, posterUrl, epCount)
                }
            }
        }.getOrDefault(emptyList())
    }

    suspend fun search(query: String): List<AnimeRelease> = withContext(Dispatchers.IO) {
        fsearchRaw(query).map { c ->
            AnimeRelease(
                id = -kotlin.math.abs(c.slug.hashCode().toLong().let { if (it == 0L) 1L else it }),
                titleRu = c.titleEn.ifBlank { c.title },
                titleEn = c.titleEn.ifBlank { c.title },
                posterUrl = c.posterUrl,
                year = c.year,
                type = c.type.uppercase().ifBlank { null },
                episodesCount = c.episodeCount,
                source = "kaa",
            )
        }
    }

    private fun resolveAniListTitles(query: String): List<String> {
        val q = query.trim()
        if (q.isEmpty()) return emptyList()
        return runCatching {
            val escaped = q.replace("\\", "\\\\").replace("\"", "\\\"")
            val gql = """{"query":"query { Media(search: \"$escaped\", type: ANIME) { title { english romaji } } }"}"""
            val req = Request.Builder()
                .url("https://graphql.anilist.co")
                .post(gql.toRequestBody("application/json".toMediaType()))
                .build()
            http.newCall(req).execute().use { resp ->
                if (!resp.isSuccessful) return@use emptyList()
                val t = json.parseToJsonElement(resp.body?.string().orEmpty()).jsonObject["data"]
                    ?.jsonObject?.get("Media")?.jsonObject?.get("title")?.jsonObject ?: return@use emptyList()
                listOfNotNull(
                    t["english"]?.jsonPrimitive?.contentOrNull?.takeIf { it.isNotBlank() },
                    t["romaji"]?.jsonPrimitive?.contentOrNull?.takeIf { it.isNotBlank() },
                )
            }
        }.getOrDefault(emptyList())
    }

    private fun norm(s: String): String =
        s.lowercase().replace(Regex("[^a-z0-9]+"), " ").trim()

    private fun buildQueries(titleEn: String, titleRu: String): List<String> {
        val out = LinkedHashSet<String>()
        fun addVariants(raw: String) {
            val clean = raw.replace(Regex("[^A-Za-z0-9\\s]"), " ").replace(Regex("\\s+"), " ").trim()
            if (clean.length < 3) return
            out.add(clean)
            val beforeColon = raw.substringBefore(':').replace(Regex("[^A-Za-z0-9\\s]"), " ").replace(Regex("\\s+"), " ").trim()
            if (beforeColon.length >= 3) out.add(beforeColon)
            val words = clean.split(" ").filter { it.isNotBlank() }
            if (words.size > 3) out.add(words.take(3).joinToString(" "))
            if (words.size > 2) out.add(words.take(2).joinToString(" "))
        }
        addVariants(titleEn)
        if (out.isEmpty()) {
            // titleEn was Cyrillic or blank — resolve EN/Romaji via AniList
            for (t in resolveAniListTitles(titleRu.ifBlank { titleEn })) {
                addVariants(t)
            }
        }
        return out.take(4)
    }

    private fun pickBestSlug(
        titleEn: String,
        titleRu: String,
        year: Int?,
        wantDub: Boolean,
    ): String? {
        val queries = buildQueries(titleEn, titleRu)
        if (queries.isEmpty()) return null
        val targetNorm = norm(titleEn.ifBlank { queries.first() })
        val all = LinkedHashMap<String, KaaCandidate>()
        for (q in queries) {
            val hits = fsearchRaw(q)
            for (h in hits) all.putIfAbsent(h.slug, h)
            if (all.size >= 6) break
        }
        if (all.isEmpty()) return null

        return all.values.maxByOrNull { c ->
            val nEn = norm(c.titleEn)
            val nJp = norm(c.title)
            var score = when {
                nEn == targetNorm || nJp == targetNorm -> 100
                nEn.contains(targetNorm) || targetNorm.contains(nEn) -> 75
                nJp.contains(targetNorm) || targetNorm.contains(nJp) -> 70
                else -> {
                    val tWords = targetNorm.split(" ").filter { it.length > 2 }.toSet()
                    val cWords = (nEn + " " + nJp).split(" ").filter { it.length > 2 }.toSet()
                    tWords.intersect(cWords).size * 15
                }
            }
            if (year != null && c.year != null) {
                val diff = kotlin.math.abs(year - c.year)
                if (diff == 0) score += 20 else if (diff == 1) score += 5 else score -= 15
            }
            if (wantDub && c.locales.any { it.startsWith("en", true) }) score += 15
            score
        }?.slug
    }

    private fun getJson(url: String): JsonObject? = runCatching {
        val req = Request.Builder()
            .url(url)
            .header("User-Agent", UA)
            .header("Accept", "application/json")
            .build()
        http.newCall(req).execute().use { resp ->
            if (!resp.isSuccessful) return@use null
            json.parseToJsonElement(resp.body?.string().orEmpty()).jsonObject
        }
    }.getOrNull()

    private fun isPlayableM3u8(url: String): Boolean = runCatching {
        val req = Request.Builder()
            .url(url)
            .header("User-Agent", UA)
            .header("Referer", REFERER)
            .build()
        http.newCall(req).execute().use { resp ->
            if (!resp.isSuccessful) return@use false
            resp.body?.string()?.take(64)?.trimStart()?.startsWith("#EXTM3U") == true
        }
    }.getOrDefault(false)

    suspend fun getStream(
        titleEn: String,
        titleRu: String,
        year: Int?,
        episode: Int,
        wantDub: Boolean,
    ): Result<AniZoneStream> = withContext(Dispatchers.IO) {
        runCatching {
            val slug = pickBestSlug(titleEn, titleRu, year, wantDub)
                ?: error("Аниме не найдено на KickAssAnime (KAA)")

            val showInfo = getJson("$BASE/api/show/$slug")
            val fullEpSlug: String = if (showInfo?.get("type")?.jsonPrimitive?.contentOrNull == "movie") {
                val watchUri = showInfo["watch_uri"]?.jsonPrimitive?.contentOrNull.orEmpty()
                Regex("""(ep-\d+-[a-f0-9]+)""", RegexOption.IGNORE_CASE).find(watchUri)?.groupValues?.get(1)
                    ?: error("Фильм не найден на KAA")
            } else {
                val epPage = getJson("$BASE/api/show/$slug/episodes?ep=$episode&lang=ja-JP")
                    ?: error("Список серий KAA недоступен")
                val arr = epPage["result"]?.jsonArray ?: JsonArray(emptyList())
                val found = arr.firstOrNull { el ->
                    el.jsonObject["episode_number"]?.jsonPrimitive?.intOrNull == episode
                } ?: arr.firstOrNull()
                val epSlug = found?.jsonObject?.get("slug")?.jsonPrimitive?.contentOrNull
                    ?: error("Серия $episode не найдена на KAA")
                val epNum = found.jsonObject["episode_number"]?.jsonPrimitive?.intOrNull ?: episode
                "ep-$epNum-$epSlug"
            }

            val epData = getJson("$BASE/api/show/$slug/episode/$fullEpSlug")
                ?: error("Серверы KAA для серии $episode не найдены")
            val servers = epData["servers"]?.jsonArray ?: error("Пустой список серверов KAA")

            for (el in servers) {
                val src = el.jsonObject["src"]?.jsonPrimitive?.contentOrNull ?: continue
                val id = Regex("""[?&]id=([^&]+)""").find(src)?.groupValues?.get(1) ?: continue
                val m3u8 = "$HLS_BASE/$id/master.m3u8"
                if (isPlayableM3u8(m3u8)) {
                    return@runCatching AniZoneStream(
                        masterUrl = m3u8,
                        referer = REFERER,
                        subtitles = emptyList(),
                    )
                }
            }
            error("Не удалось получить рабочий HLS с KAA для серии $episode")
        }
    }
}
