package com.aniplayer.android

import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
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
        val nameObj = obj["name"] as? JsonObject
        val titleRu = nameObj?.get("main")?.jsonPrimitive?.contentOrNull ?: "Без названия"
        val titleEn = nameObj?.get("english")?.jsonPrimitive?.contentOrNull ?: titleRu
        val posterPath = (obj["poster"] as? JsonObject)?.get("src")?.jsonPrimitive?.contentOrNull
        val posterUrl = posterPath?.let { if (it.startsWith("http")) it else "$baseUrl$it" }
        val year = obj["year"]?.jsonPrimitive?.intOrNull
        val type = (obj["type"] as? JsonObject)?.get("description")?.jsonPrimitive?.contentOrNull
        val desc = obj["description"]?.jsonPrimitive?.contentOrNull?.trim().orEmpty()
        val genres = (obj["genres"] as? JsonArray)?.mapNotNull {
            (it as? JsonObject)?.get("name")?.jsonPrimitive?.contentOrNull
        } ?: emptyList()
        val epTotal = obj["episodes_total"]?.jsonPrimitive?.intOrNull

        val eps = (obj["episodes"] as? JsonArray)?.mapNotNull { el ->
            val e = el as? JsonObject ?: return@mapNotNull null
            val num = e["ordinal"]?.jsonPrimitive?.intOrNull
                ?: e["ordinal"]?.jsonPrimitive?.doubleOrNull?.takeIf { it % 1.0 == 0.0 }?.toInt()
                ?: return@mapNotNull null
            val op = e["opening"] as? JsonObject
            val ed = e["ending"] as? JsonObject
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

    private fun normWords(s: String): Set<String> =
        s.lowercase()
            .replace(Regex("[^a-zа-яё0-9]+"), " ")
            .trim()
            .split(Regex("\\s+"))
            .filter { it.isNotBlank() }
            .toSet()

    private fun jaccardSimilarity(a: String, b: String): Double {
        val wa = normWords(a)
        val wb = normWords(b)
        if (wa.isEmpty() || wb.isEmpty()) return 0.0
        val inter = wa.intersect(wb).size.toDouble()
        val union = wa.union(wb).size.toDouble()
        return if (union > 0.0) inter / union else 0.0
    }

    /**
     * Extracts explicit season number from RU/EN titles (defaults to 1 if no sequel marker).
     * Handles: "2 сезон", "сезон 2", "Season 2", "2nd Season", "S2", "Part 2", "II / III / IV", trailing digit " 2".
     */
    fun extractSeasonNumber(vararg titles: String): Int {
        for (raw in titles) {
            val s = raw.trim()
            if (s.isEmpty()) continue
            val lower = s.lowercase()
            Regex("""(?:^|[\s(\[-])(\d{1,2})(?:\s*-?\s*(?:й|ой|ый))?\s*(?:сезон|nd\s*season|rd\s*season|th\s*season|st\s*season)""")
                .find(lower)?.groupValues?.get(1)?.toIntOrNull()?.let { if (it in 1..20) return it }
            Regex("""(?:сезон|season|part|часть)\s*(\d{1,2})\b""")
                .find(lower)?.groupValues?.get(1)?.toIntOrNull()?.let { if (it in 1..20) return it }
            Regex("""\bs(\d{1,2})\b""")
                .find(lower)?.groupValues?.get(1)?.toIntOrNull()?.let { if (it in 2..20) return it }
            // Roman numerals as standalone sequel tokens (e.g. "Spice and Wolf II", "Overlord III")
            val roman = Regex("""(?:^|[\s:(\[-])(VI|IV|V|III|II)(?:$|[\s)\]:!?.,-])""")
                .find(s)?.groupValues?.get(1)
            when (roman) {
                "II" -> return 2
                "III" -> return 3
                "IV" -> return 4
                "V" -> return 5
                "VI" -> return 6
            }
            // Trailing Arabic season number (2..9) at end of title, e.g. "OreGairu 2"
            Regex("""[\s:-]([2-9])\s*$""")
                .find(s)?.groupValues?.get(1)?.toIntOrNull()?.let { return it }
        }
        return 1
    }

    private fun formatBucket(type: String?, titleRu: String, titleEn: String): String {
        val t = type?.lowercase().orEmpty()
        val combined = "${titleRu.lowercase()} ${titleEn.lowercase()}"
        return when {
            t.contains("ova") || t.contains("ona") || t.contains("special") ||
                Regex("""\b(ova|special|спешл)\b""").containsMatchIn(combined) -> "ova"
            t.contains("movie") || t.contains("фильм") ||
                Regex("""\b(movie|фильм)\b""").containsMatchIn(combined) -> "movie"
            else -> "tv"
        }
    }

    fun isStrictReleaseMatch(rel: AnimeRelease, cand: AnimeRelease): Boolean {
        // 1. Year check (±1 year tolerance)
        if (rel.year != null && cand.year != null && abs(rel.year - cand.year) > 1) {
            return false
        }
        // 2. Season number check (e.g. Season 1 must NEVER match Season 2 / II)
        val relSeason = extractSeasonNumber(rel.titleRu, rel.titleEn)
        val candSeason = extractSeasonNumber(cand.titleRu, cand.titleEn)
        if (relSeason != candSeason) {
            return false
        }
        // 3. Format check (TV vs OVA/Movie)
        val relFmt = formatBucket(rel.type, rel.titleRu, rel.titleEn)
        val candFmt = formatBucket(cand.type, cand.titleRu, cand.titleEn)
        if (relFmt != candFmt) {
            return false
        }
        // 4. Exact normalized match OR high word-level Jaccard similarity (no blind substring matching!)
        val cEn = normKey(cand.titleEn)
        val cRu = normKey(cand.titleRu)
        val rEn = normKey(rel.titleEn)
        val rRu = normKey(rel.titleRu)
        if (rEn.isNotEmpty() && cEn == rEn) return true
        if (rRu.isNotEmpty() && cRu == rRu) return true
        val simEn = if (rel.titleEn.isNotBlank() && cand.titleEn.isNotBlank()) jaccardSimilarity(rel.titleEn, cand.titleEn) else 0.0
        val simRu = if (rel.titleRu.isNotBlank() && cand.titleRu.isNotBlank()) jaccardSimilarity(rel.titleRu, cand.titleRu) else 0.0
        return maxOf(simEn, simRu) >= 0.85
    }

    /**
     * Multi-source parallel search across AniLiberty (with mirrors), AniZone, Shikimori, and AniList.
     * Merges and deduplicates results so titles missing from the primary source are still found and playable.
     */
    suspend fun search(query: String, engProxyUrl: String = ""): List<AnimeRelease> = withContext(Dispatchers.IO) {
        val q = query.trim()
        if (q.isEmpty()) return@withContext emptyList()
        coroutineScope {
            val dLib = async { searchAniLiberty(q) }
            val dKaa = async { KaaDirectApi.search(q) }
            val dProxy = async {
                if (engProxyUrl.isNotBlank()) EngProxyApi.searchAll(engProxyUrl, q) else emptyList()
            }
            val dShiki = async { searchShikimori(q) }
            val dAl = async { searchAniList(q) }

            val merged = LinkedHashMap<String, AnimeRelease>()
            fun addAll(items: List<AnimeRelease>) {
                for (item in items) {
                    val itemSeason = extractSeasonNumber(item.titleRu, item.titleEn)
                    val kEn = normKey(item.titleEn)
                    val kRu = normKey(item.titleRu)
                    val itemFmt = formatBucket(item.type, item.titleRu, item.titleEn)
                    val existingKey = merged.entries.firstOrNull { (_, cur) ->
                        val curSeason = extractSeasonNumber(cur.titleRu, cur.titleEn)
                        if (curSeason != itemSeason) return@firstOrNull false
                        if (formatBucket(cur.type, cur.titleRu, cur.titleEn) != itemFmt) return@firstOrNull false
                        if (cur.year != null && item.year != null && abs(cur.year - item.year) > 1) return@firstOrNull false
                        val cEn = normKey(cur.titleEn)
                        val cRu = normKey(cur.titleRu)
                        (kEn.isNotEmpty() && cEn == kEn) || (kRu.isNotEmpty() && cRu == kRu)
                    }?.key
                    if (existingKey != null) {
                        val cur = merged[existingKey]!!
                        val takeShikiRu = item.source == "shikimori" && cur.source in setOf("kaa", "hianime", "proxy", "anilist")
                        merged[existingKey] = cur.copy(
                            titleRu = if (takeShikiRu) item.titleRu else cur.titleRu,
                            posterUrl = cur.posterUrl ?: item.posterUrl,
                            year = cur.year ?: item.year,
                            description = cur.description.ifBlank { item.description },
                            genres = cur.genres.ifEmpty { item.genres },
                            episodesCount = cur.episodesCount ?: item.episodesCount,
                            anizoneSlug = cur.anizoneSlug ?: item.anizoneSlug,
                        )
                    } else {
                        val yTag = item.year?.toString() ?: "ny"
                        val key = "${kEn.ifEmpty { kRu }.ifEmpty { "${item.source}_${item.id}" }}_s${itemSeason}_$yTag"
                        merged[key] = item
                    }
                }
            }
            // Priority order: AniLiberty (RU+EN) -> KAA (direct ENG/JP) -> ENG Proxies (HiAnime/AllAnime/Kuhi) -> Shikimori -> AniList
            addAll(dLib.await())
            addAll(dKaa.await())
            addAll(dProxy.await())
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
        // Try finding a STRICTLY matching RU release on AniLiberty (same year ±1, same season, same format)
        val libHit = (searchAniLiberty(rel.titleRu) + if (rel.titleEn != rel.titleRu) searchAniLiberty(rel.titleEn) else emptyList())
            .firstOrNull { cand -> isStrictReleaseMatch(rel, cand) }
        if (libHit != null && libHit.id > 0L) {
            val full = fetchReleaseDetails(libHit.id)
            if (full != null && isStrictReleaseMatch(rel, full)) {
                return@withContext (full.copy(anizoneSlug = rel.anizoneSlug ?: full.anizoneSlug) to null)
            }
        }
        // No exact match on AniLibria: preserve original Shikimori/AniList/KAA metadata & year,
        // and play directly via KAA / ENG Proxy using the original title + year!
        val count = (rel.episodesCount ?: 12).coerceIn(1, 200)
        val virtualEps = (1..count).map { n -> EpisodeStream(n, null, null, null, null) }
        rel.copy(episodes = rel.episodes.ifEmpty { virtualEps }) to "eng_dub"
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
        val blocks = raw.removePrefix("\uFEFF").split(Regex("""\r?\n[ \t]*\r?\n+"""))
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

    private val translationCache = object : LinkedHashMap<String, String>(128, 0.75f, true) {
        override fun removeEldestEntry(eldest: MutableMap.MutableEntry<String, String>?): Boolean = size > 128
    }

    /**
     * Quick word/sentence translation (EN/JP -> RU) for clickable subtitles with in-memory LRU cache
     * and 3-tier automatic fallback (clients5 Google -> gtx Google -> MyMemory) so VPN/429 never breaks translation.
     */
    suspend fun translateWord(word: String): String = withContext(Dispatchers.IO) {
        val clean = word.trim()
        if (clean.isEmpty()) return@withContext ""
        synchronized(translationCache) {
            translationCache[clean]?.let { return@withContext it }
        }
        val enc = URLEncoder.encode(clean, "UTF-8")
        val ua = "Mozilla/5.0 (Linux; Android 15) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Mobile Safari/537.36"

        // 1. Google clients5 dict-chrome-ex (works reliably even behind VPNs)
        var translated = runCatching {
            val url = "https://clients5.google.com/translate_a/t?client=dict-chrome-ex&sl=auto&tl=ru&q=$enc"
            val req = Request.Builder().url(url).header("User-Agent", ua).build()
            http.newCall(req).execute().use { resp ->
                if (!resp.isSuccessful) return@use ""
                val text = resp.body?.string()?.trim() ?: return@use ""
                if (!text.startsWith("[")) return@use ""
                val root = json.parseToJsonElement(text).jsonArray
                val first = root.firstOrNull() ?: return@use ""
                when (first) {
                    is JsonArray -> first.firstOrNull()?.jsonPrimitive?.contentOrNull.orEmpty().trim()
                    is kotlinx.serialization.json.JsonPrimitive -> first.contentOrNull.orEmpty().trim()
                    else -> ""
                }
            }
        }.getOrDefault("")

        // 2. Google translate_a/single (gtx) fallback
        if (translated.isBlank()) {
            translated = runCatching {
                val url = "https://translate.googleapis.com/translate_a/single?client=gtx&sl=auto&tl=ru&dt=t&q=$enc"
                val req = Request.Builder().url(url).header("User-Agent", ua).build()
                http.newCall(req).execute().use { resp ->
                    if (!resp.isSuccessful) return@use ""
                    val text = resp.body?.string()?.trim() ?: return@use ""
                    if (!text.startsWith("[")) return@use ""
                    val arr = json.parseToJsonElement(text).jsonArray
                    arr[0].jsonArray.mapNotNull { seg ->
                        seg.jsonArray[0].jsonPrimitive.contentOrNull
                    }.joinToString("").trim()
                }
            }.getOrDefault("")
        }

        // 3. MyMemory public API fallback (completely independent of Google)
        if (translated.isBlank()) {
            translated = runCatching {
                val srcLang = when (detectLang(clean)) {
                    "ja" -> "ja"
                    "ru" -> "ru"
                    else -> "en"
                }
                if (srcLang == "ru") return@runCatching clean
                val url = "https://api.mymemory.translated.net/get?q=$enc&langpair=$srcLang|ru"
                val req = Request.Builder().url(url).header("User-Agent", ua).build()
                http.newCall(req).execute().use { resp ->
                    if (!resp.isSuccessful) return@use ""
                    val text = resp.body?.string() ?: return@use ""
                    val obj = json.parseToJsonElement(text).jsonObject
                    val data = obj["responseData"]?.jsonObject ?: return@use ""
                    data["translatedText"]?.jsonPrimitive?.contentOrNull.orEmpty().trim()
                }
            }.getOrDefault("")
        }

        if (translated.isNotBlank()) {
            synchronized(translationCache) { translationCache[clean] = translated }
        }
        translated
    }

    fun detectLang(word: String): String {
        return when {
            word.any { c -> c in '\u3040'..'\u30FF' || c in '\u4E00'..'\u9FFF' } -> "ja"
            word.any { c -> c in '\u0400'..'\u04FF' } -> "ru"
            else -> "en"
        }
    }
}
