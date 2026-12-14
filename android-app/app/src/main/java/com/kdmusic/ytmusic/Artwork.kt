package com.kdmusic.ytmusic

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.MusicNote
import androidx.compose.material3.Icon
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import java.net.HttpURLConnection
import java.net.URL

/** Artwork cache: decode once per URL, downsampled, ~48 MB byte-capped LRU
 *  (access-ordered, so scrolling back to recent art stays cached). */
object ArtworkCache {
    private const val MAX_BYTES = 48L * 1024 * 1024
    private val cache = LinkedHashMap<String, Bitmap>(64, 0.75f, true)
    private var bytes = 0L

    fun get(url: String): Bitmap? = synchronized(cache) { cache[url] }

    fun put(url: String, bmp: Bitmap) {
        synchronized(cache) {
            val old = cache.put(url, bmp)
            bytes += bmp.byteCount - (old?.byteCount ?: 0)
            val it = cache.entries.iterator()
            while (bytes > MAX_BYTES && it.hasNext()) {
                bytes -= it.next().value.byteCount
                it.remove()
            }
        }
    }
}

/** Longest edge a decoded thumb is kept at — plenty for cards/player,
 *  a fraction of the full download's memory (was: decode at native size). */
private const val MAX_DIM = 640

private fun decodeSampled(data: ByteArray): Bitmap? {
    val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
    BitmapFactory.decodeByteArray(data, 0, data.size, bounds)
    if (bounds.outWidth <= 0 || bounds.outHeight <= 0) return null
    var sample = 1
    while (maxOf(bounds.outWidth, bounds.outHeight) / (sample * 2) >= MAX_DIM) sample *= 2
    val opts = BitmapFactory.Options().apply { inSampleSize = sample }
    return BitmapFactory.decodeByteArray(data, 0, data.size, opts)
}

private suspend fun loadBitmap(url: String): Bitmap? {
    ArtworkCache.get(url)?.let { return it }
    return withContext(Dispatchers.IO) {
        ArtworkCache.get(url)?.let { return@withContext it }
        try {
            val conn = (URL(url).openConnection() as HttpURLConnection).apply {
                connectTimeout = 8000
                readTimeout = 12000
                doInput = true
                setRequestProperty("User-Agent", "KD Music")
            }
            conn.inputStream.use { input ->
                decodeSampled(input.readBytes())?.also { ArtworkCache.put(url, it) }
            }
        } catch (e: Exception) {
            null
        }
    }
}

/** Rounded artwork with a music-note placeholder while loading / on error.
 *  [corner] is the corner radius in dp. */
@Composable
fun Artwork(
    url: String?,
    modifier: Modifier = Modifier,
    corner: Int = 12,
    placeholderSize: Int = 28,
) {
    val shape = RoundedCornerShape(corner.dp)
    val bmp by produceState<Bitmap?>(initialValue = url?.let { ArtworkCache.get(it) }, url) {
        value = if (url.isNullOrEmpty()) null else loadBitmap(url)
    }
    Box(
        modifier = modifier
            .clip(shape)
            .background(KdColors.CardLight),
        contentAlignment = Alignment.Center,
    ) {
        val b = bmp
        if (b != null) {
            Image(
                bitmap = b.asImageBitmap(),
                contentDescription = null,
                contentScale = ContentScale.Crop,
                modifier = Modifier.fillMaxSize(),
            )
        } else {
            Icon(
                Icons.Filled.MusicNote,
                contentDescription = null,
                tint = KdColors.Dim,
                modifier = Modifier
                    .fillMaxSize()
                    .padding((placeholderSize / 2).dp),
            )
        }
    }
}
