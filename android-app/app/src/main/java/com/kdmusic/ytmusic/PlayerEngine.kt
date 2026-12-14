package com.kdmusic.ytmusic

import android.content.Context
import android.media.MediaPlayer
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

private const val PREFS_NAME = "kd_settings"
private const val KEY_SLEEP_DEFAULT = "sleep_default_min"

/**
 * Native playback engine: android.media.MediaPlayer streaming the AAC
 * URLs resolved by the Rust core (or local download files).
 * Compose state drives the UI; playback continues in the foreground
 * service process lifetime via [PlaybackService].
 */
class PlayerEngine(
    context: Context,
    private val core: CoreRepo,
) {
    private val appContext = context.applicationContext
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main)

    var queue by mutableStateOf<List<Track>>(emptyList())
        private set
    var index by mutableIntStateOf(-1)
        private set
    var isPlaying by mutableStateOf(false)
        private set
    var isLoading by mutableStateOf(false)
        private set
    var positionMs by mutableLongStateOf(0L)
        private set
    var durationMs by mutableLongStateOf(0L)
        private set
    var speed by mutableFloatStateOf(1f)
        private set
    var shuffle by mutableStateOf(false)
    /** 0 off, 1 all, 2 one */
    var repeatMode by mutableIntStateOf(0)
    /** -1 off, otherwise minutes remaining (UI-set). */
    var sleepMinutes by mutableIntStateOf(-1)
        private set
    /** Persisted sleep-timer default (Settings): minutes, 0 = off. Armed
     *  when a track starts playing with no timer running. */
    var sleepDefaultMinutes by mutableIntStateOf(0)
        private set
    /** A–B practice loop points (ms); null = unset. Tap A–B chip: set A, set B, clear. */
    var loopA by mutableStateOf<Long?>(null)
        private set
    var loopB by mutableStateOf<Long?>(null)
        private set
    var error by mutableStateOf<String?>(null)
        private set

    private var sleepDeadlineMs = 0L
    private val speeds = listOf(0.75f, 1f, 1.25f, 1.5f, 2f)

    /** Host hook (Jam): fired after transport/state changes. */
    var onPlaybackChanged: (() -> Unit)? = null
    /** Service hook: refresh notification/MediaSession. */
    var onServiceStateChanged: (() -> Unit)? = null

    private val mp = MediaPlayer()
    private var loadSeq = 0
    private var loadJob: Job? = null
    private var prepared = false

    init {
        sleepDefaultMinutes = appContext
            .getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
            .getInt(KEY_SLEEP_DEFAULT, 0)
        mp.setOnCompletionListener { onTrackCompleted() }
        mp.setOnErrorListener { _, what, extra ->
            error = "Playback error ($what/$extra)"
            isPlaying = false
            isLoading = false
            prepared = false
            notifyChanged()
            true
        }
        scope.launch {
            while (true) {
                delay(500)
                if (prepared) {
                    try {
                        positionMs = mp.currentPosition.toLong()
                        if (mp.duration > 0) durationMs = mp.duration.toLong()
                    } catch (_: Exception) { }
                    val a = loopA
                    val b = loopB
                    if (a != null && b != null && positionMs >= b) {
                        try { mp.seekTo(a.toInt()); positionMs = a } catch (_: Exception) { }
                    }
                }
                if (sleepDeadlineMs > 0 && System.currentTimeMillis() >= sleepDeadlineMs) {
                    sleepDeadlineMs = 0
                    sleepMinutes = -1
                    pauseLocal()
                } else if (sleepDeadlineMs > 0) {
                    sleepMinutes = (((sleepDeadlineMs - System.currentTimeMillis()) + 59999) / 60000).toInt()
                }
            }
        }
    }

    fun currentTrack(): Track? = queue.getOrNull(index)

    private fun notifyChanged() {
        onPlaybackChanged?.invoke()
        onServiceStateChanged?.invoke()
    }

    fun playFrom(list: List<Track>, startIndex: Int) {
        if (list.isEmpty()) return
        queue = list
        index = startIndex.coerceIn(0, list.lastIndex)
        loadCurrent(autoplay = true)
    }

    /** Replace the queue without loading (Jam host applying a guest add). */
    fun setQueue(newQueue: List<Track>, newIndex: Int) {
        queue = newQueue
        index = newIndex
    }

    fun addToQueue(track: Track) {
        queue = queue + track
    }

    fun playNextInserted(track: Track) {
        if (queue.isEmpty() || index < 0) {
            queue = listOf(track)
            index = 0
            loadCurrent(autoplay = true)
        } else {
            val mutable = queue.toMutableList()
            mutable.add(index + 1, track)
            queue = mutable
        }
    }

    fun removeFromQueue(at: Int) {
        if (at !in queue.indices) return
        val mutable = queue.toMutableList()
        mutable.removeAt(at)
        queue = mutable
        when {
            mutable.isEmpty() -> {
                index = -1
                stopPlayback()
            }
            at < index -> index -= 1
            at == index -> {
                index = at.coerceAtMost(mutable.lastIndex)
                loadCurrent(autoplay = isPlaying)
            }
        }
        notifyChanged()
    }

    fun loadCurrent(autoplay: Boolean, startPosMs: Long = 0L) {
        val track = currentTrack() ?: return
        val seq = ++loadSeq
        loopA = null
        loopB = null
        prepared = false
        isLoading = true
        error = null
        positionMs = startPosMs
        durationMs = (track.durationSecs?.times(1000L)) ?: 0L
        loadJob?.cancel()
        loadJob = scope.launch {
            try {
                val local = core.downloadedPath(track.id)
                val source = if (local.isNotEmpty()) local else core.resolveStream(track.id)
                if (seq != loadSeq) return@launch
                mp.reset()
                mp.setDataSource(source)
                mp.setOnPreparedListener {
                    if (seq != loadSeq) return@setOnPreparedListener
                    prepared = true
                    isLoading = false
                    try {
                        if (mp.duration > 0) durationMs = mp.duration.toLong()
                        if (startPosMs > 0) mp.seekTo(startPosMs.toInt())
                        applySpeed()
                    } catch (_: Exception) { }
                    if (autoplay) {
                        if (sleepDeadlineMs == 0L && sleepDefaultMinutes > 0) {
                            setSleepTimer(sleepDefaultMinutes)
                        }
                        mp.start()
                        isPlaying = true
                        PlaybackService.ensureStarted(appContext)
                    } else {
                        isPlaying = false
                    }
                    notifyChanged()
                }
                mp.prepareAsync()
            } catch (e: Exception) {
                if (seq != loadSeq) return@launch
                isLoading = false
                error = e.message ?: "Could not load track"
                notifyChanged()
            }
        }
    }

    /** Jam guest: adopt the host's queue/position wholesale. */
    fun loadJamState(newQueue: List<Track>, newIndex: Int, posMs: Long, playing: Boolean) {
        queue = newQueue
        index = newIndex.coerceIn(0, maxOf(0, newQueue.lastIndex))
        loadCurrent(autoplay = playing, startPosMs = posMs)
    }

    fun toggleLocal() {
        if (queue.isEmpty()) return
        if (currentTrack() == null) {
            index = 0
            loadCurrent(autoplay = true)
            return
        }
        if (isLoading) {
            loadSeq++
            isLoading = false
            pauseLocal()
            return
        }
        try {
            if (mp.isPlaying) {
                mp.pause()
                isPlaying = false
            } else {
                if (!prepared) {
                    loadCurrent(autoplay = true, startPosMs = positionMs)
                    return
                }
                mp.start()
                isPlaying = true
                PlaybackService.ensureStarted(appContext)
            }
        } catch (_: Exception) {
            loadCurrent(autoplay = true, startPosMs = positionMs)
            return
        }
        notifyChanged()
    }

    fun pauseLocal() {
        try {
            if (mp.isPlaying) mp.pause()
        } catch (_: Exception) { }
        isPlaying = false
        notifyChanged()
    }

    fun resumeLocal() {
        if (!isPlaying && prepared) {
            try {
                mp.start()
                isPlaying = true
                PlaybackService.ensureStarted(appContext)
                notifyChanged()
            } catch (_: Exception) { }
        } else if (!prepared && currentTrack() != null) {
            loadCurrent(autoplay = true, startPosMs = positionMs)
        }
    }

    fun seekLocal(posMs: Long) {
        positionMs = posMs
        if (prepared) {
            try { mp.seekTo(posMs.toInt()) } catch (_: Exception) { }
        }
        notifyChanged()
    }

    fun nextLocal(manual: Boolean = true) {
        if (queue.isEmpty()) return
        val wasPlaying = isPlaying || manual
        index = when {
            shuffle && queue.size > 1 -> {
                var n = index
                while (n == index) n = (queue.indices).random()
                n
            }
            index + 1 < queue.size -> index + 1
            repeatMode == 1 && manual -> 0
            manual -> 0
            else -> {
                stopPlayback()
                return
            }
        }
        loadCurrent(autoplay = wasPlaying)
        notifyChanged()
    }

    fun prevLocal() {
        if (queue.isEmpty()) return
        if (positionMs > 3000) {
            seekLocal(0)
            return
        }
        index = if (index - 1 >= 0) index - 1 else queue.lastIndex
        loadCurrent(autoplay = true)
        notifyChanged()
    }

    fun jumpLocal(newIndex: Int) {
        if (newIndex !in queue.indices) return
        index = newIndex
        loadCurrent(autoplay = true)
        notifyChanged()
    }

    private fun onTrackCompleted() {
        positionMs = durationMs
        when (repeatMode) {
            2 -> {
                seekLocal(0)
                resumeLocal()
            }
            else -> nextLocal(manual = false)
        }
    }

    fun cycleSpeed() {
        val i = speeds.indexOf(speed)
        speed = speeds[(i + 1) % speeds.size]
        applySpeed()
    }

    /** A–B chip tap: set A → set B (looping starts) → clear. Returns a status line. */
    fun cycleABLoop(): String {
        val pos = try { if (prepared) mp.currentPosition.toLong() else positionMs } catch (_: Exception) { positionMs }
        val a = loopA
        return when {
            a == null -> { loopA = pos; "A–B: A set — tap again for B" }
            loopB == null && pos > a -> { loopB = pos; "A–B loop on" }
            loopB == null -> { loopA = pos; "A–B: A moved — tap again for B" }
            else -> { loopA = null; loopB = null; "A–B loop off" }
        }
    }

    private fun applySpeed() {
        if (!prepared) return
        try {
            mp.playbackParams = mp.playbackParams.setSpeed(speed)
        } catch (_: Exception) { }
    }

    fun setSleepTimer(minutes: Int) {
        sleepMinutes = minutes
        sleepDeadlineMs = if (minutes > 0) System.currentTimeMillis() + minutes * 60_000L else 0L
    }

    /** Persist the Settings default (0 = off). Does not arm a timer itself;
     *  Settings also calls [setSleepTimer] so the choice applies right away. */
    fun setSleepDefault(minutes: Int) {
        sleepDefaultMinutes = minutes
        appContext.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
            .edit().putInt(KEY_SLEEP_DEFAULT, minutes).apply()
    }

    fun stopPlayback() {
        loadSeq++
        loadJob?.cancel()
        try {
            mp.stop()
            mp.reset()
        } catch (_: Exception) { }
        prepared = false
        isPlaying = false
        isLoading = false
        positionMs = 0
        notifyChanged()
    }
}
