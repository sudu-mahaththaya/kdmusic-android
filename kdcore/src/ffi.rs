//! UniFFI surface for the Kotlin/Compose UI.
//! Design rule (batch across the boundary): every method is one
//! high-level command returning a complete JSON payload, never
//! per-row/per-frame calls. Playback itself runs natively in Kotlin
//! (android.media.MediaPlayer) off URLs resolved here.

use std::collections::HashMap;
use std::sync::Mutex;

use serde_json::{Value, json};

use crate::core::{self, Card, Client, Track};
use crate::jam::{self, Cmd, Event, GuestCap, Jam, RoomState, Tick};

#[derive(Debug, uniffi::Error)]
pub enum FfiError {
    Msg(String),
}

impl std::fmt::Display for FfiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FfiError::Msg(m) => write!(f, "{m}"),
        }
    }
}
impl std::error::Error for FfiError {}

type FResult<T> = Result<T, FfiError>;
fn err<T>(e: impl std::fmt::Display) -> FResult<T> {
    Err(FfiError::Msg(e.to_string()))
}

pub fn track_json(t: &Track) -> Value {
    json!({
        "id": t.id,
        "title": t.title,
        "artists": t.artists,
        "artist_ids": t.artist_ids,
        "duration": t.duration,
        "thumb": t.thumb,
    })
}

pub fn parse_track(v: &Value) -> Track {
    Track {
        id: v["id"].as_str().unwrap_or_default().into(),
        title: v["title"].as_str().unwrap_or_default().into(),
        artists: v["artists"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_owned)).collect()).unwrap_or_default(),
        artist_ids: v["artist_ids"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_owned)).collect()).unwrap_or_default(),
        duration: v["duration"].as_u64().map(|d| d as u32),
        thumb: v["thumb"].as_str().map(str::to_owned),
    }
}

fn tracks_json(ts: &[Track]) -> Value {
    Value::Array(ts.iter().map(track_json).collect())
}

fn card_json(c: &Card) -> Value {
    json!({"title": c.title, "subtitle": c.subtitle, "browseId": c.browse_id, "thumb": c.thumb})
}

fn cards_json(cs: &[Card]) -> Value {
    Value::Array(cs.iter().map(card_json).collect())
}

fn string_map(m: &HashMap<String, String>) -> Value {
    Value::Object(m.iter().map(|(k, v)| (k.clone(), Value::String(v.clone()))).collect())
}

fn parse_string_map(v: &Value) -> HashMap<String, String> {
    v.as_object().map(|o| o.iter().filter_map(|(k, x)| x.as_str().map(|s| (k.clone(), s.to_owned()))).collect()).unwrap_or_default()
}

/// The core client: holds one tokio runtime + InnerTube client.
/// Every method blocks the calling (Kotlin IO) thread on that runtime;
/// callers must dispatch from background threads, exactly like the
/// old egui backend threads did.
#[derive(uniffi::Object)]
pub struct Core {
    rt: tokio::runtime::Runtime,
    client: Client,
}

#[uniffi::export]
impl Core {
    #[uniffi::constructor]
    pub fn new() -> Self {
        Self {
            rt: tokio::runtime::Builder::new_multi_thread().enable_all().build().expect("tokio runtime"),
            client: Client::new(),
        }
    }

    pub fn fetch_home(&self) -> FResult<String> {
        match self.rt.block_on(self.client.home()) {
            Ok((tracks, cards)) => Ok(json!({"tracks": tracks_json(&tracks), "cards": cards_json(&cards)}).to_string()),
            Err(e) => err(e),
        }
    }

    /// filter: "songs" | "albums" | "playlists" | "artists"
    pub fn search(&self, query: String, filter: String) -> FResult<String> {
        let out = self.rt.block_on(async {
            if filter == "songs" {
                let tracks = self.client.search_songs(&query).await?;
                Ok::<_, anyhow::Error>(json!({"tracks": tracks_json(&tracks), "cards": []}))
            } else {
                let params = match filter.as_str() {
                    "albums" => core::ALBUMS_PARAMS,
                    "artists" => core::ARTISTS_PARAMS,
                    _ => core::PLAYLISTS_PARAMS,
                };
                let v = self.client.search_filter(&query, params).await?;
                Ok(json!({"tracks": tracks_json(&core::search_tracks(&v)), "cards": cards_json(&core::search_cards(&v))}))
            }
        });
        match out {
            Ok(v) => Ok(v.to_string()),
            Err(e) => err(e),
        }
    }

    pub fn fetch_page(&self, browse_id: String) -> FResult<String> {
        match self.rt.block_on(self.client.playlist_tracks(&browse_id)) {
            Ok(tracks) => Ok(json!({"tracks": tracks_json(&tracks)}).to_string()),
            Err(e) => err(e),
        }
    }

    pub fn fetch_radio(&self, video_id: String) -> FResult<String> {
        match self.rt.block_on(self.client.radio_tracks(&video_id)) {
            Ok(tracks) => Ok(json!({"tracks": tracks_json(&tracks)}).to_string()),
            Err(e) => err(e),
        }
    }

    /// One song by video id (deep links). Empty string when not found.
    pub fn fetch_track(&self, video_id: String) -> FResult<String> {
        match self.rt.block_on(self.client.song_by_id(&video_id)) {
            Ok(Some(t)) => Ok(track_json(&t).to_string()),
            Ok(None) => Ok(String::new()),
            Err(e) => err(e),
        }
    }

    pub fn fetch_charts(&self) -> FResult<String> {
        match self.rt.block_on(self.client.charts()) {
            Ok((tracks, cards)) => Ok(json!({"tracks": tracks_json(&tracks), "cards": cards_json(&cards)}).to_string()),
            Err(e) => err(e),
        }
    }

    pub fn fetch_moods(&self) -> FResult<String> {
        match self.rt.block_on(self.client.moods()) {
            Ok(groups) => Ok(json!({"groups": groups.iter().map(|(title, items)| json!({
                "title": title,
                "items": items.iter().map(|(label, params)| json!({"label": label, "params": params})).collect::<Vec<_>>(),
            })).collect::<Vec<_>>()}).to_string()),
            Err(e) => err(e),
        }
    }

    pub fn fetch_mood_cards(&self, params: String) -> FResult<String> {
        match self.rt.block_on(self.client.mood_cards(&params)) {
            Ok(cards) => Ok(json!({"cards": cards_json(&cards)}).to_string()),
            Err(e) => err(e),
        }
    }

    /// Resolve a playable AAC stream URL (visionOS, unciphered).
    /// Returns the URL only; the bytes stream natively in Kotlin.
    pub fn resolve_stream(&self, video_id: String) -> FResult<String> {
        match self.rt.block_on(self.client.aac_stream(&video_id)) {
            Ok(s) => Ok(s.url),
            Err(e) => err(e),
        }
    }

    pub fn fetch_lyrics(&self, video_id: String, title: String, artist: String, duration_secs: i64) -> FResult<String> {
        let track = Track {
            id: video_id,
            title,
            artists: if artist.is_empty() { vec![] } else { vec![artist] },
            artist_ids: vec![],
            duration: if duration_secs < 0 { None } else { Some(duration_secs as u32) },
            thumb: None,
        };
        match self.rt.block_on(self.client.lyrics(&track)) {
            Ok(lines) => Ok(Value::Array(lines.iter().map(|(t, text)| json!({"t": t, "text": text})).collect()).to_string()),
            Err(e) => err(e),
        }
    }

    pub fn list_downloads(&self) -> String {
        tracks_json(&core::list_downloads()).to_string()
    }

    pub fn downloaded_path(&self, video_id: String) -> String {
        let p = core::download_path(&video_id);
        if p.exists() { p.to_string_lossy().into_owned() } else { String::new() }
    }

    /// Download a track's AAC file into app-private storage. Returns its path.
    pub fn download_track(&self, track_json_str: String) -> FResult<String> {
        let v: Value = match serde_json::from_str(&track_json_str) {
            Ok(v) => v,
            Err(e) => return err(e),
        };
        let track = parse_track(&v);
        let existing = core::download_path(&track.id);
        if existing.exists() {
            return Ok(existing.to_string_lossy().into_owned());
        }
        let client = &self.client;
        let bytes = match self.rt.block_on(async {
            let s = client.aac_stream(&track.id).await?;
            client.fetch_stream(&s).await
        }) {
            Ok(b) => b,
            Err(e) => return err(e),
        };
        match core::store_download(&track, &bytes) {
            Ok(p) => Ok(p.to_string_lossy().into_owned()),
            Err(e) => err(e),
        }
    }

    pub fn remove_download(&self, video_id: String) {
        core::remove_download(&video_id);
    }

    pub fn new_jam_code(&self) -> String {
        jam::new_code()
    }
}

fn state_json(s: &RoomState) -> Value {
    json!({
        "queue": tracks_json(&s.queue),
        "index": s.index,
        "vid": s.vid,
        "pos": s.pos,
        "playing": s.playing,
        "by": string_map(&s.by),
        "owner": string_map(&s.owner),
        "guestCap": s.guest_waiting.limit(),
    })
}

fn parse_state(v: &Value) -> RoomState {
    let queue: Vec<Track> = v["queue"].as_array().map(|a| a.iter().map(parse_track).collect()).unwrap_or_default();
    let guest_waiting = match &v["guestCap"] {
        Value::Null => GuestCap::UNLIMITED,
        Value::Number(n) => GuestCap::songs(n.as_u64().unwrap_or(5) as u32),
        _ => GuestCap::default(),
    };
    RoomState {
        queue,
        index: v["index"].as_u64().unwrap_or(0) as usize,
        by: parse_string_map(&v["by"]),
        owner: parse_string_map(&v["owner"]),
        entries: Vec::new(),
        vid: v["vid"].as_str().unwrap_or_default().into(),
        pos: v["pos"].as_u64().unwrap_or(0),
        playing: v["playing"].as_bool().unwrap_or(false),
        guest_waiting,
    }
}

fn cmd_json(c: &Cmd) -> Value {
    match c {
        Cmd::Add { track } => json!({"k": "add", "track": track_json(track)}),
        Cmd::Next { track } => json!({"k": "next", "track": track_json(track)}),
        Cmd::Toggle => json!({"k": "toggle"}),
        Cmd::Skip => json!({"k": "skip"}),
        Cmd::Prev => json!({"k": "prev"}),
        Cmd::Seek { pos } => json!({"k": "seek", "pos": pos}),
        Cmd::Jump { index } => json!({"k": "jump", "index": index}),
    }
}

fn parse_cmd(v: &Value) -> Option<Cmd> {
    Some(match v["k"].as_str()? {
        "add" => Cmd::Add { track: parse_track(&v["track"]) },
        "next" => Cmd::Next { track: parse_track(&v["track"]) },
        "toggle" => Cmd::Toggle,
        "skip" => Cmd::Skip,
        "prev" => Cmd::Prev,
        "seek" => Cmd::Seek { pos: v["pos"].as_u64()? },
        "jump" => Cmd::Jump { index: v["index"].as_u64()? as usize },
        _ => return None,
    })
}

fn event_json(ev: Event) -> Value {
    match ev {
        Event::Welcome { you, host, control, queue, members, roles, chat } => json!({
            "type": "welcome", "you": you, "host": host, "control": control, "queue": queue,
            "members": members.iter().map(|m| json!({"id": m.id, "name": m.name})).collect::<Vec<_>>(),
            "roles": string_map(&roles),
            "chat": chat.iter().map(|c| json!({"id": c.id, "from": c.from, "name": c.name, "text": c.text, "ts": c.ts})).collect::<Vec<_>>(),
        }),
        Event::Members { host, members } => json!({
            "type": "members", "host": host,
            "members": members.iter().map(|m| json!({"id": m.id, "name": m.name})).collect::<Vec<_>>(),
        }),
        Event::Roles { roles } => json!({"type": "roles", "roles": string_map(&roles)}),
        Event::Control { on, queue } => json!({"type": "control", "on": on, "queue": queue}),
        Event::State(state, _) => json!({"type": "state", "state": state_json(&state)}),
        Event::Tick(t, _) => json!({"type": "tick", "vid": t.vid, "pos": t.pos, "playing": t.playing}),
        Event::Req { from, name, cmd } => json!({"type": "req", "from": from, "name": name, "cmd": cmd_json(&cmd)}),
        Event::Chat(c) => json!({"type": "chat", "id": c.id, "from": c.from, "name": c.name, "text": c.text, "ts": c.ts}),
        Event::Notice(s) => json!({"type": "notice", "text": s}),
        Event::Closed(s) => json!({"type": "closed", "text": s}),
        Event::Reconnecting => json!({"type": "reconnecting"}),
    }
}

/// Jam session handle: `start`ed once, then polled for events and fed
/// commands. All JSON, one call per UI tick — no per-frame chatter.
#[derive(uniffi::Object)]
pub struct JamHandle {
    inner: Mutex<Option<Jam>>,
}

#[uniffi::export]
impl JamHandle {
    #[uniffi::constructor]
    pub fn new() -> Self {
        Self { inner: Mutex::new(None) }
    }

    pub fn start(&self, code: String, create: bool, name: String) {
        *self.inner.lock().unwrap() = Some(Jam::start(code, create, name));
    }

    /// Drain pending events as JSON strings (empty when none).
    pub fn poll_events(&self) -> Vec<String> {
        let guard = self.inner.lock().unwrap();
        let Some(jam) = guard.as_ref() else { return Vec::new() };
        let mut out = Vec::new();
        while let Some(ev) = jam.try_recv() {
            out.push(event_json(ev).to_string());
        }
        out
    }

    pub fn send_state(&self, state_json_str: String) {
        let Ok(v) = serde_json::from_str::<Value>(&state_json_str) else { return };
        if let Some(jam) = self.inner.lock().unwrap().as_ref() {
            jam.send_state(&parse_state(&v));
        }
    }

    pub fn send_tick(&self, video_id: String, pos_ms: u64, playing: bool) {
        if let Some(jam) = self.inner.lock().unwrap().as_ref() {
            jam.send_tick(&Tick { vid: video_id, pos: pos_ms, playing });
        }
    }

    pub fn send_chat(&self, text: String) -> bool {
        self.inner.lock().unwrap().as_ref().map(|j| j.send_chat(&text)).unwrap_or(false)
    }

    /// role: "queen" to crown, "" to clear.
    pub fn set_role(&self, member_id: String, role: String) {
        if let Some(jam) = self.inner.lock().unwrap().as_ref() {
            jam.set_role(&member_id, if role.is_empty() { None } else { Some(&role) });
        }
    }

    pub fn set_control(&self, on: bool, queue: bool) {
        if let Some(jam) = self.inner.lock().unwrap().as_ref() {
            jam.set_control(on, queue);
        }
    }

    /// Guest request from a cmd JSON (see `cmd_json` shape).
    pub fn send_cmd(&self, cmd_json_str: String) {
        let Ok(v) = serde_json::from_str::<Value>(&cmd_json_str) else { return };
        let Some(cmd) = parse_cmd(&v) else { return };
        if let Some(jam) = self.inner.lock().unwrap().as_ref() {
            jam.request(cmd);
        }
    }

    pub fn end(&self) {
        if let Some(jam) = self.inner.lock().unwrap().as_ref() {
            jam.end();
        }
        *self.inner.lock().unwrap() = None;
    }

    pub fn leave(&self) {
        if let Some(jam) = self.inner.lock().unwrap().as_ref() {
            jam.leave();
        }
        *self.inner.lock().unwrap() = None;
    }
}
