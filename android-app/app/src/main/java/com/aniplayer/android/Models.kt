package com.aniplayer.android

import kotlinx.serialization.Serializable

@Serializable
data class VocabWord(
    val word: String = "",
    val key: String = "",
    val lang: String = "en",
    val translation: String = "",
    val altTranslations: List<String> = emptyList(),
    val context: String = "",
    val contextTranslation: String = "",
    val animeTitle: String = "",
    val animeKey: String = "",
    val episode: Int = 0,
    val timestampMs: Long = 0L,
    val clipPath: String = "",
    val addedAt: Long = 0L,
    val correct: Int = 0,
    val wrong: Int = 0,
    val level: Int = 0,
    val dueAt: Long = 0L,
    val ease: Float = 2.3f,
    val lastSeenAt: Long = 0L,
    val streak: Int = 0,
    val intervalMs: Long = 0L,
    val stability: Float = 0f,
    val difficulty: Float = 5.0f,
    val lapses: Int = 0,
    val note: String = "",
    val extraContexts: List<String> = emptyList(),
    val forms: List<String> = emptyList(),
)

@Serializable
data class HistoryItem(
    val key: String = "",
    val malId: Long? = null,
    val anilibertyId: Long? = null,
    val anilistId: Long? = null,
    val anizoneSlug: String? = null,
    val titleRu: String? = null,
    val titleEn: String? = null,
    val title: String = "",
    val poster: String? = null,
    val episode: Int = 1,
    val mode: String = "ru_dub",
    val time: Double = 0.0,
    val duration: Double = 0.0,
    val updatedAt: Long = 0L,
)

@Serializable
data class BookmarkItem(
    val key: String = "",
    val malId: Long? = null,
    val anilibertyId: Long? = null,
    val anilistId: Long? = null,
    val anizoneSlug: String? = null,
    val titleRu: String? = null,
    val titleEn: String? = null,
    val title: String = "",
    val poster: String? = null,
    val status: String = "watching",
    val knownEpisodes: Int = 0,
    val latestEpisodes: Int = 0,
    val updatedAt: Long = 0L,
)

@Serializable
data class SyncPayload(
    val vocab: List<VocabWord> = emptyList(),
    val history: List<HistoryItem> = emptyList(),
    val bookmarks: List<BookmarkItem> = emptyList(),
    val vocabActivity: Map<String, Int> = emptyMap(),
)

@Serializable
data class PeerInfo(
    val deviceId: String = "",
    val deviceName: String = "",
    val ip: String = "",
    val port: Int = 47778,
    val platform: String = "pc",
    val vocabCount: Int = 0,
    val historyCount: Int = 0,
    val bookmarksCount: Int = 0,
)

data class AnimeRelease(
    val id: Long,
    val titleRu: String,
    val titleEn: String,
    val posterUrl: String?,
    val year: Int?,
    val type: String? = null,
    val description: String = "",
    val genres: List<String> = emptyList(),
    val episodesCount: Int? = null,
    val episodes: List<EpisodeStream> = emptyList(),
    val anizoneSlug: String? = null,
    val source: String = "aniliberty",
)

data class EpisodeStream(
    val number: Int,
    val name: String?,
    val hls1080: String?,
    val hls720: String?,
    val hls480: String?,
    val openingStartSec: Double? = null,
    val openingStopSec: Double? = null,
    val endingStartSec: Double? = null,
    val endingStopSec: Double? = null,
) {
    fun availableQualities(): List<Pair<Int, String>> = buildList {
        if (!hls1080.isNullOrBlank()) add(1080 to hls1080)
        if (!hls720.isNullOrBlank()) add(720 to hls720)
        if (!hls480.isNullOrBlank()) add(480 to hls480)
    }

    fun urlForQuality(q: Int?): String? {
        val list = availableQualities()
        if (q != null) {
            list.find { it.first == q }?.let { return it.second }
        }
        return list.firstOrNull()?.second
    }
}

data class SubtitleCue(
    val startMs: Long,
    val endMs: Long,
    val text: String,
)

data class SubTrack(
    val label: String,
    val lang: String,
    val url: String? = null,
    val inlineSrt: String? = null,
)
