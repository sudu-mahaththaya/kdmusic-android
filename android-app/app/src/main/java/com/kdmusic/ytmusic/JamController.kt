package com.kdmusic.ytmusic

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject
import uniffi.kdcore.JamHandle

data class JamMember(val id: String, val name: String)
data class JamChat(val id: String, val from: String, val name: String, val text: String, val ts: Long)

/**
 * Listen Together (KD Music Jam) session controller.
 * The Rust core owns the wire protocol (kdcore JamHandle, byte-compatible
 * with desktop KD Music); this class polls events in batches and applies
 * them to the [PlayerEngine], like the desktop/egui build did.
 */
class JamController(
    private val engine: PlayerEngine,
    @Suppress("unused") private val core: CoreRepo,
) {
    var active by mutableStateOf(false)
        private set
    var isHost by mutableStateOf(false)
        private set
    var welcomed by mutableStateOf(false)
        private set
    var code by mutableStateOf("")
        private set
    var displayName by mutableStateOf("")
        private set
    var youId by mutableStateOf("")
        private set
    var hostId by mutableStateOf("")
        private set
    var members by mutableStateOf<List<JamMember>>(emptyList())
        private set
    var roles by mutableStateOf<Map<String, String>>(emptyMap())
        private set
    var chat by mutableStateOf<List<JamChat>>(emptyList())
        private set
    var guestControl by mutableStateOf(false)
        private set
    var guestQueueAllowed by mutableStateOf(true)
        private set
    /** null = unlimited */
    var guestCap by mutableStateOf<Int?>(5)
        private set
    var status by mutableStateOf("")
        private set

    val isGuest: Boolean get() = active && !isHost && welcomed

    private var handle: JamHandle? = null
    private var pollJob: Job? = null
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main)
    private val ownerByVid = mutableMapOf<String, String>()
    /** videoId -> display name of who added it (queue attributions). */
    var byByVid by mutableStateOf<Map<String, String>>(emptyMap())
        private set
    private var lastTickMs = 0L

    fun connect(create: Boolean, roomCode: String, name: String) {
        disconnect(clearState = true)
        val h = JamHandle()
        h.start(roomCode, create, name)
        handle = h
        active = true
        isHost = create
        welcomed = false
        code = roomCode
        displayName = name
        status = if (create) "Hosting room $roomCode…" else "Joining $roomCode…"
        members = emptyList()
        roles = emptyMap()
        chat = emptyList()
        youId = ""
        hostId = ""
        ownerByVid.clear()
        byByVid = emptyMap()
        if (create) {
            engine.onPlaybackChanged = { broadcastState() }
            broadcastState()
        }
        pollJob = scope.launch {
            while (active) {
                delay(250)
                val events = withContext(Dispatchers.IO) {
                    try { h.pollEvents() } catch (_: Exception) { emptyList<String>() }
                }
                for (json in events) handleEvent(JSONObject(json))
                if (isHost && welcomed && System.currentTimeMillis() - lastTickMs >= 3000) {
                    lastTickMs = System.currentTimeMillis()
                    val t = engine.currentTrack()
                    withContext(Dispatchers.IO) {
                        try { h.sendTick(t?.id ?: "", engine.positionMs.toULong(), engine.isPlaying) } catch (_: Exception) { }
                    }
                }
            }
        }
    }

    fun leave() {
        handle?.let { runCatching { it.leave() } }
        disconnect(clearState = true)
    }

    fun endRoom() {
        handle?.let { runCatching { it.end() } }
        disconnect(clearState = true)
    }

    private fun disconnect(clearState: Boolean) {
        pollJob?.cancel()
        pollJob = null
        if (isHost) engine.onPlaybackChanged = null
        runCatching { handle?.close() }
        handle = null
        active = false
        welcomed = false
        isHost = false
        if (clearState) {
            status = ""
            members = emptyList()
            roles = emptyMap()
            chat = emptyList()
        }
    }

    // ---- host outgoing -------------------------------------------------

    fun broadcastState() {
        if (!isHost || !active) return
        val h = handle ?: return
        val queueArr = JSONArray()
        for (t in engine.queue) queueArr.put(JSONObject(t.toJson()))
        val byObj = JSONObject()
        for ((k, v) in byByVid) byObj.put(k, v)
        val ownerObj = JSONObject()
        for ((k, v) in ownerByVid) ownerObj.put(k, v)
        val state = JSONObject().apply {
            put("queue", queueArr)
            put("index", engine.index)
            put("vid", engine.currentTrack()?.id ?: "")
            put("pos", engine.positionMs)
            put("playing", engine.isPlaying)
            put("by", byObj)
            put("owner", ownerObj)
            val cap = guestCap
            if (cap == null) put("guestCap", JSONObject.NULL) else put("guestCap", cap)
        }
        scope.launch(Dispatchers.IO) {
            runCatching { h.sendState(state.toString()) }
        }
    }

    fun setGuestControl(on: Boolean, queueAllowed: Boolean) {
        guestControl = on
        guestQueueAllowed = queueAllowed
        val h = handle ?: return
        scope.launch(Dispatchers.IO) { runCatching { h.setControl(on, queueAllowed) } }
    }

    fun applyGuestCap(cap: Int?) {
        guestCap = cap
        broadcastState()
    }

    fun crown(memberId: String, queen: Boolean) {
        val h = handle ?: return
        scope.launch(Dispatchers.IO) {
            runCatching { h.setRole(memberId, if (queen) "queen" else "") }
        }
    }

    fun noteHostAdded(track: Track) {
        byByVid = byByVid + (track.id to displayName)
        ownerByVid[track.id] = youId.ifEmpty { "host" }
        if (isHost) broadcastState()
    }

    // ---- chat / guest requests ----------------------------------------

    fun sendChat(text: String) {
        val h = handle ?: return
        val trimmed = text.trim()
        if (trimmed.isEmpty()) return
        scope.launch(Dispatchers.IO) { runCatching { h.sendChat(trimmed) } }
    }

    fun sendCmd(cmd: JSONObject) {
        val h = handle ?: return
        scope.launch(Dispatchers.IO) { runCatching { h.sendCmd(cmd.toString()) } }
    }

    fun guestToggle() = sendCmd(JSONObject().put("k", "toggle"))
    fun guestNext() = sendCmd(JSONObject().put("k", "skip"))
    fun guestPrev() = sendCmd(JSONObject().put("k", "prev"))
    fun guestSeek(posMs: Long) = sendCmd(JSONObject().put("k", "seek").put("pos", posMs))
    fun guestJump(index: Int) = sendCmd(JSONObject().put("k", "jump").put("index", index))
    fun guestAdd(track: Track, playNext: Boolean) {
        val cmd = JSONObject().put("k", if (playNext) "next" else "add").put("track", JSONObject(track.toJson()))
        sendCmd(cmd)
    }

    // ---- incoming ------------------------------------------------------

    private fun parseMembers(arr: JSONArray?): List<JamMember> =
        if (arr == null) emptyList() else (0 until arr.length()).map {
            val o = arr.getJSONObject(it)
            JamMember(o.optString("id"), o.optString("name"))
        }

    private fun parseChat(arr: JSONArray?): List<JamChat> =
        if (arr == null) emptyList() else (0 until arr.length()).map {
            val o = arr.getJSONObject(it)
            JamChat(o.optString("id"), o.optString("from"), o.optString("name"), o.optString("text"), o.optLong("ts"))
        }

    private fun parseRoles(o: JSONObject?): Map<String, String> {
        if (o == null) return emptyMap()
        val out = mutableMapOf<String, String>()
        val keys = o.keys()
        while (keys.hasNext()) { val k = keys.next(); out[k] = o.optString(k) }
        return out
    }

    private fun handleEvent(ev: JSONObject) {
        when (ev.optString("type")) {
            "welcome" -> {
                youId = ev.optString("you")
                hostId = ev.optString("host")
                guestControl = ev.optBoolean("control")
                guestQueueAllowed = ev.optBoolean("queue")
                members = parseMembers(ev.optJSONArray("members"))
                roles = parseRoles(ev.optJSONObject("roles"))
                if (ev.has("chat")) chat = parseChat(ev.optJSONArray("chat"))
                welcomed = true
                status = if (isHost) "Room $code live — share the code!" else "Connected to room $code"
                if (isHost) broadcastState()
            }
            "members" -> {
                hostId = ev.optString("host", hostId)
                members = parseMembers(ev.optJSONArray("members"))
            }
            "roles" -> roles = parseRoles(ev.optJSONObject("roles"))
            "control" -> {
                guestControl = ev.optBoolean("on")
                guestQueueAllowed = ev.optBoolean("queue")
                status = "Host: guests ${if (guestControl) "can" else "can't"} control playback"
            }
            "state" -> ev.optJSONObject("state")?.let { applyGuestState(it) }
            "tick" -> applyTick(ev)
            "req" -> if (isHost) applyReq(ev)
            "chat" -> {
                val c = JamChat(ev.optString("id"), ev.optString("from"), ev.optString("name"), ev.optString("text"), ev.optLong("ts"))
                chat = (chat + c).takeLast(100)
            }
            "notice" -> status = ev.optString("text")
            "closed" -> {
                status = ev.optString("text")
                welcomed = false
                if (isHost) engine.onPlaybackChanged = null
                active = false
                pollJob?.cancel()
            }
            "reconnecting" -> status = "Connection dropped — reconnecting…"
        }
    }

    private fun applyGuestState(state: JSONObject) {
        if (!isGuest) return
        val qArr = state.optJSONArray("queue") ?: return
        val queue = (0 until qArr.length()).map { parseTrack(qArr.getJSONObject(it)) }
        val index = state.optInt("index")
        val vid = state.optString("vid")
        val pos = state.optLong("pos")
        val playing = state.optBoolean("playing")
        if (state.has("guestCap") && !state.isNull("guestCap")) {
            guestCap = state.optInt("guestCap")
        } else if (state.has("guestCap")) {
            guestCap = null
        }
        val current = engine.currentTrack()
        val sameQueue = queue.map { it.id } == engine.queue.map { it.id }
        if (vid != current?.id || !sameQueue) {
            engine.loadJamState(queue, index, pos, playing)
        } else {
            syncPlayPos(pos, playing)
        }
    }

    private fun applyTick(ev: JSONObject) {
        if (!isGuest) return
        val vid = ev.optString("vid")
        if (vid != engine.currentTrack()?.id) return
        syncPlayPos(ev.optLong("pos"), ev.optBoolean("playing"))
    }

    private fun syncPlayPos(pos: Long, playing: Boolean) {
        val drift = pos - engine.positionMs
        if (kotlin.math.abs(drift) > 1500 && engine.durationMs > 0) {
            engine.seekLocal(pos)
        }
        if (playing && !engine.isPlaying) engine.resumeLocal()
        if (!playing && engine.isPlaying) engine.pauseLocal()
    }

    private fun applyReq(ev: JSONObject) {
        val from = ev.optString("from")
        val name = ev.optString("name")
        val cmd = ev.optJSONObject("cmd") ?: return
        when (cmd.optString("k")) {
            "add", "next" -> {
                val track = parseTrack(cmd.optJSONObject("track") ?: return)
                val cap = guestCap
                val mine = engine.queue.count { ownerByVid[it.id] == from }
                if (cap != null && mine >= cap) return
                ownerByVid[track.id] = from
                byByVid = byByVid + (track.id to name)
                if (cmd.optString("k") == "next" && engine.index >= 0) {
                    val mutable = engine.queue.toMutableList()
                    mutable.add(engine.index + 1, track)
                    engine.setQueue(mutable, engine.index)
                } else {
                    val wasEmpty = engine.queue.isEmpty()
                    engine.addToQueue(track)
                    if (wasEmpty) engine.jumpLocal(0)
                }
            }
            "toggle" -> engine.toggleLocal()
            "skip" -> engine.nextLocal(manual = true)
            "prev" -> engine.prevLocal()
            "seek" -> engine.seekLocal(cmd.optLong("pos"))
            "jump" -> engine.jumpLocal(cmd.optInt("index"))
        }
        broadcastState()
    }
}
