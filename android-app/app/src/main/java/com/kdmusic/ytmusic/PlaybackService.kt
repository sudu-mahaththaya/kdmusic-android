package com.kdmusic.ytmusic

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.media.MediaMetadata
import android.media.session.MediaSession
import android.media.session.PlaybackState
import android.os.IBinder
import android.os.PowerManager
import androidx.core.content.ContextCompat

/**
 * Foreground media service: owns the lockscreen/shade presence
 * (framework MediaSession + media notification + wakelock) while the
 * [PlayerEngine] does the actual playback. Actions route to the engine.
 */
class PlaybackService : Service() {

    private var session: MediaSession? = null
    private var wakeLock: PowerManager.WakeLock? = null
    private var engine: PlayerEngine? = null

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onCreate() {
        super.onCreate()
        instance = this
        createChannel()
        session = MediaSession(this, "KD Music").apply {
            setCallback(object : MediaSession.Callback() {
                override fun onPlay() { engineRef()?.resumeLocal() }
                override fun onPause() { engineRef()?.pauseLocal() }
                override fun onSkipToNext() { engineRef()?.nextLocal(manual = true) }
                override fun onSkipToPrevious() { engineRef()?.prevLocal() }
                override fun onSeekTo(pos: Long) { engineRef()?.seekLocal(pos) }
                override fun onStop() { engineRef()?.stopPlayback() }
            })
            isActive = true
        }
        wakeLock = (getSystemService(POWER_SERVICE) as PowerManager)
            .newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "KD Music:playback")
            .apply { setReferenceCounted(false) }
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        engine = engineRef()
        engine?.onServiceStateChanged = { refresh() }
        when (intent?.action) {
            ACTION_PLAY_PAUSE -> engine?.toggleLocal()
            ACTION_NEXT -> engine?.nextLocal(manual = true)
            ACTION_PREV -> engine?.prevLocal()
            ACTION_STOP -> engine?.stopPlayback()
        }
        val e = engine
        if (e != null) {
            startForeground(NOTIF_ID, buildNotification(e))
            refresh()
        } else {
            startForeground(NOTIF_ID, buildNotification(null))
        }
        return START_STICKY
    }

    override fun onDestroy() {
        try { wakeLock?.release() } catch (_: Exception) { }
        session?.release()
        if (instance === this) instance = null
        super.onDestroy()
    }

    private fun refresh() {
        val e = engine ?: engineRef() ?: return
        engine = e
        updateSession(e)
        updateWakeLock(e)
        try {
            getSystemService(NotificationManager::class.java).notify(NOTIF_ID, buildNotification(e))
        } catch (_: Exception) { }
    }

    private fun updateWakeLock(e: PlayerEngine) {
        val wl = wakeLock ?: return
        try {
            if (e.isPlaying) {
                if (!wl.isHeld) wl.acquire(4 * 60 * 60 * 1000L)
            } else if (wl.isHeld) {
                wl.release()
            }
        } catch (_: Exception) { }
    }

    private fun updateSession(e: PlayerEngine) {
        val s = session ?: return
        val t = e.currentTrack()
        val meta = MediaMetadata.Builder()
        if (t != null) {
            meta.putString(MediaMetadata.METADATA_KEY_TITLE, t.title)
            meta.putString(MediaMetadata.METADATA_KEY_ARTIST, t.artistLine())
            meta.putString(MediaMetadata.METADATA_KEY_ALBUM, "KD Music")
            t.thumb?.let { ArtworkCache.get(it) }?.let { meta.putBitmap(MediaMetadata.METADATA_KEY_ALBUM_ART, it) }
        }
        if (e.durationMs > 0) meta.putLong(MediaMetadata.METADATA_KEY_DURATION, e.durationMs)
        s.setMetadata(meta.build())
        val state = if (e.isPlaying) PlaybackState.STATE_PLAYING else PlaybackState.STATE_PAUSED
        s.setPlaybackState(
            PlaybackState.Builder()
                .setState(state, e.positionMs, if (e.isPlaying) e.speed else 0f)
                .setActions(
                    PlaybackState.ACTION_PLAY or PlaybackState.ACTION_PAUSE or
                        PlaybackState.ACTION_SKIP_TO_NEXT or PlaybackState.ACTION_SKIP_TO_PREVIOUS or
                        PlaybackState.ACTION_SEEK_TO or PlaybackState.ACTION_STOP
                )
                .build()
        )
    }

    private fun actionIntent(action: String, requestCode: Int): PendingIntent {
        val intent = Intent(this, PlaybackService::class.java).setAction(action)
        return PendingIntent.getService(
            this, requestCode, intent,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
    }

    private fun buildNotification(e: PlayerEngine?): Notification {
        val t = e?.currentTrack()
        val playPause = if (e?.isPlaying == true) {
            Notification.Action.Builder(android.R.drawable.ic_media_pause, "Pause", actionIntent(ACTION_PLAY_PAUSE, 2)).build()
        } else {
            Notification.Action.Builder(android.R.drawable.ic_media_play, "Play", actionIntent(ACTION_PLAY_PAUSE, 2)).build()
        }
        val builder = Notification.Builder(this, CHANNEL_ID)
            .setSmallIcon(android.R.drawable.ic_media_play)
            .setContentTitle(t?.title ?: "KD Music")
            .setContentText(t?.artistLine() ?: "Ready")
            .setOngoing(true)
            .setVisibility(Notification.VISIBILITY_PUBLIC)
            .addAction(Notification.Action.Builder(android.R.drawable.ic_media_previous, "Previous", actionIntent(ACTION_PREV, 1)).build())
            .addAction(playPause)
            .addAction(Notification.Action.Builder(android.R.drawable.ic_media_next, "Next", actionIntent(ACTION_NEXT, 3)).build())
            .setStyle(
                Notification.MediaStyle()
                    .setMediaSession(session?.sessionToken)
                    .setShowActionsInCompactView(0, 1, 2)
            )
        return builder.build()
    }

    private fun createChannel() {
        val nm = getSystemService(NotificationManager::class.java)
        nm.createNotificationChannel(
            NotificationChannel(CHANNEL_ID, "Playback", NotificationManager.IMPORTANCE_LOW).apply {
                description = "KD Music playback controls"
                setShowBadge(false)
            }
        )
    }

    companion object {
        private const val CHANNEL_ID = "kd_playback"
        private const val NOTIF_ID = 1
        const val ACTION_PLAY_PAUSE = "com.kdmusic.ytmusic.PLAY_PAUSE"
        const val ACTION_NEXT = "com.kdmusic.ytmusic.NEXT"
        const val ACTION_PREV = "com.kdmusic.ytmusic.PREV"
        const val ACTION_STOP = "com.kdmusic.ytmusic.STOP"

        @Volatile
        private var instance: PlaybackService? = null

        @Volatile
        var sharedEngine: PlayerEngine? = null

        fun engineRef(): PlayerEngine? = sharedEngine

        fun ensureStarted(context: Context) {
            try {
                ContextCompat.startForegroundService(
                    context,
                    Intent(context, PlaybackService::class.java),
                )
            } catch (_: Exception) { }
        }

        fun update() {
            instance?.refresh()
        }
    }
}
