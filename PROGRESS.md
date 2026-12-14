# KD Music Android — progress & TODO

Last updated: 2025-12-14 (during v0.6.0 on-device debugging, Galaxy A16 5G SM-A166P)

## Stack

Rust core (`kdcore/`, reuses `src/core.rs` + `src/jam.rs` via `#[path]`) + Jetpack
Compose UI via UniFFI. Kotlin owns MediaPlayer playback + media-session service.
Build: `./build-apk.sh` → `dist/kdmusic-android.apk`. Old egui builder: `build-egui.sh`.

## Done & verified on device

- [x] Home feed renders (Jump back in, Moods & moments, Genres, Quick picks)
- [x] Status-bar inset fixed (titles no longer under the clock)
- [x] Search works (Songs filter); query/results now survive tab switches (hoisted `SearchHolder`)
- [x] Tapping a track plays; queue auto-advances; mini-player shows
- [x] Card tap → Detail page (e.g. Mellow Pop Classics, 49 songs, Play all)
- [x] Mood chip tap → mood Detail page (Chill, 99 songs)
- [x] Android Back on Detail returns Home instead of exiting app (`BackHandler`)
- [x] Player screen: play/pause, next, prev verified working
- [x] Downloads: ⋮ → Download shows persistent "Downloading…" message, completes,
      appears in Downloads tab, plays offline. Downloads list auto-refreshes
      when a download finishes (`dlVersion` reload key)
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

## TODO / known issues (resume here)

- [ ] Verify by tap: genre chips, seekbar tap-to-seek (drag verified),
      Jam guest join/chat/Queen from phone
- [ ] Jam on phone as guest: join a PC-hosted room, guest add/track controls,
      send chat from phone, Queen/King crown toggles
- [ ] Parity extras if time: Related shelf, Charts; sign-in/library needs user
      cookies (out of scope for now); Opus streaming is cipher-blocked (AAC only)
- [ ] After fixes: rebuild (`./build-apk.sh`), reinstall, retest, then bump to
      v0.6.1: commit, tag, `gh release upload v0.6.1 dist/kdmusic-android.apk`

## Notes

- Phone lockscreen blocks adb taps/screencaps when locked — unlock it before tests.
- Screencap coordinates: images display at 923×2000 for a 1080×2340 screen;
  multiply display coords by 1.17 for `adb shell input tap`.
- Bottom nav centers (real coords): Home 108, Search 324, Downloads 540,
  Jam 756, Player 972 at y≈2210.
