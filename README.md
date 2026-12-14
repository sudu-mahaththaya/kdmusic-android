# KD Music for Android

**KD Music** (`kdmusic-android`) — a native YouTube Music player for Android
built on the fastest proven mobile stack: **Rust core + Jetpack Compose
UI**, connected via **UniFFI**. All heavy work (InnerTube parsing, stream
resolution, downloads, the Jam/Listen-Together protocol) lives in the
Rust core (`kdcore/`, `libkdcore.so`); the Kotlin/Compose side owns the
native UI, `android.media.MediaPlayer` playback and the foreground
media service. Calls across the boundary are batched high-level
commands returning complete JSON payloads — never per-row/per-frame.
(v0.1–v0.5 were a fully-Rust `egui`/NativeActivity build; that code
remains as an alternative desktop/dev build via `build-egui.sh`.)

> Desktop sibling: [KD Music](https://github.com/sudu-mahaththaya/kdmusic)
> (native Linux desktop client, forked from
> [ytm-rs](https://github.com/grapedjuice/ytm-rs)). This app's core logic
> is adapted from it (GPL-3.0, same licence) and aims for feature parity
> with the desktop app.

```sh
./build-apk.sh                      # needs Android SDK + NDK + JDK 17 + Gradle 8.9+
adb install -r dist/kdmusic-android.apk
# …or download the APK from GitHub Releases and side-load it (debug-signed).
cargo test --manifest-path kdcore/Cargo.toml   # Rust core tests
```

**Website:** https://sudu-mahaththaya.github.io/kdmusic-android/ — features, screenshots, install guide and FAQ.

## Features (v0.6.0)

- Home cards + quick picks, Explore moods/genres (upstream `moods()` ports)
- Search with **Songs / Albums / Playlists / Artists** filters; album,
  playlist and artist pages open to their tracks (header artist/cover
  fill album rows, which carry neither)
- Native AAC streaming playback (Rust resolves the visionOS URL,
  `MediaPlayer` streams it), seek, durations, gapless-ish queue advance
- Queue: play next / add to queue / remove, shuffle + repeat (off/all/one),
  auto-advance, **Start radio** (`RDAMVM<videoId>` watch-next panel)
- **Lyrics**: LRCLib time-synced lines highlighted by playback position,
  falling back to YouTube Music's own plain lyrics tab
- **Downloads**: row menu → Download saves the AAC file to app-private
  storage; Downloads tab lists, plays (instant, offline) and deletes them
- **Background playback**: Kotlin foreground media service with a
  framework `MediaSession` + media notification + wakelock — lockscreen/
  shade shows the track with prev/play/next, playback and auto-advance
  continue with the screen off
- **Playback speed** (0.75×–2×) and **sleep timer** on the player screen
- **Listen Together (Jam)** — host a room by 6-char code or join one:
  shared queue/playback synced by the host, room chat, guest control and
  per-guest add caps, 👑/💗 King/Queen roles. Byte-compatible with the
  desktop app's Jam (`src/jam.rs` port, same public relay)

## How ytm-rs (upstream) works, and what this keeps

Understanding the desktop app first (ytm-rs, ~115k lines in one
binary crate, GPL-3.0):

| Layer | Upstream | Here |
|---|---|---|
| Transport | `ytmapi.rs`: scrapes `ytcfg` for client version + visitor data, anonymous-or-signed-in WEB_REMIX calls | `core.rs`: anonymous-only subset (no cookies/SAPISID, no keyring) |
| Parsing | `ytm.rs` (5.6k lines): home/search/playlist/album/artist/library shelves → `model::Track` | `core.rs`: `list_item`/`two_row_song` reduced; home = tree-walk collecting rows/cards, de-duped |
| Stream resolution | `innertube.rs`: visionOS client → plain URLs, picks Opus 251 / AAC 140, original-language track via `xtags` | `core.rs`: same visionOS pick, AAC 140/139 only (see below) |
| Playback | `stream.rs` + `opus.rs` + `audio.rs`: progressive/range streaming decoder feeding a rodio thread, gapless/crossfade/EQ | Rust resolves the AAC URL (`core::aac_stream`); Android `MediaPlayer` streams/decodes natively; queue/shuffle/repeat/speed/sleep logic in Kotlin `PlayerEngine` |
| Concurrency | `backend.rs`: tokio runtime thread, `Req`/`Resp` channels drained per frame | Rust core holds one multi-thread tokio runtime; Kotlin calls it from `Dispatchers.IO` (batched JSON), Jam polls events every 250 ms |
| UI | `ui/` (~60 files): sidebar, player bar, now-playing, themes, mini-player… | Jetpack Compose (`android-app/`): KD navy/blue/pink theme (`#0B1220`/`#2563EB`/`#FF5C8A`), bottom nav Home/Search/Downloads/Jam/Player, mini-player, now-playing with transport + queue + lyrics + speed/sleep, card home |

Deliberately **not** ported (desktop-only or out of scope): sign-in
(WebKitGTK `wry` + keyring — meaningless on Android without a browser
flow; library/liked features need it), videos (`openh264`),
themes, tray, Spotify transfer, scrobbling,
Chromecast/AirPlay, updater, node/yt-dlp fallbacks. Downloads and
background playback/MediaSession notifications *are* ported (above).

**Why AAC-only:** upstream prefers Opus 251 (WebM) decoded by its own
`opus.rs` source wrapper. Android's `MediaPlayer` decodes MP4 AAC
natively, so this client asks visionOS for itag 140 (128 kbps) then
139 — slightly lower ceiling, no custom opus pipeline. Porting
`opus.rs` is the obvious quality upgrade.

## Layout

```
kdcore/             Rust core crate (libkdcore.so): reuses src/core.rs +
                    src/jam.rs via #[path], exposes them over UniFFI (ffi.rs)
android-app/        Jetpack Compose app (Gradle): MainActivity screens,
                    PlayerEngine (MediaPlayer), PlaybackService (MediaSession),
                    JamController, uniffi/kdcore generated Kotlin bindings
src/core.rs         InnerTube client + parsers + stream picking (+tests)
src/jam.rs          Listen Together protocol (host/guest, chat, roles)
src/app.rs          legacy egui UI (v0.5 and earlier; desktop dev build)
build-apk.sh        cargo kdcore (NDK clang, 3 ABIs) → Gradle assembleRelease
build-egui.sh       previous fully-Rust egui/NativeActivity APK builder
```

## Building the APK

`build-apk.sh` needs: `rustup target add aarch64-linux-android
armv7-linux-androideabi x86_64-linux-android`, an Android SDK with
`platforms;android-35` + an NDK, JDK 17+, and Gradle 8.9+ (`GRADLE=`
override supported). It cargo-builds `libkdcore.so` for all three ABIs
into `jniLibs/`, then runs Gradle `assembleRelease`, signing with the
stable key in `dist/keys/` so updates install over previous builds.
The UniFFI Kotlin bindings are generated from the Rust metadata:
`kdcore-bindgen` (host binary in `kdcore/src/bin/`).

## Verified on device (Galaxy A16 5G, SM-A166P, Android 16)

- Install/launch, home cards + artwork, Explore mood chips → decks,
  album search → album page (header artist/cover filled), song tap →
  buffering → playing, pause/resume, seek, auto-next, shuffle pick,
  radio queue, queue remove, synthesised-lyrics highlight (LRCLib),
  safe-area insets, no logcat fatals.
- Background: foreground service + MediaSession metadata sync, shade
  media card with working next/prev/play-pause, screen-off playback
  with auto-advance to the next queue track.
- Downloads: download a track (progress shown), play it from the
  Downloads tab offline, header shows song count + on-device MB;
  speed and sleep-timer buttons on the player screen.
- `cargo test` (6 tests) + `cargo run --example live` against real
  music.youtube.com; `./build-apk.sh` all three ABIs, page-aligned
  (`zipalign -P 16`), `apksigner verify` OK.

## Known limits

- Signed-out only (no library/liked songs without sign-in);
  AAC itags only (no Opus pipeline)
- First sound after a tap depends on network/track (stream start,
  not a full download)
- Debug-signed side-load APK; no Play Store listing yet

## Licence

GPL-3.0-only, same as upstream. Adapted code in `src/core.rs` derives from ytm-rs's
`ytmapi.rs`/`ytm.rs`/`innertube.rs` by the same project.
