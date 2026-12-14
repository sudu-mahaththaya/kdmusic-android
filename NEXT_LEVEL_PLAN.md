# KD Music Android — Next Level Plan

Status: **planning only** (2026-12-14). Builds on `docs/meta/PARITY_PLAN.md`
in the desktop repo and `PROGRESS.md` here. Nothing in this plan is
committed/published until approved.

## North star

**KD Music Android 1.0 = the desktop KD Music feature set, phone-native.**
Same plum-glass vibe and Jam rooms as desktop, plus the things only a phone
app can do well: lockscreen/widget/Android Auto control, deep links from
everywhere, offline downloads that just work, and a 16 MB side-load APK
anyone can verify from source (fewest-permissions YTM client: INTERNET,
foreground media playback, notifications, wakelock — nothing else).

Differentiators to protect: **Jam (host/join/chat/King👑/Queen💗)**
byte-compatible with desktop, **no account needed to listen**, GPL-3.0,
Rust core shared with desktop logic.

## Where we are (verified 2026-12-14)

| | State |
|---|---|
| Stack | Rust `kdcore` (UniFFI) + Jetpack Compose, `MediaPlayer` AAC playback, foreground `MediaSession` service |
| Code size | Kotlin ~2,600 lines (all screens in one 1,393-line `MainActivity.kt`), Rust core 857 + Jam 939 + FFI 383 |
| Version | v0.6.0 released (GitHub APK, debug-stable signing); Phase 1 plum vibe built + device-verified, uncommitted |
| Working | Home/search/detail, playback+queue+radio, lyrics (timed highlight now desktop-style), downloads offline, Jam host/guest/chat/roles, background/lockscreen, speed/sleep timer |
| Gaps | No sign-in/library, AAC-only (no Opus/EQ/crossfade), no deep links/widget/Auto/themes/i18n/notifications-actions beyond transport, no CI, no settings screen |
| Device matrix | Galaxy A16 (SM-A166P) only; minSdk 26 / target 35 |

Next level = six pillars, sequenced as milestones v0.6.1 → v1.0.

---

## Milestone 0.6.1 — "Ship Phase 1 properly" (days, S)

Goal: turn today's verified-but-uncommitted work into a clean release habit.

1. Commit Phase 1 (theme tokens, lyrics, glow, PROGRESS updates) — **local commit first, push on approval**.
2. Bump `versionName` 0.6.0 → 0.6.1 (and legacy root `Cargo.toml` note).
3. Tag `v0.6.1`, GitHub release with this build's APK + changelog
   (plum vibe, lyrics highlight, seekbar verification notes).
4. Add **GitHub Actions CI** (repo has none today):
   - `cargo test` for `kdcore`
   - `./build-apk.sh` (JDK 17 + Gradle 8.9 + NDK) on push/PR
   - `assembleRelease` on tag `v*` → attach APK to release
   - Cache: cargo registry + Gradle (build is slow cold)
5. `adb-smoke.sh` script (committed): install → launch → assert no
   `FATAL EXCEPTION` in logcat → tap-play → screenshot. Encodes today's
   manual PROGRESS checklist so regressions are one command.

Exit criteria: CI green on main; v0.6.1 release downloadable; smoke script
passes on the Galaxy A16.

## Milestone 0.7.0 — "Desktop parity, phone edition" (1–2 weeks, M)

Everything from PARITY_PLAN Phase 2, plus the settings home these features need:

1. **Artist browse IDs end-to-end** (fixes the missing artist tap):
   `core.rs` parses artist `browseId`s → `Track` JSON gains `artistIds`
   → `Models.kt` carries them → Player/Search/rows open `DetailScreen`.
2. **Deep links + sharing** (Manifest intent filters):
   `VIEW` for `music.youtube.com/watch`, `/playlist`, `/channel`,
   `/browse/...` and `vnd.youtube` schemes → resolve to track/detail;
   share sheet from track rows; copy-link in ⋮ menus.
3. **Content parity**: Related shelf + Charts on artist/pages, podcast
   search filter + episode rows, album-header artist/cover backfill audit.
4. **Queue**: drag-reorder, "play next" affordance already there — polish
   swipe-remove consistency (verified × removal works).
5. **A–B loop** toggle in `PlayerEngine` (endpoints on seekbar long-press
   or loop chip); **lyrics auto-follow** (scroll active line into view,
   pause-follow on manual scroll — desktop behavior).
6. **Settings screen** (first one): account placeholder, audio quality
   (AAC now, Opus later), downloads storage path/size, theme (plum/navy),
   sleep-timer default, about/licenses. Backed by DataStore.
7. **Split `MainActivity.kt`** into per-screen files (`Home.kt`,
   `Search.kt`, `Player.kt`, `Jam.kt`, …) + `Nav` state object — pure
   refactor, no behavior change, unblocks everything below.

Exit criteria: deep link from browser opens the right track; artist tap
works from Player; related/charts render; settings persist across restart.

## Milestone 0.8.0 — "Your library" (2–4 weeks, L) ⚠️ biggest unlock

Sign-in is the gate to liked songs, playlists, subscriptions, uploads —
half the desktop feature list. Desktop does it via WebKitGTK + keyring
(`login.rs`/`vault.rs`); Android equivalent:

1. **Sign-in flow**: in-app WebView/Custom Tab on `accounts.google.com`,
   capture session cookies (`SAPISID`, `__Secure-1PSID`, …) for
   `music.youtube.com`, hand to Rust core via new UniFFI call
   `set_session_cookies(...)`. Fallback: paste-cookies field in Settings
   (power users, F-Droid reviewers).
2. **Secure storage**: cookies encrypted at rest (Android Keystore-wrapped
   AES-GCM in DataStore/SharedPreferences), never logged; wipe on sign-out.
   Rust core mirrors desktop `ytmapi.rs` signed-request handling
   (SAPISIDHASH), anonymous path unchanged when signed out.
3. **Library UI**: Liked songs, Playlists (list/create/rename/delete,
   add/remove tracks), Subscriptions, History, Your uploads (list+play),
   Library tab in bottom nav (6th tab or replaces Downloads slot logic).
4. **Sync semantics**: local queue/download state stays local; library
   mutations are the only signed writes. Offline downloads remain playable
   signed-out.
5. Account switcher in Settings + avatar initial; graceful "session
   refused" states mirroring desktop tests (`session_refusals`).

Risks: cookie fragility (Google rotates requirements — desktop already
handles refusal/retry patterns to copy), ToS sensitivity (keep sign-in
opt-in, side-load distribution, clear in-app note), WebView cookie capture
quirks per OEM. Mitigate with paste-cookies fallback from day one.

Exit criteria: sign in on Galaxy A16, like a song + build a playlist on
phone, see it on desktop KD Music signed into the same account (and back).

## Milestone 0.9.0 — "Audio engine upgrade" (2–3 weeks, L)

Replace `MediaPlayer` with **Media3/ExoPlayer** behind the existing
`PlayerEngine` API (`playFrom`, `loadJamState`, `cycleSpeed`, …), so
`JamController`/`PlaybackService` barely change:

1. **Opus 251 + AAC 140/139** stream picking (desktop parity, core already
   prefers Opus in `core.rs` picking logic — expose ranked URLs).
2. **Gapless** queue advance (ExoPlayer playlist) + optional **crossfade**
   (0–12s setting) matching desktop `audio.rs` behavior.
3. **EQ** (3–5 band via ExoPlayer audio processors), pitch-preserved
   tempo controls beyond the speed chip, loudness normalization using
   track gain from core metadata.
4. **Lyrics karaoke-lite**: word-highlight when LRCLib provides it,
   synced/plain states already modeled in `LyricLine.t`.
5. HLS URLs if core returns them; SponsorBlock skip segments (opt-in,
   desktop has `sponsorblock.rs`).

Risks: Jam sync tolerances with ExoPlayer buffering (host state already
carries position/playing — re-verify guest drift), APK size growth
(Media3 + opus decoder ≈ +3–6 MB — watch the 16 MB story; use ABI splits
in CI artifacts if needed), OEM battery killers (Samsung: already handled
via foreground service; add battery-optimization hint in Settings).

Exit criteria: Opus plays on device, gapless tested album play-through,
Jam host+guest (PC↔phone) drift < ~300ms, EQ audible A/B.

## Milestone 1.0.0 — "Phone superpowers + ship quality" (2–4 weeks, M–L)

1. **Home-screen widget**: now-playing + controls (Glance), artwork,
   tap→Player. **Android Auto**: `MediaBrowserService` browse tree
   (Home/Library/Downloads as roots) + playback — via Media3 session from 0.9.
2. **Quick Settings tile** (toggle play/pause), richer notification actions
   (like/download/add-to-queue), lockscreen artwork already via MediaSession.
3. **Themes**: preset token sets in Settings — KD Plum (default, Phase 1),
   KD Navy (legacy), OLED True Black, Light; dynamic accent-from-cover
   (sample artwork palette → accent role, desktop-style).
4. **i18n skeleton**: extract strings, ship en + one more (e.g. si/de
   matching desktop locales), RTL layout audit (`supportsRtl` already on).
5. **Scrobbling** (opt-in Last.fm/ListenBrainz keys in Settings — desktop
   `lastfm.rs`/`listenbrainz.rs` parity), playlist export/share file.
6. **Cast support** (Cast SDK, opt-in) if demand shows; Spotify import
   stays desktop-only.
7. **Distribution hardening**:
   - Real release signing continuity plan (keep `kddebug` keystore for
     side-load updates *or* cut over with a clear migration note — never
     silently break `adb install -r` for existing users)
   - AAB + Play Console internal-track readiness **or** F-Droid metadata
     (GPL-3.0, fdroiddata recipe) — pick one primary channel, GitHub stays canonical
   - R8/proguard verification (release already configures it — test the
     obfuscated build on device), lintVital in CI, APK size budget in CI
8. **Accessibility + form factors**: contrast audit (Dim `#B2ACBA` on
   `#0C0A0E`), font-scale checks, 48dp targets audit, tablet/foldable
   two-pane (list + player side by side) at width ≥600dp.
9. **Docs/site**: store screenshots (Home/Player/Lyrics/Jam) from the
   Phase 1 device, feature matrix = PARITY_PLAN table, install guide.

Exit criteria: 1.0.0 tagged; widget + Auto smoke-tested; F-Droid/Play
submission-ready artifacts; zero P0 on the tap checklist.

---

## Cross-cutting (every milestone)

- **Architecture**: keep the Rust-core/Jetpack split (it's the moat);
  evolve the UniFFI boundary from JSON strings to typed records
  (`Track{artistIds}`, `LyricLine`, session state) one model at a time —
  JSON stays for bulk payloads. Desugar `MainActivity.kt` (0.7) before
  0.8/0.9 land, or diffs stay unreviewable.
- **Testing**: Rust parser fixtures ported from desktop `ytm.rs` tests;
  Kotlin unit tests for `PlayerEngine` queue/shuffle/repeat logic;
  `adb-smoke.sh` on every release; manual tap checklist in PROGRESS.md
  shrinks as automation grows.
- **Performance budgets**: cold start < 1.5s on Galaxy A16, tap-to-sound
  dominated by network only, APK ≤ 20MB (splittable per-ABI), idle
  battery = foreground-service only while playing.
- **Privacy**: no analytics/crash beacons by default; any future opt-in
  diagnostics are a Settings toggle with plain-language labeling.
- **Versioning**: minor bump per milestone above; `versionName` in
  `build.gradle.kts` is the source of truth (legacy root `Cargo.toml`
  0.5.0 is the old egui build — freeze or delete it in 0.7 cleanup).

## Suggested immediate sprint (after approval)

1. Commit Phase 1 locally → push → tag **v0.6.1** + CI workflow (Milestone 0.6.1).
2. 0.7 cheap wins first: artist IDs + deep links + settings skeleton (DataStore).
3. Split `MainActivity.kt` while the tree is small.
4. Then decide the big fork: **0.8 sign-in** vs **0.9 Media3** order
   (recommendation: 0.8 first — library is the most-visible missing half
   of the desktop app; Media3 is mostly invisible quality).

## Decisions needed from you

1. **Sign-in method**: WebView cookie capture (recommended) + paste-cookies
   fallback — OK?
2. **Order**: 0.8 Account before 0.9 Audio (recommended), or reverse?
3. **Distribution**: keep GitHub side-load only, or prepare F-Droid /
   Play listing for 1.0? (Play needs the signing-key decision above.)
4. **Signing**: keep the stable `kddebug` keystore forever (seamless
   updates, weaker key hygiene) or cut over at 1.0 with a fresh-APK note?
5. **Themes at 1.0**: ship the 4 presets listed, or plum-only polish?
