package com.kdmusic.ytmusic

import org.json.JSONArray
import org.json.JSONObject

/** Mirrors the Rust core's Track (kdcore JSON over UniFFI). */
data class Track(
    val id: String,
    val title: String,
    val artists: List<String>,
    val durationSecs: Int?,
    val thumb: String?,
    /** Parallel to [artists]: browse id per credit, "" when unlinked. */
    val artistIds: List<String> = emptyList(),
) {
    fun artistLine(): String = if (artists.isEmpty()) "Unknown artist" else artists.joinToString(" & ")

    fun durationText(): String {
        val s = durationSecs ?: return ""
        return "%d:%02d".format(s / 60, s % 60)
    }

    fun toJson(): String {
        val o = JSONObject()
        o.put("id", id)
        o.put("title", title)
        o.put("artists", JSONArray(artists))
        o.put("artist_ids", JSONArray(artistIds))
        if (durationSecs != null) o.put("duration", durationSecs) else o.put("duration", JSONObject.NULL)
        if (thumb != null) o.put("thumb", thumb) else o.put("thumb", JSONObject.NULL)
        return o.toString()
    }
}

data class Card(
    val title: String,
    val subtitle: String,
    val browseId: String,
    val thumb: String?,
)

data class LyricLine(val t: Float?, val text: String)

data class MoodItem(val label: String, val params: String)
data class MoodGroup(val title: String, val items: List<MoodItem>)

fun parseTrack(o: JSONObject): Track {
    val artists = mutableListOf<String>()
    val arr = o.optJSONArray("artists")
    if (arr != null) for (i in 0 until arr.length()) arr.optString(i).takeIf { it.isNotEmpty() }?.let { artists.add(it) }
    // Parallel ids, padded/truncated to the (filtered) artist list.
    val idArr = o.optJSONArray("artist_ids")
    val artistIds = (0 until artists.size).map { i -> idArr?.optString(i) ?: "" }
    return Track(
        id = o.optString("id"),
        title = o.optString("title"),
        artists = artists,
        durationSecs = if (o.isNull("duration")) null else o.optInt("duration").takeIf { it > 0 },
        thumb = if (o.isNull("thumb")) null else o.optString("thumb").takeIf { it.isNotEmpty() },
        artistIds = artistIds,
    )
}

fun parseTracks(json: String): List<Track> {
    val root = JSONObject(json)
    val arr = root.optJSONArray("tracks") ?: return emptyList()
    return (0 until arr.length()).map { parseTrack(arr.getJSONObject(it)) }.filter { it.id.isNotEmpty() }
}

fun parseCards(json: String): List<Card> {
    val root = JSONObject(json)
    val arr = root.optJSONArray("cards") ?: return emptyList()
    return (0 until arr.length()).map { val o = arr.getJSONObject(it)
        Card(
            title = o.optString("title"),
            subtitle = o.optString("subtitle"),
            browseId = o.optString("browseId"),
            thumb = if (o.isNull("thumb")) null else o.optString("thumb").takeIf { s -> s.isNotEmpty() },
        ) }.filter { it.browseId.isNotEmpty() }
}

fun parseLyrics(json: String): List<LyricLine> {
    val arr = JSONArray(json)
    return (0 until arr.length()).map { val o = arr.getJSONObject(it)
        LyricLine(t = if (o.isNull("t")) null else o.optDouble("t").toFloat(), text = o.optString("text")) }
}

fun parseMoods(json: String): List<MoodGroup> {
    val root = JSONObject(json)
    val arr = root.optJSONArray("groups") ?: return emptyList()
    return (0 until arr.length()).map { val g = arr.getJSONObject(it)
        val items = g.optJSONArray("items")
        val list = if (items == null) emptyList() else (0 until items.length()).map { val o = items.getJSONObject(it)
            MoodItem(o.optString("label"), o.optString("params")) }
        MoodGroup(g.optString("title"), list)
    }
}
