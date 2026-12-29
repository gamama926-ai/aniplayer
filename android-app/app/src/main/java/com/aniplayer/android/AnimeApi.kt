package com.aniplayer.android

import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.contentOrNull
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
        val eps = obj["episodes"]?.jsonArray?.mapNotNull { el ->
            val e = el.jsonObject
            val num = e["ordinal"]?.jsonPrimitive?.intOrNull ?: return@mapNotNull null
            EpisodeStream(
                number = num,
                name = e["name"]?.jsonPrimitive?.contentOrNull,
                hls1080 = e["hls_1080"]?.jsonPrimitive?.contentOrNull,
                hls720 = e["hls_720"]?.jsonPrimitive?.contentOrNull,
                hls480 = e["hls_480"]?.jsonPrimitive?.contentOrNull,
            )
        } ?: emptyList()
        return AnimeRelease(id, titleRu, titleEn, posterUrl, year, eps)
    }

    suspend fun fetchLatest(): List<AnimeRelease> = withContext(Dispatchers.IO) {
        runCatching {
            val req = Request.Builder()
                .url("$ANILIBERTY_BASE/api/v1/anime/releases/latest?limit=24")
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
}
