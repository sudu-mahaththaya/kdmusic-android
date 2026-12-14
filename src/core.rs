//! Portable core of ytm-rs, adapted from `upstream/src/{ytmapi,ytm,innertube}.rs`
//! (GPL-3.0, same licence). What upstream keeps in three entangled modules —
//! transport (`ytmapi.rs`), response parsing (`ytm.rs`, 5.6k lines) and player
//! resolution (`innertube.rs`) — is reduced here to the signed-out subset an
//! Android MVP needs: WEB_REMIX browse/search + visionOS stream picking.
//! Desktop-only machinery (sign-in cookies/SAPISID, system keyring, proxy,
//! video, downloads, lyrics, jam) is intentionally not ported; see ../README.md.

use std::collections::HashMap;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};

pub const UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Safari/537.36";
const VISIONOS_UA: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 15_7_3) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.0 Safari/605.1.15";
const ORIGIN: &str = "https://music.youtube.com";
const CONSENT: &str = "SOCS=CAISAiAD";
const FALLBACK_VERSION: &str = "1.20261006.10.00";
/// Search filter params, as upstream `ytm::Filter::params`.
pub const SONGS_PARAMS: &str = "EgWKAQIIAWoQEAMQBBAJEAoQBRAREBAQFQ%3D%3D";
pub const ALBUMS_PARAMS: &str = "EgWKAQIYAWoQEAMQBBAJEAoQBRAREBAQFQ%3D%3D";
pub const ARTISTS_PARAMS: &str = "EgWKAQIgAWoQEAMQBBAJEAoQBRAREBAQFQ%3D%3D";
pub const PLAYLISTS_PARAMS: &str = "EgeKAQQoADgBahIQAxAEEAkQDhAKEAUQERAQEBU%3D";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Track {
    pub id: String,
    pub title: String,
    pub artists: Vec<String>,
    /// Parallel to `artists`: the artist's browse id (UC…), or "" when the
    /// row didn't link the credit. Lets the UI open the artist page.
    pub artist_ids: Vec<String>,
    pub duration: Option<u32>,
    pub thumb: Option<String>,
}

impl Track {
    pub fn artist_line(&self) -> String {
        if self.artists.is_empty() { "Unknown artist".into() } else { self.artists.join(" & ") }
    }
}

/// A home card that opens a playlist/album page (upstream's `model::Card`).
#[derive(Clone, Debug, PartialEq)]
pub struct Card {
    pub title: String,
    pub subtitle: String,
    pub browse_id: String,
    pub thumb: Option<String>,
}

#[derive(Clone)]
struct Web {
    version: String,
    visitor_data: String,
}

/// Anonymous InnerTube client: scrapes `ytcfg` for visitor data + client
/// version (upstream `ytmapi::Api::read_web`), then POSTs WEB_REMIX calls.
pub struct Client {
    http: reqwest::Client,
    web: std::sync::Mutex<Option<Web>>,
}

impl Client {
    pub fn new() -> Self {
        Self { http: reqwest::Client::new(), web: std::sync::Mutex::new(None) }
    }

    async fn web(&self) -> Result<Web> {
        if let Some(w) = self.web.lock().unwrap().clone()
            && !w.visitor_data.is_empty() {
                return Ok(w);
            }
        let resp = self.http.get(ORIGIN).header("User-Agent", UA).header("Cookie", CONSENT)
            .timeout(Duration::from_secs(20)).send().await?.error_for_status()?;
        let cookie = resp.headers().get_all("set-cookie").iter().find_map(|c| {
            let v = c.to_str().ok()?.strip_prefix("__Secure-YEC=")?.split(';').next()?;
            (!v.is_empty()).then(|| v.to_owned())
        });
        let html = resp.text().await?;
        let visitor_data = cookie
            .or_else(|| between(&html, "\"VISITOR_DATA\":\"", "\"").map(str::to_owned))
            .ok_or_else(|| anyhow::anyhow!("no visitor data on music.youtube.com"))?;
        let version = between(&html, "\"INNERTUBE_CLIENT_VERSION\":\"", "\"")
            .or_else(|| between(&html, "\"INNERTUBE_CONTEXT_CLIENT_VERSION\":\"", "\""))
            .unwrap_or(FALLBACK_VERSION).to_owned();
        let w = Web { version, visitor_data };
        *self.web.lock().unwrap() = Some(w.clone());
        Ok(w)
    }

    pub async fn visitor_data(&self) -> Result<String> {
        Ok(self.web().await?.visitor_data)
    }

    async fn call(&self, endpoint: &str, body: Value) -> Result<Value> {
        let web = self.web().await?;
        let mut payload = body;
        payload["context"] = json!({ "client": {
            "clientName": "WEB_REMIX",
            "clientVersion": web.version,
            "platform": "DESKTOP",
            "originalUrl": ORIGIN,
            "visitorData": web.visitor_data,
            "hl": "en", "gl": "US",
        }, "request": {"useSsl": true}, "user": {"lockedSafetyMode": false} });
        let resp = self.http.post(format!("{ORIGIN}/youtubei/v1/{endpoint}?prettyPrint=false"))
            .header("User-Agent", UA).header("Origin", ORIGIN)
            .header("X-YouTube-Client-Name", "67").header("X-YouTube-Client-Version", &web.version)
            .header("X-Goog-Visitor-Id", &web.visitor_data)
            .header("Cookie", CONSENT)
            .timeout(Duration::from_secs(15)).json(&payload).send().await?;
        let status = resp.status();
        let text = resp.text().await?;
        if !status.is_success() {
            bail!("{endpoint}: HTTP {status}");
        }
        Ok(serde_json::from_str(&text)?)
    }

    /// Home feed: song rows plus playlist/album cards (upstream
    /// `ytm::home` + `parse_home`). Signed-out home is mostly cards.
    pub async fn home(&self) -> Result<(Vec<Track>, Vec<Card>)> {
        let v = self.call("browse", json!({ "browseId": "FEmusic_home" })).await?;
        Ok((collect_tracks(&v), collect_cards(&v)))
    }

    /// A playlist/album page's songs: browse, falling back to the
    /// watch-next (`next`) panel upstream uses for mixes. Album rows
    /// carry no artist of their own — fill from the page header.
    pub async fn playlist_tracks(&self, browse_id: &str) -> Result<Vec<Track>> {
        let v = self.call("browse", json!({ "browseId": browse_id })).await?;
        let mut tracks = collect_tracks(&v);
        // Album/artist pages: rows carry no artist (and often no art) of
        // their own — fill both from the page header.
        if tracks.iter().all(|t| t.artists.is_empty())
            && let Some(artist) = header_artist(&v) {
                // An artist page's own browse id is the header artist's id.
                let artist_id = if browse_id.starts_with("UC") { browse_id.to_owned() } else { String::new() };
                for t in &mut tracks {
                    if t.artists.is_empty() {
                        t.artists = vec![artist.clone()];
                        t.artist_ids = vec![artist_id.clone()];
                    }
                }
            }
        if tracks.iter().all(|t| t.thumb.is_none())
            && let Some(cover) = header_thumb(&v) {
                for t in &mut tracks { if t.thumb.is_none() { t.thumb = Some(cover.clone()); } }
            }
        if !tracks.is_empty() {
            return Ok(tracks);
        }
        let playlist_id = browse_id.strip_prefix("VL").unwrap_or(browse_id);
        let v = self.call("next", json!({ "playlistId": playlist_id })).await?;
        Ok(collect_tracks(&v))
    }

    /// Song search (upstream `ytm::search_songs_page`).
    pub async fn search_songs(&self, query: &str) -> Result<Vec<Track>> {
        let v = self.call("search", json!({ "query": query, "params": SONGS_PARAMS })).await?;
        Ok(search_tracks(&v))
    }

    /// Raw browse response (debug/dump tooling).
    pub async fn browse_raw(&self, browse_id: &str) -> Result<Value> {
        Ok(self.call("browse", json!({ "browseId": browse_id })).await?)
    }

    /// Filtered search, raw response (dump/debug + card parsers share it).
    pub async fn search_filter(&self, query: &str, params: &str) -> Result<Value> {
        Ok(self.call("search", json!({ "query": query, "params": params })).await?)
    }

    /// A song's radio/mix (upstream `ytm::radio`): watch-next panel for
    /// `RDAMVM<videoId>`.
    pub async fn radio_tracks(&self, video_id: &str) -> Result<Vec<Track>> {
        let v = self.call("next", json!({ "playlistId": format!("RDAMVM{video_id}") })).await?;
        Ok(collect_tracks(&v))
    }

    /// One song by video id alone (deep links; upstream `ytm::song`):
    /// the watch-next panel for the id, matched back to itself.
    pub async fn song_by_id(&self, video_id: &str) -> Result<Option<Track>> {
        let v = self.call("next", json!({
            "videoId": video_id,
            "isAudioOnly": true,
            "enablePersistentPlaylistPanel": true,
        })).await?;
        Ok(collect_tracks(&v).into_iter().find(|t| t.id == video_id))
    }

    /// Explore: mood/genre groups (upstream `ytm::moods`/`parse_moods`).
    pub async fn moods(&self) -> Result<Vec<(String, Vec<(String, String)>)>> {
        let v = self.call("browse", json!({ "browseId": "FEmusic_moods_and_genres" })).await?;
        Ok(parse_moods(&v))
    }

    /// Charts page (desktop `ytm::charts`): chart playlists + songs.
    pub async fn charts(&self) -> Result<(Vec<Track>, Vec<Card>)> {
        let v = self.call("browse", json!({
            "browseId": "FEmusic_charts",
            "params": "sgYPRkVtdXNpY19leHBsb3Jl",
        })).await?;
        Ok((collect_tracks(&v), collect_cards(&v)))
    }

    /// One mood/genre category page → its playlist cards.
    pub async fn mood_cards(&self, params: &str) -> Result<Vec<Card>> {
        let v = self.call("browse", json!({ "browseId": "FEmusic_moods_and_genres_category", "params": params })).await?;
        Ok(collect_cards(&v))
    }

    /// Lyrics lines `(time_secs?, text)`: LRCLib synced first (timed
    /// highlight), else YouTube Music's own plain lyrics tab, else LRCLib
    /// plain. Upstream `ytm::lyrics` + `lyrics.rs` LRCLib direct search.
    pub async fn lyrics(&self, track: &Track) -> Result<Vec<(Option<f32>, String)>> {
        if let Ok(lines) = self.lrclib(&track.title, &track.artist_line(), track.duration).await
            && !lines.is_empty() {
                return Ok(lines);
            }
        let watch = self.call("next", json!({ "videoId": track.id })).await?;
        let tabs = &watch["contents"]["singleColumnMusicWatchNextResultsRenderer"]["tabbedRenderer"]["watchNextTabbedResultsRenderer"]["tabs"];
        let Some(id) = arr(tabs).iter().filter_map(|t| t["tabRenderer"]["endpoint"]["browseEndpoint"]["browseId"].as_str()).find(|id| id.starts_with("MPLY")) else {
            return Ok(Vec::new());
        };
        let page = self.call("browse", json!({ "browseId": id })).await?;
        let text: String = arr(&page["contents"]["sectionListRenderer"]["contents"])
            .iter()
            .flat_map(|s| arr(&s["musicDescriptionShelfRenderer"]["description"]["runs"]))
            .filter_map(|r| r["text"].as_str())
            .collect();
        Ok(text.lines().map(|l| (None, l.trim().to_owned())).filter(|(_, l)| !l.is_empty()).collect())
    }

    async fn lrclib(&self, title: &str, artist: &str, dur: Option<u32>) -> Result<Vec<(Option<f32>, String)>> {
        let clean = title.split('(').next().unwrap_or(title).trim();
        let url = format!("https://lrclib.net/api/search?track_name={}&artist_name={}",
            urlenc(clean), urlenc(artist.split('&').next().unwrap_or(artist).trim()));
        let resp: Value = self.http.get(&url).header("User-Agent", "kdmusic-android/0.3")
            .timeout(Duration::from_secs(10)).send().await?.error_for_status()?.json().await?;
        let items = arr(&resp);
        let pick = items.iter().find(|i| {
            !i["syncedLyrics"].as_str().is_none_or(|s| s.trim().is_empty())
                && dur.is_none_or(|d| (i["duration"].as_f64().unwrap_or(0.0) as u32).abs_diff(d) <= 4)
        }).or_else(|| items.iter().find(|i| !i["syncedLyrics"].as_str().is_none_or(|s| s.trim().is_empty())));
        if let Some(i) = pick {
            return Ok(parse_lrc(i["syncedLyrics"].as_str().unwrap_or_default()));
        }
        if let Some(i) = items.first() {
            let plain = i["plainLyrics"].as_str().unwrap_or_default();
            return Ok(plain.lines().map(|l| (None, l.trim().to_owned())).filter(|(_, l)| !l.is_empty()).collect());
        }
        Ok(Vec::new())
    }

    /// Resolve a song to its AAC stream URL via the visionOS player client —
    /// plain (unciphered, no PO-token) URLs, as in upstream `innertube.rs`.
    /// AAC itags only (140, then 139): rodio/Symphonia decodes MP4 AAC with no
    /// custom source. Upstream prefers Opus 251 behind its `opus.rs` decoder.
    pub async fn aac_stream(&self, video_id: &str) -> Result<Stream> {
        let visitor = self.visitor_data().await?;
        let resp = player(&self.http, video_id, &visitor).await?;
        pick_aac(&resp, video_id).context("visionOS player")
    }

    /// Download with byte progress (downloaded, total-or-0) for buffering UI.
    pub async fn fetch_stream_progress<F: FnMut(u64, u64)>(&self, stream: &Stream, mut on_progress: F) -> Result<Vec<u8>> {
        let mut resp = self.http.get(&stream.url).header("User-Agent", VISIONOS_UA)
            .timeout(Duration::from_secs(300)).send().await?.error_for_status()?;
        let total = resp.content_length().unwrap_or(stream.size);
        let mut out = Vec::with_capacity(total as usize);
        while let Some(chunk) = resp.chunk().await? {
            out.extend_from_slice(&chunk);
            on_progress(out.len() as u64, total);
        }
        Ok(out)
    }

    /// Download a resolved stream's bytes (preview-able by rodio's decoder).
    pub async fn fetch_stream(&self, stream: &Stream) -> Result<Vec<u8>> {
        self.fetch_stream_progress(stream, |_, _| {}).await
    }
}

impl Default for Client {
    fn default() -> Self {
        Self::new()
    }
}

/// Offline downloads live in app-private storage:
/// `<files>/downloads/<videoId>.m4a` + a small JSON index. No storage
/// permission needed (internal sandbox).
pub fn downloads_dir() -> std::path::PathBuf {
    #[cfg(target_os = "android")]
    {
        std::path::PathBuf::from("/data/user/0/com.kdmusic.ytmusic/files/downloads")
    }
    #[cfg(not(target_os = "android"))]
    {
        std::env::temp_dir().join("kdmusic-downloads")
    }
}

fn dl_name(id: &str) -> String {
    id.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect()
}

pub fn download_path(id: &str) -> std::path::PathBuf {
    downloads_dir().join(format!("{}.m4a", dl_name(id)))
}

fn dl_index_path() -> std::path::PathBuf { downloads_dir().join("index.json") }

fn dl_read_index() -> Vec<Track> {
    let Ok(text) = std::fs::read_to_string(dl_index_path()) else { return Vec::new() };
    let Ok(v) = serde_json::from_str::<Value>(&text) else { return Vec::new() };
    arr(&v).iter().filter_map(|m| {
        let id = m["id"].as_str()?.to_owned();
        Some(Track {
            id,
            title: m["title"].as_str().unwrap_or_default().to_owned(),
            artists: arr(&m["artists"]).iter().filter_map(|a| a.as_str().map(str::to_owned)).collect(),
            artist_ids: arr(&m["artist_ids"]).iter().filter_map(|a| a.as_str().map(str::to_owned)).collect(),
            duration: m["duration"].as_u64().map(|d| d as u32),
            thumb: m["thumb"].as_str().map(str::to_owned),
        })
    }).collect()
}

fn dl_write_index(tracks: &[Track]) {
    let v: Vec<Value> = tracks.iter().map(|t| json!({
        "id": t.id, "title": t.title, "artists": t.artists, "artist_ids": t.artist_ids,
        "duration": t.duration, "thumb": t.thumb,
    })).collect();
    let _ = std::fs::create_dir_all(downloads_dir());
    let _ = std::fs::write(dl_index_path(), serde_json::to_string(&v).unwrap_or_default());
}

/// Downloaded tracks whose files still exist, newest last.
pub fn list_downloads() -> Vec<Track> {
    dl_read_index().into_iter().filter(|t| download_path(&t.id).exists()).collect()
}

pub fn store_download(track: &Track, bytes: &[u8]) -> Result<std::path::PathBuf> {
    std::fs::create_dir_all(downloads_dir()).context("create downloads dir")?;
    let path = download_path(&track.id);
    let tmp = path.with_extension("part");
    std::fs::write(&tmp, bytes).context("write download")?;
    std::fs::rename(&tmp, &path).context("rename download")?;
    let mut tracks = list_downloads();
    tracks.retain(|t| t.id != track.id);
    tracks.push(track.clone());
    dl_write_index(&tracks);
    Ok(path)
}

pub fn remove_download(id: &str) {
    let _ = std::fs::remove_file(download_path(id));
    let mut tracks = list_downloads();
    tracks.retain(|t| t.id != id);
    dl_write_index(&tracks);
}

pub struct Stream {
    pub url: String,
    pub size: u64,
    pub duration_ms: u64,
}

fn urlenc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b { b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")), }
    }
    out
}

/// `[mm:ss.xx]text` lines → (secs, text); header tags skipped.
fn parse_lrc(s: &str) -> Vec<(Option<f32>, String)> {
    let mut out = Vec::new();
    for line in s.lines() {
        let mut rest = line;
        let mut time = None;
        let mut saw_stamp = false;
        while let Some(stripped) = rest.strip_prefix('[') {
            let Some(end) = stripped.find(']') else { break };
            let tag = &stripped[..end];
            let mut it = tag.split(':');
            let (mm, ss) = (it.next(), it.next());
            if let (Some(mm), Some(ss)) = (mm, ss)
                && let (Ok(m), Ok(sec)) = (mm.parse::<f32>(), ss.parse::<f32>()) {
                    time = Some(m * 60.0 + sec);
                    saw_stamp = true;
                    rest = &stripped[end + 1..];
            } else { break; }
        }
        // Header tags ([ti:...], [ar:...]) are not lyrics.
        if line.starts_with('[') && !saw_stamp { continue; }
        let text = rest.trim();
        if !text.is_empty() { out.push((time, text.to_owned())); }
    }
    out
}

/// Mood/genre groups from `FEmusic_moods_and_genres` (upstream `parse_moods`):
/// (group title, [(chip title, browse params)]).
fn parse_moods(v: &Value) -> Vec<(String, Vec<(String, String)>)> {
    let sec = &v["contents"]["singleColumnBrowseResultsRenderer"]["tabs"][0]["tabRenderer"]["content"]["sectionListRenderer"];
    arr(&sec["contents"]).iter().filter_map(|s| {
        let g = &s["gridRenderer"];
        let title = text(&g["header"]["gridHeaderRenderer"]["title"])?;
        let moods: Vec<(String, String)> = arr(&g["items"]).iter().filter_map(|i| {
            let b = &i["musicNavigationButtonRenderer"];
            Some((text(&b["buttonText"])?, b["clickCommand"]["browseEndpoint"]["params"].as_str()?.to_owned()))
        }).collect();
        (!moods.is_empty()).then_some((title, moods))
    }).collect()
}

fn between<'a>(s: &'a str, start: &str, end: &str) -> Option<&'a str> {
    let i = s.find(start)? + start.len();
    s[i..].find(end).map(|j| &s[i..i + j])
}

// ---------------------------------------------------------------- parsing

fn arr(v: &Value) -> Vec<&Value> {
    v.as_array().map(|a| a.iter().collect()).unwrap_or_default()
}

fn text(v: &Value) -> Option<String> {
    let runs = arr(&v["runs"]);
    if !runs.is_empty() {
        let s: String = runs.iter().filter_map(|r| r["text"].as_str()).collect();
        return (!s.is_empty()).then_some(s);
    }
    v["simpleText"].as_str().map(str::to_owned)
}

fn runs(v: &Value) -> Vec<&Value> {
    arr(&v["runs"])
}

/// "3:22" / "1:02:03" → seconds, as upstream's `parse_duration` checks.
fn parse_duration(s: &str) -> Option<u32> {
    let s = s.trim();
    let mut parts = s.split(':');
    let mut total: u32 = 0;
    let mut any = false;
    for p in parts.by_ref() {
        let n: u32 = p.parse().ok()?;
        total = total.checked_mul(60)?.checked_add(n)?;
        any = true;
    }
    // Require colon shape (upstream `looks_like_duration`): guards bare numbers.
    any.then_some(total).filter(|_| s.contains(':'))
}

fn biggest_thumb(r: &Value) -> Option<String> {
    // Real shapes: thumbnail.musicThumbnailRenderer.thumbnail.thumbnails[]
    // (search rows), thumbnailRenderer.thumbnail.thumbnails[] (cards),
    // thumbnail.thumbnails[] (panel rows).
    // Album-page rows keep their art in a leading thumbnailCol.
    let col_thumb = arr(&r["thumbnailCol"]).iter().find_map(|c| {
        let t = arr(&c["musicThumbnailRenderer"]["thumbnail"]["thumbnails"]);
        t.iter().rev().find_map(|x| x["url"].as_str().map(str::to_owned))
    });
    if let Some(u) = col_thumb { return Some(u); }
    let thumbs = arr(&r["thumbnail"]["musicThumbnailRenderer"]["thumbnail"]["thumbnails"]);
    thumbs.iter().rev().find_map(|t| t["url"].as_str().map(str::to_owned))
        .or_else(|| arr(&r["thumbnail"]["thumbnails"]).iter().rev().find_map(|t| t["url"].as_str().map(str::to_owned)))
        .or_else(|| arr(&r["thumbnailRenderer"]["thumbnail"]["thumbnails"]).iter().rev().find_map(|t| t["url"].as_str().map(str::to_owned)))
        .or_else(|| arr(&r["thumbnail"]["musicThumbnailRenderer"]["thumbnails"]).iter().rev().find_map(|t| t["url"].as_str().map(str::to_owned)))
        .or_else(|| arr(&r["thumbnailRenderer"]["musicThumbnailRenderer"]["thumbnail"]["thumbnails"]).iter().rev().find_map(|t| t["url"].as_str().map(str::to_owned)))
}

/// One song row: upstream `ytm::list_item`, reduced. Column 1 is
/// "Artist • Album • 3:22" on search rows and just artists on playlist rows
/// (whose length lives in fixedColumns[0]).
fn list_item(r: &Value) -> Option<Track> {
    let cols = arr(&r["flexColumns"]);
    let col = |i: usize| cols.get(i).map(|c| &c["musicResponsiveListItemFlexColumnRenderer"]["text"]);
    let title = text(col(0)?)?;
    let id = r["playlistItemData"]["videoId"].as_str()
        .or_else(|| runs(col(0)?).iter().find_map(|run| run["navigationEndpoint"]["watchEndpoint"]["videoId"].as_str()))
        .or_else(|| r["onTap"]["watchEndpoint"]["videoId"].as_str())?
        .to_owned();
    let mut artists: Vec<String> = Vec::new();
    let mut artist_ids: Vec<String> = Vec::new();
    let mut duration = None;
    if let Some(c1) = col(1) {
        let mut in_artists = true;
        for run in runs(c1) {
            let name = run["text"].as_str().unwrap_or_default();
            if name.trim() == "•" {
                in_artists = false;
                continue;
            }
            if duration.is_none()
                && let Some(d) = parse_duration(name) { duration = Some(d); }
            if in_artists && !name.is_empty() && duration.is_none()
                && !matches!(name, "Song" | "Video" | "Episode")
            {
                artists.push(name.to_owned());
                artist_ids.push(run["navigationEndpoint"]["browseEndpoint"]["browseId"].as_str().unwrap_or_default().to_owned());
            }
        }
    }
    if duration.is_none() {
        duration = r["fixedColumns"][0]["musicResponsiveListItemFixedColumnRenderer"]["text"]["runs"][0]["text"]
            .as_str().and_then(parse_duration);
    }
    let pairs: Vec<(String, String)> = artists.into_iter().zip(artist_ids)
        .filter(|(a, _)| a.trim() != "&" && a.trim() != ",").collect();
    let (artists, artist_ids): (Vec<String>, Vec<String>) = pairs.into_iter().unzip();
    Some(Track { id, title, artists, artist_ids, duration, thumb: biggest_thumb(r) })
}

/// First page header (`musicResponsiveHeaderRenderer` on album/
/// playlist pages, `musicHeaderRenderer` on artist pages), wherever
/// it nests in the browse response.
fn find_header<'a>(v: &'a Value) -> Option<&'a Value> {
    match v {
        Value::Object(m) => {
            for key in ["musicResponsiveHeaderRenderer", "musicDetailHeaderRenderer", "musicHeaderRenderer"] {
                if let Some(h) = m.get(key) { return Some(h); }
            }
            m.values().find_map(find_header)
        }
        Value::Array(a) => a.iter().find_map(find_header),
        _ => None,
    }
}

fn header_thumb(v: &Value) -> Option<String> {
    find_header(v).and_then(biggest_thumb)
}

/// Page-header artist: album/playlist headers carry it as the linked
/// `straplineTextOne` ("Petula Clark"); artist pages put it in
/// `subtitle`. Counts, durations, years and kind words are dropped
/// from the fallbacks.
fn header_artist(v: &Value) -> Option<String> {
    let h = find_header(v)?;
    let strapline: Vec<String> = runs(&h["straplineTextOne"]).iter()
        .filter_map(|x| x["text"].as_str()).map(str::to_owned)
        .filter(|p| p.trim() != "•")
        .flat_map(|p| p.split([',', '&']).map(|s| s.trim().to_owned()).filter(|s| !s.is_empty()).collect::<Vec<_>>())
        .collect();
    if !strapline.is_empty() { return Some(strapline.join(" & ")); }
    let clean = |sub: &Value| -> Vec<String> {
        runs(sub).iter().filter_map(|x| x["text"].as_str()).map(str::to_owned)
            .filter(|p| {
                let p = p.trim();
                !p.is_empty() && p != "•"
                    && !matches!(p, "Album" | "Single" | "EP" | "Playlist" | "Artist")
                    && !p.contains("songs") && !p.contains("minutes") && !p.contains("tracks")
                    && parse_duration(p).is_none()
                    && !(p.len() == 4 && p.chars().all(|c| c.is_ascii_digit()))
            })
            .map(|p| p.trim().to_owned())
            .collect()
    };
    let second = clean(&h["secondSubtitle"]);
    let parts = if !second.is_empty() { second } else { clean(&h["subtitle"]) };
    (!parts.is_empty()).then(|| parts.join(" "))
}

fn is_stat_part(p: &str) -> bool {
    let p = p.to_lowercase();
    p.contains("views") || p.contains("likes")
}

/// A radio/mix panel row (`playlistPanelVideoRenderer`, upstream `panel_item`).
/// Linked runs are the artists; unlinked video rows read "A & 2M views &
/// 32K likes" — stats/years are not artists.
fn panel_item(r: &Value) -> Option<Track> {
    let id = r["videoId"].as_str()?.to_owned();
    let title = text(&r["title"])?;
    let byline_runs = runs(&r["longBylineText"]);
    let mut artists: Vec<String> = Vec::new();
    let mut artist_ids: Vec<String> = Vec::new();
    for run in &byline_runs {
        if let Some(bid) = run["navigationEndpoint"]["browseEndpoint"]["browseId"].as_str()
            && let Some(name) = run["text"].as_str() {
                for part in name.split([',', '&']).map(|s| s.trim()).filter(|s| !s.is_empty()) {
                    artists.push(part.to_owned());
                    artist_ids.push(bid.to_owned());
                }
            }
    }
    let joined: Vec<String> = byline_runs.iter().filter_map(|x| x["text"].as_str()).map(str::to_owned).collect();
    let mut duration = None;
    if artists.is_empty() {
        if let Some(first) = joined.join("").split(" • ").next()
            && !is_stat_part(first) {
                artists = first.split([',', '&']).map(|s| s.trim().to_owned())
                    .filter(|s| !s.is_empty() && !is_stat_part(s)
                        && !(s.len() == 4 && s.chars().all(|c| c.is_ascii_digit())))
                    .collect();
                artist_ids = vec![String::new(); artists.len()];
            }
    }
    for part in joined.join("").split(" • ") {
        if let Some(d) = parse_duration(part) { duration = Some(d); }
    }
    if duration.is_none() {
        duration = r["lengthText"]["simpleText"].as_str().and_then(parse_duration);
    }
    Some(Track { id, title, artists, artist_ids, duration, thumb: biggest_thumb(r) })
}

/// A home/explore card that opens a page (`browseEndpoint`).
fn two_row_card(r: &Value) -> Option<Card> {
    let browse_id = r["navigationEndpoint"]["browseEndpoint"]["browseId"].as_str()?.to_owned();
    Some(Card {
        title: text(&r["title"])?,
        subtitle: runs(&r["subtitle"]).iter().filter_map(|x| x["text"].as_str()).collect(),
        browse_id,
        thumb: biggest_thumb(r),
    })
}

/// Walk a response collecting page-opening cards, de-duped by browse id.
pub fn collect_cards(v: &Value) -> Vec<Card> {
    fn walk(v: &Value, out: &mut Vec<Card>, seen: &mut HashMap<String, ()>) {
        match v {
            Value::Object(m) => {
                if let Some(r) = m.get("musicTwoRowItemRenderer")
                    && let Some(c) = two_row_card(r)
                        && seen.insert(c.browse_id.clone(), ()).is_none() { out.push(c); }
                for child in m.values() { walk(child, out, seen); }
            }
            Value::Array(a) => for child in a { walk(child, out, seen); },
            _ => {}
        }
    }
    let (mut out, mut seen) = (Vec::new(), HashMap::new());
    walk(v, &mut out, &mut seen);
    out
}

/// A home/explore card (`musicTwoRowItemRenderer`) that is a song.
fn two_row_song(r: &Value) -> Option<Track> {
    let id = r["navigationEndpoint"]["watchEndpoint"]["videoId"].as_str()
        .or_else(|| r["onTap"]["watchEndpoint"]["videoId"].as_str())?;
    let sub = runs(&r["subtitle"]);
    Some(Track {
        id: id.to_owned(),
        title: text(&r["title"])?,
        artist_ids: sub.iter().map(|x| x["navigationEndpoint"]["browseEndpoint"]["browseId"].as_str().unwrap_or_default().to_owned()).collect(),
        artists: sub.iter().filter_map(|x| x["text"].as_str()).map(str::to_owned).collect(),
        duration: None,
        thumb: biggest_thumb(r),
    })
}

/// Walk a whole browse response collecting every song row/card, de-duped,
/// in document order. Home nests songs under many renderers; a tree walk is
/// what upstream does shelf by shelf — this keeps the same result without
/// mirroring every shelf shape.
pub fn collect_tracks(v: &Value) -> Vec<Track> {
    fn walk(v: &Value, out: &mut Vec<Track>, seen: &mut HashMap<String, ()>) {
        match v {
            Value::Object(m) => {
                let mut push = |t: Option<Track>| {
                    if let Some(t) = t
                        && !seen.contains_key(&t.id) {
                            seen.insert(t.id.clone(), ());
                            out.push(t);
                        }
                };
                if let Some(r) = m.get("musicResponsiveListItemRenderer") {
                    push(list_item(r));
                } else if let Some(r) = m.get("playlistPanelVideoRenderer") {
                    push(panel_item(r));
                } else if let Some(r) = m.get("musicTwoRowItemRenderer") {
                    push(two_row_song(r));
                }
                for child in m.values() { walk(child, out, seen); }
            }
            Value::Array(a) => for child in a { walk(child, out, seen); },
            _ => {}
        }
    }
    let (mut out, mut seen) = (Vec::new(), HashMap::new());
    walk(v, &mut out, &mut seen);
    out
}

/// One album/playlist/artist search row (upstream `list_card`, reduced):
/// the row's own `navigationEndpoint` browse id is the page to open.
fn search_card_item(r: &Value) -> Option<Card> {
    let browse_id = r["navigationEndpoint"]["browseEndpoint"]["browseId"].as_str()?.to_owned();
    let cols = arr(&r["flexColumns"]);
    let col = |i: usize| cols.get(i).map(|c| &c["musicResponsiveListItemFlexColumnRenderer"]["text"]);
    let title = text(col(0)?)?;
    let line: String = runs(col(1)?).iter().filter_map(|x| x["text"].as_str()).collect();
    let mut parts: Vec<&str> = line.split(" • ").filter(|p| !p.is_empty()).collect();
    // Rows lead with the kind word; the card subtitle drops a leading
    // "Artist"/"Album" when more detail follows, keeps "Playlist".
    if parts.len() > 1 && matches!(parts[0], "Artist" | "Album") { parts.remove(0); }
    Some(Card { title, subtitle: parts.join(" • "), browse_id: browse_id.strip_prefix("VL").unwrap_or(&browse_id).to_owned(), thumb: biggest_thumb(r) })
}

/// Filtered search (albums/playlists/artists) → page-opening cards.
pub fn search_cards(v: &Value) -> Vec<Card> {
    let sections = arr(&v["contents"]["tabbedSearchResultsRenderer"]["tabs"][0]["tabRenderer"]["content"]["sectionListRenderer"]["contents"]);
    let mut rows: Vec<&Value> = Vec::new();
    for s in sections { rows.extend(arr(&s["musicShelfRenderer"]["contents"])); }
    if rows.is_empty() { return collect_cards(v); }
    let mut seen = HashMap::new();
    rows.iter().filter_map(|i| search_card_item(&i["musicResponsiveListItemRenderer"]))
        .filter(|c| seen.insert(c.browse_id.clone(), ()).is_none())
        .collect()
}

/// Search response → songs (upstream `search_page_rows` + `list_item`).
pub fn search_tracks(v: &Value) -> Vec<Track> {
    let sections = arr(&v["contents"]["tabbedSearchResultsRenderer"]["tabs"][0]["tabRenderer"]["content"]["sectionListRenderer"]["contents"]);
    let mut rows: Vec<&Value> = Vec::new();
    for s in sections {
        rows.extend(arr(&s["musicShelfRenderer"]["contents"]));
    }
    if rows.is_empty() {
        return collect_tracks(v);
    }
    let mut seen = HashMap::new();
    rows.iter().filter_map(|i| list_item(&i["musicResponsiveListItemRenderer"]))
        .filter(|t| seen.insert(t.id.clone(), ()).is_none())
        .collect()
}

// ------------------------------------------------------- player resolution
// Adapted from upstream innertube.rs (visionOS client, original-track pick).

async fn player(http: &reqwest::Client, video_id: &str, visitor_data: &str) -> Result<Value> {
    let body = json!({
        "context": {"client": {
            "clientName": "VISIONOS", "clientVersion": "1.02",
            "deviceMake": "Apple", "deviceModel": "RealityDevice17,1",
            "userAgent": VISIONOS_UA, "osName": "visionOS", "osVersion": "26.5.23O471",
            "hl": "en", "gl": "US", "visitorData": visitor_data,
        }},
        "videoId": video_id, "contentCheckOk": true, "racyCheckOk": true,
    });
    let resp: Value = http.post("https://www.youtube.com/youtubei/v1/player?prettyPrint=false")
        .header("User-Agent", VISIONOS_UA)
        .header("X-YouTube-Client-Name", "101")
        .header("X-YouTube-Client-Version", "1.02")
        .header("X-Goog-Visitor-Id", visitor_data)
        .header("Origin", "https://www.youtube.com")
        .timeout(Duration::from_secs(8)).json(&body).send().await?
        .error_for_status()?.json().await?;
    let status = &resp["playabilityStatus"];
    if status["status"] != "OK" {
        bail!("visionOS refused {}: {}", status["status"].as_str().unwrap_or("UNPLAYABLE"),
              status["reason"].as_str().unwrap_or("no reason given"));
    }
    Ok(resp)
}

fn is_original(xtags: &str) -> bool {
    use base64::Engine;
    const PAIR: &[u8] = b"\x05acont\x12\x08original";
    base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(xtags.trim_end_matches('='))
        .is_ok_and(|b| b.windows(PAIR.len()).any(|w| w == PAIR))
}

/// The format with `itag`, in the video's own language (dubbed tracks first).
fn audio_format(formats: &[Value], itag: u64) -> Option<&Value> {
    let same = || formats.iter().filter(move |f| f["itag"] == itag);
    same().find(|f| f["xtags"].as_str().is_some_and(is_original))
        .or_else(|| same().find(|f| f["audioTrack"]["audioIsDefault"] == true))
        .or_else(|| same().next())
}

fn pick_aac(resp: &Value, video_id: &str) -> Result<Stream> {
    let formats = resp["streamingData"]["adaptiveFormats"].as_array().map(Vec::as_slice).unwrap_or_default();
    for itag in [140u64, 139] {
        if let Some(f) = audio_format(formats, itag) {
            return Ok(Stream {
                url: f["url"].as_str().ok_or_else(|| anyhow::anyhow!("{video_id} itag {itag}: no url"))?.to_owned(),
                size: f["contentLength"].as_str().and_then(|s| s.parse().ok()).unwrap_or(0),
                duration_ms: f["approxDurationMs"].as_str().and_then(|d| d.parse().ok()).unwrap_or(0),
            });
        }
    }
    bail!("no AAC stream for {video_id} in visionOS player response (opus-only videos need upstream's opus.rs path)")
}

// ------------------------------------------------------------------ tests

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn duration_needs_a_colon() {
        assert_eq!(parse_duration("3:22"), Some(202));
        assert_eq!(parse_duration("1:02:03"), Some(3723));
        assert_eq!(parse_duration("2024"), None);
        assert_eq!(parse_duration("abc"), None);
    }

    #[test]
    fn list_item_reads_a_search_row() {
        let r = json!({
            "playlistItemData": {"videoId": "dQw4w9WgXcQ"},
            "flexColumns": [
                {"musicResponsiveListItemFlexColumnRenderer": {"text": {"runs": [{"text": "Never Gonna Give You Up"}]}}},
                {"musicResponsiveListItemFlexColumnRenderer": {"text": {"runs": [
                    {"text": "Rick Astley", "navigationEndpoint": {"browseEndpoint": {"browseId": "UC1"}}},
                    {"text": " • "},
                    {"text": "Whenever You Need Somebody"},
                    {"text": " • "},
                    {"text": "3:33"}
                ]}}}
            ],
            "thumbnail": {"musicThumbnailRenderer": {"thumbnails": [{"url": "https://i/t.jpg"}]}}
        });
        let t = list_item(&r).unwrap();
        assert_eq!(t.id, "dQw4w9WgXcQ");
        assert_eq!(t.title, "Never Gonna Give You Up");
        assert_eq!(t.artists, vec!["Rick Astley".to_owned()]);
        assert_eq!(t.artist_ids, vec!["UC1".to_owned()]);
        assert_eq!(t.duration, Some(213));
        assert_eq!(t.thumb.as_deref(), Some("https://i/t.jpg"));
    }

    #[test]
    fn search_card_item_reads_an_album_row() {
        let r = json!({
            "navigationEndpoint": {"browseEndpoint": {"browseId": "MPREb_test", "browseEndpointContextMusicConfig": {"pageType": "MUSIC_PAGE_TYPE_ALBUM"}}},
            "flexColumns": [
                {"musicResponsiveListItemFlexColumnRenderer": {"text": {"runs": [{"text": "Discovery"}]}}},
                {"musicResponsiveListItemFlexColumnRenderer": {"text": {"runs": [
                    {"text": "Album"}, {"text": " • "},
                    {"text": "Daft Punk", "navigationEndpoint": {"browseEndpoint": {"browseId": "UC1"}}},
                    {"text": " • "}, {"text": "2001"}
                ]}}}
            ],
            "thumbnail": {"musicThumbnailRenderer": {"thumbnail": {"thumbnails": [{"url": "https://i/a.jpg"}]}}}
        });
        let c = search_card_item(&r).unwrap();
        assert_eq!(c.title, "Discovery");
        assert_eq!(c.subtitle, "Daft Punk • 2001");
        assert_eq!(c.browse_id, "MPREb_test");
        assert_eq!(c.thumb.as_deref(), Some("https://i/a.jpg"));
    }

    #[test]
    fn parse_lrc_reads_timestamps_and_skips_tags() {
        let lines = parse_lrc("[ti:Song]\n[00:12.34]Hello\n[01:05.00]World\nplain line");
        assert_eq!(lines.len(), 3);
        assert!((lines[0].0.unwrap() - 12.34).abs() < 0.01);
        assert_eq!(lines[0].1, "Hello");
        assert_eq!(lines[1].1, "World");
        assert_eq!(lines[2].0, None);
    }

    #[test]
    fn pick_aac_prefers_140_original_language() {
        let resp = json!({"streamingData": {"adaptiveFormats": [
            {"itag": 251, "url": "https://a/251", "contentLength": "2200000"},
            {"itag": 140, "url": "https://a/140ar", "contentLength": "100", "xtags": "Cg8KBWFjb250EgZkdWJiZWQKCgoEbGFuZxICYXI"},
            {"itag": 140, "url": "https://a/140en", "contentLength": "1820000", "approxDurationMs": "182000", "xtags": "ChEKBWFjb250EghvcmlnaW5hbAoNCgRsYW5nEgVlbi1VUw"}
        ]}});
        let s = pick_aac(&resp, "x").unwrap();
        assert_eq!((s.url.as_str(), s.duration_ms), ("https://a/140en", 182_000));
    }

    #[test]
    fn collect_tracks_dedupes_walked_home() {
        let v = json!({"contents": [{"musicTwoRowItemRenderer": {
            "title": {"runs": [{"text": "Song A"}]},
            "navigationEndpoint": {"watchEndpoint": {"videoId": "aaa"}},
            "thumbnail": {"musicThumbnailRenderer": {"thumbnails": [{"url": "u1"}]}}
        }}, {"musicTwoRowItemRenderer": {
            "title": {"runs": [{"text": "Song A again"}]},
            "navigationEndpoint": {"watchEndpoint": {"videoId": "aaa"}},
            "thumbnail": {"musicThumbnailRenderer": {"thumbnails": [{"url": "u1"}]}}
        }}]});
        let tracks = collect_tracks(&v);
        assert_eq!(tracks.len(), 1);
        assert_eq!(tracks[0].title, "Song A");
    }
}
