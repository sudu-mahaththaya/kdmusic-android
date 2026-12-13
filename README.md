# KD Music for Android

**KD Music** (`kdmusic-android`) — a fully-Rust YouTube Music player for Android.
No Electron, no WebView, no Java/Kotlin: `egui` + InnerTube in pure Rust.
The APK is a plain `android.app.NativeActivity` loading `libytmusic.so`;
the crate exports `android_main` (see `src/lib.rs`).

> Desktop sibling: [KD Music](https://github.com/sudu-mahaththaya/kdmusic)
> (native Linux desktop client, forked from
> [ytm-rs](https://github.com/grapedjuice/ytm-rs)). This app's core logic
> is adapted from it (GPL-3.0, same licence) and aims for feature parity
> with the desktop app.

```sh
./build-apk.sh                      # needs Android SDK + NDK + a JDK (for signing)
adb install -r dist/ytmusic-android.apk
# …or download the APK from GitHub Releases and side-load it (debug-signed).
cargo run                           # same UI in a phone-sized desktop window
cargo test                          # core parsing/resolution tests
```

## Features (v0.5.0)

- Home cards + quick picks, Explore moods/genres (upstream `moods()` ports)
- Search with **Songs / Albums / Playlists / Artists** filters; album,
  playlist and artist pages open to their tracks (header artist/cover
  fill album rows, which carry neither)
- Progressive ranged AAC playback (256 KB `Range:` fetches, moov-aware),
  seek, volume, durations from the decoder
- Queue: play next / add to queue / remove, shuffle + repeat (off/all/one),
  auto-advance, **Start radio** (`RDAMVM<videoId>` watch-next panel)
- **Lyrics**: LRCLib time-synced lines highlighted by playback position,
  falling back to YouTube Music's own plain lyrics tab
- **Downloads**: row menu → Download saves the AAC file to app-private
  storage; Downloads tab lists, plays (instant, offline) and deletes them
- **Background playback**: foreground media service with a framework
  `MediaSession` — lockscreen/shade shows the track with prev/play/next,
  playback and auto-advance continue with the screen off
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
| Playback | `stream.rs` + `opus.rs` + `audio.rs`: progressive/range streaming decoder feeding a rodio thread, gapless/crossfade/EQ | `streaming.rs`: ranged MP4 source (256 KB chunks, cached) → rodio/Symphonia decoder → cpal (AAudio on Android); `player.rs` is the output handle |
| Concurrency | `backend.rs`: tokio runtime thread, `Req`/`Resp` channels drained per frame | `app.rs`: same pattern, two small threads |
| UI | `ui/` (~60 files): sidebar, player bar, now-playing, themes, mini-player… | `app.rs`: bottom nav (Home/Search/Downloads/Player, Morphe-inspired), mini-player, now-playing with transport + queue + lyrics + speed/sleep, card home. Phone layout, mobile-first. |

Deliberately **not** ported (desktop-only or out of scope): sign-in
(WebKitGTK `wry` + keyring — meaningless on Android without a browser
flow; library/liked features need it), videos (`openh264`),
themes, tray, Spotify transfer, scrobbling,
Chromecast/AirPlay, updater, node/yt-dlp fallbacks. Downloads and
background playback/MediSession notifications *are* ported (above);
the Android service is a small build-generated framework stub
(`PlaybackService` in `build-apk.sh`) that only handles the
notification/MediaSession/wakelock, all logic stays in Rust.

**Why AAC-only:** upstream prefers Opus 251 (WebM) decoded by its own
`opus.rs` source wrapper. rodio/Symphonia decodes MP4 AAC out of the box,
so this client asks visionOS for itag 140 (128 kbps) then 139 — slightly
lower ceiling, one dependency instead of a custom opus pipeline. Porting
`opus.rs` is the obvious quality upgrade.

## Layout

```
Cargo.toml          eframe/egui 0.37 (same as upstream), rustls reqwest, rodio
src/lib.rs          android_main (NativeActivity entry) + module tree
src/main.rs         desktop dev binary (same app, phone-sized window)
src/core.rs         InnerTube client + parsers + stream picking (+tests)
src/streaming.rs    ranged MP4 source for progressive playback
src/player.rs       rodio/cpal output
src/app.rs          egui UI + backend threads
AndroidManifest.xml NativeActivity, INTERNET, minSdk 26 (AAudio)
build-apk.sh        cargo (NDK clang) → aapt2 → zipalign → apksigner
```

## Building the APK

`build-apk.sh` needs: `rustup target add aarch64-linux-android
armv7-linux-androideabi x86_64-linux-android`, an Android SDK with
`platforms;android-35` + `build-tools;35.0.0` + an NDK, and any JDK 17+
(for `keytool`/`apksigner`). It builds all three ABIs into one APK,
links the manifest with `aapt2`, stores the `.so` files uncompressed,
aligns and debug-signs. Set `ABIS=aarch64-linux-android` for a faster
arm64-only build. Nothing downloads app code at build time beyond crates.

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
- Shade/lockscreen media buttons are applied on the app's next frame
  poll, so a command issued while the UI is fully paused lands when
  the UI next renders
- First sound after a tap takes ~10–35 s depending on network/track
  (ranged streaming start, not a full download)
- Android Back is not intercepted by the winit/NativeActivity stack
  on tested devices — navigate with the bottom bar; exit via Home gesture
- Debug-signed side-load APK; no Play Store listing yet

## Licence

GPL-3.0-only, same as upstream. Adapted code in `src/core.rs` derives from ytm-rs's
`ytmapi.rs`/`ytm.rs`/`innertube.rs` by the same project.
