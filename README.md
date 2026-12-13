# KD Music for Android

**KD Music** (`kdmusic-android`) — a fully-Rust YouTube Music player for Android.
No Electron, no WebView, no Java/Kotlin: `egui` + InnerTube in pure Rust.
The APK is a plain `android.app.NativeActivity` loading `libytmusic.so`;
the crate exports `android_main` (see `src/lib.rs`).

> Desktop sibling: [ytm-rs](https://github.com/grapedjuice/ytm-rs) (KD Music
> desktop). This app's core logic is adapted from it (GPL-3.0, same licence).

```sh
./build-apk.sh                      # needs Android SDK + NDK + a JDK (for signing)
adb install -r dist/ytmusic-android.apk
# …or download the APK from GitHub Releases and side-load it (debug-signed).
cargo run                           # same UI in a phone-sized desktop window
cargo test                          # core parsing/resolution tests
```

## How ytm-rs (upstream) works, and what this keeps

Understanding the desktop app first (ytm-rs, ~115k lines in one
binary crate, GPL-3.0):

| Layer | Upstream | Here |
|---|---|---|
| Transport | `ytmapi.rs`: scrapes `ytcfg` for client version + visitor data, anonymous-or-signed-in WEB_REMIX calls | `core.rs`: anonymous-only subset (no cookies/SAPISID, no keyring) |
| Parsing | `ytm.rs` (5.6k lines): home/search/playlist/album/artist/library shelves → `model::Track` | `core.rs`: `list_item`/`two_row_song` reduced; home = tree-walk collecting rows/cards, de-duped |
| Stream resolution | `innertube.rs`: visionOS client → plain URLs, picks Opus 251 / AAC 140, original-language track via `xtags` | `core.rs`: same visionOS pick, AAC 140/139 only (see below) |
| Playback | `stream.rs` + `opus.rs` + `audio.rs`: progressive/range streaming decoder feeding a rodio thread, gapless/crossfade/EQ | `player.rs`: whole-file download → rodio/Symphonia decoder → cpal (AAudio on Android) |
| Concurrency | `backend.rs`: tokio runtime thread, `Req`/`Resp` channels drained per frame | `app.rs`: same pattern, two small threads |
| UI | `ui/` (~60 files): sidebar, player bar, now-playing, themes, mini-player… | `app.rs`: search bar, touch list with artwork, transport bar. Phone layout, MOBILe-first. |

Deliberately **not** ported (desktop-only or out of MVP scope): sign-in
(WebKitGTK `wry` + keyring — meaningless on Android without a browser
flow), downloads/offline files, lyrics, videos (`openh264`), Listen
Together/Jam chat, themes, tray/media-keys/notifications (Android needs a
foreground `MediaSession` service — this MVP plays while foregrounded;
background service is the next step), Spotify transfer, scrobbling,
Chromecast/AirPlay, updater, node/yt-dlp fallbacks.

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

## Verified here (2026-12-13)

- `cargo test` + `cargo clippy` clean; `cargo run --example live` against
  real music.youtube.com: home (20 cards) → playlist (95 tracks) → search
  → visionOS AAC stream fetched (full MP4) → rodio/Symphonia decoded it.
- `./build-apk.sh`: all three ABIs, `apksigner verify` OK, badging shows
  `com.kdmusic.ytmusic`, launchable `android.app.NativeActivity`,
  `android_main` exported from every `libytmusic.so` (31 MB APK).
- Not run on a device in this environment (no emulator/device attached):
  first-launch-on-hardware is the remaining check — `adb install -r
  dist/ytmusic-android.apk`.

## Licence

GPL-3.0-only, same as upstream. Adapted code in `src/core.rs` derives from ytm-rs's
`ytmapi.rs`/`ytm.rs`/`innertube.rs` by the same project.
