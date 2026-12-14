# KD Music Android — progress & TODO

Last updated: 2026-12-14 (Trigon redesign + 2027-trend pass, pre-v0.6.2 commit)

## Stack

Rust core (`kdcore/`, reuses `src/core.rs` + `src/jam.rs` via `#[path]`) + Jetpack
Compose UI via UniFFI. Kotlin owns MediaPlayer playback + media-session service.
Build: `./build-apk.sh` → `dist/kdmusic-android.apk`. Old egui builder: `build-egui.sh`.
Design system: `DESIGN.md` (tokens live in `Theme.kt` `KdColors` — update both together).

## Done & verified on device

- [x] Home feed renders (Jump back in, Moods & moments, Genres, Quick picks)
- [x] Status-bar inset fixed (titles no longer under the clock)
- [x] Search works (Songs filter); query/results now survive tab switches (hoisted `SearchHolder`)
- [x] Tapping a track plays; queue auto-advances; mini-player shows
- [x] Card tap → Detail page (e.g. Mellow Pop Classics, 49 songs, Play all)
- [x] Mood chip tap → mood Detail page (Chill, 99 songs) — re-verified after redesign
- [x] Genre chip tap → genre Detail page (African, 57 songs) — verified 2026-12-14
- [x] Android Back on Detail returns Home instead of exiting app (`BackHandler`)
- [x] Player screen: play/pause, next, prev verified working
- [x] Downloads: ⋮ → Download shows persistent "Downloading…" message, completes,
      appears in Downloads tab, plays offline. Downloads list auto-refreshes
      when a download finishes (`dlVersion` reload key). (List was empty at the
      2026-12-14 settings check — data cleared sometime; re-verify flow next session)
- [x] Jam: phone hosts a room (code shown, Live, People, chat box); a PC guest
      (same Rust Jam client) joined, chat echoed both ways, host ticks/state received
- [x] v0.6.0 released on GitHub with APK; same signing key as earlier builds
- [x] PlayerScreen UI bugfixes (code-complete in build):
      - Replaced `Slider` with custom `PlayerSeekBar` Canvas (fixed left-edge overshoot, added drag & tap seek)
      - Fixed play/pause button cosmetics (crisp custom pause bars matching play button scale)
      - Fixed Lyrics panel opening (auto-scroll to item on open, distinct loading/empty states, track change cache reset)
- [x] On-device verified (2026-12-14 audit): seekbar drag lands where dropped
      (3:35/6:07, no left-edge overshoot), play/pause crisp, shuffle + repeat
      turn pink/active, queue auto-advances across screen-off
- [x] Phase 1 desktop-vibe parity (built + installed + verified on device):
      - `Theme.kt`: plum-charcoal desktop tokens (`#0C0A0E/#1C1820/#26222A`,
        text `#F2F0F5`, dim `#B2ACBA`, new faint `#827C8C`) + KD blue/pink/sky
      - Lyrics: active line white bold 19sp, timed lines dim, untimed faint —
        verified live (Mariah Carey: active line bright white/bold, rest dim)
      - Player: cover-glow vertical gradient behind the list
      - Verified by tap: speed chip cycles (1.0×→1.25×+toast), sleep dialog
        opens (Off/15/30/45/60), queue remove (×) works (20→19 songs)
- [x] Perf + fast wins (built + verified on device):
      - Artwork: downsampled decode (≤640px) + 48MB byte-capped LRU cache
      - Per-ABI APKs (arm64 13MB vs 16MB universal; see `build-apk.sh`)
      - Artist IDs end-to-end: Player artist-name tap opens artist page
        (verified: Rick Astley, 25 songs)
      - Deep links: `music.youtube.com/watch|playlist|channel|browse` +
        `youtu.be` VIEW intents; watch resolves via core `song_by_id`
        (verified: watch link → playing, incl. while app already open)
- [x] Phase 2 (verified on device): Share in track ⋮ menu (system chooser
      with watch URL), A–B loop chip in Player (set A → set B → wraps;
      third tap clears), Related shelf at the bottom of Detail pages
      (radio from first track, page tracks excluded), Charts section on
      Home (`FEmusic_charts` cards + top songs; core `charts()` + FFI)
- [x] Trigon redesign (built + screenshot-verified on device):
      - Light-glass tokens in `Theme.kt` (bg `#F6F7FA`, white cards, ink
        text; Sky/Pink/Faint deepened for AA on light surfaces) +
        `lightColorScheme`; window chrome in new `res/values/themes.xml`
      - Player hero: circular artwork disc inside iridescent triangle
        prism (Sky→Blue→Pink) with sonar waveform bars (Canvas)
      - Controls above the thin seekbar; rounded-square white play tile
        with shadow; circular row thumbnails; `TriangleMark` brand header
        (`KD MUSIC` / `YT Music`) replacing the static "Good evening"
- [x] 2027-trend pass (built + device-verified):
      - `DESIGN.md`: machine-readable tokens/components/rules (glass-up,
        motion moments, AA ratios, responsive breakpoints)
      - Responsive: content capped at 700dp centered on ≥600dp widths;
        hero disc scales with width (≤280dp); nav stays full-width
      - Motion as feedback: disc spring-settle on track change,
        play/pause glyph crossfade (`AnimatedContent`)
      - Agent/TalkBack semantics: TrackRow `Play {title}` now exposed in
        uiautomator dumps (merged semantics before `clickable`) — verified
      - AA contrast: Sky 5.5:1, Pink 4.9:1, Faint 4.8:1 on Bg
      - "Showing your work": Jam queue rows show `added by {name}`;
        warm Pink→Sky wash on Player; members list fixed 168dp height
        (rows + crown reachable); nav taps clear the Settings overlay
        (bugfix); ⋮ glyph copy → words
- [x] Settings screen (gear on Home): sleep-timer default persisted
      (SharedPreferences via `PlayerEngine.setSleepDefault`, armed when a
      track starts with no timer running), downloads count/MB/path
      (real data), honest AAC/Media3 audio note, about + version.
      Verified: 45m selection survives force-stop + relaunch
- [x] Lyrics auto-follow: active line scrolls into view (offset above
      fold), manual scroll pauses following for 8s, then resumes; track
      change re-enables. Verified on Mariah Carey timed lyrics
      (pause shot = user position held; +11s shot = active line back)
- [x] Seekbar tap-to-seek verified by tap (75% tap → 2:49 of 3:38;
      drag was already verified, no left-edge overshoot)
- [x] Jam fully verified both directions with the committed PC peer
      (`examples/jam_pc.rs`, host+guest CLI over FIFOs for chat/crown):
      - Phone-as-guest vs PC host: join, synced Daft Punk playback,
        chat both ways (PC Host 👑 bubble on phone), guest ADD via
        Search ⋮ menu (host log), guest SKIP/control honored,
        crowned Queen 💗 by PC host (`/queen` on host stdin)
      - Phone-as-host vs PC guest: guest join + STATE sync (queue of
        4, ticks advancing), guest chat received, guest ADD applied
        by phone host (queue=5, `by={…: "PC Guest"}` in state),
        phone chat sent, crown from phone (guest logs ROLES queen)
- [x] CI + smoke harness: `.github/workflows/ci.yml` (kdcore `cargo test`
      on push/PR; `./build-apk.sh` on tags → release APKs, stable
      signing via base64 `KD_DEBUG_KEYSTORE` secret with loud warning
      fallback) and `adb-smoke.sh` (install → launch → no FATAL →
      Home → tap-play → screenshots in `dist/smoke-*.png`; SMOKE_OK)

- [x] Website live (2026-12-15): SEO-friendly GitHub Pages site in `docs/`
      at https://sudu-mahaththaya.github.io/kdmusic-android/ — semantic
      HTML, OG/Twitter cards, SoftwareApplication + FAQ JSON-LD,
      sitemap/robots, optimized screenshots, Trigon styling; repo
      description/topics/homepage set for discoverability. Search-engine
      indexing still needs a Google Search Console submission (user-owned)

## TODO / known issues (resume here)

- [x] Ship v0.6.2 (2026-12-14): pushed main, set the `KD_DEBUG_KEYSTORE`
      secret (CI release APK cert verified identical to the local stable
      key, so it installs as an update), tagged `v0.6.2` → GitHub release
      with per-ABI APKs. First CI runs needed two fixes, both in-tree and
      green since: `contents: write` permission for the release upload,
      and dropping `android-actions/setup-android` (its legacy `tools`
      package was removed upstream) for the runner SDK + `sdkmanager`
- [ ] Re-verify Downloads flow end-to-end (list was empty at last check;
      code unchanged this sprint, empty state renders correctly)
- [ ] 0.7 leftovers: podcast search filter + episode rows (needs live
      params verification in core), queue drag-reorder, split
      `MainActivity.kt` (~1,700 lines now) into per-screen files before 0.8
- [ ] Decide 0.8 (sign-in/library) vs 0.9 (Media3/Opus) order + signing
      strategy — see `NEXT_LEVEL_PLAN.md` "Decisions needed"
- [ ] Tablet two-pane Player at ≥600dp (content cap landed; two-pane is
      the 1.0 item in `NEXT_LEVEL_PLAN.md`)

## Notes

- Phone lockscreen blocks adb taps/screencaps when locked — unlock it before tests.
- Screencap coordinates: images display at 923×2000 for a 1080×2340 screen;
  multiply display coords by 1.17 for `adb shell input tap`.
- Bottom nav centers (real coords): Home 108, Search 324, Downloads 540,
  Jam 756, Player 972 at y≈2210. Prefer y≈2196 — y≈2240 clips the gesture bar.
- adb input flakiness (2026-12-14): USB drops mid-batch ("device still
  authorizing"); slow `input motionevent` drags scroll reliably where
  fast `input swipe` flings sometimes don't; uiautomator dumps can go
  stale after a drop — the tap helper deletes its dump file first and
  retries. First-run POST_NOTIFICATIONS dialog can intercept taps:
  `pm grant` it before scripted runs (smoke script does).
- Jam test rig: `examples/jam_pc.rs` + FIFO stdin
  (`host KDTEST "PC Host" <query…>` / `guest CODE "NAME"`); keep a
  feeder writer open on the FIFO (`exec 3>fifo; sleep` loop) or the
  peer's stdin thread sees EOF and stops reading commands.
