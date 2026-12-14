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

## TODO / known issues (resume here)

- [ ] On-device re-test with new build:
      - Verify seekbar drag & tap seek without left-edge overshoot
      - Verify play/pause pause bars sizing & visibility during playback
      - Verify lyrics panel opens smoothly on Lyrics chip tap
- [ ] Verify by tap: shuffle, repeat cycle, speed chip, sleep-timer chip,
      queue row tap / remove (×), artist-row tap → artist page, genre chips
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
