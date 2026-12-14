//! Listen Together ("Jam"): a room on a small relay server that keeps
//! everyone on the same song at the same moment.
//!
//! Ported from desktop KD Music's `src/jam.rs` (same wire protocol, so an
//! Android room joins desktop rooms and vice versa). No audio goes through
//! the server: each member streams from YouTube like any other. The host's
//! app is the authority: it sends the queue and play state, guests follow.
//! Guests' requests (add a song, and pause/skip/seek when the host allows
//! it) go to the host, which applies them and sends the new state.
//!
//! The socket lives on its own thread with a current-thread tokio runtime;
//! the UI talks to it through crossbeam channels and polls per frame
//! (egui repaints at ~5 fps here, which is fine for chat/sync).

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crossbeam_channel::{Receiver, Sender, unbounded};
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;

use crate::core::Track;

/// The relay: KD Music's public relay (chat and the Queen role included,
/// so a code from any KD Music copy joins anywhere). `YTM_JAM_SERVER`
/// overrides it (e.g. `ws://127.0.0.1:8787` for the local relay).
/// On Android there is no env to read; the public relay is the default.
const SERVER: &str = "wss://kdmusic-jam.sudu-mahaththaya.workers.dev";

/// Room codes: no 0/O, 1/I/L, so they survive being read out loud.
pub const ALPHABET: &str = "ABCDEFGHJKMNPQRSTUVWXYZ23456789";
pub const CODE_LEN: usize = 6;

/// A fresh random room code (crypto-random via uuid bytes).
pub fn new_code() -> String {
    let b = uuid::Uuid::new_v4().into_bytes();
    let mut n = u64::from_le_bytes(b[..8].try_into().unwrap());
    let chars = ALPHABET.as_bytes();
    (0..CODE_LEN)
        .map(|_| {
            let c = chars[(n % chars.len() as u64) as usize] as char;
            n /= chars.len() as u64;
            c
        })
        .collect()
}

/// `code` cleaned up (case, spaces, dashes) if it's a valid room code.
pub fn normalize_code(code: &str) -> Option<String> {
    let c: String = code.chars().filter(|c| !c.is_whitespace() && *c != '-').collect::<String>().to_ascii_uppercase();
    let key = if c.len() == CODE_LEN + 2 { c.strip_prefix("JM")? } else { &c };
    (key.len() == CODE_LEN && key.chars().all(|ch| ALPHABET.contains(ch))).then(|| key.to_owned())
}

#[derive(Clone, Debug, Deserialize)]
pub struct Member {
    pub id: String,
    pub name: String,
}

/// The one special role the host can give a member: the Queen.
pub const ROLE_QUEEN: &str = "queen";

pub fn role_known(role: &str) -> bool {
    role == ROLE_QUEEN
}

fn clean_roles(roles: HashMap<String, String>) -> HashMap<String, String> {
    roles.into_iter().filter(|(_, role)| role_known(role)).collect()
}

/// An added occurrence of a song in the room's queue.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct QueueEntry {
    pub id: String,
    pub owner: String,
    pub by: Option<String>,
}

impl QueueEntry {
    pub fn new(owner: String, by: Option<String>) -> Self {
        Self { id: uuid::Uuid::new_v4().to_string(), owner, by }
    }
}

/// Songs one guest may have waiting in the queue at once. Sent as a number,
/// or `null` for no limit. Defaults to 5, the cap before hosts could pick.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct GuestCap(Option<u32>);

impl GuestCap {
    pub const UNLIMITED: Self = Self(None);
    pub const fn songs(n: u32) -> Self {
        Self(Some(n))
    }
    pub fn limit(self) -> Option<u32> {
        self.0
    }
}

impl Default for GuestCap {
    fn default() -> Self {
        Self::songs(5)
    }
}

/// Where playback is, without the queue (the host's periodic heartbeat).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Tick {
    pub vid: String,
    pub pos: u64,
    pub playing: bool,
}

impl Tick {
    /// Position now, given when (locally) it was at `pos`.
    pub fn position_at(&self, at: Instant) -> Duration {
        let pos = Duration::from_millis(self.pos);
        if self.playing { pos + at.elapsed() } else { pos }
    }
}

/// Longest chat message, in characters. The relay enforces the same.
pub const MAX_CHAT_CHARS: usize = 500;
/// Chat messages kept on screen; older ones fall off.
pub const CHAT_KEPT: usize = 100;

/// One line of the room chat. `from` and `name` are the relay's.
#[derive(Clone, Debug, Deserialize)]
pub struct ChatMessage {
    pub id: String,
    pub from: String,
    pub name: String,
    pub text: String,
    #[serde(default)]
    pub ts: i64,
}

/// A chat text as it may be shown: control characters out, trimmed, cut.
pub fn clean_chat(text: &str) -> Option<String> {
    let plain: String = text.chars().filter(|c| !c.is_control()).collect();
    let plain = plain.trim();
    (!plain.is_empty()).then(|| plain.chars().take(MAX_CHAT_CHARS).collect())
}

/// 11 letters, digits, `-` or `_`.
pub fn is_video_id(id: &str) -> bool {
    id.len() == 11 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// An https link to one of the hosts YouTube's pictures come from.
fn youtube_image(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else { return false };
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let ours = |domain: &str| host == domain || host.strip_suffix(domain).is_some_and(|sub| sub.ends_with('.'));
    host.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-') && (ours("ytimg.com") || ours("googleusercontent.com") || ours("ggpht.com"))
}

// ---------------------------------------------------------------------------
// Wire conversion: desktop `model::Track` shape <-> this crate's `Track`.
// Desktop Track has no serde defaults on its core fields, so outgoing
// tracks must carry artists as Link objects, thumbs, album/track_nr/plays.
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct WireLink {
    name: String,
    #[serde(default)]
    id: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct WireThumb {
    #[serde(default)]
    url: String,
    #[serde(default)]
    width: u32,
    #[serde(default)]
    height: u32,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct WireTrack {
    #[serde(default)]
    id: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    artists: Vec<WireLink>,
    #[serde(default)]
    album: Option<WireLink>,
    #[serde(default)]
    duration: Option<u32>,
    #[serde(default)]
    thumbs: Vec<WireThumb>,
    #[serde(default)]
    track_nr: Option<u16>,
    #[serde(default)]
    plays: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    stands_for: Option<String>,
}

impl WireTrack {
    fn from_track(t: &Track) -> Self {
        Self {
            id: t.id.clone(),
            title: t.title.clone(),
            artists: t.artists.iter().enumerate().map(|(i, a)| WireLink {
                name: a.clone(),
                id: t.artist_ids.get(i).filter(|s| !s.is_empty()).cloned(),
            }).collect(),
            duration: t.duration,
            thumbs: t.thumb.as_ref().map(|u| WireThumb { url: u.clone(), width: 226, height: 226 }).into_iter().collect(),
            ..Default::default()
        }
    }

    /// Our Track, or None when the song isn't a plausible YouTube video ID.
    fn to_track(&self) -> Option<Track> {
        if !is_video_id(&self.id) {
            return None;
        }
        if self.stands_for.as_deref().is_some_and(|v| !is_video_id(v)) {
            return None;
        }
        // Only YouTube-hosted pictures are kept (they get fetched for UI).
        let thumb = self.thumbs.iter()
            .filter(|th| youtube_image(&th.url))
            .max_by_key(|th| th.width)
            .map(|th| th.url.clone());
        let pairs: Vec<(String, String)> = self.artists.iter()
            .filter(|a| !a.name.is_empty())
            .map(|a| (a.name.clone(), a.id.clone().unwrap_or_default()))
            .collect();
        let (artists, artist_ids): (Vec<String>, Vec<String>) = pairs.into_iter().unzip();
        Some(Track {
            id: self.id.clone(),
            title: self.title.clone(),
            artists,
            artist_ids,
            duration: self.duration,
            thumb,
        })
    }
}

fn tracks_to_wire(tracks: &[Track]) -> Vec<WireTrack> {
    tracks.iter().map(WireTrack::from_track).collect()
}

fn tracks_from_wire(wire: &[WireTrack]) -> Result<Vec<Track>, String> {
    wire.iter().map(|w| w.to_track().ok_or_else(|| "bad track id".to_owned())).collect()
}

/// The host's queue and playback, as sent to guests.
#[derive(Clone, Debug, Default)]
pub struct RoomState {
    pub queue: Vec<Track>,
    pub index: usize,
    /// Who added which song (video ID -> member name), for display.
    pub by: HashMap<String, String>,
    /// Which member added which song (video ID -> member ID), for the cap.
    pub owner: HashMap<String, String>,
    /// Occurrence metadata aligned with queue rows.
    pub entries: Vec<Option<QueueEntry>>,
    pub vid: String,
    /// Position in ms at `ts`.
    pub pos: u64,
    pub playing: bool,
    /// Set by the host. Missing (older hosts): the old fixed cap.
    pub guest_waiting: GuestCap,
}

impl RoomState {
    /// Position now, given when (locally) it was at `pos`.
    pub fn position_at(&self, at: Instant) -> Duration {
        let pos = Duration::from_millis(self.pos);
        if self.playing { pos + at.elapsed() } else { pos }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct WireRoomState {
    #[serde(default)]
    queue: Vec<WireTrack>,
    #[serde(default)]
    index: usize,
    #[serde(default)]
    by: HashMap<String, String>,
    #[serde(default)]
    owner: HashMap<String, String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    entries: Vec<Option<QueueEntry>>,
    #[serde(default)]
    vid: String,
    #[serde(default)]
    pos: u64,
    #[serde(default)]
    playing: bool,
    #[serde(default)]
    guest_waiting: GuestCap,
}

impl Serialize for RoomState {
    fn serialize<S: serde::Serializer>(&self, ser: S) -> Result<S::Ok, S::Error> {
        WireRoomState {
            queue: tracks_to_wire(&self.queue),
            index: self.index,
            by: self.by.clone(),
            owner: self.owner.clone(),
            entries: self.entries.clone(),
            vid: self.vid.clone(),
            pos: self.pos,
            playing: self.playing,
            guest_waiting: self.guest_waiting,
        }.serialize(ser)
    }
}

impl<'de> Deserialize<'de> for RoomState {
    fn deserialize<D: serde::Deserializer<'de>>(de: D) -> Result<Self, D::Error> {
        let w = WireRoomState::deserialize(de)?;
        let queue = tracks_from_wire(&w.queue).map_err(serde::de::Error::custom)?;
        if !w.vid.is_empty() && !is_video_id(&w.vid) {
            return Err(serde::de::Error::custom("bad vid"));
        }
        if !w.entries.is_empty() {
            let mut ids = std::collections::HashSet::new();
            if w.entries.len() != queue.len() || !w.entries.iter().flatten().all(|e| !e.id.is_empty() && ids.insert(&e.id)) {
                return Err(serde::de::Error::custom("bad entries"));
            }
        }
        Ok(Self {
            queue,
            index: w.index,
            by: w.by,
            owner: w.owner,
            entries: w.entries,
            vid: w.vid,
            pos: w.pos,
            playing: w.playing,
            guest_waiting: w.guest_waiting,
        })
    }
}

/// What a guest asks the host to do.
#[derive(Clone, Debug)]
pub enum Cmd {
    Add { track: Track },
    /// Play next.
    Next { track: Track },
    Toggle,
    Skip,
    Prev,
    Seek { pos: u64 },
    Jump { index: usize },
}

impl Cmd {
    /// Only allowed while the host lets everyone control playback.
    pub fn is_control(&self) -> bool {
        !matches!(self, Cmd::Add { .. } | Cmd::Next { .. })
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "k", rename_all = "lowercase")]
enum WireCmd {
    Add { track: WireTrack },
    Next { track: WireTrack },
    Toggle,
    Skip,
    Prev,
    Seek { pos: u64 },
    Jump { index: usize },
}

impl Serialize for Cmd {
    fn serialize<S: serde::Serializer>(&self, ser: S) -> Result<S::Ok, S::Error> {
        let w = match self {
            Cmd::Add { track } => WireCmd::Add { track: WireTrack::from_track(track) },
            Cmd::Next { track } => WireCmd::Next { track: WireTrack::from_track(track) },
            Cmd::Toggle => WireCmd::Toggle,
            Cmd::Skip => WireCmd::Skip,
            Cmd::Prev => WireCmd::Prev,
            Cmd::Seek { pos } => WireCmd::Seek { pos: *pos },
            Cmd::Jump { index } => WireCmd::Jump { index: *index },
        };
        w.serialize(ser)
    }
}

impl<'de> Deserialize<'de> for Cmd {
    fn deserialize<D: serde::Deserializer<'de>>(de: D) -> Result<Self, D::Error> {
        Ok(match WireCmd::deserialize(de)? {
            WireCmd::Add { track } => Cmd::Add { track: track.to_track().ok_or_else(|| serde::de::Error::custom("bad track"))? },
            WireCmd::Next { track } => Cmd::Next { track: track.to_track().ok_or_else(|| serde::de::Error::custom("bad track"))? },
            WireCmd::Toggle => Cmd::Toggle,
            WireCmd::Skip => Cmd::Skip,
            WireCmd::Prev => Cmd::Prev,
            WireCmd::Seek { pos } => Cmd::Seek { pos },
            WireCmd::Jump { index } => Cmd::Jump { index },
        })
    }
}

#[derive(Debug)]
pub enum Event {
    /// Joined (or rejoined after a dropped connection).
    Welcome { you: String, host: String, control: bool, queue: bool, members: Vec<Member>, roles: HashMap<String, String>, chat: Vec<ChatMessage> },
    Members { host: String, members: Vec<Member> },
    /// The host's special roles, by member id (everyone gets the whole map).
    Roles { roles: HashMap<String, String> },
    /// What guests may do: control playback, add songs.
    Control { on: bool, queue: bool },
    /// The host's state; `Instant` is when (locally) playback was at `state.pos`.
    State(RoomState, Instant),
    Tick(Tick, Instant),
    /// For the host: a guest's request.
    Req { from: String, name: String, cmd: Cmd },
    /// A line of room chat, the sender's own included (the relay echoes it).
    Chat(ChatMessage),
    /// A request the server turned down (`denied`, `rate`, `bad`).
    Notice(String),
    /// The connection is gone for good: a reason to show.
    Closed(String),
    Reconnecting,
}

enum Out {
    Text(String),
    Leave,
}

pub struct Jam {
    pub code: String,
    out: mpsc::UnboundedSender<Out>,
    events: Receiver<Event>,
}

fn unix_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

fn percent_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

impl Jam {
    /// Connect to room `code`: `create` starts it (we're the host), otherwise join.
    /// Runs the socket on a dedicated thread with its own current-thread
    /// tokio runtime; returns immediately.
    pub fn start(code: String, create: bool, name: String) -> Jam {
        let (out_tx, out_rx) = mpsc::unbounded_channel();
        let (ev_tx, ev_rx) = unbounded::<Event>();
        let conn = Conn {
            code: code.clone(),
            create,
            name,
            events: ev_tx,
            offset: Arc::new(AtomicI64::new(0)),
        };
        std::thread::Builder::new()
            .name("jam".into())
            .spawn(move || {
                let rt = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build();
                if let Ok(rt) = rt {
                    rt.block_on(conn.run(out_rx));
                }
            })
            .ok();
        Jam { code, out: out_tx, events: ev_rx }
    }

    pub fn try_recv(&self) -> Option<Event> {
        self.events.try_recv().ok()
    }

    fn send(&self, v: serde_json::Value) {
        let _ = self.out.send(Out::Text(v.to_string()));
    }

    /// One serialization straight to the wire, where `send` would first
    /// build a `Value` tree. State is the big one and goes out per change.
    fn send_tagged<T: Serialize>(&self, kind: &str, v: &T) -> usize {
        #[derive(Serialize)]
        struct Stamped<'a, T: Serialize> {
            t: &'a str,
            #[serde(flatten)]
            v: &'a T,
        }
        match serde_json::to_string(&Stamped { t: kind, v }) {
            Ok(s) => {
                let len = s.len();
                let _ = self.out.send(Out::Text(s));
                len
            }
            Err(_) => 0,
        }
    }

    /// The frame's size in bytes (0 when it could not be written).
    pub fn send_state(&self, s: &RoomState) -> usize {
        self.send_tagged("state", s)
    }

    pub fn send_tick(&self, t: &Tick) {
        self.send_tagged("tick", t);
    }

    /// A line of room chat. The relay stamps who sent it and echoes it to
    /// everyone, the sender included.
    pub fn send_chat(&self, text: &str) -> bool {
        let Some(text) = clean_chat(text) else { return false };
        self.send(serde_json::json!({ "t": "chat", "id": uuid::Uuid::new_v4().to_string(), "text": text }));
        true
    }

    /// Host: give a member a special role (the Queen), or take it away.
    pub fn set_role(&self, member: &str, role: Option<&str>) {
        self.send(serde_json::json!({ "t": "role", "id": member, "role": role }));
    }

    /// Host: let guests control playback (`on`) and add songs (`queue`).
    pub fn set_control(&self, on: bool, queue: bool) {
        self.send(serde_json::json!({ "t": "control", "on": on, "queue": queue }));
    }

    pub fn request(&self, cmd: Cmd) {
        self.send(serde_json::json!({ "t": "req", "cmd": cmd }));
    }

    /// Host: close the room for everyone.
    pub fn end(&self) {
        self.send(serde_json::json!({ "t": "end" }));
    }

    pub fn leave(&self) {
        let _ = self.out.send(Out::Leave);
    }
}

impl Drop for Jam {
    fn drop(&mut self) {
        self.leave();
    }
}

#[derive(Deserialize)]
#[serde(tag = "t", rename_all = "lowercase")]
enum In {
    Welcome {
        you: String,
        host: String,
        control: bool,
        #[serde(default = "yes")]
        queue: bool,
        members: Vec<Member>,
        #[serde(default)]
        roles: HashMap<String, String>,
        #[serde(default)]
        chat: Vec<ChatMessage>,
        state: Option<Stamped<RoomState>>,
        tick: Option<Stamped<Tick>>,
        now: i64,
    },
    Members { host: String, members: Vec<Member> },
    Roles {
        #[serde(default)]
        roles: HashMap<String, String>,
    },
    Control {
        on: bool,
        #[serde(default = "yes")]
        queue: bool,
    },
    State(Stamped<RoomState>),
    Tick(Stamped<Tick>),
    Req { from: String, name: String, cmd: Cmd },
    Chat(ChatMessage),
    Pong { c: i64, s: i64 },
    Error { code: String, msg: Option<String> },
    Ended,
}

impl In {
    /// Chat lines cleaned again on the way in; the song checks already
    /// happened inside `RoomState`/`Cmd` deserialization.
    fn checked(self) -> Option<Self> {
        Some(match self {
            In::Welcome { you, host, control, queue, members, roles, chat, state, tick, now } => {
                let roles = clean_roles(roles);
                let chat = chat.into_iter().filter_map(checked_chat).collect();
                In::Welcome { you, host, control, queue, members, roles, chat, state, tick, now }
            }
            In::Chat(m) => In::Chat(checked_chat(m)?),
            In::Roles { roles } => In::Roles { roles: clean_roles(roles) },
            m => m,
        })
    }
}

fn checked_chat(mut m: ChatMessage) -> Option<ChatMessage> {
    m.text = clean_chat(&m.text)?;
    Some(m)
}

#[derive(Deserialize)]
struct Stamped<T> {
    #[serde(flatten)]
    v: T,
    ts: i64,
}

fn yes() -> bool {
    true
}

/// Why a connection ended.
enum End {
    /// Left, or the room ended: nothing to show or retry.
    Done(Option<String>),
    /// The server refused us (bad code, full...): show it, don't retry.
    Refused(String),
    /// The network dropped: try again.
    Dropped(String),
}

struct Conn {
    code: String,
    create: bool,
    name: String,
    events: Sender<Event>,
    /// Server clock minus ours, in ms.
    offset: Arc<AtomicI64>,
}

impl Conn {
    fn emit(&self, e: Event) {
        let _ = self.events.send(e);
    }

    /// When (locally) the server time `ts` was.
    fn local_instant(&self, ts: i64) -> Instant {
        let age = (unix_ms() + self.offset.load(Ordering::Relaxed) - ts).clamp(0, 60_000);
        Instant::now() - Duration::from_millis(age as u64)
    }

    async fn run(mut self, mut out: mpsc::UnboundedReceiver<Out>) {
        let mut retries = 0;
        loop {
            let started = Instant::now();
            let end = self.session(&mut out).await;
            if started.elapsed() > Duration::from_secs(120) {
                retries = 0;
            }
            match end {
                End::Done(msg) => {
                    if let Some(m) = msg {
                        self.emit(Event::Closed(m));
                    }
                    return;
                }
                End::Refused(msg) => {
                    self.emit(Event::Closed(msg));
                    return;
                }
                End::Dropped(e) => {
                    log::warn!("jam: connection dropped: {e}");
                    self.create = false;
                    retries += 1;
                    if retries > 6 {
                        self.emit(Event::Closed("Connection to the room was lost.".to_owned()));
                        return;
                    }
                    self.emit(Event::Reconnecting);
                    tokio::time::sleep(Duration::from_secs(2 * retries)).await;
                    if matches!(out.try_recv(), Ok(Out::Leave)) || out.is_closed() {
                        return;
                    }
                }
            }
        }
    }

    async fn session(&mut self, out: &mut mpsc::UnboundedReceiver<Out>) -> End {
        let base = SERVER;
        let create = if self.create { "1" } else { "0" };
        let url = format!(
            "{}/jam/{}?create={}&name={}&v=1",
            base.trim_end_matches('/'),
            self.code,
            create,
            percent_encode(&self.name)
        );
        // Resolve and connect ourselves, briefly trying each address:
        // `connect_async` tries IPv6 first and can hang on it for minutes
        // on IPv6-preferred networks (observed: repeated 10s timeouts).
        let (host, port) = {
            let rest = base.split("://").nth(1).unwrap_or("kdmusic-jam.sudu-mahaththaya.workers.dev");
            let host = rest.split('/').next().unwrap_or(rest).to_owned();
            let port = if base.starts_with("wss://") || base.starts_with("https://") { 443 } else { 80 };
            (host, port)
        };
        let mut tcp = None;
        if let Ok(addrs) = tokio::net::lookup_host((host.as_str(), port)).await {
            for addr in addrs {
                match tokio::time::timeout(Duration::from_secs(3), tokio::net::TcpStream::connect(addr)).await {
                    Ok(Ok(s)) => {
                        tcp = Some(s);
                        break;
                    }
                    _ => continue,
                }
            }
        }
        let Some(tcp) = tcp else {
            return End::Dropped("could not connect".into());
        };
        let ws = match tokio::time::timeout(Duration::from_secs(10), tokio_tungstenite::client_async_tls(&url, tcp)).await {
            Ok(Ok((ws, _))) => ws,
            Ok(Err(e)) => return End::Dropped(e.to_string()),
            Err(_) => return End::Dropped("timed out".into()),
        };
        let (mut tx, mut rx) = ws.split();
        let mut keepalive = tokio::time::interval(Duration::from_secs(25));
        keepalive.tick().await;
        let mut sync = tokio::time::interval(Duration::from_millis(200));
        let mut pings_left = 0u32;
        let mut best_rtt = i64::MAX;
        let mut last_rx = Instant::now();
        loop {
            tokio::select! {
                msg = out.recv() => match msg {
                    Some(Out::Text(t)) => {
                        if let Err(e) = tx.send(Message::text(t)).await {
                            return End::Dropped(e.to_string());
                        }
                    }
                    Some(Out::Leave) | None => {
                        let _ = tx.send(Message::text(r#"{"t":"bye"}"#)).await;
                        let _ = tx.close().await;
                        return End::Done(None);
                    }
                },
                _ = keepalive.tick() => {
                    if last_rx.elapsed() > Duration::from_secs(60) {
                        return End::Dropped("no reply from the server".into());
                    }
                    if let Err(e) = tx.send(Message::text("ping")).await {
                        return End::Dropped(e.to_string());
                    }
                }
                _ = sync.tick(), if pings_left > 0 => {
                    pings_left -= 1;
                    let _ = tx.send(Message::text(format!(r#"{{"t":"ping","c":{}}}"#, unix_ms()))).await;
                }
                msg = rx.next() => {
                    last_rx = Instant::now();
                    let text = match msg {
                        Some(Ok(Message::Text(t))) => t,
                        Some(Ok(Message::Close(_))) | None => return End::Dropped("closed by server".into()),
                        Some(Ok(_)) => continue,
                        Some(Err(e)) => return End::Dropped(e.to_string()),
                    };
                    if text.as_str() == "pong" {
                        continue;
                    }
                    let Ok(m) = serde_json::from_str::<In>(&text) else {
                        log::warn!("jam: unreadable message {text}");
                        continue;
                    };
                    let Some(m) = m.checked() else {
                        log::warn!("jam: dropped a chat line that was empty after cleaning");
                        continue;
                    };
                    match m {
                        In::Welcome { you, host, control, queue, members, roles, chat, state, tick, now } => {
                            self.offset.store(now - unix_ms(), Ordering::Relaxed);
                            pings_left = 5;
                            self.create = false;
                            self.emit(Event::Welcome { you, host, control, queue, members, roles: clean_roles(roles), chat });
                            if let Some(s) = state {
                                let at = self.local_instant(s.ts);
                                self.emit(Event::State(s.v, at));
                            }
                            if let Some(t) = tick {
                                let at = self.local_instant(t.ts);
                                self.emit(Event::Tick(t.v, at));
                            }
                        }
                        In::Members { host, members } => self.emit(Event::Members { host, members }),
                        In::Roles { roles } => self.emit(Event::Roles { roles: clean_roles(roles) }),
                        In::Control { on, queue } => self.emit(Event::Control { on, queue }),
                        In::State(s) => {
                            let at = self.local_instant(s.ts);
                            self.emit(Event::State(s.v, at));
                        }
                        In::Tick(t) => {
                            let at = self.local_instant(t.ts);
                            self.emit(Event::Tick(t.v, at));
                        }
                        In::Req { from, name, cmd } => self.emit(Event::Req { from, name, cmd }),
                        In::Chat(m) => self.emit(Event::Chat(m)),
                        In::Pong { c, s } => {
                            let rtt = unix_ms() - c;
                            if rtt >= 0 && rtt < best_rtt {
                                best_rtt = rtt;
                                self.offset.store(s - (c + rtt / 2), Ordering::Relaxed);
                            }
                        }
                        In::Error { code, msg } => {
                            let text = match code.as_str() {
                                "not_found" => "That room doesn't exist (yet) — check the code, or host it yourself.".to_owned(),
                                "taken" => "That code is taken — try another room code.".to_owned(),
                                "full" => "That room is full (16 people max).".to_owned(),
                                "denied" => match msg.as_deref() {
                                    Some("Only the host can control playback") => "Only the host can control playback.".to_owned(),
                                    Some("The host turned off adding songs") => "The host turned off adding songs.".to_owned(),
                                    Some(m) if !m.eq_ignore_ascii_case("only the host can do that") => m.to_owned(),
                                    _ => "Only the host can do that.".to_owned(),
                                },
                                "rate" => "Slow down a bit — the relay is rate-limiting you.".to_owned(),
                                "bad" if msg.as_deref() == Some("unknown message type") => "This room's relay doesn't support chat yet.".to_owned(),
                                "bad" => msg.unwrap_or_else(|| code.clone()),
                                _ => msg.unwrap_or(code.clone()),
                            };
                            if matches!(code.as_str(), "denied" | "rate" | "bad") {
                                self.emit(Event::Notice(text));
                            } else {
                                return End::Refused(text);
                            }
                        }
                        In::Ended => return End::Done(Some("The host ended the jam.".to_owned())),
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes() {
        for _ in 0..50 {
            let c = new_code();
            assert_eq!(normalize_code(&c).as_deref(), Some(c.as_str()));
            assert_eq!(normalize_code(&format!("JM{c}")).as_deref(), Some(c.as_str()));
        }
        assert_eq!(normalize_code(" abc-234 ").as_deref(), Some("ABC234"));
        assert_eq!(normalize_code(" jmab-c234 ").as_deref(), Some("ABC234"));
        assert_eq!(normalize_code("JMABC234").as_deref(), Some("ABC234"));
        assert_eq!(normalize_code("JMAB23").as_deref(), Some("JMAB23"));
        assert_eq!(normalize_code("JMJMAB23").as_deref(), Some("JMAB23"));
        assert_eq!(normalize_code("XXAB-C234"), None);
        assert_eq!(normalize_code("JMAB-C23O"), None);
        assert_eq!(normalize_code("ABC2345"), None);
    }

    #[test]
    fn wire_track_matches_desktop_shape() {
        let t = Track {
            id: "dQw4w9WgXcQ".into(),
            title: "Song".into(),
            artists: vec!["A".into(), "B".into()],
            artist_ids: vec!["UCAAAAAAAAAAAAAAAAAAAAAA".into(), String::new()],
            duration: Some(200),
            thumb: Some("https://i.ytimg.com/vi/dQw4w9WgXcQ/hqdefault.jpg".into()),
        };
        let v: serde_json::Value = serde_json::to_value(WireTrack::from_track(&t)).unwrap();
        // Desktop Track deserialization needs every core field present.
        for k in ["id", "title", "artists", "album", "duration", "thumbs", "track_nr", "plays"] {
            assert!(v.get(k).is_some(), "missing {k} in {v}");
        }
        assert_eq!(v["artists"][0]["name"], "A");
        assert_eq!(v["thumbs"][0]["url"], "https://i.ytimg.com/vi/dQw4w9WgXcQ/hqdefault.jpg");
        // ...and a desktop-shaped track converts back to ours.
        let back: WireTrack = serde_json::from_value(serde_json::json!({
            "id": "dQw4w9WgXcQ", "title": "Song",
            "artists": [{"name": "A", "id": "UCx"}],
            "album": null, "duration": 200,
            "thumbs": [{"url": "https://i.ytimg.com/vi/dQw4w9WgXcQ/hqdefault.jpg", "width": 60, "height": 60}],
            "track_nr": null, "plays": null
        })).unwrap();
        let ours = back.to_track().unwrap();
        assert_eq!(ours.artists, vec!["A".to_string()]);
        assert_eq!(ours.thumb.as_deref(), Some("https://i.ytimg.com/vi/dQw4w9WgXcQ/hqdefault.jpg"));
        // A path-like id is not a song.
        let bad = WireTrack { id: "../../../../x".into(), ..Default::default() };
        assert!(bad.to_track().is_none());
        let evil = WireTrack {
            id: "dQw4w9WgXcQ".into(),
            thumbs: vec![WireThumb { url: "https://evil.example/a.jpg".into(), width: 60, height: 60 }],
            ..Default::default()
        };
        assert!(evil.to_track().unwrap().thumb.is_none());
    }

    #[test]
    fn parses_server_messages() {
        let m: In = serde_json::from_str(r#"{"t":"tick","vid":"x","pos":1200,"playing":true,"ts":5}"#).unwrap();
        assert!(matches!(m, In::Tick(Stamped { ts: 5, .. })));
        let m: In = serde_json::from_str(r#"{"t":"req","from":"a","name":"Sam","cmd":{"k":"seek","pos":3000}}"#).unwrap();
        assert!(matches!(m, In::Req { cmd: Cmd::Seek { pos: 3000 }, .. }));
        let m: In = serde_json::from_str(r#"{"t":"welcome","you":"a","host":"a","control":false,"members":[{"id":"a","name":"Sam"}],"state":null,"tick":null,"now":1}"#).unwrap();
        assert!(matches!(m, In::Welcome { .. }));
        // A state with a path-like song id fails to parse (whole frame dropped).
        let bad = r#"{"t":"state","queue":[{"id":"../../../../x","title":"","artists":[],"album":null,"duration":null,"thumbs":[],"track_nr":null,"plays":null}],"index":0,"by":{},"vid":"","pos":0,"playing":false,"ts":5}"#;
        assert!(serde_json::from_str::<In>(bad).is_err());
    }

    #[test]
    fn chat_is_cleaned_and_cut() {
        assert_eq!(clean_chat("  hi\u{7} there  ").as_deref(), Some("hi there"));
        assert_eq!(clean_chat(" \u{1}\t "), None);
        assert_eq!(clean_chat(&"x".repeat(MAX_CHAT_CHARS + 50)).map(|s| s.chars().count()), Some(MAX_CHAT_CHARS));
    }

    #[test]
    fn cap_survives_the_wire() {
        let cap = |extra: &str| {
            let m: In = serde_json::from_str(&format!(r#"{{"t":"state","queue":[],"index":0,"by":{{}},"vid":"","pos":0,"playing":false,"ts":5{extra}}}"#)).unwrap();
            let Some(In::State(s)) = m.checked() else { panic!("not a state") };
            s.v.guest_waiting.limit()
        };
        assert_eq!(cap(""), Some(5));
        assert_eq!(cap(r#","guest_waiting":null"#), None);
        assert_eq!(cap(r#","guest_waiting":20"#), Some(20));
    }
}
