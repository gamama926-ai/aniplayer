package com.aniplayer.android

import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.coroutineScope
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
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import java.net.URLEncoder
import kotlin.math.abs

object AnimeApi {
    // Primary + automatic fallback mirrors for AniLiberty API
    private val ANILIBERTY_MIRRORS = listOf(
        "https://aniliberty.top",
        "https://anilibria.top",
        "https://anilibria.wtf",
    )
    private val SHIKIMORI_MIRRORS = listOf(
        "https://shikimori.io",
        "https://shikimori.one",
    )
    private const val ANILIST_ENDPOINT = "https://graphql.anilist.co"
    private const val SHIKI_UA = "AniPlayerMobile/1.0"

    private val json = Json { ignoreUnknownKeys = true }
    private val http = SharedHttp.client

    private fun parseRelease(obj: JsonObject, baseUrl: String): AnimeRelease {
        val id = obj["id"]?.jsonPrimitive?.longOrNull ?: 0L
        val nameObj = obj["name"]?.jsonObject
        val titleRu = nameObj?.get("main")?.jsonPrimitive?.contentOrNull ?: "Без названия"
        val titleEn = nameObj?.get("english")?.jsonPrimitive?.contentOrNull ?: titleRu
        val posterPath = obj["poster"]?.jsonObject?.get("src")?.jsonPrimitive?.contentOrNull
        val posterUrl = posterPath?.let { if (it.startsWith("http")) it else "$baseUrl$it" }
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
            source = "aniliberty",
        )
    }

    private fun getFromMirrors(mirrors: List<String>, path: String, ua: String? = null): Pair<String, String>? {
        for (base in mirrors) {
            val res = runCatching {
                val b = Request.Builder().url("$base$path")
                if (ua != null) b.header("User-Agent", ua)
                http.newCall(b.build()).execute().use { resp ->
                    if (!resp.isSuccessful) return@use null
                    val body = resp.body?.string()
                    if (body.isNullOrBlank()) null else (base to body)
                }
            }.getOrNull()
            if (res != null) return res
        }
        return null
    }

    suspend fun fetchLatest(): List<AnimeRelease> = withContext(Dispatchers.IO) {
        val (base, text) = getFromMirrors(ANILIBERTY_MIRRORS, "/api/v1/anime/releases/latest?limit=28")
            ?: return@withContext emptyList()
        runCatching {
            json.parseToJsonElement(text).jsonArray.map { parseRelease(it.jsonObject, base) }
        }.getOrDefault(emptyList())
    }

    private suspend fun searchAniLiberty(query: String): List<AnimeRelease> = withContext(Dispatchers.IO) {
        val enc = URLEncoder.encode(query.trim(), "UTF-8")
        val (base, text) = getFromMirrors(ANILIBERTY_MIRRORS, "/api/v1/app/search/releases?query=$enc")
            ?: return@withContext emptyList()
        runCatching {
            json.parseToJsonElement(text).jsonArray.map { parseRelease(it.jsonObject, base) }
        }.getOrDefault(emptyList())
    }

    private suspend fun searchShikimori(query: String): List<AnimeRelease> = withContext(Dispatchers.IO) {
        val enc = URLEncoder.encode(query.trim(), "UTF-8")
        val (base, text) = getFromMirrors(SHIKIMORI_MIRRORS, "/api/animes?search=$enc&limit=15", SHIKI_UA)
            ?: return@withContext emptyList()
        runCatching {
            json.parseToJsonElement(text).jsonArray.mapNotNull { el ->
                val obj = el.jsonObject
                val shikiId = obj["id"]?.jsonPrimitive?.longOrNull ?: return@mapNotNull null
                val nameEn = obj["name"]?.jsonPrimitive?.contentOrNull?.takeIf { it.isNotBlank() } ?: return@mapNotNull null
                val nameRu = obj["russian"]?.jsonPrimitive?.contentOrNull?.takeIf { it.isNotBlank() } ?: nameEn
                val imgPath = obj["image"]?.jsonObject?.get("original")?.jsonPrimitive?.contentOrNull
                val poster = imgPath?.let { if (it.startsWith("http")) it else "$base$it" }
                val year = obj["aired_on"]?.jsonPrimitive?.contentOrNull?.take(4)?.toIntOrNull()
                val eps = obj["episodes"]?.jsonPrimitive?.intOrNull?.takeIf { it > 0 }
                    ?: obj["episodes_aired"]?.jsonPrimitive?.intOrNull?.takeIf { it > 0 }
                val kind = obj["kind"]?.jsonPrimitive?.contentOrNull?.uppercase()
                AnimeRelease(
                    id = -abs(shikiId + 1_000_000L),
                    titleRu = nameRu,
                    titleEn = nameEn,
                    posterUrl = poster,
                    year = year,
                    type = kind,
                    episodesCount = eps,
                    source = "shikimori",
                )
            }
        }.getOrDefault(emptyList())
    }

    private suspend fun searchAniList(query: String): List<AnimeRelease> = withContext(Dispatchers.IO) {
        runCatching {
            val escaped = query.trim().replace("\\", "\\\\").replace("\"", "\\\"")
            val gql = """{"query":"query { Page(perPage: 12) { media(search: \"$escaped\", type: ANIME) { id title { romaji english native } coverImage { large } seasonYear episodes format description(asHtml: false) genres } } }"}"""
            val req = Request.Builder()
                .url(ANILIST_ENDPOINT)
                .post(gql.toRequestBody("application/json".toMediaType()))
                .build()
            http.newCall(req).execute().use { resp ->
                if (!resp.isSuccessful) return@use emptyList()
                val txt = resp.body?.string().orEmpty()
                val media = json.parseToJsonElement(txt).jsonObject["data"]?.jsonObject
                    ?.get("Page")?.jsonObject?.get("media")?.jsonArray ?: return@use emptyList()
                media.mapNotNull { el ->
                    val m = el.jsonObject
                    val alId = m["id"]?.jsonPrimitive?.longOrNull ?: return@mapNotNull null
                    val t = m["title"]?.jsonObject
                    val en = t?.get("english")?.jsonPrimitive?.contentOrNull?.takeIf { it.isNotBlank() }
                        ?: t?.get("romaji")?.jsonPrimitive?.contentOrNull?.takeIf { it.isNotBlank() }
                        ?: return@mapNotNull null
                    val romaji = t?.get("romaji")?.jsonPrimitive?.contentOrNull?.takeIf { it.isNotBlank() } ?: en
                    val poster = m["coverImage"]?.jsonObject?.get("large")?.jsonPrimitive?.contentOrNull
                    val year = m["seasonYear"]?.jsonPrimitive?.intOrNull
                    val eps = m["episodes"]?.jsonPrimitive?.intOrNull?.takeIf { it > 0 }
                    val fmt = m["format"]?.jsonPrimitive?.contentOrNull
                    val desc = m["description"]?.jsonPrimitive?.contentOrNull
                        ?.replace(Regex("<[^>]+>"), "")?.trim().orEmpty()
                    val genres = m["genres"]?.jsonArray?.mapNotNull { it.jsonPrimitive.contentOrNull } ?: emptyList()
                    AnimeRelease(
                        id = -abs(alId + 2_000_000L),
                        titleRu = romaji,
                        titleEn = en,
                        posterUrl = poster,
                        year = year,
                        type = fmt,
                        description = desc,
                        genres = genres,
                        episodesCount = eps,
                        source = "anilist",
                    )
                }
            }
        }.getOrDefault(emptyList())
    }

    private fun normKey(s: String): String =
        s.lowercase().replace(Regex("[^a-zа-яё0-9]+"), "")

    /**
     * Multi-source parallel search across AniLiberty (with mirrors), AniZone, Shikimori, and AniList.
     * Merges and deduplicates results so titles missing from the primary source are still found and playable.
     */
    suspend fun search(query: String): List<AnimeRelease> = withContext(Dispatchers.IO) {
        val q = query.trim()
        if (q.isEmpty()) return@withContext emptyList()
        coroutineScope {
            val dLib = async { searchAniLiberty(q) }
            val dZone = async { AniZoneApi.search(q) }
            val dShiki = async { searchShikimori(q) }
            val dAl = async { searchAniList(q) }

            val merged = LinkedHashMap<String, AnimeRelease>()
            fun addAll(items: List<AnimeRelease>) {
                for (item in items) {
                    val kEn = normKey(item.titleEn)
                    val kRu = normKey(item.titleRu)
                    val existingKey = when {
                        kEn.isNotEmpty() && merged.containsKey(kEn) -> kEn
                        kRu.isNotEmpty() && merged.containsKey(kRu) -> kRu
                        else -> null
                    }
                    if (existingKey != null) {
                        val cur = merged[existingKey]!!
                        merged[existingKey] = cur.copy(
                            titleRu = if (cur.source == "anilist" && item.source == "shikimori") item.titleRu else cur.titleRu,
                            posterUrl = cur.posterUrl ?: item.posterUrl,
                            description = cur.description.ifBlank { item.description },
                            genres = cur.genres.ifEmpty { item.genres },
                            episodesCount = cur.episodesCount ?: item.episodesCount,
                            anizoneSlug = cur.anizoneSlug ?: item.anizoneSlug,
                        )
                    } else {
                        val key = kEn.ifEmpty { kRu }.ifEmpty { "${item.source}_${item.id}" }
                        merged[key] = item
                    }
                }
            }
            // Priority order: AniLiberty (RU+EN) -> AniZone (direct ENG/JP streams) -> Shikimori (RU catalog) -> AniList (global)
            addAll(dLib.await())
            addAll(dZone.await())
            addAll(dShiki.await())
            addAll(dAl.await())
            merged.values.toList()
        }
    }

    suspend fun fetchReleaseDetails(id: Long): AnimeRelease? = withContext(Dispatchers.IO) {
        if (id <= 0L) return@withContext null
        val (base, text) = getFromMirrors(ANILIBERTY_MIRRORS, "/api/v1/anime/releases/$id")
            ?: return@withContext null
        runCatching {
            parseRelease(json.parseToJsonElement(text).jsonObject, base)
        }.getOrNull()
    }

    /**
     * Resolves any AnimeRelease (from AniLiberty, AniZone, Shikimori, or AniList) into a playable release.
     * If it's not on AniLiberty, tries matching on AniLiberty first, then falls back to AniZone virtual episodes.
     */
    suspend fun resolvePlayableRelease(rel: AnimeRelease): Pair<AnimeRelease, String?> = withContext(Dispatchers.IO) {
        if (rel.id > 0L) {
            val full = fetchReleaseDetails(rel.id)
            if (full != null) {
                return@withContext (full.copy(anizoneSlug = full.anizoneSlug ?: rel.anizoneSlug) to null)
            }
        }
        // Try finding a matching RU release on AniLiberty by title
        val libHit = (searchAniLiberty(rel.titleRu) + if (rel.titleEn != rel.titleRu) searchAniLiberty(rel.titleEn) else emptyList())
            .firstOrNull { cand ->
                val cEn = normKey(cand.titleEn)
                val cRu = normKey(cand.titleRu)
                val rEn = normKey(rel.titleEn)
                val rRu = normKey(rel.titleRu)
                (rEn.isNotEmpty() && (cEn == rEn || cEn.contains(rEn) || rEn.contains(cEn))) ||
                    (rRu.isNotEmpty() && (cRu == rRu || cRu.contains(rRu) || rRu.contains(cRu)))
            }
        if (libHit != null && libHit.id > 0L) {
            val full = fetchReleaseDetails(libHit.id)
            if (full != null) {
                return@withContext (full.copy(anizoneSlug = rel.anizoneSlug ?: full.anizoneSlug) to null)
            }
        }
        // Fallback: playable directly via AniZone (ENG Dub / Original)
        val count = (rel.episodesCount ?: 12).coerceIn(1, 200)
        val virtualEps = (1..count).map { n -> EpisodeStream(n, null, null, null, null) }
        val slug = rel.anizoneSlug ?: AniZoneApi.findSlug(rel.titleEn, rel.titleRu)
        rel.copy(episodes = rel.episodes.ifEmpty { virtualEps }, anizoneSlug = slug) to "eng_sub"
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
