package com.aniplayer.android

import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.*
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody

/**
 * Fallback ENG Dub / Original stream resolver via Anivexa-API (multi-provider aggregator:
 * kaa / anizone / anihq / anikoto / animesalt).
 * Automatically validates that the returned HLS manifest starts with #EXTM3U (skipping Cloudflare-blocked hosts).
 */
data class ProxyCheckResult(
    val ok: Boolean,
    val message: String,
    val latencyMs: Long = 0L,
    val providersCount: Int = 0,
)

object EngProxyApi {
    private const val ANILIST_ENDPOINT = "https://graphql.anilist.co"
    private const val UA = "Mozilla/5.0 (Linux; Android 15) AppleWebKit/537.36 Chrome/131.0 Mobile Safari/537.36"
    private val json = Json { ignoreUnknownKeys = true }
    private val http = SharedHttp.client

    @Volatile
    var lastProxyWorking: Boolean = false
        private set

    // Ordered by real-world direct HLS reliability (kaa serves clean multi-audio #EXTM3U)
    private val PROVIDERS = listOf("kaa", "anizone", "anihq", "anikoto", "animesalt")

    suspend fun checkHealth(proxyBaseUrl: String): ProxyCheckResult = withContext(Dispatchers.IO) {
        val base = proxyBaseUrl.trim().trimEnd('/')
        if (base.isEmpty()) {
            lastProxyWorking = false
            return@withContext ProxyCheckResult(false, "Прямой режим (прокси не задан)")
        }
        val t0 = System.currentTimeMillis()
        runCatching {
            val req = Request.Builder().url("$base/health").header("User-Agent", UA).build()
            http.newCall(req).execute().use { resp ->
                val ms = (System.currentTimeMillis() - t0).coerceAtLeast(1L)
                if (!resp.isSuccessful) {
                    lastProxyWorking = false
                    return@use ProxyCheckResult(false, "Прокси недоступен (HTTP ${resp.code})", ms, 0)
                }
                val body = resp.body?.string().orEmpty()
                val obj = runCatching { json.parseToJsonElement(body).jsonObject }.getOrNull()
                val count = obj?.get("providers")?.jsonArray?.size ?: 0
                lastProxyWorking = true
                val suffix = if (count > 0) " ($count пров. · ${ms}мс)" else " (${ms}мс)"
                ProxyCheckResult(true, "Работает по прокси$suffix", ms, count)
            }
        }.getOrElse { err ->
            lastProxyWorking = false
            ProxyCheckResult(false, "Нет связи с прокси: ${err.message?.take(48) ?: "таймаут"}")
        }
    }

    suspend fun resolveAniListId(titleEn: String, titleRu: String): Long? = withContext(Dispatchers.IO) {
        val q = titleEn.ifBlank { titleRu }.trim()
        if (q.isEmpty()) return@withContext null
        runCatching {
            val escaped = q.replace("\\", "\\\\").replace("\"", "\\\"")
            val gql = """{"query":"query { Media(search: \"$escaped\", type: ANIME) { id } }"}"""
            val req = Request.Builder()
                .url(ANILIST_ENDPOINT)
                .post(gql.toRequestBody("application/json".toMediaType()))
                .build()
            http.newCall(req).execute().use { resp ->
                if (!resp.isSuccessful) return@use null
                val root = json.parseToJsonElement(resp.body?.string().orEmpty()).jsonObject
                root["data"]?.jsonObject?.get("Media")?.jsonObject?.get("id")?.jsonPrimitive?.longOrNull
            }
        }.getOrNull()
    }

    private fun isPlayableHls(url: String, referer: String?): Boolean {
        return runCatching {
            val b = Request.Builder().url(url).header("User-Agent", UA)
            if (!referer.isNullOrBlank()) b.header("Referer", referer)
            http.newCall(b.build()).execute().use { resp ->
                if (!resp.isSuccessful) return@use false
                val head = resp.body?.string()?.take(128).orEmpty().trimStart()
                head.startsWith("#EXTM3U")
            }
        }.getOrDefault(false)
    }

    suspend fun getStream(
        proxyBaseUrl: String,
        titleEn: String,
        titleRu: String,
        episode: Int,
        wantDub: Boolean,
    ): Result<AniZoneStream> = withContext(Dispatchers.IO) {
        runCatching {
            val base = proxyBaseUrl.trim().trimEnd('/')
            if (base.isEmpty()) error("URL ENG-прокси не задан")
            val alId = resolveAniListId(titleEn, titleRu)
                ?: error("AniList ID не найден для '$titleEn'")
            val audio = if (wantDub) "dub" else "sub"

            var lastErr: String? = null
            for (provider in PROVIDERS) {
                val url = "$base/watch/$provider/$alId/$audio/$provider-$episode"
                val candidate = runCatching {
                    val req = Request.Builder().url(url).header("User-Agent", UA).build()
                    http.newCall(req).execute().use { resp ->
                        if (!resp.isSuccessful) return@use null
                        val root = json.parseToJsonElement(resp.body?.string().orEmpty()).jsonObject
                        val streams = root["streams"]?.jsonArray ?: return@use null
                        for (el in streams) {
                            val st = el.jsonObject
                            // Skip XOR-encrypted manifests (FlixCloud playlist_key)
                            if (st["playlist_key"]?.jsonPrimitive?.contentOrNull?.isNotBlank() == true) continue
                            val m3u8 = st["url"]?.jsonPrimitive?.contentOrNull?.takeIf { it.isNotBlank() } ?: continue
                            val ref = st["referer"]?.jsonPrimitive?.contentOrNull
                                ?: st["headers"]?.jsonObject?.get("Referer")?.jsonPrimitive?.contentOrNull
                                ?: ""
                            if (!isPlayableHls(m3u8, ref)) continue
                            val subs = st["subtitles"]?.jsonArray?.mapNotNull { subEl ->
                                val s = subEl.jsonObject
                                val sUrl = s["url"]?.jsonPrimitive?.contentOrNull?.takeIf { it.isNotBlank() }
                                    ?: return@mapNotNull null
                                val lang = s["language"]?.jsonPrimitive?.contentOrNull
                                    ?: s["lang"]?.jsonPrimitive?.contentOrNull
                                    ?: "en"
                                SubTrack(label = lang, lang = lang, url = sUrl)
                            } ?: emptyList()
                            return@use AniZoneStream(
                                masterUrl = m3u8,
                                referer = ref,
                                subtitles = subs,
                            )
                        }
                        null
                    }
                }.onFailure { lastErr = it.message }.getOrNull()
                if (candidate != null) return@runCatching candidate
            }
            error(lastErr ?: "ENG-прокси не нашёл рабочий HLS для серии $episode")
        }
    }
}
