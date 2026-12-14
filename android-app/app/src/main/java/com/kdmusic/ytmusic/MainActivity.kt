package com.kdmusic.ytmusic

import android.Manifest
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.BackHandler
import androidx.activity.compose.setContent
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.spring
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.DragInteraction
import androidx.compose.foundation.interaction.Interaction
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.ArrowBack
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material.icons.filled.Download
import androidx.compose.material.icons.filled.Headphones
import androidx.compose.material.icons.filled.Home
import androidx.compose.material.icons.filled.MoreVert
import androidx.compose.material.icons.filled.MusicNote
import androidx.compose.material.icons.filled.Pause
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material.icons.filled.QueueMusic
import androidx.compose.material.icons.filled.Repeat
import androidx.compose.material.icons.filled.RepeatOne
import androidx.compose.material.icons.filled.Search
import androidx.compose.material.icons.filled.Send
import androidx.compose.material.icons.filled.Settings
import androidx.compose.material.icons.filled.Shuffle
import androidx.compose.material.icons.filled.SkipNext
import androidx.compose.material.icons.filled.SkipPrevious
import androidx.compose.material3.AssistChip
import androidx.compose.material3.Badge
import androidx.compose.material3.BadgedBox
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.FilterChip
import androidx.compose.material3.FilterChipDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.NavigationBarItemDefaults
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.OutlinedTextFieldDefaults
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.SwitchDefaults
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.ProgressBarRangeInfo
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.progressBarRangeInfo
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.FlowCollector
import kotlinx.coroutines.launch
import kotlin.math.abs
import kotlin.math.max
import kotlin.math.sin

class MainActivity : ComponentActivity() {
    // Pending deep link (cold start intent or onNewIntent); consumed by KdApp.
    private var linkUri by mutableStateOf<Uri?>(null)

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        if (Build.VERSION.SDK_INT >= 33) {
            requestPermissions(arrayOf(Manifest.permission.POST_NOTIFICATIONS), 7)
        }
        linkUri = intent?.data
        val repo = CoreRepo()
        val engine = PlayerEngine(applicationContext, repo)
        PlaybackService.sharedEngine = engine
        setContent {
            KdMusicTheme {
                KdApp(repo, engine, linkUri) { linkUri = null }
            }
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        linkUri = intent.data
    }
}

private fun fmtMs(ms: Long): String {
    val s = (ms / 1000).toInt()
    return "%d:%02d".format(s / 60, s % 60)
}

private class Actions(
    val playFromList: (List<Track>, Int) -> Unit,
    val playNext: (Track) -> Unit,
    val addQueue: (Track) -> Unit,
    val download: (Track) -> Unit,
    val radio: (Track) -> Unit,
    val jamAdd: (Track) -> Unit,
    val jamNext: (Track) -> Unit,
    val toggle: () -> Unit,
    val next: () -> Unit,
    val prev: () -> Unit,
    val seek: (Long) -> Unit,
    val jump: (Int) -> Unit,
    val openCard: (Card) -> Unit,
    val showMsg: (String) -> Unit,
    val openPlayerTab: () -> Unit,
    val openSettings: () -> Unit,
)

@Composable
private fun KdApp(repo: CoreRepo, engine: PlayerEngine, linkUri: Uri?, onLinkHandled: () -> Unit) {
    val scope = rememberCoroutineScope()
    val jam = remember { JamController(engine, repo) }
    val searchHolder = remember { SearchHolder() }
    var tab by remember { mutableIntStateOf(0) }
    var browse by remember { mutableStateOf<Pair<String, String>?>(null) }
    var showSettings by remember { mutableStateOf(false) }
    BackHandler(enabled = browse != null || showSettings) {
        if (showSettings) showSettings = false else browse = null
    }
    var msg by remember { mutableStateOf<String?>(null) }
    var dlVersion by remember { mutableIntStateOf(0) }

    fun showMsg(s: String) { msg = s }
    LaunchedEffect(msg) {
        val current = msg
        if (current != null) {
            kotlinx.coroutines.delay(if (current.startsWith("Downloading")) 120_000 else 4200)
            if (msg == current) msg = null
        }
    }

    val actions = remember(jam, engine) {
        Actions(
            playFromList = { list, idx ->
                if (jam.isGuest) {
                    jam.guestAdd(list[idx], playNext = false)
                    showMsg("Added to Jam queue")
                } else {
                    engine.playFrom(list, idx)
                }
            },
            playNext = { t ->
                if (jam.isGuest) { jam.guestAdd(t, playNext = true); showMsg("Queued next in Jam") }
                else { engine.playNextInserted(t); showMsg("Will play next") }
            },
            addQueue = { t ->
                if (jam.isGuest) { jam.guestAdd(t, playNext = false); showMsg("Added to Jam queue") }
                else { engine.addToQueue(t); showMsg("Added to queue") }
            },
            download = { t ->
                showMsg("Downloading ${t.title}…")
                scope.launch {
                    try {
                        repo.downloadTrack(t)
                        showMsg("Downloaded: ${t.title}")
                        dlVersion++
                    } catch (e: Exception) {
                        showMsg("Download failed: ${e.message}")
                    }
                }
            },
            radio = { t ->
                scope.launch {
                    try {
                        val radio = repo.fetchRadio(t.id)
                        if (radio.isEmpty()) showMsg("No radio for this song")
                        else if (jam.isGuest) { jam.guestAdd(radio[0], playNext = false); showMsg("Radio added to Jam") }
                        else { engine.playFrom(radio, 0); showMsg("Radio started") }
                    } catch (e: Exception) {
                        showMsg("Radio failed: ${e.message}")
                    }
                }
            },
            jamAdd = { t ->
                if (jam.active && !jam.isHost) jam.guestAdd(t, playNext = false)
                else if (jam.isHost) { jam.noteHostAdded(t); engine.addToQueue(t); jam.broadcastState(); showMsg("Added to Jam queue") }
                else showMsg("Start or join a Jam first (Jam tab)")
            },
            jamNext = { t ->
                if (jam.active && !jam.isHost) jam.guestAdd(t, playNext = true)
                else if (jam.isHost) { jam.noteHostAdded(t); engine.playNextInserted(t); jam.broadcastState(); showMsg("Will play next in Jam") }
                else showMsg("Start or join a Jam first (Jam tab)")
            },
            toggle = { if (jam.isGuest) jam.guestToggle() else engine.toggleLocal() },
            next = { if (jam.isGuest) jam.guestNext() else engine.nextLocal(manual = true) },
            prev = { if (jam.isGuest) jam.guestPrev() else engine.prevLocal() },
            seek = { ms -> if (jam.isGuest) jam.guestSeek(ms) else engine.seekLocal(ms) },
            jump = { i -> if (jam.isGuest) jam.guestJump(i) else engine.jumpLocal(i) },
            openCard = { c -> browse = c.browseId to c.title },
            showMsg = { s -> showMsg(s) },
            openPlayerTab = { tab = 4 },
            openSettings = { showSettings = true },
        )
    }

    // Deep links (music.youtube.com / youtu.be): resolve once, then consume.
    LaunchedEffect(linkUri) {
        val uri = linkUri ?: return@LaunchedEffect
        try {
            val videoId = when {
                uri.host == "youtu.be" -> uri.pathSegments.firstOrNull()
                uri.path == "/watch" -> uri.getQueryParameter("v")
                else -> null
            }
            val channelId = if (uri.path?.startsWith("/channel/") == true) uri.pathSegments.getOrNull(1) else null
            val browseSeg = if (uri.path?.startsWith("/browse/") == true) uri.pathSegments.getOrNull(1) else null
            val listId = uri.getQueryParameter("list")
            when {
                !videoId.isNullOrEmpty() -> {
                    val track = runCatching { repo.fetchTrack(videoId) }.getOrNull()
                    if (track != null) {
                        actions.playFromList(listOf(track), 0)
                        browse = null
                        tab = 4
                    } else actions.showMsg("Couldn't open that link")
                }
                !channelId.isNullOrEmpty() -> { browse = channelId to "Artist"; tab = 0 }
                !browseSeg.isNullOrEmpty() -> { browse = browseSeg to "KD Music"; tab = 0 }
                !listId.isNullOrEmpty() -> {
                    val bid = if (listId.startsWith("VL")) listId else "VL$listId"
                    browse = bid to "Playlist"; tab = 0
                }
                else -> actions.showMsg("Couldn't open that link")
            }
        } finally {
            onLinkHandled()
        }
    }

    Box(Modifier.fillMaxSize().background(KdColors.Bg)) {
        Column(Modifier.fillMaxSize().statusBarsPadding()) {
            Box(Modifier.weight(1f), contentAlignment = Alignment.Center) {
              Box(Modifier.fillMaxSize().widthIn(max = 700.dp)) {
                val b = browse
                when {
                    showSettings -> SettingsScreen(repo, engine, actions) { showSettings = false }
                    b != null -> DetailScreen(b.first, b.second, repo, actions) { browse = null }
                    tab == 0 -> HomeScreen(repo, actions)
                    tab == 1 -> SearchScreen(repo, actions, searchHolder)
                    tab == 2 -> DownloadsScreen(repo, engine, actions, dlVersion)
                    tab == 3 -> JamScreen(jam, repo, actions)
                    else -> PlayerScreen(repo, engine, jam, actions)
                }
              }
            }
            if (msg != null) {
                Surface(
                    color = KdColors.Card.copy(alpha = 0.94f),
                    shadowElevation = 6.dp,
                    shape = RoundedCornerShape(topStart = 16.dp, topEnd = 16.dp),
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Text(
                        msg!!,
                        color = KdColors.Text,
                        fontSize = 14.sp,
                        modifier = Modifier.padding(horizontal = 16.dp, vertical = 10.dp),
                    )
                }
            }
            if (engine.currentTrack() != null && tab != 4 && browse == null && !showSettings) {
                MiniPlayer(engine, actions) { tab = 4 }
            }
            NavigationBar(containerColor = KdColors.Card, tonalElevation = 2.dp) {
                val itemColors = NavigationBarItemDefaults.colors(
                    selectedIconColor = KdColors.Sky,
                    selectedTextColor = KdColors.Sky,
                    unselectedIconColor = KdColors.Dim,
                    unselectedTextColor = KdColors.Dim,
                    indicatorColor = KdColors.CardLight,
                )
                NavigationBarItem(
                    selected = tab == 0 && browse == null,
                    onClick = { tab = 0; browse = null; showSettings = false },
                    icon = { Icon(Icons.Filled.Home, contentDescription = "Home") },
                    label = { Text("Home") },
                    colors = itemColors,
                )
                NavigationBarItem(
                    selected = tab == 1 && browse == null,
                    onClick = { tab = 1; browse = null; showSettings = false },
                    icon = { Icon(Icons.Filled.Search, contentDescription = "Search") },
                    label = { Text("Search") },
                    colors = itemColors,
                )
                NavigationBarItem(
                    selected = tab == 2 && browse == null,
                    onClick = { tab = 2; browse = null; showSettings = false },
                    icon = { Icon(Icons.Filled.Download, contentDescription = "Downloads") },
                    label = { Text("Downloads") },
                    colors = itemColors,
                )
                NavigationBarItem(
                    selected = tab == 3 && browse == null,
                    onClick = { tab = 3; browse = null; showSettings = false },
                    icon = {
                        BadgedBox(badge = {
                            if (jam.active) Badge(containerColor = KdColors.Pink) { Text("•") }
                        }) {
                            Icon(Icons.Filled.Headphones, contentDescription = "Jam")
                        }
                    },
                    label = { Text("Jam") },
                    colors = itemColors,
                )
                NavigationBarItem(
                    selected = tab == 4,
                    onClick = { tab = 4; browse = null; showSettings = false },
                    icon = { Icon(Icons.Filled.QueueMusic, contentDescription = "Player") },
                    label = { Text("Player") },
                    colors = itemColors,
                )
            }
        }
    }
}

// ---------------------------------------------------------------- rows

@Composable
private fun TrackRow(
    track: Track,
    actions: Actions,
    isCurrent: Boolean = false,
    subtitleExtra: String? = null,
    trailing: (@Composable () -> Unit)? = null,
    onClick: () -> Unit,
) {
    var menuOpen by remember { mutableStateOf(false) }
    val context = LocalContext.current
    Row(
        Modifier
            .fillMaxWidth()
            .semantics(mergeDescendants = true) { contentDescription = "Play ${track.title}" }
            .clickable { onClick() }
            .padding(horizontal = 12.dp, vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Artwork(track.thumb, Modifier.size(56.dp), corner = 28)
        Spacer(Modifier.width(12.dp))
        Column(Modifier.weight(1f)) {
            Text(
                track.title.ifEmpty { "Unknown title" },
                color = if (isCurrent) KdColors.Sky else KdColors.Text,
                fontSize = 16.sp,
                fontWeight = if (isCurrent) FontWeight.SemiBold else FontWeight.Normal,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Text(
                track.artistLine() + (subtitleExtra?.let { " · added by $it" } ?: ""),
                color = KdColors.Dim,
                fontSize = 13.sp,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
        if (trailing != null) {
            trailing()
        } else {
            val dur = track.durationText()
            if (dur.isNotEmpty()) {
                Text(dur, color = KdColors.Dim, fontSize = 13.sp, modifier = Modifier.padding(end = 4.dp))
            }
            Box {
                IconButton(onClick = { menuOpen = true }, Modifier.size(48.dp)) {
                    Icon(Icons.Filled.MoreVert, contentDescription = "Song options", tint = KdColors.Dim)
                }
                DropdownMenu(
                    expanded = menuOpen,
                    onDismissRequest = { menuOpen = false },
                    containerColor = KdColors.CardLight,
                ) {
                    DropdownMenuItem(text = { Text("Play next") }, onClick = { menuOpen = false; actions.playNext(track) })
                    DropdownMenuItem(text = { Text("Add to queue") }, onClick = { menuOpen = false; actions.addQueue(track) })
                    DropdownMenuItem(text = { Text("Download") }, onClick = { menuOpen = false; actions.download(track) })
                    DropdownMenuItem(text = { Text("Start radio") }, onClick = { menuOpen = false; actions.radio(track) })
                    DropdownMenuItem(text = { Text("🎧 Add to Jam") }, onClick = { menuOpen = false; actions.jamAdd(track) })
                    DropdownMenuItem(text = { Text("🎧 Jam next") }, onClick = { menuOpen = false; actions.jamNext(track) })
                    DropdownMenuItem(text = { Text("Share") }, onClick = {
                        menuOpen = false
                        val send = Intent(Intent.ACTION_SEND).apply {
                            type = "text/plain"
                            putExtra(Intent.EXTRA_SUBJECT, track.title)
                            putExtra(Intent.EXTRA_TEXT, "https://music.youtube.com/watch?v=${track.id}")
                        }
                        context.startActivity(Intent.createChooser(send, "Share"))
                    })
                }
            }
        }
    }
}

@Composable
private fun SectionTitle(text: String) {
    Text(
        text,
        color = KdColors.Text,
        fontSize = 20.sp,
        fontWeight = FontWeight.Bold,
        modifier = Modifier.padding(start = 16.dp, top = 20.dp, bottom = 10.dp),
    )
}

@Composable
private fun LoadingBox(text: String = "Loading…") {
    Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
        Column(horizontalAlignment = Alignment.CenterHorizontally) {
            CircularProgressIndicator(color = KdColors.Blue)
            Text(text, color = KdColors.Dim, fontSize = 14.sp, modifier = Modifier.padding(top = 12.dp))
        }
    }
}

@Composable
private fun ErrorBox(error: String, onRetry: () -> Unit) {
    Box(Modifier.fillMaxSize().padding(24.dp), contentAlignment = Alignment.Center) {
        Column(horizontalAlignment = Alignment.CenterHorizontally) {
            Text(error, color = KdColors.Pink, fontSize = 15.sp, textAlign = TextAlign.Center)
            Spacer(Modifier.height(16.dp))
            Button(onClick = onRetry, colors = ButtonDefaults.buttonColors(containerColor = KdColors.Blue)) {
                Text("Retry")
            }
        }
    }
}

// ---------------------------------------------------------------- home

@Composable
private fun HomeScreen(repo: CoreRepo, actions: Actions) {
    var tracks by remember { mutableStateOf<List<Track>>(emptyList()) }
    var cards by remember { mutableStateOf<List<Card>>(emptyList()) }
    var chartsTracks by remember { mutableStateOf<List<Track>>(emptyList()) }
    var chartsCards by remember { mutableStateOf<List<Card>>(emptyList()) }
    var moods by remember { mutableStateOf<List<MoodGroup>>(emptyList()) }
    var loading by remember { mutableStateOf(true) }
    var error by remember { mutableStateOf<String?>(null) }
    var attempt by remember { mutableIntStateOf(0) }
    val scope = rememberCoroutineScope()

    fun loadMood(src: MoodItem) {
        scope.launch {
            try {
                val cs = repo.fetchMoodCards(src.params)
                if (cs.isEmpty()) actions.showMsg("Nothing here yet")
                else actions.openCard(cs.first().copy(title = src.label))
            } catch (e: Exception) {
                actions.showMsg("Could not open mood: ${e.message}")
            }
        }
    }

    LaunchedEffect(attempt) {
        loading = true
        error = null
        try {
            val (t, c) = repo.fetchHome()
            tracks = t
            cards = c
            runCatching { moods = repo.fetchMoods() }
            runCatching { val (ct, cc) = repo.fetchCharts(); chartsTracks = ct; chartsCards = cc }
        } catch (e: Exception) {
            error = e.message ?: "Could not load home"
        } finally {
            loading = false
        }
    }

    when {
        loading -> LoadingBox("Making your mix…")
        error != null -> ErrorBox(error!!) { attempt++ }
        else -> LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(bottom = 24.dp)) {
            item {
                Row(
                    Modifier.fillMaxWidth().padding(start = 16.dp, end = 8.dp, top = 24.dp, bottom = 4.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    TriangleMark(Modifier.size(42.dp))
                    Spacer(Modifier.width(10.dp))
                    Column(Modifier.weight(1f)) {
                        Text("KD MUSIC", color = KdColors.Text, fontSize = 21.sp, fontWeight = FontWeight.Bold, letterSpacing = 1.5.sp)
                        Text("YT Music", color = KdColors.Dim, fontSize = 12.sp)
                    }
                    IconButton(onClick = { actions.openSettings() }, Modifier.size(48.dp)) {
                        Icon(Icons.Filled.Settings, contentDescription = "Settings", tint = KdColors.Dim)
                    }
                }
            }
            if (cards.isNotEmpty()) {
                item { SectionTitle("Jump back in") }
                item {
                    LazyRow(
                        contentPadding = PaddingValues(horizontal = 12.dp),
                        horizontalArrangement = Arrangement.spacedBy(12.dp),
                    ) {
                        items(cards) { card ->
                            Column(
                                Modifier
                                    .width(168.dp)
                                    .clip(RoundedCornerShape(20.dp))
                                    .background(KdColors.Card)
                                    .clickable { actions.openCard(card) }
                                    .padding(10.dp),
                            ) {
                                Artwork(card.thumb, Modifier.fillMaxWidth().aspectRatio(1f), corner = 14)
                                Spacer(Modifier.height(10.dp))
                                Text(card.title, color = KdColors.Text, fontSize = 15.sp, fontWeight = FontWeight.SemiBold, maxLines = 2, overflow = TextOverflow.Ellipsis)
                                if (card.subtitle.isNotEmpty()) {
                                    Text(card.subtitle, color = KdColors.Dim, fontSize = 12.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
                                }
                            }
                        }
                    }
                }
            }
            if (chartsCards.isNotEmpty() || chartsTracks.isNotEmpty()) {
                item { SectionTitle("Charts") }
                if (chartsCards.isNotEmpty()) {
                    item {
                        LazyRow(
                            contentPadding = PaddingValues(horizontal = 12.dp),
                            horizontalArrangement = Arrangement.spacedBy(12.dp),
                        ) {
                            items(chartsCards) { card ->
                                Column(
                                    Modifier
                                        .width(168.dp)
                                        .clip(RoundedCornerShape(20.dp))
                                        .background(KdColors.Card)
                                        .clickable { actions.openCard(card) }
                                        .padding(10.dp),
                                ) {
                                    Artwork(card.thumb, Modifier.fillMaxWidth().aspectRatio(1f), corner = 14)
                                    Spacer(Modifier.height(10.dp))
                                    Text(card.title, color = KdColors.Text, fontSize = 15.sp, fontWeight = FontWeight.SemiBold, maxLines = 2, overflow = TextOverflow.Ellipsis)
                                    if (card.subtitle.isNotEmpty()) {
                                        Text(card.subtitle, color = KdColors.Dim, fontSize = 12.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
                                    }
                                }
                            }
                        }
                    }
                }
                itemsIndexed(chartsTracks.take(5), key = { i, t -> "ch-$i-${t.id}" }) { idx, track ->
                    TrackRow(track, actions) { actions.playFromList(chartsTracks, idx) }
                }
            }
            for (group in moods.take(4)) {
                if (group.items.isEmpty()) continue
                item { SectionTitle(group.title) }
                item {
                    LazyRow(
                        contentPadding = PaddingValues(horizontal = 16.dp),
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        items(group.items) { itemMood ->
                            AssistChip(
                                onClick = { loadMood(itemMood) },
                                label = { Text(itemMood.label, color = KdColors.Text) },
                            )
                        }
                    }
                }
            }
            if (tracks.isNotEmpty()) {
                item { SectionTitle("Quick picks") }
                itemsIndexed(tracks, key = { i, t -> "$i-${t.id}" }) { idx, track ->
                    TrackRow(track, actions) { actions.playFromList(tracks, idx) }
                }
            }
            if (tracks.isEmpty() && cards.isEmpty()) {
                item {
                    Text("Home is empty right now — try Search.", color = KdColors.Dim, modifier = Modifier.padding(16.dp))
                }
            }
        }
    }
}

// ---------------------------------------------------------------- search

/** Search state hoisted to KdApp so switching tabs keeps the query/results. */
private class SearchHolder {
    val queryState = mutableStateOf("")
    val filterState = mutableStateOf("songs")
    val tracksState = mutableStateOf<List<Track>>(emptyList())
    val cardsState = mutableStateOf<List<Card>>(emptyList())
    val searchedState = mutableStateOf(false)
}

@Composable
private fun SearchScreen(repo: CoreRepo, actions: Actions, holder: SearchHolder) {
    var query by holder.queryState
    var filter by holder.filterState
    var tracks by holder.tracksState
    var cards by holder.cardsState
    var searched by holder.searchedState
    var loading by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    val scope = rememberCoroutineScope()

    fun doSearch() {
        val q = query.trim()
        if (q.isEmpty()) return
        scope.launch {
            loading = true
            error = null
            try {
                val (t, c) = repo.search(q, filter)
                tracks = t
                cards = c
                searched = true
            } catch (e: Exception) {
                error = e.message ?: "Search failed"
                searched = true
            } finally {
                loading = false
            }
        }
    }

    Column(Modifier.fillMaxSize()) {
        Text("Search", color = KdColors.Text, fontSize = 28.sp, fontWeight = FontWeight.Bold, modifier = Modifier.padding(start = 16.dp, top = 24.dp, bottom = 12.dp))
        OutlinedTextField(
            value = query,
            onValueChange = { query = it },
            placeholder = { Text("Songs, albums, artists…", color = KdColors.Dim) },
            leadingIcon = { Icon(Icons.Filled.Search, contentDescription = "Search", tint = KdColors.Dim) },
            trailingIcon = {
                if (query.isNotEmpty()) {
                    IconButton(onClick = { query = "" }) {
                        Icon(Icons.Filled.Close, contentDescription = "Clear", tint = KdColors.Dim)
                    }
                }
            },
            singleLine = true,
            shape = RoundedCornerShape(28.dp),
            colors = OutlinedTextFieldDefaults.colors(
                focusedContainerColor = KdColors.Card,
                unfocusedContainerColor = KdColors.Card,
                focusedBorderColor = KdColors.Blue,
                unfocusedBorderColor = Color.Transparent,
                focusedTextColor = KdColors.Text,
                unfocusedTextColor = KdColors.Text,
            ),
            keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
            keyboardActions = KeyboardActions(onSearch = { doSearch() }),
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 16.dp)
                .height(56.dp),
        )
        Row(
            Modifier.padding(horizontal = 16.dp, vertical = 12.dp),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            for ((value, label) in listOf("songs" to "Songs", "albums" to "Albums", "playlists" to "Playlists", "artists" to "Artists")) {
                FilterChip(
                    selected = filter == value,
                    onClick = { filter = value; if (searched && query.isNotBlank()) doSearch() },
                    label = { Text(label) },
                    colors = FilterChipDefaults.filterChipColors(
                        containerColor = KdColors.Card,
                        selectedContainerColor = KdColors.Blue,
                        labelColor = KdColors.Text,
                        selectedLabelColor = Color.White,
                    ),
                )
            }
        }
        when {
            loading -> LoadingBox("Searching…")
            error != null -> ErrorBox(error!!) { doSearch() }
            !searched -> Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                Column(horizontalAlignment = Alignment.CenterHorizontally, modifier = Modifier.padding(24.dp)) {
                    Icon(Icons.Filled.Search, contentDescription = null, tint = KdColors.Dim, modifier = Modifier.size(48.dp))
                    Text("Search YouTube Music", color = KdColors.Dim, fontSize = 16.sp, modifier = Modifier.padding(top = 12.dp), textAlign = TextAlign.Center)
                }
            }
            tracks.isEmpty() && cards.isEmpty() -> Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                Text("No results for “${query.trim()}”", color = KdColors.Dim, fontSize = 15.sp)
            }
            else -> LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(bottom = 24.dp)) {
                if (cards.isNotEmpty()) {
                    item { SectionTitle("Top results") }
                    items(cards, key = { it.browseId }) { card ->
                        Row(
                            Modifier.fillMaxWidth().clickable { actions.openCard(card) }.padding(horizontal = 12.dp, vertical = 8.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Artwork(card.thumb, Modifier.size(56.dp), corner = 28)
                            Spacer(Modifier.width(12.dp))
                            Column(Modifier.weight(1f)) {
                                Text(card.title, color = KdColors.Text, fontSize = 16.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
                                Text(card.subtitle, color = KdColors.Dim, fontSize = 13.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
                            }
                        }
                    }
                }
                if (tracks.isNotEmpty()) {
                    item { SectionTitle("Songs") }
                    itemsIndexed(tracks, key = { i, t -> "$i-${t.id}" }) { idx, track ->
                        TrackRow(track, actions) { actions.playFromList(tracks, idx) }
                    }
                }
            }
        }
    }
}

// ---------------------------------------------------------------- detail

@Composable
private fun DetailScreen(browseId: String, title: String, repo: CoreRepo, actions: Actions, onBack: () -> Unit) {
    var tracks by remember(browseId) { mutableStateOf<List<Track>>(emptyList()) }
    var related by remember(browseId) { mutableStateOf<List<Track>>(emptyList()) }
    var loading by remember(browseId) { mutableStateOf(true) }
    var error by remember(browseId) { mutableStateOf<String?>(null) }
    var attempt by remember(browseId) { mutableIntStateOf(0) }

    LaunchedEffect(browseId, attempt) {
        loading = true
        error = null
        try {
            tracks = repo.fetchPage(browseId)
            runCatching {
                val seed = tracks.firstOrNull()
                if (seed != null) {
                    val ids = tracks.map { it.id }.toSet()
                    related = repo.fetchRadio(seed.id).filter { it.id !in ids }.take(10)
                }
            }
        } catch (e: Exception) {
            error = e.message ?: "Could not open this page"
        } finally {
            loading = false
        }
    }

    Column(Modifier.fillMaxSize()) {
        Row(Modifier.fillMaxWidth().padding(8.dp), verticalAlignment = Alignment.CenterVertically) {
            IconButton(onClick = onBack, Modifier.size(48.dp)) {
                Icon(Icons.Filled.ArrowBack, contentDescription = "Back", tint = KdColors.Text)
            }
            Text("Back", color = KdColors.Dim, fontSize = 14.sp)
        }
        when {
            loading -> LoadingBox("Opening…")
            error != null -> ErrorBox(error!!) { attempt++ }
            tracks.isEmpty() -> Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                Text("No songs found here.", color = KdColors.Dim)
            }
            else -> LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(bottom = 24.dp)) {
                item {
                    Column(
                        Modifier.fillMaxWidth().padding(horizontal = 24.dp, vertical = 8.dp),
                        horizontalAlignment = Alignment.CenterHorizontally,
                    ) {
                        Artwork(tracks.firstOrNull()?.thumb, Modifier.fillMaxWidth().aspectRatio(1.4f), corner = 24)
                        Spacer(Modifier.height(16.dp))
                        Text(title, color = KdColors.Text, fontSize = 24.sp, fontWeight = FontWeight.Bold, textAlign = TextAlign.Center, maxLines = 3, overflow = TextOverflow.Ellipsis)
                        val sub = tracks.firstOrNull()?.artistLine().orEmpty()
                        if (sub.isNotEmpty()) Text(sub, color = KdColors.Dim, fontSize = 15.sp, textAlign = TextAlign.Center)
                        Text("${tracks.size} songs", color = KdColors.Dim, fontSize = 13.sp, modifier = Modifier.padding(top = 4.dp))
                        Spacer(Modifier.height(14.dp))
                        Button(
                            onClick = { actions.playFromList(tracks, 0) },
                            colors = ButtonDefaults.buttonColors(containerColor = KdColors.Blue),
                            shape = RoundedCornerShape(28.dp),
                            modifier = Modifier.height(52.dp).width(220.dp),
                        ) {
                            Icon(Icons.Filled.PlayArrow, contentDescription = null, tint = Color.White)
                            Spacer(Modifier.width(8.dp))
                            Text("Play all", color = Color.White, fontSize = 16.sp, fontWeight = FontWeight.SemiBold)
                        }
                    }
                }
                itemsIndexed(tracks, key = { i, t -> "$i-${t.id}" }) { idx, track ->
                    TrackRow(track, actions) { actions.playFromList(tracks, idx) }
                }
                if (related.isNotEmpty()) {
                    item { SectionTitle("Related") }
                    itemsIndexed(related, key = { i, t -> "rel-$i-${t.id}" }) { idx, track ->
                        TrackRow(track, actions) { actions.playFromList(related, idx) }
                    }
                }
            }
        }
    }
}

// ---------------------------------------------------------------- downloads

@Composable
private fun DownloadsScreen(repo: CoreRepo, engine: PlayerEngine, actions: Actions, reloadKey: Int = 0) {
    var items by remember { mutableStateOf<List<Track>>(emptyList()) }
    var loading by remember { mutableStateOf(true) }
    var error by remember { mutableStateOf<String?>(null) }
    var attempt by remember { mutableIntStateOf(0) }
    val scope = rememberCoroutineScope()

    LaunchedEffect(attempt, reloadKey) {
        loading = true
        error = null
        try {
            items = repo.listDownloads()
        } catch (e: Exception) {
            error = e.message ?: "Could not load downloads"
        } finally {
            loading = false
        }
    }

    Column(Modifier.fillMaxSize()) {
        Text("Downloads", color = KdColors.Text, fontSize = 28.sp, fontWeight = FontWeight.Bold, modifier = Modifier.padding(start = 16.dp, top = 24.dp, bottom = 8.dp))
        Text("Saved on this phone · plays offline", color = KdColors.Dim, fontSize = 14.sp, modifier = Modifier.padding(start = 16.dp, bottom = 8.dp))
        when {
            loading -> LoadingBox("Loading downloads…")
            error != null -> ErrorBox(error!!) { attempt++ }
            items.isEmpty() -> Box(Modifier.weight(1f).fillMaxWidth(), contentAlignment = Alignment.Center) {
                Column(horizontalAlignment = Alignment.CenterHorizontally, modifier = Modifier.padding(24.dp)) {
                    Icon(Icons.Filled.Download, contentDescription = null, tint = KdColors.Dim, modifier = Modifier.size(48.dp))
                    Text("No downloads yet", color = KdColors.Text, fontSize = 18.sp, fontWeight = FontWeight.SemiBold, modifier = Modifier.padding(top = 12.dp))
                    Text("Open a song's options menu and tap Download to save it here.", color = KdColors.Dim, fontSize = 14.sp, textAlign = TextAlign.Center, modifier = Modifier.padding(top = 6.dp))
                }
            }
            else -> LazyColumn(Modifier.weight(1f), contentPadding = PaddingValues(bottom = 24.dp)) {
                itemsIndexed(items, key = { _, t -> t.id }) { idx, track ->
                    TrackRow(
                        track,
                        actions,
                        isCurrent = engine.currentTrack()?.id == track.id,
                        trailing = {
                            IconButton(
                                onClick = {
                                    scope.launch {
                                        runCatching { repo.removeDownload(track.id) }
                                        items = items.filter { it.id != track.id }
                                        actions.showMsg("Deleted download")
                                    }
                                },
                                Modifier.size(48.dp),
                            ) {
                                Icon(Icons.Filled.Delete, contentDescription = "Delete download", tint = KdColors.Pink)
                            }
                        },
                    ) { actions.playFromList(items, idx) }
                }
            }
        }
    }
}

// ---------------------------------------------------------------- settings

@Composable
private fun SettingsScreen(repo: CoreRepo, engine: PlayerEngine, actions: Actions, onBack: () -> Unit) {
    var sleepDefault by remember { mutableIntStateOf(engine.sleepDefaultMinutes) }
    var dlCount by remember { mutableIntStateOf(0) }
    var dlBytes by remember { mutableLongStateOf(0L) }
    var dlDir by remember { mutableStateOf<String?>(null) }
    val context = LocalContext.current
    val version = remember {
        runCatching { context.packageManager.getPackageInfo(context.packageName, 0).versionName }
            .getOrNull() ?: "—"
    }

    LaunchedEffect(Unit) {
        runCatching {
            val items = repo.listDownloads()
            var total = 0L
            var dir: String? = null
            for (t in items) {
                val p = repo.downloadedPath(t.id)
                if (p.isNotEmpty()) {
                    total += java.io.File(p).length()
                    if (dir == null) dir = java.io.File(p).parent
                }
            }
            dlCount = items.size
            dlBytes = total
            dlDir = dir
        }
    }

    Column(Modifier.fillMaxSize()) {
        Row(Modifier.fillMaxWidth().padding(8.dp), verticalAlignment = Alignment.CenterVertically) {
            IconButton(onClick = onBack, Modifier.size(48.dp)) {
                Icon(Icons.Filled.ArrowBack, contentDescription = "Back", tint = KdColors.Text)
            }
            Text("Settings", color = KdColors.Text, fontSize = 18.sp, fontWeight = FontWeight.SemiBold)
        }
        LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(start = 16.dp, end = 16.dp, bottom = 24.dp)) {
            item { SectionTitle("Sleep timer default") }
            item {
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    for (m in listOf(0, 15, 30, 45, 60)) {
                        FilterChip(
                            selected = sleepDefault == m,
                            onClick = {
                                sleepDefault = m
                                engine.setSleepDefault(m)
                                engine.setSleepTimer(m)
                                actions.showMsg(if (m > 0) "Sleep timer default: $m minutes" else "Sleep timer default off")
                            },
                            label = { Text(if (m == 0) "Off" else "${m}m") },
                            colors = FilterChipDefaults.filterChipColors(
                                containerColor = KdColors.Card,
                                selectedContainerColor = KdColors.Blue,
                                labelColor = KdColors.Text,
                                selectedLabelColor = Color.White,
                            ),
                        )
                    }
                }
                Text(
                    "Arms automatically when a song starts playing. The 🌙 button on the Player overrides it for the current session.",
                    color = KdColors.Dim, fontSize = 13.sp,
                    modifier = Modifier.padding(top = 10.dp),
                )
            }
            item { SectionTitle("Downloads") }
            item {
                if (dlCount == 0) {
                    Text(
                        "No downloads yet — songs saved from a track's options menu live here and play offline.",
                        color = KdColors.Dim, fontSize = 14.sp,
                    )
                } else {
                    Text(
                        "$dlCount songs · ${dlBytes / 1_000_000} MB on this phone",
                        color = KdColors.Text, fontSize = 15.sp,
                    )
                    val dir = dlDir
                    if (!dir.isNullOrEmpty()) {
                        Text(dir, color = KdColors.Faint, fontSize = 12.sp, modifier = Modifier.padding(top = 4.dp))
                    }
                    Text(
                        "App-private storage — no files are written anywhere else.",
                        color = KdColors.Dim, fontSize = 13.sp, modifier = Modifier.padding(top = 6.dp),
                    )
                }
            }
            item { SectionTitle("Audio") }
            item {
                Text(
                    "Streaming uses AAC (128 kbps) resolved by the Rust core. Opus, EQ and crossfade arrive with the Media3 engine upgrade.",
                    color = KdColors.Dim, fontSize = 14.sp,
                )
            }
            item { SectionTitle("About") }
            item {
                Text("KD Music Android $version", color = KdColors.Text, fontSize = 15.sp)
                Text(
                    "GPL-3.0 · Rust core via UniFFI + Jetpack Compose. Jam rooms are byte-compatible with desktop KD Music — host on your phone, join from your computer (or the other way round).",
                    color = KdColors.Dim, fontSize = 14.sp, modifier = Modifier.padding(top = 6.dp),
                )
            }
        }
    }
}

// ---------------------------------------------------------------- jam

@Composable
private fun JamScreen(jam: JamController, repo: CoreRepo, actions: Actions) {
    var name by remember { mutableStateOf("") }
    var joinCode by remember { mutableStateOf("") }
    var chatInput by remember { mutableStateOf("") }
    val clipboard = LocalClipboardManager.current
    val chatListState = rememberLazyListState()

    LaunchedEffect(jam.chat.size) {
        if (jam.chat.isNotEmpty()) chatListState.animateScrollToItem(jam.chat.lastIndex)
    }

    if (!jam.active) {
        LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(16.dp)) {
            item {
                Text("Listen Together", color = KdColors.Text, fontSize = 28.sp, fontWeight = FontWeight.Bold)
                Text(
                    "Host a room and share the 6-letter code — everyone hears the same song at the same moment. The host is the King 👑; with one tap he crowns his Queen 💗.",
                    color = KdColors.Dim, fontSize = 15.sp, modifier = Modifier.padding(top = 8.dp, bottom = 20.dp),
                )
                Card(colors = CardDefaults.cardColors(containerColor = KdColors.Card), shape = RoundedCornerShape(20.dp), modifier = Modifier.fillMaxWidth()) {
                    Column(Modifier.padding(16.dp)) {
                        Text("Host a room", color = KdColors.Text, fontSize = 18.sp, fontWeight = FontWeight.Bold)
                        Spacer(Modifier.height(12.dp))
                        OutlinedTextField(
                            value = name, onValueChange = { name = it },
                            label = { Text("Your name") }, singleLine = true,
                            shape = RoundedCornerShape(16.dp),
                            colors = OutlinedTextFieldDefaults.colors(focusedContainerColor = KdColors.Bg, unfocusedContainerColor = KdColors.Bg, focusedBorderColor = KdColors.Blue, unfocusedBorderColor = KdColors.Divider, focusedTextColor = KdColors.Text, unfocusedTextColor = KdColors.Text),
                            modifier = Modifier.fillMaxWidth(),
                        )
                        Spacer(Modifier.height(12.dp))
                        Button(
                            onClick = { jam.connect(create = true, roomCode = repo.newJamCode(), name = name.trim().ifEmpty { "Host" }) },
                            colors = ButtonDefaults.buttonColors(containerColor = KdColors.Blue),
                            shape = RoundedCornerShape(28.dp),
                            modifier = Modifier.fillMaxWidth().height(52.dp),
                        ) { Text("Host room", color = Color.White, fontSize = 16.sp, fontWeight = FontWeight.SemiBold) }
                    }
                }
                Spacer(Modifier.height(16.dp))
                Card(colors = CardDefaults.cardColors(containerColor = KdColors.Card), shape = RoundedCornerShape(20.dp), modifier = Modifier.fillMaxWidth()) {
                    Column(Modifier.padding(16.dp)) {
                        Text("Join a room", color = KdColors.Text, fontSize = 18.sp, fontWeight = FontWeight.Bold)
                        Spacer(Modifier.height(12.dp))
                        OutlinedTextField(
                            value = joinCode,
                            onValueChange = { joinCode = it.uppercase().filter { c -> c.isLetterOrDigit() }.take(6) },
                            label = { Text("Room code (6 letters)") }, singleLine = true,
                            shape = RoundedCornerShape(16.dp),
                            colors = OutlinedTextFieldDefaults.colors(focusedContainerColor = KdColors.Bg, unfocusedContainerColor = KdColors.Bg, focusedBorderColor = KdColors.Blue, unfocusedBorderColor = KdColors.Divider, focusedTextColor = KdColors.Text, unfocusedTextColor = KdColors.Text),
                            modifier = Modifier.fillMaxWidth(),
                        )
                        Spacer(Modifier.height(12.dp))
                        OutlinedTextField(
                            value = name, onValueChange = { name = it },
                            label = { Text("Your name") }, singleLine = true,
                            shape = RoundedCornerShape(16.dp),
                            colors = OutlinedTextFieldDefaults.colors(focusedContainerColor = KdColors.Bg, unfocusedContainerColor = KdColors.Bg, focusedBorderColor = KdColors.Blue, unfocusedBorderColor = KdColors.Divider, focusedTextColor = KdColors.Text, unfocusedTextColor = KdColors.Text),
                            modifier = Modifier.fillMaxWidth(),
                        )
                        Spacer(Modifier.height(12.dp))
                        Button(
                            onClick = {
                                val c = joinCode.trim().uppercase()
                                if (c.length != 6) actions.showMsg("Enter the 6-letter room code")
                                else jam.connect(create = false, roomCode = c, name = name.trim().ifEmpty { "Guest" })
                            },
                            colors = ButtonDefaults.buttonColors(containerColor = KdColors.Pink),
                            shape = RoundedCornerShape(28.dp),
                            modifier = Modifier.fillMaxWidth().height(52.dp),
                        ) { Text("Join room", color = Color.White, fontSize = 16.sp, fontWeight = FontWeight.SemiBold) }
                    }
                }
                Text("Works with KD Music on desktop too — same rooms, same chat.", color = KdColors.Dim, fontSize = 13.sp, modifier = Modifier.padding(top = 16.dp))
            }
        }
        return
    }

    Column(Modifier.fillMaxSize().padding(horizontal = 16.dp)) {
        Spacer(Modifier.height(16.dp))
        if (jam.isHost) {
            Text("Your room code", color = KdColors.Dim, fontSize = 13.sp)
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(
                    jam.code, color = KdColors.Sky, fontSize = 40.sp, fontWeight = FontWeight.Bold,
                    modifier = Modifier.weight(1f),
                )
                AssistChip(
                    onClick = { clipboard.setText(AnnotatedString(jam.code)); actions.showMsg("Code copied") },
                    label = { Text("Copy", color = KdColors.Text) },
                )
            }
            Text("Share it anywhere — up to 16 people can listen.", color = KdColors.Dim, fontSize = 13.sp)
        } else {
            Text("Room ${jam.code}", color = KdColors.Sky, fontSize = 26.sp, fontWeight = FontWeight.Bold)
            Text(
                if (jam.isGuest) "You're in — playback syncs from the host 👑" else "Connecting…",
                color = KdColors.Dim, fontSize = 14.sp,
            )
        }
        if (jam.status.isNotEmpty()) {
            Text(jam.status, color = KdColors.Sky, fontSize = 13.sp, modifier = Modifier.padding(top = 6.dp))
        }

        if (jam.isHost) {
            Spacer(Modifier.height(12.dp))
            Card(colors = CardDefaults.cardColors(containerColor = KdColors.Card), shape = RoundedCornerShape(16.dp), modifier = Modifier.fillMaxWidth()) {
                Column(Modifier.padding(14.dp)) {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Text("Guests can control playback", color = KdColors.Text, fontSize = 15.sp, modifier = Modifier.weight(1f))
                        Switch(
                            checked = jam.guestControl,
                            onCheckedChange = { jam.setGuestControl(it, jam.guestQueueAllowed) },
                            colors = SwitchDefaults.colors(checkedThumbColor = Color.White, checkedTrackColor = KdColors.Blue),
                        )
                    }
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Text("Guests can add songs", color = KdColors.Text, fontSize = 15.sp, modifier = Modifier.weight(1f))
                        Switch(
                            checked = jam.guestQueueAllowed,
                            onCheckedChange = { jam.setGuestControl(jam.guestControl, it) },
                            colors = SwitchDefaults.colors(checkedThumbColor = Color.White, checkedTrackColor = KdColors.Blue),
                        )
                    }
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Text("Songs per guest", color = KdColors.Text, fontSize = 15.sp, modifier = Modifier.weight(1f))
                        val capLabel = jam.guestCap?.toString() ?: "Unlimited"
                        AssistChip(
                            onClick = {
                                val options = listOf<Int?>(1, 2, 3, 5, 10, null)
                                val next = options[(options.indexOf(jam.guestCap) + 1).mod(options.size)]
                                jam.applyGuestCap(next)
                            },
                            label = { Text(capLabel, color = KdColors.Text) },
                        )
                    }
                }
            }
        }

        Text("People (${jam.members.size})", color = KdColors.Text, fontSize = 17.sp, fontWeight = FontWeight.Bold, modifier = Modifier.padding(top = 16.dp, bottom = 6.dp))
        LazyColumn(Modifier.fillMaxWidth().height(168.dp)) {
            items(jam.members, key = { it.id }) { member ->
                val isQueen = jam.roles[member.id] == "queen"
                val isKing = member.id == jam.hostId
                Row(
                    Modifier.fillMaxWidth().clip(RoundedCornerShape(14.dp)).background(KdColors.Card).padding(horizontal = 12.dp, vertical = 10.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Box(
                        Modifier.size(40.dp).clip(CircleShape).background(if (isQueen) KdColors.Pink else KdColors.CardLight),
                        contentAlignment = Alignment.Center,
                    ) {
                        Text(
                            member.name.trim().firstOrNull()?.uppercase() ?: "?",
                            color = if (isQueen) Color.White else KdColors.Text, fontSize = 16.sp, fontWeight = FontWeight.Bold,
                        )
                    }
                    Spacer(Modifier.width(10.dp))
                    Column(Modifier.weight(1f)) {
                        Text(member.name, color = KdColors.Text, fontSize = 15.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
                        when {
                            isKing -> Text("👑 King (host)", color = KdColors.Sky, fontSize = 12.sp)
                            isQueen -> Text("💗 Queen", color = KdColors.Pink, fontSize = 12.sp)
                        }
                    }
                    if (jam.isHost && member.id != jam.youId) {
                        TextButton(onClick = { jam.crown(member.id, queen = !isQueen) }) {
                            Text(if (isQueen) "Uncrown" else "💗 Crown Queen", color = if (isQueen) KdColors.Dim else KdColors.Pink, fontSize = 13.sp)
                        }
                    }
                }
                Spacer(Modifier.height(6.dp))
            }
        }

        Text("Room chat", color = KdColors.Text, fontSize = 17.sp, fontWeight = FontWeight.Bold, modifier = Modifier.padding(top = 10.dp, bottom = 6.dp))
        LazyColumn(state = chatListState, modifier = Modifier.weight(1f).fillMaxWidth()) {
            if (jam.chat.isEmpty()) {
                item { Text("Say hi to the room 👋", color = KdColors.Dim, fontSize = 14.sp) }
            }
            items(jam.chat, key = { it.id + it.ts }) { c ->
                val mine = c.from == jam.youId
                val queen = jam.roles[c.from] == "queen"
                Column(
                    Modifier.fillMaxWidth().padding(vertical = 3.dp),
                    horizontalAlignment = if (mine) Alignment.End else Alignment.Start,
                ) {
                    Text(
                        buildString {
                            append(c.name)
                            if (c.from == jam.hostId) append(" 👑")
                            if (queen) append(" 💗")
                        },
                        color = when { queen -> KdColors.Pink; c.from == jam.hostId -> KdColors.Sky; else -> KdColors.Dim },
                        fontSize = 12.sp,
                    )
                    Surface(
                        color = if (mine) KdColors.Blue else KdColors.Card,
                        shape = RoundedCornerShape(16.dp),
                    ) {
                        Text(c.text, color = if (mine) Color.White else KdColors.Text, fontSize = 14.sp, modifier = Modifier.padding(horizontal = 12.dp, vertical = 8.dp))
                    }
                }
            }
        }
        Row(Modifier.fillMaxWidth().padding(vertical = 10.dp), verticalAlignment = Alignment.CenterVertically) {
            OutlinedTextField(
                value = chatInput, onValueChange = { chatInput = it },
                placeholder = { Text("Message the room…", color = KdColors.Dim) },
                singleLine = true,
                shape = RoundedCornerShape(24.dp),
                colors = OutlinedTextFieldDefaults.colors(focusedContainerColor = KdColors.Card, unfocusedContainerColor = KdColors.Card, focusedBorderColor = KdColors.Blue, unfocusedBorderColor = Color.Transparent, focusedTextColor = KdColors.Text, unfocusedTextColor = KdColors.Text),
                modifier = Modifier.weight(1f),
            )
            Spacer(Modifier.width(8.dp))
            IconButton(
                onClick = { jam.sendChat(chatInput); chatInput = "" },
                modifier = Modifier.size(52.dp).clip(CircleShape).background(KdColors.Blue),
            ) {
                Icon(Icons.Filled.Send, contentDescription = "Send message", tint = Color.White)
            }
        }
        Row(Modifier.fillMaxWidth().padding(bottom = 12.dp), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            OutlinedButton(onClick = { jam.leave() }, modifier = Modifier.weight(1f).height(48.dp), shape = RoundedCornerShape(24.dp)) {
                Text("Leave", color = KdColors.Text)
            }
            if (jam.isHost) {
                Button(
                    onClick = { jam.endRoom() },
                    colors = ButtonDefaults.buttonColors(containerColor = KdColors.Pink),
                    modifier = Modifier.weight(1f).height(48.dp),
                    shape = RoundedCornerShape(24.dp),
                ) { Text("End room", color = Color.White) }
            }
        }
    }
}

// ---------------------------------------------------------------- player

@Composable
private fun MiniPlayer(engine: PlayerEngine, actions: Actions, onOpen: () -> Unit) {
    val t = engine.currentTrack() ?: return
    Surface(color = KdColors.Card, shadowElevation = 6.dp, modifier = Modifier.fillMaxWidth().padding(horizontal = 10.dp, vertical = 6.dp)) {
        Row(
            Modifier.clip(RoundedCornerShape(16.dp)).clickable { onOpen() }.padding(8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Artwork(t.thumb, Modifier.size(48.dp), corner = 24)
            Spacer(Modifier.width(10.dp))
            Column(Modifier.weight(1f)) {
                Text(t.title, color = KdColors.Text, fontSize = 15.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis)
                Text(if (engine.isLoading) "Loading…" else t.artistLine(), color = KdColors.Dim, fontSize = 13.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
            IconButton(onClick = { actions.toggle() }, Modifier.size(52.dp)) {
                Icon(
                    if (engine.isPlaying) Icons.Filled.Pause else Icons.Filled.PlayArrow,
                    contentDescription = if (engine.isPlaying) "Pause" else "Play",
                    tint = KdColors.Text, modifier = Modifier.size(32.dp),
                )
            }
            IconButton(onClick = { actions.next() }, Modifier.size(52.dp)) {
                Icon(Icons.Filled.SkipNext, contentDescription = "Next", tint = KdColors.Text, modifier = Modifier.size(30.dp))
            }
        }
    }
}

/** Trigon brand mark: gradient triangle outline with a center dot. */
@Composable
private fun TriangleMark(modifier: Modifier = Modifier) {
    Canvas(modifier) {
        val cx = size.width / 2f
        val pad = size.minDimension * 0.08f
        val top = Offset(cx, pad)
        val left = Offset(pad, size.height - pad)
        val right = Offset(size.width - pad, size.height - pad)
        val path = Path().apply {
            moveTo(top.x, top.y)
            lineTo(right.x, right.y)
            lineTo(left.x, left.y)
            close()
        }
        val brush = Brush.linearGradient(listOf(KdColors.Sky, KdColors.Pink), start = left, end = right)
        drawPath(path, brush, style = Stroke(width = 2.5.dp.toPx(), cap = StrokeCap.Round, join = StrokeJoin.Round))
        drawCircle(KdColors.Pink, radius = 2.5.dp.toPx(), center = Offset(cx, size.height * 0.62f))
    }
}

/** Player hero (Trigon concept): circular artwork disc centered in an
 *  iridescent triangle prism, sonar waveform bars behind it. */
@Composable
private fun PlayerHeroArtwork(thumb: String?) {
    BoxWithConstraints(Modifier.fillMaxWidth().aspectRatio(1.12f), contentAlignment = Alignment.Center) {
        val disc = minOf(maxWidth * 0.62f, 280.dp)
        var discScale by remember(thumb) { mutableStateOf(0.92f) }
        LaunchedEffect(thumb) { discScale = 1f }
        val settledScale by animateFloatAsState(
            targetValue = discScale,
            animationSpec = spring(dampingRatio = 0.72f, stiffness = 300f),
            label = "discSettle",
        )
        Canvas(Modifier.fillMaxSize()) {
            val cx = size.width / 2f
            val cy = size.height / 2f
            val bars = 25
            val maxBarH = size.height * 0.66f
            for (i in 0 until bars) {
                val fx = (i - (bars - 1) / 2f) / ((bars - 1) / 2f)
                val h = maxBarH * (0.18f + 0.82f * abs(sin(fx * 3.1f)) * (1f - abs(fx) * 0.55f))
                val x = cx + fx * size.width * 0.40f
                val col = if (fx < 0f) KdColors.Sky else KdColors.Pink
                drawLine(
                    col.copy(alpha = 0.28f),
                    Offset(x, cy - h / 2f),
                    Offset(x, cy + h / 2f),
                    strokeWidth = 3.dp.toPx(),
                    cap = StrokeCap.Round,
                )
            }
            val triW = size.width * 0.80f
            val triH = triW * 0.84f
            val top = Offset(cx, cy - triH / 2f)
            val left = Offset(cx - triW / 2f, cy + triH / 2f)
            val right = Offset(cx + triW / 2f, cy + triH / 2f)
            val path = Path().apply {
                moveTo(top.x, top.y)
                lineTo(right.x, right.y)
                lineTo(left.x, left.y)
                close()
            }
            val brush = Brush.linearGradient(
                listOf(KdColors.Sky, KdColors.Blue, KdColors.Pink),
                start = left,
                end = right,
            )
            drawPath(path, brush, alpha = 0.10f)
            drawPath(
                path,
                brush,
                style = Stroke(width = 3.dp.toPx(), cap = StrokeCap.Round, join = StrokeJoin.Round),
            )
        }
        Artwork(thumb, Modifier.size(disc).graphicsLayer { scaleX = settledScale; scaleY = settledScale }, corner = 140)
    }
}

@Composable
private fun PlayerSeekBar(
    positionMs: Long,
    durationMs: Long,
    onDrag: (Long?) -> Unit,
    onSeek: (Long) -> Unit,
) {
    val dur = max(1L, durationMs)
    val fraction = (positionMs.toFloat() / dur.toFloat()).coerceIn(0f, 1f)
    val currentDur by rememberUpdatedState(dur)
    val currentOnDrag by rememberUpdatedState(onDrag)
    val currentOnSeek by rememberUpdatedState(onSeek)
    var draggingMs by remember { mutableStateOf<Long?>(null) }

    fun xToMs(x: Float, widthPx: Int, thumbR: Float): Long {
        val usable = (widthPx - 2f * thumbR).coerceAtLeast(1f)
        val f = ((x - thumbR) / usable).coerceIn(0f, 1f)
        return (f * currentDur).toLong()
    }

    Canvas(
        modifier = Modifier
            .fillMaxWidth()
            .height(36.dp)
            .semantics {
                contentDescription = "Seek"
                progressBarRangeInfo = ProgressBarRangeInfo(fraction, 0f..1f)
            }
            .pointerInput(Unit) {
                val thumbR = 7.dp.toPx()
                detectTapGestures { offset ->
                    val ms = xToMs(offset.x, size.width, thumbR)
                    currentOnDrag(null)
                    currentOnSeek(ms)
                }
            }
            .pointerInput(Unit) {
                val thumbR = 7.dp.toPx()
                detectHorizontalDragGestures(
                    onDragStart = { offset ->
                        val ms = xToMs(offset.x, size.width, thumbR)
                        draggingMs = ms
                        currentOnDrag(ms)
                    },
                    onHorizontalDrag = { change, _ ->
                        change.consume()
                        val ms = xToMs(change.position.x, size.width, thumbR)
                        draggingMs = ms
                        currentOnDrag(ms)
                    },
                    onDragEnd = {
                        draggingMs?.let { currentOnSeek(it) }
                        draggingMs = null
                        currentOnDrag(null)
                    },
                    onDragCancel = {
                        draggingMs = null
                        currentOnDrag(null)
                    },
                )
            },
    ) {
        val thumbR = 7.dp.toPx()
        val trackStroke = 4.dp.toPx()
        val cy = size.height / 2f
        val startX = thumbR
        val endX = (size.width - thumbR).coerceAtLeast(startX)
        val thumbX = startX + fraction * (endX - startX)
        drawLine(
            color = KdColors.CardLight,
            start = Offset(startX, cy),
            end = Offset(endX, cy),
            strokeWidth = trackStroke,
            cap = StrokeCap.Round,
        )
        if (thumbX > startX) {
            drawLine(
                color = KdColors.Sky,
                start = Offset(startX, cy),
                end = Offset(thumbX, cy),
                strokeWidth = trackStroke,
                cap = StrokeCap.Round,
            )
        }
        drawCircle(
            color = Color.White,
            radius = thumbR,
            center = Offset(thumbX, cy),
        )
        drawCircle(
            color = KdColors.Text.copy(alpha = 0.28f),
            radius = thumbR,
            center = Offset(thumbX, cy),
            style = Stroke(width = 1.5.dp.toPx()),
        )
    }
}

@Composable
private fun PlayerScreen(repo: CoreRepo, engine: PlayerEngine, jam: JamController, actions: Actions) {
    val track = engine.currentTrack()
    var showLyrics by remember { mutableStateOf(false) }
    var showSleep by remember { mutableStateOf(false) }
    var lyrics by remember { mutableStateOf<List<LyricLine>>(emptyList()) }
    var lyricsLoading by remember { mutableStateOf(false) }
    var lyricsLoadedForId by remember { mutableStateOf<String?>(null) }
    var dragPos by remember { mutableStateOf<Long?>(null) }
    val listState = rememberLazyListState()
    var followLyrics by remember { mutableStateOf(true) }
    var resumeFollowJob by remember { mutableStateOf<Job?>(null) }
    val followOffsetPx = with(LocalDensity.current) { (-160).dp.roundToPx() }

    LaunchedEffect(track?.id, showLyrics) {
        val t = track ?: return@LaunchedEffect
        if (lyricsLoadedForId != t.id) {
            lyrics = emptyList()
        }
        if (showLyrics && lyricsLoadedForId != t.id) {
            lyricsLoading = true
            try {
                val fetched = runCatching { repo.fetchLyrics(t) }.getOrDefault(emptyList())
                lyrics = fetched
                lyricsLoadedForId = t.id
            } finally {
                lyricsLoading = false
            }
        }
    }
    val posSec = engine.positionMs / 1000f
    var activeLyric = -1
    if (showLyrics) {
        for ((i, line) in lyrics.withIndex()) {
            val lt = line.t
            if (lt != null && lt <= posSec) activeLyric = i
        }
    }

    // Lyrics auto-follow (desktop behavior): keep the active line in view.
    // A manual scroll pauses following for 8s; a track change re-enables it.
    LaunchedEffect(track?.id) { followLyrics = true }
    LaunchedEffect(listState) {
        val collectScope = this
        listState.interactionSource.interactions.collect(object : FlowCollector<Interaction> {
            override suspend fun emit(value: Interaction) {
                when (value) {
                    is DragInteraction.Start -> {
                        followLyrics = false
                        resumeFollowJob?.cancel()
                    }
                    is DragInteraction.Stop, is DragInteraction.Cancel -> {
                        resumeFollowJob?.cancel()
                        resumeFollowJob = collectScope.launch {
                            delay(8_000)
                            followLyrics = true
                        }
                    }
                    else -> Unit
                }
            }
        })
    }
    LaunchedEffect(showLyrics, activeLyric, followLyrics) {
        if (!showLyrics || !followLyrics) return@LaunchedEffect
        when {
            activeLyric >= 0 && lyrics.isNotEmpty() && !lyricsLoading ->
                // Item 0 is the player header, 1 the "Lyrics" title, so
                // lyric i sits at list index i + 2 (when lyrics are shown).
                listState.animateScrollToItem(activeLyric + 2, followOffsetPx)
            activeLyric < 0 -> listState.animateScrollToItem(1)
        }
    }

    if (track == null) {
        Box(Modifier.fillMaxSize().padding(24.dp), contentAlignment = Alignment.Center) {
            Column(horizontalAlignment = Alignment.CenterHorizontally) {
                TriangleMark(Modifier.size(76.dp))
                Text("Nothing playing yet", color = KdColors.Text, fontSize = 20.sp, fontWeight = FontWeight.Bold, modifier = Modifier.padding(top = 16.dp))
                Text("Pick a song from Home or Search and it lands here.", color = KdColors.Dim, fontSize = 14.sp, textAlign = TextAlign.Center, modifier = Modifier.padding(top = 6.dp))
            }
        }
        return
    }

    val duration = max(1L, engine.durationMs)
    val pos = (dragPos ?: engine.positionMs).coerceIn(0L, duration)

    LazyColumn(
        state = listState,
        modifier = Modifier.fillMaxSize().background(
            Brush.verticalGradient(
                colors = listOf(KdColors.Pink.copy(alpha = 0.10f), KdColors.Sky.copy(alpha = 0.06f), Color.Transparent),
                startY = 0f,
                endY = 1000f,
            )
        ),
        contentPadding = PaddingValues(start = 20.dp, end = 20.dp, top = 16.dp, bottom = 32.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        item {
            PlayerHeroArtwork(track.thumb)
            Spacer(Modifier.height(18.dp))
            Text(track.title, color = KdColors.Text, fontSize = 24.sp, fontWeight = FontWeight.Bold, textAlign = TextAlign.Center, maxLines = 2, overflow = TextOverflow.Ellipsis)
            val linkedArtist = track.artists.indices.firstOrNull { track.artistIds.getOrNull(it)?.isNotEmpty() == true }
            Text(
                track.artistLine(), color = KdColors.Dim, fontSize = 16.sp, textAlign = TextAlign.Center,
                maxLines = 1, overflow = TextOverflow.Ellipsis,
                modifier = Modifier.padding(top = 4.dp).then(
                    if (linkedArtist != null) Modifier.clickable {
                        actions.openCard(Card(track.artists[linkedArtist], "", track.artistIds[linkedArtist], null))
                    } else Modifier
                ),
            )
            if (jam.isGuest) {
                Text("🎧 Following the Jam host", color = KdColors.Pink, fontSize = 13.sp, modifier = Modifier.padding(top = 6.dp))
            }
            if (engine.error != null) {
                Text(engine.error!!, color = KdColors.Pink, fontSize = 13.sp, textAlign = TextAlign.Center, modifier = Modifier.padding(top = 8.dp))
            }
            Spacer(Modifier.height(16.dp))
            Row(
                Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceEvenly,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                IconButton(
                    onClick = { engine.shuffle = !engine.shuffle },
                    modifier = Modifier.size(52.dp).semantics { contentDescription = "Shuffle" },
                ) {
                    Icon(Icons.Filled.Shuffle, contentDescription = "Shuffle", tint = if (engine.shuffle) KdColors.Pink else KdColors.Dim, modifier = Modifier.size(26.dp))
                }
                IconButton(onClick = { actions.prev() }, modifier = Modifier.size(60.dp)) {
                    Icon(Icons.Filled.SkipPrevious, contentDescription = "Previous", tint = KdColors.Text, modifier = Modifier.size(36.dp))
                }
                Box(
                    Modifier.size(76.dp).shadow(10.dp, RoundedCornerShape(24.dp)).clip(RoundedCornerShape(24.dp)).background(KdColors.Card).clickable { actions.toggle() }
                        .semantics { contentDescription = if (engine.isPlaying) "Pause" else "Play" },
                    contentAlignment = Alignment.Center,
                ) {
                    AnimatedContent(
                        targetState = when {
                            engine.isLoading -> "loading"
                            engine.isPlaying -> "pause"
                            else -> "play"
                        },
                        transitionSpec = { fadeIn() togetherWith fadeOut() },
                        label = "transportGlyph",
                    ) { glyph ->
                        when (glyph) {
                            "loading" -> CircularProgressIndicator(color = KdColors.Blue, modifier = Modifier.size(34.dp))
                            "pause" -> Row(horizontalArrangement = Arrangement.spacedBy(7.dp), verticalAlignment = Alignment.CenterVertically) {
                                Box(Modifier.size(width = 7.dp, height = 26.dp).clip(RoundedCornerShape(2.dp)).background(KdColors.Text))
                                Box(Modifier.size(width = 7.dp, height = 26.dp).clip(RoundedCornerShape(2.dp)).background(KdColors.Text))
                            }
                            else -> Icon(
                                Icons.Filled.PlayArrow,
                                contentDescription = null,
                                tint = KdColors.Text,
                                modifier = Modifier.size(44.dp),
                            )
                        }
                    }
                }
                IconButton(onClick = { actions.next() }, modifier = Modifier.size(60.dp)) {
                    Icon(Icons.Filled.SkipNext, contentDescription = "Next", tint = KdColors.Text, modifier = Modifier.size(36.dp))
                }
                IconButton(
                    onClick = { engine.repeatMode = (engine.repeatMode + 1) % 3 },
                    modifier = Modifier.size(52.dp),
                ) {
                    Icon(
                        if (engine.repeatMode == 2) Icons.Filled.RepeatOne else Icons.Filled.Repeat,
                        contentDescription = "Repeat",
                        tint = if (engine.repeatMode > 0) KdColors.Pink else KdColors.Dim,
                        modifier = Modifier.size(26.dp),
                    )
                }
            }
            Spacer(Modifier.height(14.dp))
            PlayerSeekBar(
                positionMs = pos,
                durationMs = duration,
                onDrag = { dragPos = it },
                onSeek = { actions.seek(it) },
            )
            Row(Modifier.fillMaxWidth()) {
                Text(fmtMs(pos), color = KdColors.Dim, fontSize = 13.sp, modifier = Modifier.weight(1f))
                Text(fmtMs(duration), color = KdColors.Dim, fontSize = 13.sp)
            }
            Spacer(Modifier.height(12.dp))
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                AssistChip(
                    onClick = { engine.cycleSpeed(); actions.showMsg("Speed ${engine.speed}×") },
                    label = { Text("${engine.speed}× speed", color = KdColors.Text) },
                )
                AssistChip(
                    onClick = { showSleep = true },
                    label = { Text(if (engine.sleepMinutes > 0) "🌙 ${engine.sleepMinutes}m" else "🌙 Sleep", color = KdColors.Text) },
                )
                FilterChip(
                    selected = showLyrics,
                    onClick = { showLyrics = !showLyrics },
                    label = { Text("Lyrics") },
                    colors = FilterChipDefaults.filterChipColors(containerColor = KdColors.Card, selectedContainerColor = KdColors.Blue, labelColor = KdColors.Text, selectedLabelColor = Color.White),
                )
                FilterChip(
                    selected = engine.loopB != null,
                    onClick = { actions.showMsg(engine.cycleABLoop()) },
                    label = { Text(if (engine.loopB != null) "A–B on" else "A–B") },
                    colors = FilterChipDefaults.filterChipColors(containerColor = KdColors.Card, selectedContainerColor = KdColors.Blue, labelColor = KdColors.Text, selectedLabelColor = Color.White),
                )
            }
        }

        if (showLyrics) {
            item {
                Spacer(Modifier.height(18.dp))
                Text("Lyrics", color = KdColors.Text, fontSize = 18.sp, fontWeight = FontWeight.Bold, modifier = Modifier.fillMaxWidth())
                Spacer(Modifier.height(8.dp))
            }
            if (lyricsLoading) {
                item {
                    Text("Loading lyrics…", color = KdColors.Dim, fontSize = 14.sp)
                }
            } else if (lyrics.isEmpty()) {
                item {
                    Text("No lyrics found for this song.", color = KdColors.Dim, fontSize = 14.sp)
                }
            } else {
                itemsIndexed(lyrics, key = { i, _ -> i }) { i, line ->
                    val isActive = i == activeLyric
                    Text(
                        line.text.ifEmpty { "♪" },
                        color = when {
                            isActive -> KdColors.Text
                            line.t != null -> KdColors.Dim
                            else -> KdColors.Faint
                        },
                        fontSize = if (isActive) 19.sp else 16.sp,
                        fontWeight = if (isActive) FontWeight.Bold else FontWeight.Normal,
                        modifier = Modifier.fillMaxWidth().padding(vertical = 6.dp),
                    )
                }
            }
        }

        item {
            Spacer(Modifier.height(22.dp))
            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                Text("Queue", color = KdColors.Text, fontSize = 18.sp, fontWeight = FontWeight.Bold, modifier = Modifier.weight(1f))
                Text("${engine.queue.size} songs", color = KdColors.Dim, fontSize = 13.sp)
            }
        }
        itemsIndexed(engine.queue, key = { i, t -> "$i-${t.id}" }) { idx, t ->
            val isCurrent = idx == engine.index
            TrackRow(
                t, actions,
                isCurrent = isCurrent,
                subtitleExtra = if (jam.active) jam.byByVid[t.id] else null,
                trailing = if (!jam.isGuest) {
                    {
                        IconButton(
                            onClick = { engine.removeFromQueue(idx) },
                            Modifier.size(48.dp),
                        ) {
                            Icon(Icons.Filled.Close, contentDescription = "Remove from queue", tint = KdColors.Dim)
                        }
                    }
                } else null,
            ) { actions.jump(idx) }
        }
    }

    if (showSleep) {
        androidx.compose.material3.AlertDialog(
            onDismissRequest = { showSleep = false },
            containerColor = KdColors.Card,
            title = { Text("Sleep timer", color = KdColors.Text) },
            text = {
                Column {
                    for (m in listOf(0, 15, 30, 45, 60)) {
                        TextButton(onClick = {
                            engine.setSleepTimer(m)
                            showSleep = false
                            actions.showMsg(if (m > 0) "Sleep timer: $m minutes" else "Sleep timer off")
                        }) {
                            Text(if (m == 0) "Off" else "$m minutes", color = if (engine.sleepMinutes == m || (m == 0 && engine.sleepMinutes < 0)) KdColors.Sky else KdColors.Text)
                        }
                    }
                }
            },
            confirmButton = {
                TextButton(onClick = { showSleep = false }) { Text("Close", color = KdColors.Sky) }
            },
        )
    }
}
