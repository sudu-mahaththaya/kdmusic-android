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
/// Search filter params for songs, as upstream `ytm::Filter::Songs`.
const SONGS_PARAMS: &str = "EgWKAQIIAWoQEAMQBBAJEAoQBRAREBAQFQ%3D%3D";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Track {
    pub id: String,
    pub title: String,
    pub artists: Vec<String>,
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
    /// watch-next (`next`) panel upstream uses for mixes.
    pub async fn playlist_tracks(&self, browse_id: &str) -> Result<Vec<Track>> {
        let v = self.call("browse", json!({ "browseId": browse_id })).await?;
        let tracks = collect_tracks(&v);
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

pub struct Stream {
    pub url: String,
    pub size: u64,
    pub duration_ms: u64,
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
    let mut artists = Vec::new();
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
            let linked_artist = !run["navigationEndpoint"]["browseEndpoint"]["browseId"].as_str().is_none();
            let typed = run["navigationEndpoint"]["browseEndpoint"]["params"].is_object();
            let _ = typed;
            if in_artists && !name.is_empty() && duration.is_none()
                && !matches!(name, "Song" | "Video" | "Episode")
            {
                let _ = linked_artist;
                artists.push(name.to_owned());
            }
        }
    }
    if duration.is_none() {
        duration = r["fixedColumns"][0]["musicResponsiveListItemFixedColumnRenderer"]["text"]["runs"][0]["text"]
            .as_str().and_then(parse_duration);
    }
    let artists: Vec<String> = artists.into_iter().filter(|a| a.trim() != "&" && a.trim() != ",").collect();
    Some(Track { id, title, artists, duration, thumb: biggest_thumb(r) })
}

/// A radio/mix panel row (`playlistPanelVideoRenderer`, upstream `panel_item`).
fn panel_item(r: &Value) -> Option<Track> {
    let id = r["videoId"].as_str()?.to_owned();
    let title = text(&r["title"])?;
    let byline: Vec<String> = runs(&r["longBylineText"]).iter()
        .filter_map(|x| x["text"].as_str()).map(str::to_owned).collect();
    let mut artists = Vec::new();
    let mut duration = None;
    for part in byline.join("").split(" • ") {
        if let Some(d) = parse_duration(part) { duration = Some(d); }
        else if !part.is_empty() { artists.push(part.to_owned()); }
    }
    if duration.is_none() {
        duration = r["lengthText"]["simpleText"].as_str().and_then(parse_duration);
    }
    Some(Track { id, title, artists, duration, thumb: biggest_thumb(r) })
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
    Some(Track {
        id: id.to_owned(),
        title: text(&r["title"])?,
        artists: runs(&r["subtitle"]).iter().filter_map(|x| x["text"].as_str()).map(str::to_owned).collect(),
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
        assert_eq!(t.duration, Some(213));
        assert_eq!(t.thumb.as_deref(), Some("https://i/t.jpg"));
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
