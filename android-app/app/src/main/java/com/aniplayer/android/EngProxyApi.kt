package com.aniplayer.android

import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.*
import okhttp3.HttpUrl.Companion.toHttpUrlOrNull
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import java.net.URLEncoder

enum class ProxyKind(val label: String) {
    Anivexa("Anivexa"),
    HiAnime("HiAnime"),
    Kuhi("Kuhi/FastAPI"),
    AllAnime("AllAnime"),
    Unknown("Прокси"),
}

data class ProxyCheckResult(
    val ok: Boolean,
    val message: String,
    val latencyMs: Long = 0L,
    val providersCount: Int = 0,
    val kind: ProxyKind = ProxyKind.Unknown,
)

/**
 * Universal ENG Dub / Original multi-proxy client.
 * Supports one or multiple proxy URLs (comma/newline separated) and auto-detects:
 *  - Anivexa-API (/health, /watch/{provider}/{alId}/{dub|sub}/{provider}-{ep})
 *  - HiAnime / AniWatch API (/api/v2/hianime/search, /anime/{id}/episodes, /episode/sources)
 *  - AllAnime / AllManga REST proxies (/search, /episodes, /play)
 *  - Kuhi / Miruro / Consumet-style APIs (/watch/{alId}/{ep}?type=dub|sub)
 */
object EngProxyApi {
    private const val ANILIST_ENDPOINT = "https://graphql.anilist.co"
    private const val UA = "Mozilla/5.0 (Linux; Android 15) AppleWebKit/537.36 Chrome/131.0 Mobile Safari/537.36"
    private val json = Json { ignoreUnknownKeys = true }
    private val http = SharedHttp.withReadTimeout(30)

    // Common local/LAN proxy ports: Anivexa(4044), ryanwtf88/hianime(3030), aniwatch(3000), rust-hianime(4000), FastAPI/Kuhi(8000)
    val COMMON_PORTS = listOf(4044, 3030, 3000, 4000, 8000)

    @Volatile
    var lastProxyWorking: Boolean = false
        private set

    // Ordered by live reliability on cloud Render/VPS (anikoto serves clean HLS for rare/older ENG dubs!)
    private val ANIVEXA_PROVIDERS = listOf(
        "anikoto", "kaa", "animegg", "animenosub", "animeheaven", "anizone", "anihq", "animesalt", "pahenime", "reanime"
    )
    private val HIANIME_SERVERS = listOf("hd-1", "hd-2", "megacloud", "vidstreaming", "vidcloud")

    fun splitProxyUrls(raw: String): List<String> =
        raw.split(',', ';', '\n', ' ')
            .map { it.trim().trimEnd('/') }
            .filter { it.startsWith("http://") || it.startsWith("https://") }
            .distinct()

    private fun httpGetJson(url: String, referer: String? = null): Pair<Int, JsonElement?> {
        return runCatching {
            val b = Request.Builder().url(url).header("User-Agent", UA).header("Accept", "application/json")
            if (!referer.isNullOrBlank()) b.header("Referer", referer)
            http.newCall(b.build()).execute().use { resp ->
                val code = resp.code
                val body = resp.body?.string().orEmpty()
                val parsed = if (body.isNotBlank()) runCatching { json.parseToJsonElement(body) }.getOrNull() else null
                code to parsed
            }
        }.getOrDefault(0 to null)
    }

    private fun detectKindSingle(base: String): ProxyCheckResult {
        val t0 = System.currentTimeMillis()
        // 1. Check Anivexa / FastAPI /health (must be valid JSON object — reject HTML 200 pages!)
        val (hCode, hJson) = httpGetJson("$base/health")
        if (hCode in 200..299 && hJson is JsonObject) {
            val ms = (System.currentTimeMillis() - t0).coerceAtLeast(1L)
            val provs = (hJson["providers"] as? JsonArray)?.size ?: 0
            val kind = if (provs > 0 || hJson.containsKey("providers")) ProxyKind.Anivexa else ProxyKind.Kuhi
            val suffix = if (provs > 0) "${kind.label} · $provs пров. · ${ms}мс" else "${kind.label} · ${ms}мс"
            return ProxyCheckResult(true, "Работает по прокси ($suffix)", ms, provs, kind)
        }
        // 2. Check HiAnime / AniWatch API (/api/v2/hianime/home)
        val (hiCode, hiJson) = httpGetJson("$base/api/v2/hianime/home")
        if (hiCode in 200..299 && hiJson != null) {
            val ms = (System.currentTimeMillis() - t0).coerceAtLeast(1L)
            return ProxyCheckResult(true, "Работает по прокси (HiAnime · ${ms}мс)", ms, 1, ProxyKind.HiAnime)
        }
        // 3. Check Rust hianime-api (/home) or AllAnime proxy (/search?q=naruto)
        val (homeCode, homeJson) = httpGetJson("$base/home")
        if (homeCode in 200..299 && homeJson != null) {
            val ms = (System.currentTimeMillis() - t0).coerceAtLeast(1L)
            return ProxyCheckResult(true, "Работает по прокси (HiAnime · ${ms}мс)", ms, 1, ProxyKind.HiAnime)
        }
        val (aaCode, aaJson) = httpGetJson("$base/search?q=frieren")
        if (aaCode in 200..299 && aaJson != null) {
            val ms = (System.currentTimeMillis() - t0).coerceAtLeast(1L)
            return ProxyCheckResult(true, "Работает по прокси (AllAnime · ${ms}мс)", ms, 1, ProxyKind.AllAnime)
        }
        val ms = (System.currentTimeMillis() - t0).coerceAtLeast(1L)
        val errCode = listOf(hCode, hiCode, homeCode, aaCode).firstOrNull { it > 0 } ?: 0
        val reason = if (errCode > 0) "HTTP $errCode" else "таймаут"
        return ProxyCheckResult(false, "Прокси недоступен ($reason)", ms, 0, ProxyKind.Unknown)
    }

    suspend fun checkHealth(proxyBaseUrl: String): ProxyCheckResult = withContext(Dispatchers.IO) {
        val urls = splitProxyUrls(proxyBaseUrl)
        if (urls.isEmpty()) {
            lastProxyWorking = false
            return@withContext ProxyCheckResult(false, "Прямой режим (прокси не задан)")
        }
        val results = coroutineScope {
            urls.map { u -> async { detectKindSingle(u) } }.awaitAll()
        }
        val okList = results.filter { it.ok }
        if (okList.isNotEmpty()) {
            lastProxyWorking = true
            val first = okList.first()
            if (okList.size == 1) {
                first
            } else {
                val labels = okList.map { it.kind.label }.distinct().joinToString("+")
                ProxyCheckResult(
                    ok = true,
                    message = "Активно прокси: ${okList.size} ($labels · ${first.latencyMs}мс)",
                    latencyMs = first.latencyMs,
                    providersCount = okList.sumOf { it.providersCount.coerceAtLeast(1) },
                    kind = first.kind,
                )
            }
        } else {
            lastProxyWorking = false
            results.first()
        }
    }

    suspend fun resolveAniListId(titleEn: String, titleRu: String, year: Int? = null): Long? = withContext(Dispatchers.IO) {
        val q = titleEn.ifBlank { titleRu }.trim()
        if (q.isEmpty()) return@withContext null
        val wantSeason = AnimeApi.extractSeasonNumber(titleRu, titleEn)
        runCatching {
            val escaped = q.replace("\\", "\\\\").replace("\"", "\\\"")
            val gql = """{"query":"query { Page(perPage: 8) { media(search: \"$escaped\", type: ANIME) { id seasonYear title { english romaji } } } }"}"""
            val req = Request.Builder()
                .url(ANILIST_ENDPOINT)
                .post(gql.toRequestBody("application/json".toMediaType()))
                .build()
            http.newCall(req).execute().use { resp ->
                if (!resp.isSuccessful) return@use null
                val root = json.parseToJsonElement(resp.body?.string().orEmpty()).jsonObject
                val list = root["data"]?.jsonObject?.get("Page")?.jsonObject?.get("media")?.jsonArray
                    ?: return@use null
                val targetNorm = norm(q)
                list.mapNotNull { it as? JsonObject }.maxByOrNull { m ->
                    val t = m["title"]?.jsonObject
                    val en = t?.get("english")?.jsonPrimitive?.contentOrNull.orEmpty()
                    val rom = t?.get("romaji")?.jsonPrimitive?.contentOrNull.orEmpty()
                    val mYear = m["seasonYear"]?.jsonPrimitive?.intOrNull
                    val mSeason = AnimeApi.extractSeasonNumber(en, rom)
                    var sc = 0
                    val nEn = norm(en)
                    val nRom = norm(rom)
                    sc += when {
                        nEn == targetNorm || nRom == targetNorm -> 100
                        nEn.contains(targetNorm) || nRom.contains(targetNorm) -> 60
                        else -> 10
                    }
                    if (year != null && mYear != null) {
                        val diff = kotlin.math.abs(year - mYear)
                        sc += when (diff) {
                            0 -> 80
                            1 -> 30
                            else -> -120
                        }
                    }
                    if (mSeason != wantSeason) sc -= 90
                    sc
                }?.get("id")?.jsonPrimitive?.longOrNull
            }
        }.getOrNull()
    }

    private fun originOf(referer: String): String {
        val u = referer.toHttpUrlOrNull() ?: return referer.trimEnd('/')
        val port = if (u.port != okhttp3.HttpUrl.defaultPort(u.scheme)) ":${u.port}" else ""
        return "${u.scheme}://${u.host}$port"
    }

    private fun isPlayableHls(url: String, referer: String?): Boolean {
        return runCatching {
            val b = Request.Builder().url(url).header("User-Agent", UA)
            if (!referer.isNullOrBlank()) {
                b.header("Referer", referer)
                b.header("Origin", originOf(referer))
            }
            http.newCall(b.build()).execute().use { resp ->
                if (!resp.isSuccessful) return@use false
                val head = resp.peekBody(512).string().trimStart()
                head.startsWith("#EXTM3U")
            }
        }.getOrDefault(false)
    }

    private fun norm(s: String): String =
        s.lowercase().replace(Regex("[^a-z0-9]+"), " ").trim()

    private fun parseSubTracks(arr: JsonArray?): List<SubTrack> {
        if (arr == null) return emptyList()
        return arr.mapNotNull { subEl ->
            val s = subEl as? JsonObject ?: return@mapNotNull null
            val sUrl = s["url"]?.jsonPrimitive?.contentOrNull
                ?: s["file"]?.jsonPrimitive?.contentOrNull
                ?: return@mapNotNull null
            if (sUrl.isBlank()) return@mapNotNull null
            val kind = s["kind"]?.jsonPrimitive?.contentOrNull.orEmpty()
            if (kind.equals("thumbnails", true)) return@mapNotNull null
            val lang = s["label"]?.jsonPrimitive?.contentOrNull
                ?: s["language"]?.jsonPrimitive?.contentOrNull
                ?: s["lang"]?.jsonPrimitive?.contentOrNull
                ?: "English"
            SubTrack(label = lang, lang = lang, url = sUrl)
        }
    }

    /**
     * Search anime across all configured ENG proxies (HiAnime, AllAnime, Kuhi) in parallel.
     */
    suspend fun searchAll(proxyBaseUrl: String, query: String): List<AnimeRelease> = withContext(Dispatchers.IO) {
        val urls = splitProxyUrls(proxyBaseUrl)
        val q = query.trim()
        if (urls.isEmpty() || q.length < 2) return@withContext emptyList()
        val enc = URLEncoder.encode(q, "UTF-8")

        coroutineScope {
            urls.map { base ->
                async {
                    runCatching {
                    val out = mutableListOf<AnimeRelease>()
                    // 1. HiAnime / AniWatch search
                    val (hiCode, hiEl) = httpGetJson("$base/api/v2/hianime/search?q=$enc&page=1")
                    if (hiCode in 200..299 && hiEl is JsonObject) {
                        val animes = (hiEl["data"] as? JsonObject)?.get("animes") as? JsonArray
                            ?: hiEl["animes"] as? JsonArray
                        animes?.take(10)?.forEach { el ->
                            val o = el as? JsonObject ?: return@forEach
                            val idStr = o["id"]?.jsonPrimitive?.contentOrNull ?: return@forEach
                            val name = o["name"]?.jsonPrimitive?.contentOrNull?.takeIf { it.isNotBlank() } ?: return@forEach
                            val poster = o["poster"]?.jsonPrimitive?.contentOrNull
                            val epsObj = o["episodes"] as? JsonObject
                            val epCnt = epsObj?.get("dub")?.jsonPrimitive?.intOrNull
                                ?: epsObj?.get("sub")?.jsonPrimitive?.intOrNull
                            val type = o["type"]?.jsonPrimitive?.contentOrNull
                            out.add(
                                AnimeRelease(
                                    id = -kotlin.math.abs(("hianime_$idStr").hashCode().toLong().let { if (it == 0L) 1L else it }),
                                    titleRu = name,
                                    titleEn = name,
                                    posterUrl = poster,
                                    year = null,
                                    type = type,
                                    episodesCount = epCnt,
                                    source = "hianime",
                                )
                            )
                        }
                    }
                    if (out.isNotEmpty()) return@runCatching out

                    // 2. AllAnime / Kuhi generic /search?q=
                    val (aaCode, aaEl) = httpGetJson("$base/search?q=$enc")
                    if (aaCode in 200..299 && aaEl != null) {
                        val list = when (aaEl) {
                            is JsonArray -> aaEl
                            is JsonObject -> aaEl["results"] as? JsonArray
                                ?: aaEl["data"] as? JsonArray
                                ?: aaEl["shows"] as? JsonArray
                            else -> null
                        }
                        list?.take(10)?.forEach { el ->
                            val o = el as? JsonObject ?: return@forEach
                            val idStr = o["id"]?.jsonPrimitive?.contentOrNull
                                ?: o["_id"]?.jsonPrimitive?.contentOrNull ?: return@forEach
                            val name = o["englishName"]?.jsonPrimitive?.contentOrNull?.takeIf { it.isNotBlank() }
                                ?: o["title"]?.jsonPrimitive?.contentOrNull?.takeIf { it.isNotBlank() }
                                ?: o["name"]?.jsonPrimitive?.contentOrNull?.takeIf { it.isNotBlank() }
                                ?: return@forEach
                            val poster = o["poster"]?.jsonPrimitive?.contentOrNull
                                ?: o["thumbnail"]?.jsonPrimitive?.contentOrNull
                                ?: o["image"]?.jsonPrimitive?.contentOrNull
                            out.add(
                                AnimeRelease(
                                    id = -kotlin.math.abs(("proxy_$idStr").hashCode().toLong().let { if (it == 0L) 1L else it }),
                                    titleRu = name,
                                    titleEn = name,
                                    posterUrl = poster,
                                    year = o["year"]?.jsonPrimitive?.intOrNull,
                                    type = o["type"]?.jsonPrimitive?.contentOrNull,
                                    episodesCount = o["episodes"]?.jsonPrimitive?.intOrNull,
                                    source = "proxy",
                                )
                            )
                        }
                    }
                    out
                    }.getOrDefault(emptyList())
                }
            }.awaitAll().flatten()
        }
    }

    private fun tryAnivexa(base: String, alId: Long, episode: Int, wantDub: Boolean): AniZoneStream? {
        val audio = if (wantDub) "dub" else "sub"
        for (provider in ANIVEXA_PROVIDERS) {
            val url = "$base/watch/$provider/$alId/$audio/$provider-$episode"
            val (code, el) = httpGetJson(url)
            if (code !in 200..299 || el !is JsonObject) continue
            val streams = el["streams"]?.jsonArray ?: continue
            for (stEl in streams) {
                val st = stEl as? JsonObject ?: continue
                if (st["playlist_key"]?.jsonPrimitive?.contentOrNull?.isNotBlank() == true) continue
                val m3u8 = st["url"]?.jsonPrimitive?.contentOrNull?.takeIf { it.isNotBlank() } ?: continue
                val ref = st["referer"]?.jsonPrimitive?.contentOrNull
                    ?: st["headers"]?.jsonObject?.get("Referer")?.jsonPrimitive?.contentOrNull
                    ?: ""
                if (!isPlayableHls(m3u8, ref)) continue
                return AniZoneStream(
                    masterUrl = m3u8,
                    referer = ref,
                    subtitles = parseSubTracks(st["subtitles"]?.jsonArray),
                    hasEngAudio = wantDub,
                )
            }
        }
        return null
    }

    private fun tryHiAnime(
        base: String,
        titleEn: String,
        titleRu: String,
        episode: Int,
        wantDub: Boolean,
        strictAudio: Boolean = true,
    ): AniZoneStream? {
        val q = titleEn.ifBlank { titleRu }.trim()
        if (q.isEmpty()) return null
        val enc = URLEncoder.encode(q, "UTF-8")
        val (sCode, sEl) = httpGetJson("$base/api/v2/hianime/search?q=$enc&page=1")
        if (sCode !in 200..299 || sEl !is JsonObject) return null
        val animes = sEl["data"]?.jsonObject?.get("animes")?.jsonArray
            ?: sEl["animes"]?.jsonArray ?: return null
        val targetNorm = norm(q)
        val ranked = animes.mapNotNull { it as? JsonObject }.sortedByDescending { o ->
            val n = norm(o["name"]?.jsonPrimitive?.contentOrNull.orEmpty())
            val hasDub = (o["episodes"]?.jsonObject?.get("dub")?.jsonPrimitive?.intOrNull ?: 0) >= episode
            var sc = when {
                n == targetNorm -> 100
                n.contains(targetNorm) || targetNorm.contains(n) -> 70
                else -> 10
            }
            if (wantDub && hasDub) sc += 30
            sc
        }

        val categories = when {
            strictAudio && wantDub -> listOf("dub")
            strictAudio && !wantDub -> listOf("sub")
            wantDub -> listOf("dub", "sub")
            else -> listOf("sub", "dub")
        }
        for (cand in ranked.take(2)) {
            val animeId = cand["id"]?.jsonPrimitive?.contentOrNull ?: continue
            val (epCode, epEl) = httpGetJson("$base/api/v2/hianime/anime/$animeId/episodes")
            if (epCode !in 200..299 || epEl !is JsonObject) continue
            val episodes = epEl["data"]?.jsonObject?.get("episodes")?.jsonArray
                ?: epEl["episodes"]?.jsonArray ?: continue
            val epObj = episodes.mapNotNull { it as? JsonObject }.firstOrNull {
                it["number"]?.jsonPrimitive?.intOrNull == episode
            } ?: continue
            val epId = epObj["episodeId"]?.jsonPrimitive?.contentOrNull ?: continue
            val encEpId = URLEncoder.encode(epId, "UTF-8")

            for (cat in categories) {
                for (srv in HIANIME_SERVERS) {
                    val (srcCode, srcEl) = httpGetJson(
                        "$base/api/v2/hianime/episode/sources?animeEpisodeId=$encEpId&server=$srv&category=$cat"
                    )
                    if (srcCode !in 200..299 || srcEl !is JsonObject) continue
                    val data = srcEl["data"]?.jsonObject ?: srcEl
                    val ref = data["headers"]?.jsonObject?.get("Referer")?.jsonPrimitive?.contentOrNull
                        ?: "https://megacloud.blog/"
                    val subs = parseSubTracks(data["tracks"]?.jsonArray ?: data["subtitles"]?.jsonArray)
                    val sources = data["sources"]?.jsonArray ?: continue
                    for (src in sources) {
                        val u = (src as? JsonObject)?.get("url")?.jsonPrimitive?.contentOrNull
                            ?.takeIf { it.isNotBlank() } ?: continue
                        if (!isPlayableHls(u, ref)) continue
                        return AniZoneStream(
                            masterUrl = u,
                            referer = ref,
                            subtitles = subs,
                            hasEngAudio = cat == "dub",
                        )
                    }
                }
            }
        }
        return null
    }

    private fun tryAllAnimeOrKuhi(base: String, titleEn: String, titleRu: String, alId: Long?, episode: Int, wantDub: Boolean): AniZoneStream? {
        val audio = if (wantDub) "dub" else "sub"
        // A. Kuhi / Miruro style: /watch/{alId}/{ep}?type=dub|sub
        if (alId != null) {
            val (kCode, kEl) = httpGetJson("$base/watch/$alId/$episode?type=$audio")
            if (kCode in 200..299 && kEl is JsonObject) {
                val streams = kEl["streams"]?.jsonArray ?: kEl["sources"]?.jsonArray
                streams?.forEach { stEl ->
                    val st = stEl as? JsonObject ?: return@forEach
                    val u = st["url"]?.jsonPrimitive?.contentOrNull?.takeIf { it.isNotBlank() } ?: return@forEach
                    val ref = st["referer"]?.jsonPrimitive?.contentOrNull
                        ?: st["headers"]?.jsonObject?.get("Referer")?.jsonPrimitive?.contentOrNull ?: ""
                    if (isPlayableHls(u, ref)) {
                        return AniZoneStream(
                            masterUrl = u,
                            referer = ref,
                            subtitles = parseSubTracks(kEl["subtitles"]?.jsonArray ?: st["subtitles"]?.jsonArray),
                            hasEngAudio = wantDub,
                        )
                    }
                }
            }
        }

        // B. AllAnime REST proxy style: /search?q=... -> /play?id=...&ep=...&mode=dub|sub
        val q = titleEn.ifBlank { titleRu }.trim()
        if (q.isEmpty()) return null
        val enc = URLEncoder.encode(q, "UTF-8")
        val (sCode, sEl) = httpGetJson("$base/search?q=$enc")
        if (sCode !in 200..299 || sEl == null) return null
        val list = when (sEl) {
            is JsonArray -> sEl
            is JsonObject -> sEl["results"]?.jsonArray ?: sEl["data"]?.jsonArray ?: sEl["shows"]?.jsonArray
            else -> null
        } ?: return null
        val firstId = list.firstOrNull()?.let { el ->
            (el as? JsonObject)?.get("id")?.jsonPrimitive?.contentOrNull
                ?: (el as? JsonObject)?.get("_id")?.jsonPrimitive?.contentOrNull
        } ?: return null
        val encId = URLEncoder.encode(firstId, "UTF-8")
        for (path in listOf(
            "$base/play?id=$encId&ep=$episode&mode=$audio",
            "$base/stream?id=$encId&ep=$episode&type=$audio",
        )) {
            val (pCode, pEl) = httpGetJson(path)
            if (pCode !in 200..299 || pEl !is JsonObject) continue
            val ref = pEl["referer"]?.jsonPrimitive?.contentOrNull
                ?: pEl["headers"]?.jsonObject?.get("Referer")?.jsonPrimitive?.contentOrNull ?: ""
            val directUrl = pEl["url"]?.jsonPrimitive?.contentOrNull?.takeIf { it.isNotBlank() }
            if (directUrl != null && isPlayableHls(directUrl, ref)) {
                return AniZoneStream(directUrl, ref, parseSubTracks(pEl["subtitles"]?.jsonArray), wantDub)
            }
            val arr = pEl["sources"]?.jsonArray ?: pEl["streams"]?.jsonArray ?: continue
            for (s in arr) {
                val u = (s as? JsonObject)?.get("url")?.jsonPrimitive?.contentOrNull?.takeIf { it.isNotBlank() } ?: continue
                val sRef = (s as? JsonObject)?.get("referer")?.jsonPrimitive?.contentOrNull ?: ref
                if (isPlayableHls(u, sRef)) {
                    return AniZoneStream(u, sRef, parseSubTracks(pEl["subtitles"]?.jsonArray), wantDub)
                }
            }
        }
        return null
    }

    suspend fun getStream(
        proxyBaseUrl: String,
        titleEn: String,
        titleRu: String,
        episode: Int,
        wantDub: Boolean,
        strictAudio: Boolean = true,
        year: Int? = null,
    ): Result<AniZoneStream> = withContext(Dispatchers.IO) {
        runCatching {
            val urls = splitProxyUrls(proxyBaseUrl)
            if (urls.isEmpty()) error("URL ENG-прокси не задан")
            val alId = resolveAniListId(titleEn, titleRu, year)

            // Pass 1: probe all proxies in parallel, then strictly search for requested audio track
            val alive = coroutineScope {
                urls.map { base ->
                    async {
                        val detected = detectKindSingle(base)
                        if (detected.ok) (base to detected.kind) else null
                    }
                }.awaitAll().filterNotNull()
            }
            for ((base, kind) in alive) {
                val hit: AniZoneStream? = when (kind) {
                    ProxyKind.Anivexa -> {
                        (if (alId != null) tryAnivexa(base, alId, episode, wantDub) else null)
                            ?: tryHiAnime(base, titleEn, titleRu, episode, wantDub, strictAudio = true)
                    }
                    ProxyKind.HiAnime -> {
                        tryHiAnime(base, titleEn, titleRu, episode, wantDub, strictAudio = true)
                            ?: (if (alId != null) tryAnivexa(base, alId, episode, wantDub) else null)
                    }
                    ProxyKind.AllAnime, ProxyKind.Kuhi -> {
                        tryAllAnimeOrKuhi(base, titleEn, titleRu, alId, episode, wantDub)
                            ?: tryHiAnime(base, titleEn, titleRu, episode, wantDub, strictAudio = true)
                            ?: (if (alId != null) tryAnivexa(base, alId, episode, wantDub) else null)
                    }
                    ProxyKind.Unknown -> {
                        tryHiAnime(base, titleEn, titleRu, episode, wantDub, strictAudio = true)
                            ?: (if (alId != null) tryAnivexa(base, alId, episode, wantDub) else null)
                            ?: tryAllAnimeOrKuhi(base, titleEn, titleRu, alId, episode, wantDub)
                    }
                }
                if (hit != null && (!wantDub || hit.hasEngAudio)) {
                    return@runCatching hit
                }
            }

            // Pass 2 (only if !strictAudio): allow opposite audio track (e.g. sub when dub missing everywhere)
            if (!strictAudio) {
                for ((base, kind) in alive) {
                    val alt = when (kind) {
                        ProxyKind.HiAnime -> tryHiAnime(base, titleEn, titleRu, episode, wantDub, strictAudio = false)
                        ProxyKind.Anivexa -> if (alId != null) tryAnivexa(base, alId, episode, !wantDub) else null
                        else -> tryAllAnimeOrKuhi(base, titleEn, titleRu, alId, episode, !wantDub)
                    }
                    if (alt != null) return@runCatching alt
                }
            }
            error("Ни один ENG-прокси не нашёл ${if (wantDub) "ENG Dub" else "Оригинал"} для серии $episode")
        }
    }

    /**
     * Lightweight background subtitle fetcher: collects all external VTT/SRT subtitle tracks
     * from configured proxies even when video is playing from KAA or AniLibria (which have no subtitles).
     */
    suspend fun fetchSubtitlesForEpisode(
        proxyBaseUrl: String,
        titleEn: String,
        titleRu: String,
        episode: Int,
        year: Int? = null,
    ): List<SubTrack> = withContext(Dispatchers.IO) {
        val urls = splitProxyUrls(proxyBaseUrl)
        if (urls.isEmpty()) return@withContext emptyList()
        val alId = resolveAniListId(titleEn, titleRu, year)
        val collected = LinkedHashMap<String, SubTrack>()

        for (base in urls) {
            val detected = detectKindSingle(base)
            if (!detected.ok) continue
            when (detected.kind) {
                ProxyKind.Anivexa -> {
                    if (alId != null) {
                        for (audio in listOf("sub", "dub")) {
                            for (provider in ANIVEXA_PROVIDERS.take(5)) {
                                val (code, el) = httpGetJson("$base/watch/$provider/$alId/$audio/$provider-$episode")
                                if (code !in 200..299 || el !is JsonObject) continue
                                val streams = el["streams"] as? JsonArray ?: continue
                                for (stEl in streams) {
                                    val st = stEl as? JsonObject ?: continue
                                    val subs = parseSubTracks(st["subtitles"] as? JsonArray)
                                    for (s in subs) {
                                        val u = s.url ?: continue
                                        if (!collected.containsKey(u)) {
                                            collected[u] = s.copy(label = "${s.label} ($provider)")
                                        }
                                    }
                                }
                                if (collected.isNotEmpty()) break
                            }
                            if (collected.isNotEmpty()) break
                        }
                    }
                }
                ProxyKind.HiAnime -> {
                    val st = tryHiAnime(base, titleEn, titleRu, episode, wantDub = false, strictAudio = false)
                    st?.subtitles?.forEach { s ->
                        val u = s.url ?: return@forEach
                        collected.putIfAbsent(u, s.copy(label = "${s.label} (HiAnime)"))
                    }
                }
                else -> {
                    val st = tryAllAnimeOrKuhi(base, titleEn, titleRu, alId, episode, wantDub = false)
                    st?.subtitles?.forEach { s ->
                        val u = s.url ?: return@forEach
                        collected.putIfAbsent(u, s)
                    }
                }
            }
            if (collected.isNotEmpty()) break
        }
        collected.values.toList()
    }
}
