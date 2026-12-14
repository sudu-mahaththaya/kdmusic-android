# KD Music Android — design system (machine-readable)

Plain-text spec for humans *and* coding agents. Single source of truth for
tokens is `Theme.kt` (`KdColors`); change tokens there first, then update
this file. If this file and the code disagree, the code wins and this file
has a bug — fix it in the same commit.

## Concept

**Trigon light-glass.** Off-white surfaces, white raised cards, ink text,
iridescent triangle-prism motif (Sky → Blue → Pink) around circular
artwork, sonar-waveform decoration behind the player hero. Phone-first;
the desktop sibling (separate repo) owns sidebar/Up-Next-panel layouts —
on Android those become the bottom nav and the Player queue list.

## Tokens (`KdColors`, Theme.kt)

| Token       | Hex       | Role                                   |
|-------------|-----------|----------------------------------------|
| `Bg`        | `#F6F7FA` | App background                         |
| `Card`      | `#FFFFFF` | Raised cards, nav bar, play tile       |
| `CardLight` | `#EBEEF3` | Chips, placeholders, inactive fills    |
| `Blue`      | `#2563EB` | Primary actions, selected chips        |
| `Sky`       | `#0369A1` | Accent text/icons, sync state (5.5:1 on Bg) |
| `Pink`      | `#CC1F6B` | Accent text, Queen/active (4.9:1 on Bg)     |
| `Text`      | `#171A21` | Primary text                           |
| `Dim`       | `#5F6774` | Secondary text (5.3:1 on Bg)           |
| `Faint`     | `#646E7E` | De-emphasized text (4.8:1 on Bg) — still AA |
| `Divider`   | `#E2E6EE` | Hairlines                              |

Window chrome (`res/values/themes.xml`): light status bar on `#F6F7FA`,
white nav bar. Material scheme is `lightColorScheme` mapped 1:1 above —
never hardcode `Color.White`/`Color.Black` for text; white is only for
text *on* Blue/Pink fills.

## Typography

System font, `sp` everywhere (must scale with font-size settings).
Wordmark: 21sp bold tracked caps (`KD MUSIC` / `YT Music` sub).
Section titles 20sp bold. Row titles 16sp. Meta 13sp Dim. Microcopy
12sp only in token colors that pass AA at that size (see table).

## Shape, spacing, targets

- Cards 20dp radius; cards-on-Home 168dp wide tiles; search field pill
  (28dp); primary buttons pill (28dp, 52dp tall); play tile rounded
  square 24dp on white `Card` with 10dp shadow.
- Track thumbnails are **circles** (56dp rows, 48dp mini-player).
  Home/Detail hero art stays squircle — circles are for rows/discs.
- Icon-only controls ≥48dp touch target. Chips use Material defaults.

## Motion (feedback only — pick the moments)

Allowed animated moments, nothing else animated decoratively:

1. Disc settle on track change (spring scale in `PlayerHeroArtwork`).
2. Play ↔ Pause glyph crossfade in the play tile (`AnimatedContent`).
3. Seekbar drag is direct manipulation (no animation); position text
   updates at 2 Hz from the engine ticker.
4. Lyrics auto-follow: active line scrolls into view; manual scroll
   pauses following for 8s (see PROGRESS). Track change re-enables.

Use spring specs; system animation-duration scale is respected by
Compose defaults. No infinite decorative animations.

## Glass & warmth rules

- **Glass grows up**: solid surfaces wherever text is read. Translucency
  is decorative only (prism fill alpha, waveform bars) — never behind
  text. No backdrop blur (not available in Compose; don't fake it with
  low-alpha fills over content).
- Floating chrome (mini-player, bottom nav, message bar) is solid white
  with elevation/hairline separation.
- **Digital naturalism, restrained**: one warm wash on the Player
  (Pink→Sky alpha gradient at the top). Nature/warmth in the
  background, clarity in the foreground. No photographic backgrounds.

## Accessibility & agent-readiness (same work)

- Every icon-only control has a `contentDescription`. Rows expose
  `Play {title}` semantics. The seekbar exposes `Seek` +
  `progressBarRangeInfo`. Decorative art is `contentDescription = null`.
- Text tokens meet WCAG AA (≥4.5:1) on Bg/Card/CardLight — verify with
  the luminance formula before changing any token:
  `ratio = (L1+0.05)/(L2+0.05)`, `L = 0.2126R+0.7152G+0.0722B` on
  gamma-expanded sRGB channels.
- `sp` only; no fixed text sizes in `dp`. Test at font scale 1.3.

## Responsive

- Compact (<600dp width): single column, full-bleed lists (current phones).
- ≥600dp (tablets/foldables): screen content capped at 700dp and
  centered; bottom nav stays full-width. Player hero disc scales with
  available width (≤280dp). True two-pane Player (queue beside hero) is
  the 1.0 roadmap item in `NEXT_LEVEL_PLAN.md` — don't half-build it.
- Per-ABI APKs; layout must not assume a specific aspect ratio
  (hero uses `aspectRatio`, bars computed from canvas size).

## Craft: empty states, microcopy, showing work

- Every empty state says what it is + how to fill it (Downloads,
  Search, Player, Lyrics loading vs empty are distinct).
- Errors are plain language + Retry where retry helps.
- In-progress work is always visible: `Downloading…` persists until
  done/failed; Jam shows a status line; queue rows in a Jam room show
  `added by {name}`; sleep chip shows remaining minutes.
- Generative/responsive assembly: screens are blocks (hero, controls,
  seekbar, chips, lyrics, queue) that compose per state — keep new
  features as blocks with a clear appear/disappear rule, not one-off
  layouts. Ambient/glanceable rows (lockscreen, mini-player) stay
  short-content by design; widget/Android Auto land in 1.0.

## Component inventory (MainActivity.kt)

| Component | Notes |
|---|---|
| `TriangleMark` | Brand glyph: gradient triangle + dot |
| `PlayerHeroArtwork` | Prism + waveform Canvas behind circular disc |
| `PlayerSeekBar` | Canvas, tap + drag seek, AA semantics |
| `TrackRow` | Circle thumb, `Play {title}` semantics, ⋮ menu |
| `MiniPlayer` | Elevated white bar, glanceable transport |
| `SettingsScreen` | Sleep default, downloads size/path, audio note, about |
| `JamScreen` | Host/guest cards, members+roles, chat bubbles (mine=Blue/white text, others=Card/ink text) |
