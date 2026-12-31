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
                    val locales = (o["locales"] as? JsonArray)?.mapNotNull { it.jsonPrimitive.contentOrNull } ?: emptyList()
                    val epCount = o["episode_count"]?.jsonPrimitive?.intOrNull
                    val posterObj = o["poster"] as? JsonObject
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
            val gql = """{"query":"query { Media(search: \"$escaped\", type: ANIME) { title { english romaji } synonyms } }"}"""
            val req = Request.Builder()
                .url("https://graphql.anilist.co")
                .post(gql.toRequestBody("application/json".toMediaType()))
                .build()
            http.newCall(req).execute().use { resp ->
                if (!resp.isSuccessful) return@use emptyList()
                val media = json.parseToJsonElement(resp.body?.string().orEmpty()).jsonObject["data"]
                    ?.jsonObject?.get("Media")?.jsonObject ?: return@use emptyList()
                val t = media["title"]?.jsonObject
                buildList {
                    t?.get("english")?.jsonPrimitive?.contentOrNull?.takeIf { it.isNotBlank() }?.let { add(it) }
                    t?.get("romaji")?.jsonPrimitive?.contentOrNull?.takeIf { it.isNotBlank() }?.let { add(it) }
                    media["synonyms"]?.jsonArray?.mapNotNull { it.jsonPrimitive.contentOrNull }
                        ?.filter { it.length >= 4 && it.none { c -> c > '\u007F' } }
                        ?.take(2)
                        ?.forEach { add(it) }
                }
            }
        }.getOrDefault(emptyList())
    }

    private fun resolveShikimoriEnTitle(titleRu: String): String? {
        val q = titleRu.trim()
        if (q.isEmpty()) return null
        return runCatching {
            val enc = java.net.URLEncoder.encode(q, "UTF-8")
            val req = Request.Builder()
                .url("https://shikimori.io/api/animes?search=$enc&limit=3")
                .header("User-Agent", "AniPlayerMobile/1.0")
                .build()
            http.newCall(req).execute().use { resp ->
                if (!resp.isSuccessful) return@use null
                val arr = json.parseToJsonElement(resp.body?.string().orEmpty()).jsonArray
                arr.firstOrNull()?.jsonObject?.get("name")?.jsonPrimitive?.contentOrNull?.takeIf { it.isNotBlank() }
            }
        }.getOrNull()
    }

    private fun norm(s: String): String =
        s.lowercase().replace(Regex("[^a-z0-9]+"), " ").trim()

    private fun expandQueryVariants(rawTitles: List<String>): List<String> {
        val out = LinkedHashSet<String>()
        for (raw in rawTitles) {
            val clean = raw.replace(Regex("[^A-Za-z0-9\\s]"), " ").replace(Regex("\\s+"), " ").trim()
            if (clean.length < 3) continue
            out.add(clean)
            val beforeColon = raw.substringBefore(':').replace(Regex("[^A-Za-z0-9\\s]"), " ").replace(Regex("\\s+"), " ").trim()
            if (beforeColon.length >= 3) out.add(beforeColon)
            val words = clean.split(" ").filter { it.isNotBlank() }
            if (words.size > 4) out.add(words.take(4).joinToString(" "))
            if (words.size > 3) out.add(words.take(3).joinToString(" "))
            if (words.size > 2) out.add(words.take(2).joinToString(" "))
        }
        return out.toList()
    }

    private fun rankCandidates(
        all: Collection<KaaCandidate>,
        knownTitles: Collection<String>,
        titleRu: String,
        year: Int?,
        wantDub: Boolean,
    ): List<Pair<KaaCandidate, Int>> {
        if (all.isEmpty()) return emptyList()
        val normTargets = knownTitles.map { norm(it) }.filter { it.isNotEmpty() }
        val wantSeason = AnimeApi.extractSeasonNumber(titleRu, *knownTitles.toTypedArray())
        val wantOva = normTargets.any { it.contains("ova") || it.contains("special") } ||
            titleRu.lowercase().contains("ova")
        val wantMovie = normTargets.any { it.contains("movie") } || titleRu.lowercase().contains("фильм")

        val scored = mutableListOf<Pair<KaaCandidate, Int>>()
        for (c in all) {
            val nEn = norm(c.titleEn)
            val nJp = norm(c.title)
            var bestTextScore = 0
            for (t in normTargets) {
                val s = when {
                    (nEn.isNotEmpty() && nEn == t) || (nJp.isNotEmpty() && nJp == t) -> 120
                    nEn.isNotEmpty() && (nEn.contains(t) || t.contains(nEn)) -> 80
                    nJp.isNotEmpty() && (nJp.contains(t) || t.contains(nJp)) -> 75
                    else -> {
                        val tw = t.split(" ").filter { it.length > 2 }.toSet()
                        val cw = (nEn + " " + nJp).split(" ").filter { it.length > 2 }.toSet()
                        tw.intersect(cw).size * 15
                    }
                }
                if (s > bestTextScore) bestTextScore = s
            }
            var score = bestTextScore
            val cSeason = AnimeApi.extractSeasonNumber(c.titleEn, c.title)
            if (cSeason != wantSeason) score -= 100
            if (year != null && c.year != null) {
                val diff = kotlin.math.abs(year - c.year)
                score += when (diff) {
                    0 -> 45
                    1 -> 10
                    else -> -60
                }
            }
            val cIsOva = c.type.equals("ova", true) || c.type.equals("special", true) || nEn.contains("ova")
            val cIsMovie = c.type.equals("movie", true)
            if (cIsOva != wantOva) score -= 45
            if (cIsMovie != wantMovie) score -= 45
            if (wantDub && c.locales.any { it.startsWith("en", true) }) score += 20
            scored.add(c to score)
        }
        return scored.sortedByDescending { it.second }
    }

    private fun pickTopSlugs(
        titleEn: String,
        titleRu: String,
        year: Int?,
        wantDub: Boolean,
    ): List<String> {
        val knownTitles = LinkedHashSet<String>()
        if (titleEn.isNotBlank()) knownTitles.add(titleEn)

        val all = LinkedHashMap<String, KaaCandidate>()
        fun searchBatch(queries: List<String>) {
            var batchAdded = 0
            for (q in queries.take(4)) {
                val hits = fsearchRaw(q)
                for (h in hits) {
                    if (all.putIfAbsent(h.slug, h) == null) batchAdded++
                }
                if (batchAdded >= 10) break
            }
        }

        // 1. Try direct titleEn variants first (fast path)
        searchBatch(expandQueryVariants(listOf(titleEn)))
        val firstPick = rankCandidates(all.values, knownTitles, titleRu, year, wantDub).firstOrNull()

        // 2. If nothing found OR match is weak (e.g. wrong season or shorthand like "OreGairu 2"),
        //    resolve official English & Romaji titles via AniList (and Shikimori fallback for Russian titles!)
        if (firstPick == null || firstPick.second < 95) {
            val alTitles = resolveAniListTitles(titleEn.ifBlank { titleRu })
                .ifEmpty {
                    val shikiEn = resolveShikimoriEnTitle(titleRu)
                    if (shikiEn != null) listOf(shikiEn) + resolveAniListTitles(shikiEn) else emptyList()
                }
            knownTitles.addAll(alTitles)
            searchBatch(expandQueryVariants(alTitles))
        }
        return rankCandidates(all.values, knownTitles, titleRu, year, wantDub)
            .filter { it.second >= 25 }
            .take(2)
            .map { it.first.slug }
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

    private fun fetchM3u8Head(url: String): String? = runCatching {
        val req = Request.Builder()
            .url(url)
            .header("User-Agent", UA)
            .header("Referer", REFERER)
            .header("Origin", REFERER.trimEnd('/'))
            .build()
        http.newCall(req).execute().use { resp ->
            if (!resp.isSuccessful) return@use null
            val body = resp.body?.string().orEmpty()
            if (body.trimStart().startsWith("#EXTM3U")) body else null
        }
    }.getOrNull()

    private fun findEpisodeSlug(slug: String, episode: Int, wantDub: Boolean): String? {
        val showInfo = getJson("$BASE/api/show/$slug")
        if (showInfo?.get("type")?.jsonPrimitive?.contentOrNull == "movie") {
            val watchUri = showInfo["watch_uri"]?.jsonPrimitive?.contentOrNull.orEmpty()
            return Regex("""(ep-\d+-[a-f0-9]+)""", RegexOption.IGNORE_CASE).find(watchUri)?.groupValues?.get(1)
        }
        val langs = if (wantDub) listOf("en-US", "ja-JP") else listOf("ja-JP", "en-US")
        for (lang in langs) {
            val epPage = getJson("$BASE/api/show/$slug/episodes?ep=$episode&lang=$lang") ?: continue
            val arr = epPage["result"]?.jsonArray ?: continue
            val found = arr.firstOrNull { el ->
                el.jsonObject["episode_number"]?.jsonPrimitive?.intOrNull == episode
            }
            val epSlug = found?.jsonObject?.get("slug")?.jsonPrimitive?.contentOrNull
            if (!epSlug.isNullOrBlank()) return "ep-$episode-$epSlug"
        }
        return null
    }

    suspend fun getStream(
        titleEn: String,
        titleRu: String,
        year: Int?,
        episode: Int,
        wantDub: Boolean,
    ): Result<AniZoneStream> = withContext(Dispatchers.IO) {
        runCatching {
            val slugs = pickTopSlugs(titleEn, titleRu, year, wantDub)
            if (slugs.isEmpty()) error("Аниме не найдено на KickAssAnime (KAA)")

            var lastErr = "Серия $episode не найдена на KAA"
            var fallbackStream: AniZoneStream? = null
            for (slug in slugs) {
                val fullEpSlug = findEpisodeSlug(slug, episode, wantDub)
                if (fullEpSlug == null) {
                    lastErr = "Серия $episode не найдена на KAA"
                    continue
                }
                val epData = getJson("$BASE/api/show/$slug/episode/$fullEpSlug")
                if (epData == null) {
                    lastErr = "Серверы KAA для серии $episode не найдены"
                    continue
                }
                val servers = epData["servers"] as? JsonArray ?: continue
                for (el in servers) {
                    val src = (el as? JsonObject)?.get("src")?.jsonPrimitive?.contentOrNull ?: continue
                    val id = Regex("""[?&]id=([^&]+)""").find(src)?.groupValues?.get(1) ?: continue
                    val m3u8 = "$HLS_BASE/$id/master.m3u8"
                    val manifest = fetchM3u8Head(m3u8) ?: continue
                    val hasEng = manifest.contains("LANGUAGE=\"eng\"", ignoreCase = true) ||
                        manifest.contains("LANGUAGE=\"en\"", ignoreCase = true) ||
                        manifest.contains("NAME=\"English\"", ignoreCase = true)
                    val stream = AniZoneStream(
                        masterUrl = m3u8,
                        referer = REFERER,
                        subtitles = emptyList(),
                        hasEngAudio = hasEng,
                    )
                    if (!wantDub || hasEng) return@runCatching stream
                    if (fallbackStream == null) fallbackStream = stream
                }
                lastErr = "Не удалось получить рабочий HLS с KAA для серии $episode"
            }
            if (fallbackStream != null) return@runCatching fallbackStream
            error(lastErr)
        }
    }
}
