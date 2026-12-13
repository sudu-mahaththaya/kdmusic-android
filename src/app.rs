//! KD Music mobile UI — design inspired by Morphe (morpheapp) and
//! Now in Android: dark teal-accented Material-style surfaces, bottom
//! navigation bar, mini-player, dedicated Now Playing screen, card-based
//! home, chip search, and friendly loading/empty/error states. All in egui
//! (no Compose/CE here — ideas, not code, were taken). Backend-thread shape
//! follows upstream ytm-rs (`backend.rs` Req/Resp channels).

use std::collections::HashMap;
use std::time::Duration;

use crossbeam_channel::{Receiver, Sender, unbounded};
use eframe::egui;

use crate::core::{Card, Client, Track};
use crate::player::PlayerHandle;

const SPEEDS: [f32; 5] = [0.75, 1.0, 1.25, 1.5, 2.0];

// ------------------------------------------------------------- design tokens
const ACCENT: egui::Color32 = egui::Color32::from_rgb(0x1E, 0xE5, 0xAA); // Morphe teal
const ACCENT_DARK: egui::Color32 = egui::Color32::from_rgb(0x0B, 0x3D, 0x32);
const CARD_FILL: egui::Color32 = egui::Color32::from_rgb(0x17, 0x1D, 0x24);
const SUBTEXT: egui::Color32 = egui::Color32::from_rgb(0x9A, 0xA7, 0xB4);
/// Android NativeActivity lays out edge-to-edge (under status bar/camera
/// punch-hole and the gesture pill); desktop dev keeps a small inset.
const TOP_PAD: f32 = if cfg!(target_os = "android") { 52.0 } else { 10.0 };
const BOTTOM_PAD: f32 = if cfg!(target_os = "android") { 18.0 } else { 4.0 };

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SearchKind { Songs, Albums, Playlists, Artists }

impl SearchKind {
    fn params(self) -> &'static str {
        match self {
            SearchKind::Songs => crate::core::SONGS_PARAMS,
            SearchKind::Albums => crate::core::ALBUMS_PARAMS,
            SearchKind::Playlists => crate::core::PLAYLISTS_PARAMS,
            SearchKind::Artists => crate::core::ARTISTS_PARAMS,
        }
    }
    fn label(self) -> &'static str {
        match self { SearchKind::Songs => "Songs", SearchKind::Albums => "Albums", SearchKind::Playlists => "Playlists", SearchKind::Artists => "Artists" }
    }
}

#[derive(Clone, PartialEq)]
pub enum Req {
    Home,
    Search(String, SearchKind),
    Playlist(String),
    Radio(String),
    Lyrics(Track),
    Moods,
    Mood(String, String),
    Download(Track),
    DeleteDownload(String),
    DownloadsList,
}

pub enum Resp {
    Tracks(Vec<Track>),
    Cards(Vec<Card>),
    SearchCards(Vec<Card>),
    MoodCards(String, Vec<Card>),
    RadioTracks(Vec<Track>),
    Lyrics(String, Vec<(Option<f32>, String)>),
    Moods(Vec<(String, Vec<(String, String)>)>),
    DownloadProgress(String, f32),
    Downloaded(Track),
    Downloads(Vec<Track>),
    StreamReady(usize, rodio::Decoder<crate::streaming::RangedSource>),
    /// (queue index, fraction 0..1; >1.0 = indeterminate)
    Progress(usize, f32),
    Error(String),
}

fn spawn_backend(tx: Sender<Resp>, rx: Receiver<Req>) {
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().expect("tokio runtime");
        rt.block_on(async move {
            let client = Client::new();
            while let Ok(req) = rx.recv() {
                match req {
                    Req::Home => match client.home().await {
                        Ok((t, cards)) => {
                            let _ = tx.send(Resp::Cards(cards));
                            let _ = tx.send(Resp::Tracks(t));
                        }
                        Err(e) => { let _ = tx.send(Resp::Error(format!("Home: {e:#}"))); }
                    },
                    Req::Playlist(id) => match client.playlist_tracks(&id).await {
                        Ok(t) => { let _ = tx.send(Resp::Tracks(t)); }
                        Err(e) => { let _ = tx.send(Resp::Error(format!("Playlist: {e:#}"))); }
                    },
                    Req::Search(q, kind) => {
                        if kind == SearchKind::Songs {
                            match client.search_songs(&q).await {
                                Ok(t) => { let _ = tx.send(Resp::Tracks(t)); }
                                Err(e) => { let _ = tx.send(Resp::Error(format!("Search: {e:#}"))); }
                            }
                        } else {
                            match client.search_filter(&q, kind.params()).await {
                                Ok(v) => { let _ = tx.send(Resp::SearchCards(crate::core::search_cards(&v))); }
                                Err(e) => { let _ = tx.send(Resp::Error(format!("Search: {e:#}"))); }
                            }
                        }
                    }
                    Req::Radio(id) => match client.radio_tracks(&id).await {
                        Ok(t) => { let _ = tx.send(Resp::RadioTracks(t)); }
                        Err(e) => { let _ = tx.send(Resp::Error(format!("Radio: {e:#}"))); }
                    },
                    Req::Lyrics(track) => {
                        let id = track.id.clone();
                        match client.lyrics(&track).await {
                            Ok(lines) => { let _ = tx.send(Resp::Lyrics(id, lines)); }
                            Err(e) => { let _ = tx.send(Resp::Error(format!("Lyrics: {e:#}"))); }
                        }
                    }
                    Req::Moods => match client.moods().await {
                        Ok(m) => { let _ = tx.send(Resp::Moods(m)); }
                        Err(e) => { let _ = tx.send(Resp::Error(format!("Explore: {e:#}"))); }
                    },
                    Req::Mood(params, title) => match client.mood_cards(&params).await {
                        Ok(c) => { let _ = tx.send(Resp::MoodCards(title, c)); }
                        Err(e) => { let _ = tx.send(Resp::Error(format!("Explore: {e:#}"))); }
                    },
                    Req::Download(track) => {
                        let id = track.id.clone();
                        let txp = tx.clone();
                        let result = async {
                            let stream = client.aac_stream(&id).await?;
                            let bytes = client.fetch_stream_progress(&stream, |done, total| {
                                let _ = txp.send(Resp::DownloadProgress(id.clone(), done as f32 / total.max(1) as f32));
                            }).await?;
                            crate::core::store_download(&track, &bytes)?;
                            anyhow::Ok(())
                        }.await;
                        match result {
                            Ok(()) => {
                                let _ = tx.send(Resp::Downloaded(track));
                                let _ = tx.send(Resp::Downloads(crate::core::list_downloads()));
                            }
                            Err(e) => { let _ = tx.send(Resp::Error(format!("Download: {e:#}"))); }
                        }
                    }
                    Req::DeleteDownload(id) => {
                        crate::core::remove_download(&id);
                        let _ = tx.send(Resp::Downloads(crate::core::list_downloads()));
                    }
                    Req::DownloadsList => {
                        let _ = tx.send(Resp::Downloads(crate::core::list_downloads()));
                    }
                }
            }
        });
    });
}

pub enum PlayReq { Resolve(Track, usize) }

fn spawn_player_backend(tx: Sender<Resp>, rx: Receiver<PlayReq>) {
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().expect("tokio runtime");
        rt.block_on(async move {
            let client = Client::new();
            while let Ok(PlayReq::Resolve(track, idx)) = rx.recv() {
                let id = track.id.clone();
                let stream = match client.aac_stream(&id).await {
                    Ok(s) => s,
                    Err(e) => { let _ = tx.send(Resp::Error(format!("Play: {e:#}"))); continue; }
                };
                // Build the decoder (probes header + moov via range fetches)
                // off-loop; first sound follows within a couple of ranges.
                let built = tokio::task::spawn_blocking(move || {
                    crate::streaming::build_decoder(stream.url, stream.size)
                }).await;
                match built {
                    Ok(Ok(dec)) => { let _ = tx.send(Resp::StreamReady(idx, dec)); }
                    Ok(Err(e)) => { let _ = tx.send(Resp::Error(format!("Play: {e}"))); }
                    Err(e) => { let _ = tx.send(Resp::Error(format!("Play task: {e}"))); }
                }
            }
        });
    });
}

thread_local! {
    static PENDING: std::cell::RefCell<Vec<(String, Receiver<Vec<u8>>)>> = const { std::cell::RefCell::new(Vec::new()) };
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab { Home, Search, Downloads, Jam, Player }

#[derive(Clone, Copy, PartialEq, Eq)]
enum Repeat { Off, All, One }

/// What a tap on a song row asked for.
#[derive(Clone, Copy, PartialEq, Eq)]
enum RowAct { None, Play, Menu, Remove }

pub struct App {
    req_tx: Sender<Req>,
    play_tx: Sender<PlayReq>,
    resp_rx: Receiver<Resp>,
    tracks: Vec<Track>,
    cards: Vec<Card>,
    thumbs: HashMap<String, Option<egui::TextureHandle>>,
    query: String,
    tab: Tab,
    loading: bool,
    buffering: Option<(usize, f32)>,
    error: Option<String>,
    last_req: Option<Req>,
    // Playback snapshot (independent of the browse list — fixes queue bugs
    // when searching/loading while something plays).
    queue: Vec<Track>,
    qpos: Option<usize>,
    now: Option<Track>,
    stream_dur: Option<Duration>,
    pending_pause: bool,
    player: PlayerHandle,
    volume: f32,
    seek_drag: Option<f32>,
    was_playing: bool,
    // v0.3 features
    search_kind: SearchKind,
    searched: bool,
    search_cards: Vec<Card>,
    cards_title: Option<String>,
    moods: Vec<(String, Vec<(String, String)>)>,
    menu_track: Option<Track>,
    repeat: Repeat,
    shuffle: bool,
    show_lyrics: bool,
    lyrics_for: Option<String>,
    lyrics: Vec<(Option<f32>, String)>,
    lyrics_loading: bool,
    lyrics_cursor: Option<usize>,
    downloads: Vec<Track>,
    downloading: HashMap<String, f32>,
    sleep_until: Option<std::time::Instant>,
    speed_idx: usize,
    #[allow(dead_code)] // read only on Android (media service IPC)
    media_sig: String,
    #[allow(dead_code)]
    media_cmd_seen: u64,
    // Listen Together (Jam)
    jam: Option<crate::jam::Jam>,
    jam_am_host: bool,
    jam_you: String,
    jam_host_id: String,
    jam_members: Vec<crate::jam::Member>,
    jam_roles: HashMap<String, String>,
    jam_control: bool,
    jam_queue_ok: bool,
    jam_status: String,
    jam_name: String,
    jam_code_input: String,
    jam_chat: Vec<crate::jam::ChatMessage>,
    jam_chat_input: String,
    jam_unread: usize,
    jam_entries: Vec<Option<crate::jam::QueueEntry>>,
    jam_entry_vids: Vec<String>,
    jam_cap: Option<u32>,
    jam_sig: String,
    jam_tick_at: std::time::Instant,
    jam_pending_seek: Option<Duration>,
}

fn fmt_dur(secs: f32) -> String {
    let s = secs.max(0.0) as u64;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, (s % 3600) / 60, s % 60) }
    else { format!("{}:{:02}", s / 60, s % 60) }
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let mut visuals = egui::Visuals::dark();
        visuals.panel_fill = egui::Color32::from_rgb(0x0B, 0x0F, 0x14);
        visuals.widgets.noninteractive.bg_fill = egui::Color32::from_rgb(0x0B, 0x0F, 0x14);
        visuals.selection.bg_fill = ACCENT_DARK;
        visuals.hyperlink_color = ACCENT;
        cc.egui_ctx.set_visuals(visuals);

        let (req_tx, req_rx) = unbounded::<Req>();
        let (play_tx, play_rx) = unbounded::<PlayReq>();
        let (resp_tx, resp_rx) = unbounded::<Resp>();
        spawn_backend(resp_tx.clone(), req_rx);
        spawn_player_backend(resp_tx, play_rx);
        let player = PlayerHandle::new();
        let mut app = Self {
            req_tx, play_tx, resp_rx,
            tracks: Vec::new(), cards: Vec::new(), thumbs: HashMap::new(),
            query: String::new(), tab: Tab::Home,
            loading: true, buffering: None, error: None, last_req: Some(Req::Home),
            queue: Vec::new(), qpos: None, now: None, stream_dur: None, pending_pause: false,
            player, volume: 0.8, seek_drag: None, was_playing: false,
            search_kind: SearchKind::Songs, searched: false, search_cards: Vec::new(),
            cards_title: None, moods: Vec::new(), menu_track: None,
            repeat: Repeat::Off, shuffle: false,
            show_lyrics: false, lyrics_for: None, lyrics: Vec::new(), lyrics_loading: false, lyrics_cursor: None,
            downloads: Vec::new(), downloading: HashMap::new(),
            sleep_until: None, speed_idx: 1, media_sig: String::new(), media_cmd_seen: 0,
            jam: None, jam_am_host: false, jam_you: String::new(), jam_host_id: String::new(),
            jam_members: Vec::new(), jam_roles: HashMap::new(), jam_control: false, jam_queue_ok: true,
            jam_status: String::new(), jam_name: "KD Music Android".to_owned(), jam_code_input: String::new(),
            jam_chat: Vec::new(), jam_chat_input: String::new(), jam_unread: 0,
            jam_entries: Vec::new(), jam_entry_vids: Vec::new(), jam_cap: Some(5),
            jam_sig: String::new(), jam_tick_at: std::time::Instant::now(), jam_pending_seek: None,
        };
        if let Some(f) = &app.player.failed { app.error = Some(f.clone()); }
        let _ = app.req_tx.send(Req::Home);
        let _ = app.req_tx.send(Req::Moods);
        let _ = app.req_tx.send(Req::DownloadsList);
        app
    }

    fn send_req(&mut self, req: Req) {
        self.loading = true;
        self.error = None;
        self.last_req = Some(req.clone());
        let _ = self.req_tx.send(req);
    }

    fn send_search(&mut self, q: String) {
        let q = q.trim().to_owned();
        if q.is_empty() { return; }
        self.tab = Tab::Search;
        self.query = q.clone();
        self.searched = true;
        self.search_cards.clear();
        let kind = self.search_kind;
        self.send_req(Req::Search(q, kind));
    }

    /// Insert after the current track (or start the queue with it).
    fn play_next(&mut self, track: Track) {
        match self.qpos {
            Some(p) if self.now.is_some() => self.queue.insert(p + 1, track),
            _ => { self.queue = vec![track.clone()]; self.play_queue(0, track); }
        }
        self.menu_track = None;
    }

    /// Append to the queue; with nothing queued, park it as the current
    /// (paused, unstarted) track so ▶ in the player starts it.
    fn add_to_queue(&mut self, track: Track) {
        if self.now.is_none() {
            self.queue = vec![track.clone()];
            self.qpos = Some(0);
            self.now = Some(track);
            self.stream_dur = None;
        } else {
            self.queue.push(track);
        }
        self.menu_track = None;
    }

    fn start_radio(&mut self, track: Track) {
        self.menu_track = None;
        let _ = self.req_tx.send(Req::Radio(track.id));
    }

    /// Tap a row in the browse list: snapshot it as the queue and play.
    fn play_from_list(&mut self, idx: usize) {
        if let Some(t) = self.tracks.get(idx).cloned() {
            self.queue = self.tracks.clone();
            self.play_queue(idx, t);
        }
    }

    fn play_queue(&mut self, idx: usize, track: Track) {
        self.stream_dur = None;
        self.pending_pause = false;
        self.lyrics_for = None;
        self.lyrics.clear();
        self.lyrics_loading = false;
        self.lyrics_cursor = None;
        self.qpos = Some(idx);
        self.now = Some(track.clone());
        self.buffering = Some((idx, 2.0));
        self.was_playing = true;
        self.error = None;
        let _ = self.play_tx.send(PlayReq::Resolve(track, idx));
    }

    /// Play/pause tap: while buffering, arm a pause that applies the
    /// moment the stream starts (otherwise the tap was silently lost).
    /// With a parked (queued but unstarted) track, ▶ starts it.
    fn toggle_pause(&mut self) {
        if self.jam_is_guest() {
            if self.jam_control {
                if let Some(j) = &self.jam { j.request(crate::jam::Cmd::Toggle); }
            }
            return;
        }
        if self.buffering.is_some() {
            self.pending_pause = !self.pending_pause;
        } else if self.now.is_some() && self.player.finished() && !self.player.is_paused() {
            if let Some(p) = self.qpos
                && let Some(t) = self.queue.get(p).cloned() {
                    self.play_queue(p, t);
                }
        } else {
            self.player.toggle();
        }
    }

    fn shuffle_pick(&self) -> Option<usize> {
        let n = self.queue.len();
        let p = self.qpos?;
        if n < 2 { return None; }
        let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)
            .map(|d| (d.as_secs() as usize) ^ d.subsec_nanos() as usize).unwrap_or(0);
        let mut i = seed % (n - 1);
        if i >= p { i += 1; }
        Some(i)
    }

    /// Advance the queue. Manual next respects shuffle/repeat-all wrap;
    /// auto-advance at track end also honors repeat-one.
    fn advance(&mut self, manual: bool) {
        let Some(p) = self.qpos else { return };
        if !manual && self.repeat == Repeat::One {
            if let Some(t) = self.queue.get(p).cloned() { self.play_queue(p, t); }
            return;
        }
        if self.shuffle
            && let Some(i) = self.shuffle_pick()
            && let Some(t) = self.queue.get(i).cloned() {
                self.play_queue(i, t);
                return;
            }
        if p + 1 < self.queue.len() {
            let t = self.queue[p + 1].clone();
            self.play_queue(p + 1, t);
        } else if self.repeat == Repeat::All && !self.queue.is_empty() {
            let t = self.queue[0].clone();
            self.play_queue(0, t);
        }
    }

    fn play_icon(&self) -> &'static str {
        let parked = self.now.is_some() && self.buffering.is_none() && self.player.finished() && !self.player.is_paused();
        if self.pending_pause || parked || (self.buffering.is_none() && self.player.is_paused()) { "▶" } else { "⏸" }
    }

    fn next(&mut self) {
        if self.jam_is_guest() {
            if self.jam_control {
                if let Some(j) = &self.jam { j.request(crate::jam::Cmd::Skip); }
            }
            return;
        }
        self.advance(true);
    }

    fn prev(&mut self) {
        if self.jam_is_guest() {
            if self.jam_control {
                let pos_ms = self.player.pos().as_millis() as u64;
                let cmd = if self.buffering.is_none() && pos_ms > 3000 { crate::jam::Cmd::Seek { pos: 0 } } else { crate::jam::Cmd::Prev };
                if let Some(j) = &self.jam { j.request(cmd); }
            }
            return;
        }
        // Past 3s in, prev restarts the song (standard behaviour).
        if self.buffering.is_none() && self.player.pos() > Duration::from_secs(3) {
            self.player.seek(Duration::ZERO);
            return;
        }
        if let Some(p) = self.qpos.filter(|&p| p > 0)
            && let Some(t) = self.queue.get(p - 1).cloned() { self.play_queue(p - 1, t); }
    }

    fn remove_from_queue(&mut self, idx: usize) {
        if idx >= self.queue.len() { return; }
        self.queue.remove(idx);
        if let Some(p) = self.qpos {
            if idx < p { self.qpos = Some(p - 1); }
            else if idx == p {
                // Current removed (not offered in UI, but stay safe).
                self.qpos = None; self.now = None; self.player.stop(); self.was_playing = false;
            }
        }
    }

    fn poll(&mut self, ctx: &egui::Context) {
        while let Ok(resp) = self.resp_rx.try_recv() {
            match resp {
                Resp::Tracks(t) => { self.tracks = t; self.loading = false; }
                Resp::Cards(c) => { self.cards = c; self.cards_title = None; }
                Resp::SearchCards(c) => { self.search_cards = c; self.loading = false; }
                Resp::MoodCards(title, c) => { self.cards = c; self.cards_title = Some(title); self.loading = false; }
                Resp::RadioTracks(t) => {
                    if t.is_empty() {
                        self.error = Some("Radio: no songs came back — try again".into());
                    } else {
                        let first = t[0].clone();
                        self.queue = t;
                        self.play_queue(0, first);
                        self.tab = Tab::Player;
                    }
                }
                Resp::Lyrics(id, lines) => {
                    if self.now.as_ref().is_some_and(|n| n.id == id) {
                        self.lyrics_for = Some(id);
                        self.lyrics = lines;
                        self.lyrics_loading = false;
                        self.lyrics_cursor = None;
                    }
                }
                Resp::Moods(m) => { self.moods = m; }
                Resp::DownloadProgress(id, frac) => { self.downloading.insert(id, frac); }
                Resp::Downloaded(t) => { self.downloading.remove(&t.id); }
                Resp::Downloads(list) => {
                    self.downloads = list;
                    for t in &self.downloads { self.downloading.remove(&t.id); }
                }
                Resp::Progress(idx, frac) => { self.buffering = Some((idx, frac)); }
                Resp::StreamReady(idx, dec) => {
                    if self.qpos == Some(idx) {
                        self.buffering = None;
                        self.stream_dur = {
                            use rodio::Source as _;
                            dec.total_duration()
                        };
                        match self.player.play_decoder(dec) {
                            Ok(()) => {
                                self.player.set_volume(self.volume);
                                if let Some(d) = self.jam_pending_seek.take() { self.player.seek(d); }
                                if self.pending_pause { self.player.pause(); self.pending_pause = false; }
                                self.was_playing = true;
                            }
                            Err(e) => self.error = Some(e),
                        }
                    }
                }
                Resp::Error(e) => { self.error = Some(e); self.loading = false; self.buffering = None; }
            }
        }
        if self.was_playing && self.buffering.is_none() && self.now.is_some()
            && self.player.finished() && !self.player.is_paused()
        {
            self.was_playing = false;
            if !self.jam_is_guest() { self.advance(false); }
        }
        if let Some(until) = self.sleep_until
            && std::time::Instant::now() >= until {
                self.sleep_until = None;
                if !self.jam_is_guest() {
                    self.player.pause();
                    self.was_playing = false;
                }
            }
        #[cfg(target_os = "android")]
        {
            self.sync_media_state();
            self.poll_media_cmd();
        }
        self.jam_poll();
        ctx.request_repaint_after(Duration::from_millis(200));
    }

    /// Play a downloaded file (queue already set to the downloads list).
    fn play_queue_file(&mut self, idx: usize, track: Track) {
        self.pending_pause = false;
        self.lyrics_for = None;
        self.lyrics.clear();
        self.lyrics_loading = false;
        self.lyrics_cursor = None;
        self.qpos = Some(idx);
        self.now = Some(track.clone());
        self.stream_dur = track.duration.map(|d| Duration::from_secs(d as u64));
        match self.player.play_file(&crate::core::download_path(&track.id)) {
            Ok(d) => {
                if !d.is_zero() { self.stream_dur = Some(d); }
                self.was_playing = true;
            }
            Err(e) => {
                self.error = Some(format!("Downloaded file: {e}"));
                self.was_playing = false;
            }
        }
    }

    /// Publish playback state for the stub media service notification /
    /// MediaSession (Android only; files in app-private storage).
    #[cfg(target_os = "android")]
    fn sync_media_state(&mut self) {
        let (title, artist, state, dur, pos) = match &self.now {
            None => ("KD Music".to_owned(), "Ready".to_owned(), "paused", 0.0, 0.0),
            Some(t) => {
                let playing = self.buffering.is_none() && !self.player.is_paused() && !self.player.finished();
                let state = if self.buffering.is_some() { "buffering" } else if playing { "playing" } else { "paused" };
                let dur = self.stream_dur.map(|d| d.as_secs_f32()).or_else(|| t.duration.map(|d| d as f32)).unwrap_or(0.0);
                (t.title.clone(), t.artist_line(), state, dur, self.player.pos().as_secs_f32())
            }
        };
        let sig = format!("{title}|{artist}|{state}|{dur:.0}|{pos:.0}");
        if sig != self.media_sig {
            self.media_sig = sig;
            let dir = std::path::PathBuf::from("/data/user/0/com.kdmusic.ytmusic/files");
            let _ = std::fs::create_dir_all(&dir);
            let _ = std::fs::write(dir.join("kdstate.txt"), format!("{title}\n{artist}\n{state}\n{dur:.3}\n{pos:.3}\n"));
        }
    }

    /// Notification/MediaSession commands written by the stub service.
    #[cfg(target_os = "android")]
    fn poll_media_cmd(&mut self) {
        let path = "/data/user/0/com.kdmusic.ytmusic/files/kdcmd.txt";
        let Ok(text) = std::fs::read_to_string(path) else { return };
        let mut parts = text.split_whitespace();
        let stamp: u64 = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
        if stamp == 0 || stamp <= self.media_cmd_seen { return; }
        self.media_cmd_seen = stamp;
        match parts.next() {
            Some("toggle") => self.toggle_pause(),
            Some("next") => self.next(),
            Some("prev") => self.prev(),
            _ => {}
        }
    }

    /// Cached artwork by URL; downloads once on a side thread.
    fn thumb_for(&mut self, url: String) -> Option<egui::TextureHandle> {
        if let Some(t) = self.thumbs.get(&url) { return t.clone(); }
        self.thumbs.insert(url.clone(), None);
        let (tx2, rx2) = unbounded::<Vec<u8>>();
        let fetch_url = url.clone();
        std::thread::spawn(move || {
            if let Ok(r) = reqwest::blocking::Client::new().get(&fetch_url).send() {
                if let Ok(b) = r.error_for_status().and_then(|r| r.bytes().map_err(Into::into)) {
                    let _ = tx2.send(b.to_vec());
                }
            }
        });
        PENDING.with(|p| p.borrow_mut().push((url, rx2)));
        None
    }

    fn upload_thumbs(&mut self, ctx: &egui::Context) {
        let mut done = Vec::new();
        PENDING.with(|p| {
            let mut p = p.borrow_mut();
            p.retain(|(url, rx)| match rx.try_recv() {
                Ok(bytes) => { done.push((url.clone(), bytes)); false }
                Err(_) => true,
            });
        });
        for (url, bytes) in done {
            if let Ok(img) = image::load_from_memory(&bytes) {
                let img = img.to_rgba8();
                let (w, h) = (img.width() as usize, img.height() as usize);
                let tex = ctx.load_texture(url.clone(), egui::ColorImage::from_rgba_unmultiplied([w, h], img.as_raw()), egui::TextureOptions::LINEAR);
                self.thumbs.insert(url, Some(tex));
            }
        }
    }

    fn is_buffering_row(&self, track: &Track) -> Option<f32> {
        match (&self.buffering, &self.now) {
            (Some((_, frac)), Some(now)) if now.id == track.id => Some(*frac),
            _ => None,
        }
    }
    fn is_current(&self, track: &Track) -> bool {
        self.now.as_ref().is_some_and(|n| n.id == track.id)
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        // Android Back (arrives as Escape via winit): step back a tab,
        // exit from Home. Scan raw events — `key_pressed` misses the
        // back key on some winit/Android combos. Viewport Close is a
        // no-op for NativeActivity, so exit the process directly.
        let back = ui.input(|i| i.events.iter().any(|e| matches!(e,
            egui::Event::Key { key: egui::Key::Escape, pressed: true, .. })));
        if back {
            match self.tab {
                Tab::Player | Tab::Search | Tab::Downloads | Tab::Jam => self.tab = Tab::Home,
                Tab::Home => std::process::exit(0),
            }
        }
        self.poll(&ctx);
        self.upload_thumbs(&ctx);

        // ---- bottom: mini-player (when playing) + navigation bar
        egui::Panel::bottom("bottombar").frame(egui::Frame::new().fill(egui::Color32::from_rgb(0x12, 0x18, 0x20))).show(ui, |ui| {
            if self.tab != Tab::Player {
            if let Some(now) = self.now.clone() {
                let dur = self.stream_dur.map(|d| d.as_secs_f32())
                    .or_else(|| now.duration.map(|d| d as f32)).unwrap_or(0.0);
                let pos = self.seek_drag.unwrap_or_else(|| self.player.pos().as_secs_f32());
                if dur > 0.0 {
                    ui.add(egui::ProgressBar::new((pos / dur).clamp(0.0, 1.0)).desired_height(3.0).fill(ACCENT));
                }
                ui.horizontal(|ui| {
                    let tex = now.thumb.clone().and_then(|u| self.thumb_for(u));
                    match tex {
                        Some(tex) => { ui.add(egui::Image::new(egui::load::SizedTexture::new(tex.id(), egui::vec2(44.0, 44.0))).corner_radius(6.0)); }
                        None => { ui.add_sized([44.0, 44.0], egui::Label::new(egui::RichText::new("♪").size(20.0).color(SUBTEXT))); }
                    }
                    let mut open = false;
                    ui.vertical(|ui| {
                        let t = ui.add(egui::Label::new(egui::RichText::new(&now.title).size(14.0)).sense(egui::Sense::click()).truncate());
                        let a = ui.add(egui::Label::new(egui::RichText::new(now.artist_line()).size(12.0).color(SUBTEXT)).sense(egui::Sense::click()).truncate());
                        open = t.clicked() || a.clicked();
                    });
                    if open { self.tab = Tab::Player; }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let lbl = self.play_icon();
                        if ui.add(egui::Button::new(egui::RichText::new(lbl).size(20.0)).min_size(egui::vec2(44.0, 44.0))).clicked() {
                            self.toggle_pause();
                        }
                        if ui.add(egui::Button::new(egui::RichText::new("⏭").size(18.0)).min_size(egui::vec2(44.0, 44.0))).clicked() {
                            self.next();
                        }
                        if self.buffering.is_some() {
                            ui.spinner();
                        }
                    });
                });
            }
            }
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                let w = ui.available_width() / 5.0;
                let jam_lbl = if self.jam_unread > 0 { format!("Jam ({})", self.jam_unread) } else { "Jam".to_owned() };
                for (tab, icon, label) in [(Tab::Home, "⌂", "Home".to_owned()), (Tab::Search, "\u{1F50D}", "Search".to_owned()), (Tab::Downloads, "⬇", "Downloads".to_owned()), (Tab::Jam, "🎧", jam_lbl), (Tab::Player, "♪", "Player".to_owned())] {
                    let selected = self.tab == tab;
                    let fill = if selected { ACCENT_DARK } else { egui::Color32::TRANSPARENT };
                    let txt = egui::RichText::new(format!("{icon}\n{label}")).size(12.0)
                        .color(if selected { ACCENT } else { SUBTEXT });
                    if ui.add(egui::Button::new(txt).fill(fill).min_size(egui::vec2(w, 52.0))).clicked() {
                        self.tab = tab;
                    }
                }
            });
            ui.add_space(BOTTOM_PAD);
        });

        egui::CentralPanel::default().show(ui, |ui| {
            ui.add_space(TOP_PAD);
            // Error banner with retry (Morphe-style friendly recovery).
            if let Some(err) = self.error.clone() {
                let mut retry = false;
                let mut dismiss = false;
                egui::Frame::new().fill(egui::Color32::from_rgb(0x3D, 0x1A, 0x1A)).corner_radius(12.0).inner_margin(10.0)
                    .show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(egui::RichText::new(format!("⚠ {err}")).color(egui::Color32::from_rgb(0xFF, 0xB0, 0x9E)));
                            if ui.button("Retry").clicked() { retry = true; }
                            if ui.button("Dismiss").clicked() { dismiss = true; }
                        });
                    });
                ui.add_space(6.0);
                if dismiss { self.error = None; }
                if retry {
                    self.error = None;
                    if let Some(req) = self.last_req.clone() { self.send_req(req); }
                }
            }
            match self.tab {
                Tab::Home => self.home_screen(ui),
                Tab::Search => self.search_screen(ui),
                Tab::Downloads => self.downloads_screen(ui),
                Tab::Jam => self.jam_screen(ui),
                Tab::Player => self.player_screen(ui),
            }
        });
    }
}

impl App {
    fn greeting(&self) -> &'static str {
        use chrono::Timelike;
        match chrono::Local::now().hour() {
            4..=11 => "Good morning",
            12..=17 => "Good afternoon",
            _ => "Good evening",
        }
    }

    fn home_screen(&mut self, ui: &mut egui::Ui) {
        ui.add_space(10.0);
        ui.label(egui::RichText::new(self.greeting()).size(26.0).strong());
        ui.label(egui::RichText::new("Made for you · KD Music").color(SUBTEXT).size(14.0));
        ui.add_space(12.0);

        if self.loading && self.cards.is_empty() {
            ui.horizontal(|ui| { ui.spinner(); ui.label("Loading your mix…"); });
            ui.add_space(10.0);
        }

        let mut open_card: Option<String> = None;
        if !self.cards.is_empty() {
            let heading = self.cards_title.clone().unwrap_or_else(|| "Jump back in".into());
            ui.label(egui::RichText::new(heading).size(18.0).strong());
            ui.add_space(6.0);
            let cards = self.cards.clone();
            egui::ScrollArea::horizontal().id_salt("homecards").show(ui, |ui| {
                ui.horizontal(|ui| {
                    for c in &cards {
                        let mut clicked = false;
                        egui::Frame::new().fill(CARD_FILL).corner_radius(16.0).inner_margin(8.0).show(ui, |ui| {
                            ui.vertical(|ui| {
                                ui.set_width(150.0);
                                if let Some(url) = c.thumb.clone() {
                                    if let Some(tex) = self.thumb_for(url) {
                                        let img = egui::Image::new(egui::load::SizedTexture::new(tex.id(), egui::vec2(134.0, 134.0)))
                                            .corner_radius(10.0).sense(egui::Sense::click());
                                        if ui.add(img).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() { clicked = true; }
                                    } else {
                                        ui.add_sized([134.0, 134.0], egui::Label::new(egui::RichText::new("♪").size(40.0).color(SUBTEXT)));
                                    }
                                } else {
                                    ui.add_sized([134.0, 134.0], egui::Label::new(egui::RichText::new("♪").size(40.0).color(SUBTEXT)));
                                }
                                ui.add_space(6.0);
                                let t = ui.add(egui::Label::new(egui::RichText::new(&c.title).size(14.0).strong()).sense(egui::Sense::click()).truncate());
                                if t.clicked() { clicked = true; }
                                let st = ui.add(egui::Label::new(egui::RichText::new(&c.subtitle).size(12.0).color(SUBTEXT)).sense(egui::Sense::click()).truncate());
                                if st.clicked() { clicked = true; }
                            });
                        });
                        if clicked { open_card = Some(c.browse_id.clone()); }
                    }
                });
            });
            ui.add_space(12.0);
        }

        // Explore: mood/genre chips (first two groups) → category cards.
        let mut open_mood: Option<(String, String)> = None;
        if !self.moods.is_empty() {
            ui.add_space(14.0);
            ui.label(egui::RichText::new("Explore").size(18.0).strong());
            ui.add_space(6.0);
            for (gtitle, chips) in self.moods.iter().take(2) {
                ui.label(egui::RichText::new(gtitle.clone()).size(13.0).color(SUBTEXT));
                ui.add_space(4.0);
                egui::ScrollArea::horizontal().id_salt(format!("moods-{gtitle}")).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        for (ctitle, params) in chips {
                            if ui.add(egui::Button::new(ctitle.clone()).fill(CARD_FILL).min_size(egui::vec2(0.0, 38.0))).clicked() {
                                open_mood = Some((params.clone(), ctitle.clone()));
                            }
                        }
                    });
                });
                ui.add_space(8.0);
            }
        }
        if let Some((params, title)) = open_mood {
            self.send_req(Req::Mood(params, title));
        }

        if self.tracks.is_empty() && !self.cards.is_empty() && !self.loading {
            ui.add_space(18.0);
            ui.vertical_centered(|ui| {
                ui.label(egui::RichText::new("👆 Tap a card above to see its songs").size(15.0).color(SUBTEXT));
            });
        } else if self.tracks.is_empty() && self.cards.is_empty() && !self.loading {
            empty_state(ui, "🎵", "Tap a card above to start listening", "Playlists and mixes from your home feed appear here.");
        } else if !self.tracks.is_empty() {
            ui.label(egui::RichText::new("Quick picks").size(18.0).strong());
            ui.add_space(6.0);
            if let Some(i) = self.track_list(ui, &self.tracks.clone()) { self.play_from_list(i); }
        }
        if let Some(id) = open_card {
            self.queue.clear(); self.qpos = None;
            self.send_req(Req::Playlist(id));
        }
    }

    fn search_screen(&mut self, ui: &mut egui::Ui) {
        ui.add_space(10.0);
        ui.label(egui::RichText::new("Search").size(26.0).strong());
        ui.add_space(8.0);
        let mut go = false;
        ui.horizontal(|ui| {
            let resp = ui.add(egui::TextEdit::singleline(&mut self.query)
                .hint_text("Songs, artists…").font(egui::FontId::proportional(17.0))
                .desired_width(ui.available_width() - 92.0));
            if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) { go = true; }
            if ui.add(egui::Button::new(egui::RichText::new("Search").strong().color(egui::Color32::BLACK))
                .fill(ACCENT).min_size(egui::vec2(80.0, 44.0))).clicked() { go = true; }
        });
        ui.add_space(10.0);
        // Filter chips: what kind of thing to search for.
        let mut kind_changed = false;
        ui.horizontal_wrapped(|ui| {
            for kind in [SearchKind::Songs, SearchKind::Albums, SearchKind::Playlists, SearchKind::Artists] {
                let selected = self.search_kind == kind;
                let (fill, txt) = if selected {
                    (ACCENT, egui::RichText::new(kind.label()).strong().color(egui::Color32::BLACK))
                } else {
                    (CARD_FILL, egui::RichText::new(kind.label()).color(SUBTEXT))
                };
                if ui.add(egui::Button::new(txt).fill(fill).min_size(egui::vec2(0.0, 38.0))).clicked() && !selected {
                    self.search_kind = kind;
                    kind_changed = true;
                }
            }
        });
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            for q in ["Top hits", "Lo-fi beats", "Workout energy", "Chill vibes", "Party hits", "Oldies gold", "New releases"] {
                if ui.add(egui::Button::new(q).fill(CARD_FILL).min_size(egui::vec2(0.0, 36.0))).clicked() {
                    self.query = q.to_owned();
                    go = true;
                }
            }
        });
        ui.add_space(10.0);
        if kind_changed && self.searched && !self.query.trim().is_empty() { go = true; }
        if go {
            let q = self.query.clone();
            self.send_search(q);
        }
        if self.loading {
            ui.horizontal(|ui| { ui.spinner(); ui.label("Searching…"); });
        } else if self.search_kind == SearchKind::Songs {
            if !self.searched {
                empty_state(ui, "\u{1F50D}", "Find your next favourite", "Try a song, artist or mood above.");
            } else if self.tracks.is_empty() {
                empty_state(ui, "♪", "No songs found", "Try different words, or another filter above.");
            } else {
                ui.label(egui::RichText::new(format!("Songs · {}", self.tracks.len())).size(16.0).strong().color(SUBTEXT));
                ui.add_space(4.0);
                if let Some(i) = self.track_list(ui, &self.tracks.clone()) { self.play_from_list(i); }
            }
        } else if self.search_cards.is_empty() {
            if self.searched {
                let title = format!("No {} found", self.search_kind.label().to_lowercase());
                empty_state(ui, "♪", &title, "Try different words, or another filter above.");
            } else {
                empty_state(ui, "\u{1F50D}", "Find your next favourite", "Try a song, artist or mood above.");
            }
        } else {
            ui.label(egui::RichText::new(format!("{} · {}", self.search_kind.label(), self.search_cards.len())).size(16.0).strong().color(SUBTEXT));
            ui.add_space(6.0);
            let cards = self.search_cards.clone();
            let mut open: Option<String> = None;
            egui::ScrollArea::vertical().show(ui, |ui| {
                for c in &cards {
                    let mut tapped = false;
                    egui::Frame::new().fill(CARD_FILL).corner_radius(14.0).inner_margin(8.0).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            let tex = c.thumb.clone().and_then(|u| self.thumb_for(u));
                            match tex {
                                Some(tex) => {
                                    let r = ui.add(egui::Image::new(egui::load::SizedTexture::new(tex.id(), egui::vec2(56.0, 56.0))).corner_radius(10.0).sense(egui::Sense::click()));
                                    if r.clicked() { tapped = true; }
                                }
                                None => { ui.add_sized([56.0, 56.0], egui::Label::new(egui::RichText::new("♪").size(24.0).color(SUBTEXT))); }
                            }
                            ui.add_space(6.0);
                            ui.vertical(|ui| {
                                let t = ui.add(egui::Label::new(egui::RichText::new(&c.title).size(15.0).strong()).sense(egui::Sense::click()).truncate());
                                let st = ui.add(egui::Label::new(egui::RichText::new(&c.subtitle).size(13.0).color(SUBTEXT)).sense(egui::Sense::click()).truncate());
                                if t.clicked() || st.clicked() { tapped = true; }
                            });
                        });
                    });
                    ui.add_space(6.0);
                    if tapped { open = Some(c.browse_id.clone()); }
                }
            });
            if let Some(id) = open {
                self.queue.clear(); self.qpos = None;
                self.send_req(Req::Playlist(id));
                self.tab = Tab::Home;
            }
        }
    }

    fn downloads_screen(&mut self, ui: &mut egui::Ui) {
        ui.label(egui::RichText::new("Downloads").size(26.0).strong());
        let total_mb: f64 = self.downloads.iter()
            .filter_map(|t| std::fs::metadata(crate::core::download_path(&t.id)).ok())
            .map(|m| m.len() as f64).sum::<f64>() / 1_000_000.0;
        ui.label(egui::RichText::new(format!("{} songs · {:.1} MB on this device", self.downloads.len(), total_mb)).size(13.0).color(SUBTEXT));
        ui.add_space(10.0);
        if !self.downloading.is_empty() {
            ui.label(egui::RichText::new("Downloading").size(16.0).strong().color(SUBTEXT));
            let mut busy: Vec<(&String, &f32)> = self.downloading.iter().collect();
            busy.sort_by(|a, b| a.0.cmp(b.0));
            for (id, frac) in busy {
                let title = self.tracks.iter().chain(self.queue.iter()).find(|t| &t.id == id).map(|t| t.title.clone())
                    .unwrap_or_else(|| id.clone());
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(format!("{title} — {:.0}%", frac * 100.0));
                });
            }
            ui.add_space(10.0);
        }
        if self.downloads.is_empty() && self.downloading.is_empty() {
            empty_state(ui, "⬇", "Nothing downloaded yet", "Use a song's ••• menu → Download to keep it for offline listening.");
            return;
        }
        let list = self.downloads.clone();
        let mut play: Option<usize> = None;
        let mut delete: Option<String> = None;
        egui::ScrollArea::vertical().show(ui, |ui| {
            for (i, t) in list.iter().enumerate() {
                match self.track_row(ui, t, true) {
                    RowAct::Play => play = Some(i),
                    RowAct::Remove => delete = Some(t.id.clone()),
                    _ => {}
                }
            }
        });
        if let Some(id) = delete {
            let _ = self.req_tx.send(Req::DeleteDownload(id));
        }
        if let Some(i) = play
            && let Some(t) = self.downloads.get(i).cloned() {
                if self.jam_is_guest() {
                    self.error = Some("You're in a Jam as a guest — downloaded songs play solo again after you leave the room.".into());
                } else {
                    self.queue = self.downloads.clone();
                    self.play_queue_file(i, t);
                    self.tab = Tab::Player;
                }
            }
    }

    fn player_screen(&mut self, ui: &mut egui::Ui) {
        let Some(now) = self.now.clone() else {
            ui.add_space(40.0);
            empty_state(ui, "♪", "Nothing playing yet", "Pick a song from Home or Search and it will show up here.");
            ui.horizontal(|ui| {
                if ui.add(egui::Button::new("Go to Home").fill(ACCENT).min_size(egui::vec2(120.0, 44.0))).clicked() { self.tab = Tab::Home; }
                if ui.add(egui::Button::new("Search").min_size(egui::vec2(120.0, 44.0))).clicked() { self.tab = Tab::Search; }
            });
            return;
        };
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.add_space(14.0);
            ui.vertical_centered(|ui| {
                let size = ui.available_width().min(320.0);
                let tex = now.thumb.clone().and_then(|u| self.thumb_for(u));
                match tex {
                    Some(tex) => {
                        ui.add(egui::Image::new(egui::load::SizedTexture::new(tex.id(), egui::vec2(size, size))).corner_radius(20.0).maintain_aspect_ratio(true));
                    }
                    None => {
                        egui::Frame::new().fill(CARD_FILL).corner_radius(20.0).show(ui, |ui| {
                            ui.add_sized([size, size], egui::Label::new(egui::RichText::new("♪").size(90.0).color(SUBTEXT)));
                        });
                    }
                }
            });
            ui.add_space(16.0);
            ui.label(egui::RichText::new(&now.title).size(24.0).strong());
            ui.label(egui::RichText::new(now.artist_line()).size(16.0).color(SUBTEXT));
            ui.add_space(10.0);

            // Buffering state replaces the seek bar until audio starts.
            if let Some((_, frac)) = self.buffering {
                if frac > 1.0 {
                    ui.horizontal(|ui| { ui.spinner(); ui.label("Buffering…"); });
                } else {
                    ui.label(format!("Buffering… {:.0}%", frac * 100.0));
                    ui.add(egui::ProgressBar::new(frac).desired_height(8.0).fill(ACCENT).animate(true));
                }
            } else {
                let dur = self.stream_dur.map(|d| d.as_secs_f32())
                    .or_else(|| now.duration.map(|d| d as f32)).unwrap_or(0.0);
                let pos = self.seek_drag.unwrap_or_else(|| self.player.pos().as_secs_f32());
                let mut seek = pos;
                ui.horizontal(|ui| {
                    ui.label(fmt_dur(pos));
                    let r = ui.add(egui::Slider::new(&mut seek, 0.0..=dur.max(1.0)).show_value(false));
                    if r.drag_started() || r.dragged() { self.seek_drag = Some(seek); }
                    if r.drag_stopped() {
                        if self.jam_is_guest() {
                            if self.jam_control {
                                if let Some(j) = &self.jam { j.request(crate::jam::Cmd::Seek { pos: (seek * 1000.0) as u64 }); }
                            }
                        } else {
                            self.player.seek(Duration::from_secs_f32(seek));
                        }
                        self.seek_drag = None;
                    }
                    ui.label(fmt_dur(dur));
                });
            }

            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let total = 48.0 + 56.0 + 72.0 + 56.0 + 48.0 + 32.0;
                ui.add_space(((ui.available_width() - total) / 2.0).max(0.0));
                let shuf_txt = egui::RichText::new("🔀").size(20.0)
                    .color(if self.shuffle { ACCENT } else { SUBTEXT });
                if ui.add(egui::Button::new(shuf_txt).min_size(egui::vec2(48.0, 56.0))).clicked() { self.shuffle = !self.shuffle; }
                if ui.add(egui::Button::new(egui::RichText::new("⏮").size(24.0)).min_size(egui::vec2(56.0, 56.0))).clicked() { self.prev(); }
                let lbl = self.play_icon();
                if ui.add(egui::Button::new(egui::RichText::new(lbl).size(28.0).color(egui::Color32::BLACK))
                    .fill(ACCENT).min_size(egui::vec2(72.0, 72.0))).clicked() { self.toggle_pause(); }
                if ui.add(egui::Button::new(egui::RichText::new("⏭").size(24.0)).min_size(egui::vec2(56.0, 56.0))).clicked() { self.next(); }
                let (rep_lbl, rep_on) = match self.repeat {
                    Repeat::Off => ("🔁", false),
                    Repeat::All => ("🔁", true),
                    Repeat::One => ("🔂", true),
                };
                let rep_txt = egui::RichText::new(rep_lbl).size(20.0).color(if rep_on { ACCENT } else { SUBTEXT });
                if ui.add(egui::Button::new(rep_txt).min_size(egui::vec2(48.0, 56.0))).clicked() {
                    self.repeat = match self.repeat { Repeat::Off => Repeat::All, Repeat::All => Repeat::One, Repeat::One => Repeat::Off };
                }
            });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.label("🔊");
                ui.add(egui::Slider::new(&mut self.volume, 0.0..=1.0).show_value(false));
                self.player.set_volume(self.volume);
            });

            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let spd = format!("{:.2}", SPEEDS[self.speed_idx]);
                let spd_lbl = format!("{}x", spd.trim_end_matches('0').trim_end_matches('.'));
                if ui.add(egui::Button::new(spd_lbl).fill(CARD_FILL).min_size(egui::vec2(86.0, 38.0))).clicked() {
                    self.speed_idx = (self.speed_idx + 1) % SPEEDS.len();
                    self.player.set_speed(SPEEDS[self.speed_idx]);
                }
                let sleep_lbl = match self.sleep_until {
                    None => "🌙 Sleep timer".to_owned(),
                    Some(u) => {
                        let s = u.saturating_duration_since(std::time::Instant::now()).as_secs();
                        format!("🌙 {}:{:02} left", s / 60, s % 60)
                    }
                };
                if ui.add(egui::Button::new(sleep_lbl).fill(CARD_FILL).min_size(egui::vec2(150.0, 38.0))).clicked() {
                    let now = std::time::Instant::now();
                    self.sleep_until = match self.sleep_until {
                        None => Some(now + Duration::from_secs(15 * 60)),
                        Some(u) => {
                            let rem = u.saturating_duration_since(now).as_secs();
                            if rem <= 16 * 60 { Some(now + Duration::from_secs(30 * 60)) }
                            else if rem <= 31 * 60 { Some(now + Duration::from_secs(60 * 60)) }
                            else { None }
                        }
                    };
                }
            });

            // Lyrics: lazy-fetch on first open for this track; synced
            // lines highlight as playback advances.
            ui.add_space(10.0);
            let lyr_lbl = if self.show_lyrics { "🎤 Hide lyrics" } else { "🎤 Lyrics" };
            if ui.add(egui::Button::new(lyr_lbl).fill(CARD_FILL).min_size(egui::vec2(140.0, 40.0))).clicked() {
                self.show_lyrics = !self.show_lyrics;
            }
            if self.show_lyrics {
                if self.lyrics_for.as_deref() != Some(now.id.as_str()) && !self.lyrics_loading {
                    self.lyrics_loading = true;
                    let _ = self.req_tx.send(Req::Lyrics(now.clone()));
                }
                ui.add_space(8.0);
                if self.lyrics_loading && self.lyrics_for.as_deref() != Some(now.id.as_str()) {
                    ui.horizontal(|ui| { ui.spinner(); ui.label("Loading lyrics…"); });
                } else if self.lyrics.is_empty() {
                    ui.label(egui::RichText::new("No lyrics found for this song.").color(SUBTEXT));
                } else {
                    let pos = self.player.pos().as_secs_f32();
                    let current = self.lyrics.iter().rposition(|(t, _)| t.is_some_and(|t| t <= pos));
                    egui::ScrollArea::vertical().id_salt("lyrics").max_height(280.0).show(ui, |ui| {
                        ui.vertical_centered(|ui| {
                            for (i, (_, line)) in self.lyrics.iter().enumerate() {
                                let active = current == Some(i);
                                let txt = if active {
                                    egui::RichText::new(line.clone()).size(17.0).strong().color(ACCENT)
                                } else {
                                    egui::RichText::new(line.clone()).size(15.0).color(SUBTEXT)
                                };
                                let r = ui.add(egui::Label::new(txt));
                                if active && self.lyrics_cursor != current {
                                    r.scroll_to_me(Some(egui::Align::Center));
                                }
                            }
                        });
                    });
                    self.lyrics_cursor = current;
                }
            }

            // Up next queue.
            if let Some(p) = self.qpos {
                let upcoming: Vec<Track> = self.queue.iter().skip(p + 1).cloned().collect();
                if !upcoming.is_empty() {
                    ui.add_space(14.0);
                    ui.label(egui::RichText::new("Up next").size(18.0).strong());
                    ui.add_space(6.0);
                    let mut tapped: Option<usize> = None;
                    let mut remove: Option<usize> = None;
                    for (off, t) in upcoming.iter().enumerate() {
                        match self.track_row(ui, t, true) {
                            RowAct::Play => tapped = Some(p + 1 + off),
                            RowAct::Remove => remove = Some(p + 1 + off),
                            _ => {}
                        }
                    }
                    if let Some(idx) = remove { self.remove_from_queue(idx); }
                    if let Some(idx) = tapped {
                        if self.jam_is_guest() {
                            if self.jam_control {
                                if let Some(j) = &self.jam { j.request(crate::jam::Cmd::Jump { index: idx }); }
                            }
                        } else if let Some(t) = self.queue.get(idx).cloned() { self.play_queue(idx, t); }
                    }
                }
            }
        });
    }

    // -- Listen Together (Jam) -------------------------------------------

    fn jam_is_host(&self) -> bool {
        self.jam.is_some() && self.jam_am_host
    }

    fn jam_is_guest(&self) -> bool {
        self.jam.is_some() && !self.jam_am_host
    }

    fn jam_cleanup(&mut self, status: &str) {
        self.jam = None;
        self.jam_am_host = false;
        self.jam_you.clear();
        self.jam_host_id.clear();
        self.jam_members.clear();
        self.jam_roles.clear();
        self.jam_unread = 0;
        self.jam_sig.clear();
        self.jam_entries.clear();
        self.jam_entry_vids.clear();
        self.jam_pending_seek = None;
        self.jam_chat_input.clear();
        self.jam_status = status.to_owned();
    }

    fn jam_leave(&mut self, status: &str) {
        if let Some(j) = self.jam.take() {
            j.leave();
        }
        self.jam_cleanup(status);
    }

    /// Keep host queue-occurrence entries aligned with `self.queue`
    /// (by position + video id), so guest adds keep their attribution
    /// while local queue edits get fresh entries owned by the host.
    fn jam_sync_entries(&mut self) {
        let you = self.jam_you.clone();
        let mut entries = Vec::with_capacity(self.queue.len());
        let mut vids = Vec::with_capacity(self.queue.len());
        for (i, t) in self.queue.iter().enumerate() {
            let keep = self.jam_entry_vids.get(i).is_some_and(|v| v == &t.id);
            let old = if keep { self.jam_entries.get(i).cloned().flatten() } else { None };
            entries.push(Some(old.unwrap_or_else(|| crate::jam::QueueEntry::new(you.clone(), None))));
            vids.push(t.id.clone());
        }
        self.jam_entries = entries;
        self.jam_entry_vids = vids;
    }

    fn jam_room_state(&self) -> crate::jam::RoomState {
        let mut by = HashMap::new();
        let mut owner = HashMap::new();
        for (i, t) in self.queue.iter().enumerate() {
            if let Some(Some(e)) = self.jam_entries.get(i) {
                owner.insert(t.id.clone(), e.owner.clone());
                if let Some(name) = &e.by {
                    by.insert(t.id.clone(), name.clone());
                }
            }
        }
        crate::jam::RoomState {
            queue: self.queue.clone(),
            index: self.qpos.unwrap_or(0),
            by,
            owner,
            entries: self.jam_entries.clone(),
            vid: self.now.as_ref().map(|t| t.id.clone()).unwrap_or_default(),
            pos: self.player.pos().as_millis() as u64,
            playing: self.buffering.is_none() && !self.player.is_paused() && !self.player.finished(),
            guest_waiting: match self.jam_cap {
                Some(n) => crate::jam::GuestCap::songs(n),
                None => crate::jam::GuestCap::UNLIMITED,
            },
        }
    }

    fn jam_poll(&mut self) {
        let mut events = Vec::new();
        if let Some(j) = &self.jam {
            while let Some(ev) = j.try_recv() {
                events.push(ev);
            }
        }
        for ev in events {
            self.jam_on_event(ev);
        }
        if self.jam_is_host() {
            self.jam_sync_entries();
            let playing = self.buffering.is_none() && !self.player.is_paused() && !self.player.finished();
            let mut sig = String::new();
            for t in &self.queue {
                sig.push_str(&t.id);
                sig.push(',');
            }
            sig.push_str(&format!("|{:?}|{}|{}|{:?}", self.qpos, self.now.as_ref().map(|t| t.id.as_str()).unwrap_or(""), playing, self.jam_cap));
            if sig != self.jam_sig {
                self.jam_sig = sig;
                let st = self.jam_room_state();
                if let Some(j) = &self.jam {
                    j.send_state(&st);
                }
            }
            if self.now.is_some() && self.jam_tick_at.elapsed() >= Duration::from_secs(3) {
                self.jam_tick_at = std::time::Instant::now();
                let tick = crate::jam::Tick {
                    vid: self.now.as_ref().map(|t| t.id.clone()).unwrap_or_default(),
                    pos: self.player.pos().as_millis() as u64,
                    playing,
                };
                if let Some(j) = &self.jam {
                    j.send_tick(&tick);
                }
            }
        }
    }

    fn jam_on_event(&mut self, ev: crate::jam::Event) {
        use crate::jam::Event;
        match ev {
            Event::Welcome { you, host, control, queue, members, roles, chat } => {
                self.jam_you = you;
                self.jam_host_id = host;
                self.jam_control = control;
                self.jam_queue_ok = queue;
                self.jam_members = members;
                self.jam_roles = roles;
                self.jam_chat = chat;
                if self.jam_chat.len() > crate::jam::CHAT_KEPT {
                    let d = self.jam_chat.len() - crate::jam::CHAT_KEPT;
                    self.jam_chat.drain(..d);
                }
                self.jam_status = "Connected".to_owned();
                self.jam_sig.clear();
            }
            Event::Members { host, members } => {
                self.jam_host_id = host;
                self.jam_members = members;
            }
            Event::Roles { roles } => self.jam_roles = roles,
            Event::Control { on, queue } => {
                self.jam_control = on;
                self.jam_queue_ok = queue;
            }
            Event::State(state, at) => {
                if self.jam_is_guest() {
                    self.jam_apply_state(state, at);
                }
            }
            Event::Tick(tick, at) => {
                if self.jam_is_guest() {
                    self.jam_apply_tick(&tick, at);
                }
            }
            Event::Req { from, name, cmd } => {
                if self.jam_am_host {
                    self.jam_apply_req(from, name, cmd);
                }
            }
            Event::Chat(m) => {
                let mine = m.from == self.jam_you;
                if !mine && self.tab != Tab::Jam {
                    self.jam_unread += 1;
                }
                self.jam_chat.push(m);
                if self.jam_chat.len() > crate::jam::CHAT_KEPT {
                    let d = self.jam_chat.len() - crate::jam::CHAT_KEPT;
                    self.jam_chat.drain(..d);
                }
            }
            Event::Notice(text) => self.jam_status = text,
            Event::Reconnecting => self.jam_status = "Reconnecting…".to_owned(),
            Event::Closed(text) => self.jam_cleanup(&text),
        }
    }

    fn jam_apply_playing(&mut self, playing: bool) {
        if self.buffering.is_some() {
            self.pending_pause = !playing;
            return;
        }
        if playing && self.player.is_paused() && !self.player.finished() {
            self.player.toggle();
        } else if !playing && !self.player.is_paused() && !self.player.finished() {
            self.player.pause();
        }
    }

    fn jam_apply_state(&mut self, state: crate::jam::RoomState, at: std::time::Instant) {
        self.jam_cap = state.guest_waiting.limit();
        self.jam_entries = state.entries.clone();
        self.jam_entry_vids = state.queue.iter().map(|t| t.id.clone()).collect();
        if state.queue.is_empty() {
            self.queue.clear();
            self.qpos = None;
            self.now = None;
            self.buffering = None;
            self.player.stop();
            self.was_playing = false;
            return;
        }
        let idx = state.index.min(state.queue.len() - 1);
        let track = state.queue[idx].clone();
        let same = self.qpos == Some(idx) && self.now.as_ref().is_some_and(|n| n.id == state.vid);
        let target = state.position_at(at);
        let playing = state.playing;
        self.queue = state.queue;
        if same {
            let pos = self.player.pos();
            if self.buffering.is_none() && pos.abs_diff(target) > Duration::from_millis(1500) {
                self.player.seek(target);
            }
            self.jam_apply_playing(playing);
        } else {
            self.play_queue(idx, track);
            self.jam_pending_seek = Some(target);
            self.pending_pause = !playing;
        }
    }

    fn jam_apply_tick(&mut self, tick: &crate::jam::Tick, at: std::time::Instant) {
        let Some(now) = &self.now else { return };
        if now.id != tick.vid {
            return;
        }
        if self.buffering.is_none() {
            let target = tick.position_at(at);
            if self.player.pos().abs_diff(target) > Duration::from_millis(2000) {
                self.player.seek(target);
            }
        }
        self.jam_apply_playing(tick.playing);
    }

    fn jam_apply_req(&mut self, from: String, name: String, cmd: crate::jam::Cmd) {
        use crate::jam::Cmd;
        if cmd.is_control() && !self.jam_control {
            return;
        }
        self.jam_sync_entries();
        match cmd {
            Cmd::Add { track } => {
                if let Some(cap) = self.jam_cap {
                    let cur = self.qpos.unwrap_or(0);
                    let waiting = self.jam_entries.iter().skip(cur + 1).filter(|e| e.as_ref().is_some_and(|x| x.owner == from)).count();
                    if waiting >= cap as usize {
                        return;
                    }
                }
                self.queue.push(track.clone());
                self.jam_entries.push(Some(crate::jam::QueueEntry::new(from, Some(name))));
                self.jam_entry_vids.push(track.id);
            }
            Cmd::Next { track } => match self.qpos {
                Some(p) if self.now.is_some() => {
                    self.queue.insert(p + 1, track.clone());
                    self.jam_entries.insert(p + 1, Some(crate::jam::QueueEntry::new(from, Some(name))));
                    self.jam_entry_vids.insert(p + 1, track.id);
                }
                _ => {
                    self.queue = vec![track.clone()];
                    self.jam_entries = vec![Some(crate::jam::QueueEntry::new(from, Some(name)))];
                    self.jam_entry_vids = vec![track.id.clone()];
                    self.play_queue(0, track);
                }
            },
            Cmd::Toggle => self.toggle_pause(),
            Cmd::Skip => self.next(),
            Cmd::Prev => self.prev(),
            Cmd::Seek { pos } => self.player.seek(Duration::from_millis(pos)),
            Cmd::Jump { index } => {
                if let Some(t) = self.queue.get(index).cloned() {
                    self.play_queue(index, t);
                }
            }
        }
    }

    fn jam_screen(&mut self, ui: &mut egui::Ui) {
        self.jam_unread = 0;
        ui.label(egui::RichText::new("Listen Together").size(26.0).strong());
        ui.add_space(4.0);
        if self.jam.is_none() {
            ui.label(egui::RichText::new("Host a room or join friends with a 6-letter code — everyone hears the same song at the same moment, and you can chat while you listen. Works with KD Music on desktop too.").size(14.0).color(SUBTEXT));
            ui.add_space(12.0);
            ui.label(egui::RichText::new("Your name in the room").size(14.0).color(SUBTEXT));
            ui.add(egui::TextEdit::singleline(&mut self.jam_name).desired_width(ui.available_width()));
            ui.add_space(12.0);
            if ui.add(egui::Button::new("👑 Host a room").fill(ACCENT).min_size(egui::vec2(180.0, 46.0))).clicked() {
                let name = self.jam_name.trim();
                let name = if name.is_empty() { "KD Music Android".to_owned() } else { name.to_owned() };
                let code = crate::jam::new_code();
                self.jam = Some(crate::jam::Jam::start(code, true, name));
                self.jam_am_host = true;
                self.jam_entries.clear();
                self.jam_entry_vids.clear();
                self.jam_sig.clear();
                self.jam_status = "Connecting…".to_owned();
            }
            ui.add_space(18.0);
            ui.label(egui::RichText::new("Join with a code").size(14.0).color(SUBTEXT));
            ui.add(egui::TextEdit::singleline(&mut self.jam_code_input).desired_width(ui.available_width()));
            ui.add_space(8.0);
            if ui.add(egui::Button::new("🎧 Join room").fill(CARD_FILL).min_size(egui::vec2(150.0, 44.0))).clicked() {
                match crate::jam::normalize_code(&self.jam_code_input.clone()) {
                    Some(code) => {
                        let name = self.jam_name.trim();
                        let name = if name.is_empty() { "KD Music Android".to_owned() } else { name.to_owned() };
                        self.jam = Some(crate::jam::Jam::start(code, false, name));
                        self.jam_am_host = false;
                        self.jam_status = "Connecting…".to_owned();
                    }
                    None => self.jam_status = "That doesn't look like a room code (6 letters/digits).".to_owned(),
                }
            }
            if !self.jam_status.is_empty() {
                ui.add_space(10.0);
                ui.label(egui::RichText::new(&self.jam_status).size(14.0).color(SUBTEXT));
            }
            return;
        }
        let code = self.jam.as_ref().map(|j| j.code.clone()).unwrap_or_default();
        ui.label(egui::RichText::new(format!("Room {code}")).size(20.0).strong());
        ui.label(egui::RichText::new("Friends: open KD Music → Jam → enter this code").size(13.0).color(SUBTEXT));
        ui.add_space(4.0);
        let host_name = self.jam_members.iter().find(|m| m.id == self.jam_host_id).map(|m| m.name.clone());
        let role_line = if self.jam_am_host {
            "👑 You're hosting (King)".to_owned()
        } else if let Some(n) = &host_name {
            format!("🎧 Listening with {n}")
        } else {
            "🎧 Listening together".to_owned()
        };
        ui.label(egui::RichText::new(&role_line).size(15.0));
        if !self.jam_status.is_empty() {
            ui.label(egui::RichText::new(&self.jam_status).size(13.0).color(SUBTEXT));
        }
        ui.add_space(8.0);
        if self.jam_am_host {
            let mut changed = false;
            if ui.checkbox(&mut self.jam_control, "Guests can control playback").changed() { changed = true; }
            if ui.checkbox(&mut self.jam_queue_ok, "Guests can add songs").changed() { changed = true; }
            if changed {
                if let Some(j) = &self.jam { j.set_control(self.jam_control, self.jam_queue_ok); }
            }
            let cap_lbl = match self.jam_cap {
                Some(n) => format!("Songs per guest: {n} waiting"),
                None => "Songs per guest: unlimited".to_owned(),
            };
            if ui.add(egui::Button::new(cap_lbl).fill(CARD_FILL).min_size(egui::vec2(220.0, 40.0))).clicked() {
                let opts: [Option<u32>; 6] = [Some(1), Some(2), Some(3), Some(5), Some(10), None];
                let cur = opts.iter().position(|o| *o == self.jam_cap).unwrap_or(3);
                self.jam_cap = opts[(cur + 1) % opts.len()];
            }
            ui.add_space(6.0);
            let mut end = false;
            let mut leave = false;
            ui.horizontal(|ui| {
                if ui.add(egui::Button::new("End jam for everyone").fill(egui::Color32::from_rgb(0x7A, 0x2E, 0x2E)).min_size(egui::vec2(190.0, 42.0))).clicked() { end = true; }
                if ui.add(egui::Button::new("Leave").fill(CARD_FILL).min_size(egui::vec2(90.0, 42.0))).clicked() { leave = true; }
            });
            if end {
                if let Some(j) = &self.jam { j.end(); }
                self.jam_leave("Jam ended.");
                return;
            }
            if leave {
                self.jam_leave("You left the room.");
                return;
            }
        } else {
            if ui.add(egui::Button::new("Leave room").fill(CARD_FILL).min_size(egui::vec2(130.0, 42.0))).clicked() {
                self.jam_leave("You left the room.");
                return;
            }
        }
        ui.add_space(12.0);
        ui.label(egui::RichText::new("People").size(17.0).strong());
        let members = self.jam_members.clone();
        let you = self.jam_you.clone();
        let host_id = self.jam_host_id.clone();
        let roles = self.jam_roles.clone();
        for m in &members {
            ui.horizontal(|ui| {
                let icon = if m.id == host_id { "👑 " } else if roles.get(&m.id).is_some_and(|r| r == crate::jam::ROLE_QUEEN) { "💗 " } else { "" };
                let mut txt = format!("{icon}{}", m.name);
                if m.id == you { txt.push_str(" (you)"); }
                ui.label(egui::RichText::new(txt).size(15.0));
                if self.jam_am_host && m.id != you {
                    let is_queen = roles.get(&m.id).is_some_and(|r| r == crate::jam::ROLE_QUEEN);
                    let lbl = if is_queen { "Remove 💗" } else { "Crown 💗" };
                    if ui.add(egui::Button::new(lbl).fill(CARD_FILL).min_size(egui::vec2(100.0, 36.0))).clicked() {
                        if let Some(j) = &self.jam {
                            j.set_role(&m.id, if is_queen { None } else { Some(crate::jam::ROLE_QUEEN) });
                        }
                    }
                }
            });
        }
        ui.add_space(12.0);
        ui.label(egui::RichText::new("Room chat").size(17.0).strong());
        egui::ScrollArea::vertical().id_salt("jamchat").max_height(240.0).show(ui, |ui| {
            for msg in self.jam_chat.clone() {
                let mine = msg.from == self.jam_you;
                let is_queen = self.jam_roles.get(&msg.from).is_some_and(|r| r == crate::jam::ROLE_QUEEN);
                let is_host = msg.from == self.jam_host_id;
                let name_color = if is_queen { egui::Color32::from_rgb(0xFF, 0x7E, 0xB6) } else if is_host { ACCENT } else if mine { egui::Color32::WHITE } else { SUBTEXT };
                ui.horizontal_wrapped(|ui| {
                    ui.label(egui::RichText::new(&msg.name).size(14.0).strong().color(name_color));
                    ui.label(egui::RichText::new(&msg.text).size(14.0));
                });
            }
            if self.jam_chat.is_empty() {
                ui.label(egui::RichText::new("No messages yet — say hi!").size(14.0).color(SUBTEXT));
            }
        });
        ui.add_space(6.0);
        let resp = ui.horizontal(|ui| {
            let r = ui.add_sized([ui.available_width() - 92.0, 40.0], egui::TextEdit::singleline(&mut self.jam_chat_input));
            let clicked = ui.add(egui::Button::new("Send").fill(ACCENT).min_size(egui::vec2(80.0, 40.0))).clicked();
            (r, clicked)
        });
        let (edit_resp, clicked) = (resp.inner.0, resp.inner.1);
        let send_clicked = clicked;
        let enter = edit_resp.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if send_clicked || enter {
            let text = std::mem::take(&mut self.jam_chat_input);
            if let Some(j) = &self.jam {
                if !j.send_chat(&text) {
                    self.jam_chat_input = text;
                }
            }
        }
    }

    /// One song row: artwork, title/artist, duration or live state.
    /// `queue_mode` swaps the ⋮ menu button for a remove (✕) button.
    fn track_row(&mut self, ui: &mut egui::Ui, track: &Track, queue_mode: bool) -> RowAct {
        let current = self.is_current(track);
        let buffering = self.is_buffering_row(track);
        let mut act = RowAct::None;
        let frame = if current {
            egui::Frame::new().fill(ACCENT_DARK).corner_radius(14.0).inner_margin(8.0)
        } else {
            egui::Frame::new().fill(egui::Color32::TRANSPARENT).corner_radius(14.0).inner_margin(8.0)
        };
        frame.show(ui, |ui| {
            ui.horizontal(|ui| {
                // Fixed 52px artwork slot (texture or placeholder) so text never shifts.
                let tex = track.thumb.clone().and_then(|u| self.thumb_for(u));
                let img_resp = match tex {
                    Some(tex) => Some(ui.add(egui::Image::new(egui::load::SizedTexture::new(tex.id(), egui::vec2(52.0, 52.0))).corner_radius(8.0))),
                    None => Some(ui.add_sized([52.0, 52.0], egui::Label::new(egui::RichText::new("♪").size(22.0).color(SUBTEXT)))),
                };
                // egui::Image has no click sense by default; overlay an
                // interact area so the artwork itself is tappable.
                if img_resp.is_some_and(|r| ui.interact(r.rect, r.id.with("thumbclick"), egui::Sense::click()).clicked()) { act = RowAct::Play; }
                ui.add_space(4.0);
                // Bound the text column so titles truncate instead of
                // sliding under the right-side buttons.
                let reserve = if queue_mode { 52.0 } else { 112.0 };
                ui.vertical(|ui| {
                    ui.set_max_width((ui.available_width() - reserve).max(90.0));
                    let t = ui.add(egui::Label::new(egui::RichText::new(&track.title).size(15.0)).sense(egui::Sense::click()).truncate());
                    let a = ui.add(egui::Label::new(egui::RichText::new(track.artist_line()).size(13.0).color(SUBTEXT)).sense(egui::Sense::click()).truncate());
                    if t.clicked() || a.clicked() { act = RowAct::Play; }
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if queue_mode {
                        if ui.add(egui::Button::new(egui::RichText::new("×").size(18.0).color(SUBTEXT)).min_size(egui::vec2(40.0, 40.0))).clicked() {
                            act = RowAct::Remove;
                        }
                    } else if ui.add(egui::Button::new(egui::RichText::new("•••").size(15.0).color(SUBTEXT)).min_size(egui::vec2(40.0, 40.0))).clicked() {
                        act = RowAct::Menu;
                    }
                    // Right-to-left: this fills from the right edge first.
                    if let Some(frac) = buffering {
                        if frac > 1.0 { ui.spinner(); }
                        else { ui.label(format!("{:.0}%", frac * 100.0)); ui.spinner(); }
                    } else if current && !self.player.is_paused() && self.buffering.is_none() {
                        if self.player.finished() { ui.label(egui::RichText::new("♪").color(SUBTEXT)); } else { eq_bars(ui); }
                    } else if track.duration.is_some() || !queue_mode {
                        if let Some(d) = track.duration {
                            ui.label(egui::RichText::new(fmt_dur(d as f32)).color(SUBTEXT));
                        }
                    }
                });
            });
        });
        act
    }

    /// Browse list with per-row ⋮ menus (Play next / Add to queue /
    /// Start radio). Returns the tapped row index to play.
    fn track_list(&mut self, ui: &mut egui::Ui, tracks: &[Track]) -> Option<usize> {
        let mut tapped = None;
        let mut menu_for: Option<Track> = None;
        let mut act_play_next: Option<Track> = None;
        let mut act_add: Option<Track> = None;
        let mut act_radio: Option<Track> = None;
        let mut act_download: Option<Track> = None;
        let mut act_jam_add: Option<Track> = None;
        let mut act_jam_next: Option<Track> = None;
        let menu_open_id = self.menu_track.as_ref().map(|t| t.id.clone());
        egui::ScrollArea::vertical().show(ui, |ui| {
            for (i, t) in tracks.iter().enumerate() {
                match self.track_row(ui, t, false) {
                    RowAct::Play => tapped = Some(i),
                    RowAct::Menu => menu_for = Some(t.clone()),
                    _ => {}
                }
                if menu_open_id.as_deref() == Some(t.id.as_str()) {
                    let row = t.clone();
                    egui::Frame::new().fill(CARD_FILL).corner_radius(10.0).inner_margin(6.0).show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            if ui.add(egui::Button::new("▶ Play next").min_size(egui::vec2(0.0, 40.0))).clicked() { act_play_next = Some(row.clone()); }
                            if ui.add(egui::Button::new("+ Add to queue").min_size(egui::vec2(0.0, 40.0))).clicked() { act_add = Some(row.clone()); }
                            if ui.add(egui::Button::new("📻 Start radio").min_size(egui::vec2(0.0, 40.0))).clicked() { act_radio = Some(row.clone()); }
                            let downloaded = self.downloads.iter().any(|t| t.id == row.id);
                            let busy = self.downloading.contains_key(&row.id);
                            let dl_lbl = if downloaded { "⬇ Downloaded" } else if busy { "⬇ Downloading…" } else { "⬇ Download" };
                            if ui.add_enabled(!downloaded && !busy, egui::Button::new(dl_lbl).min_size(egui::vec2(0.0, 40.0))).clicked() { act_download = Some(row.clone()); }
                            if self.jam_is_guest() && self.jam_queue_ok {
                                if ui.add(egui::Button::new("🎧 Add to Jam").min_size(egui::vec2(0.0, 40.0))).clicked() { act_jam_add = Some(row.clone()); }
                                if ui.add(egui::Button::new("🎧 Jam next").min_size(egui::vec2(0.0, 40.0))).clicked() { act_jam_next = Some(row.clone()); }
                            }
                        });
                    });
                    ui.add_space(4.0);
                }
            }
        });
        if let Some(t) = menu_for {
            self.menu_track = if self.menu_track.as_ref().is_some_and(|m| m.id == t.id) { None } else { Some(t) };
        }
        if let Some(t) = act_play_next { self.play_next(t); }
        if let Some(t) = act_add { self.add_to_queue(t); }
        if let Some(t) = act_radio { self.start_radio(t); }
        if let Some(t) = act_download {
            self.downloading.insert(t.id.clone(), 0.0);
            self.menu_track = None;
            let _ = self.req_tx.send(Req::Download(t));
        }
        if let Some(t) = act_jam_add {
            self.menu_track = None;
            if let Some(j) = &self.jam { j.request(crate::jam::Cmd::Add { track: t }); }
        }
        if let Some(t) = act_jam_next {
            self.menu_track = None;
            if let Some(j) = &self.jam { j.request(crate::jam::Cmd::Next { track: t }); }
        }
        tapped
    }
}

fn empty_state(ui: &mut egui::Ui, icon: &str, title: &str, sub: &str) {
    ui.vertical_centered(|ui| {
        ui.add_space(24.0);
        ui.label(egui::RichText::new(icon).size(48.0).color(SUBTEXT));
        ui.add_space(8.0);
        ui.label(egui::RichText::new(title).size(18.0).strong());
        ui.label(egui::RichText::new(sub).size(14.0).color(SUBTEXT));
    });
}

/// Tiny animated equalizer for the playing row (Morphe/YT-Music style).
fn eq_bars(ui: &mut egui::Ui) {
    let t = ui.ctx().input(|i| i.time) as f32;
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(22.0, 20.0), egui::Sense::hover());
    let painter = ui.painter_at(rect);
    for k in 0..3 {
        let h = 6.0 + 10.0 * (0.5 + 0.5 * (t * 6.0 + k as f32 * 1.3).sin());
        let x = rect.min.x + 2.0 + k as f32 * 7.0;
        painter.rect_filled(egui::Rect::from_min_max(
            egui::pos2(x, rect.max.y - h), egui::pos2(x + 4.0, rect.max.y)), 2, ACCENT);
    }
    let _ = resp;
}

/// Shared entry used by both the desktop `main` and Android `android_main`.
pub fn run(options: eframe::NativeOptions) -> eframe::Result<()> {
    eframe::run_native("KD Music", options, Box::new(|cc| Ok(Box::new(App::new(cc)))))
}

pub fn desktop_options() -> eframe::NativeOptions {
    eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("KD Music (Android shell, desktop dev)")
            .with_inner_size([420.0, 860.0])
            .with_min_inner_size([320.0, 480.0]),
        ..Default::default()
    }
}
