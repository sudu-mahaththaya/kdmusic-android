package com.kdmusic.ytmusic

import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import uniffi.kdcore.Core

/**
 * Thin suspending wrapper over the Rust core (UniFFI).
 * Every call is one batched high-level command on Dispatchers.IO;
 * the Rust side owns parsing, stream resolution and Jam.
 */
class CoreRepo {
    private val core = Core()

    private suspend fun <T> io(block: () -> T): T = withContext(Dispatchers.IO) {
        try {
            block()
        } catch (e: Exception) {
            throw Exception(e.message ?: e.toString())
        }
    }

    suspend fun fetchHome(): Pair<List<Track>, List<Card>> = io {
        val json = core.fetchHome()
        parseTracks(json) to parseCards(json)
    }

    suspend fun search(query: String, filter: String): Pair<List<Track>, List<Card>> = io {
        val json = core.search(query, filter)
        parseTracks(json) to parseCards(json)
    }

    suspend fun fetchPage(browseId: String): List<Track> =
        io { parseTracks(core.fetchPage(browseId)) }

    suspend fun fetchRadio(videoId: String): List<Track> =
        io { parseTracks(core.fetchRadio(videoId)) }

    /** One song by video id (deep links), or null when it doesn't resolve. */
    suspend fun fetchTrack(videoId: String): Track? = io {
        val json = core.fetchTrack(videoId)
        if (json.isBlank()) null else parseTrack(org.json.JSONObject(json))
    }

    suspend fun fetchCharts(): Pair<List<Track>, List<Card>> = io {
        val json = core.fetchCharts()
        parseTracks(json) to parseCards(json)
    }

    suspend fun fetchMoods(): List<MoodGroup> =
        io { parseMoods(core.fetchMoods()) }

    suspend fun fetchMoodCards(params: String): List<Card> =
        io { parseCards(core.fetchMoodCards(params)) }

    /** Playable AAC URL for [videoId] (visionOS, unciphered). */
    suspend fun resolveStream(videoId: String): String = io { core.resolveStream(videoId) }

    suspend fun fetchLyrics(track: Track): List<LyricLine> = io {
        val json = core.fetchLyrics(
            track.id, track.title, track.artistLine(),
            (track.durationSecs ?: -1).toLong(),
        )
        parseLyrics(json)
    }

    suspend fun listDownloads(): List<Track> = io {
        val arr = org.json.JSONArray(core.listDownloads())
        (0 until arr.length()).map { parseTrack(arr.getJSONObject(it)) }.filter { it.id.isNotEmpty() }
    }

    fun downloadedPath(videoId: String): String = core.downloadedPath(videoId)

    suspend fun downloadTrack(track: Track): String = io { core.downloadTrack(track.toJson()) }

    suspend fun removeDownload(videoId: String) = io { core.removeDownload(videoId) }

    fun newJamCode(): String = core.newJamCode()
}
