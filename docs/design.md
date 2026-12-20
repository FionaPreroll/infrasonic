# infrasonic design language

For every player: Android (phone, TV), the web player, the desktop app (Slint) and, as far as a
terminal allows, the terminal player. What the players do and where things are is in
[features.md](features.md); this file says how it looks and feels.

## Principles

1. **The music is the colour.** Covers and the visualizer bring colour. The interface around them is
   neutral: near-black or white grounds, grey text, one accent.
2. **Every flourish has a reason.** An animation, border, colour or badge must show a state, guide
   to the main action or separate things that belong apart. If it only makes the screen look
   busier or "modern", leave it out.
3. **One main action per view.** Album page: Play. Player: play/pause. It is the only filled
   control; the rest are quiet icon or outline buttons.
4. **Calm lists.** A row shows what you need to choose it (title, artist, length, playing,
   favourite). Actions appear on hover, focus or long press, and in the row's menu, not as a row
   of icons on every line.
5. **Same words, same places.** Section names, their order and the settings groups are the same on
   every player ([features.md](features.md): NAV-*, SET-*). Platforms differ in layout (bottom
   bar, sidebar, tabs), not in vocabulary.
6. **Plain copy.** Labels are nouns or verbs from the listener's world ("Offline", "Equalizer",
   "Next"). A hint below a setting only says what the label cannot: a consequence, a cost, a unit.
   Never repeat the label, never name the technology (no "Material You", "WebGPU", "redb"), never
   praise the product.

## Tokens

One set of values for every player, kept in [`design/tokens.toml`](../design/tokens.toml).
[`design/tokens.py`](../design/tokens.py) writes the Compose tokens (`ui/Tokens.kt`), the CSS
variables (`crates/web/www/tokens.css`), the Slint global (`crates/desktop/ui/tokens.slint`) and the terminal
themes (`crates/tui/src/tokens.rs`) from it and refuses texts below 4.5:1 on the grounds; CI fails
while a written file is out of date. The table below and the file must agree.

| Token | Dark | Light | Use |
|---|---|---|---|
| ground | #111113 | #FAFAFA | app background |
| surface | #161618 | #F2F2F3 | sidebar, player bar, bottom bar |
| raised | #1C1C1F | #FFFFFF | fields, mini player, menus |
| hover | #1F1F23 | #E9E9EC | hover and pressed rows |
| line | #24242A | #E2E2E6 | dividers |
| text | #ECECEF | #18181B | primary text |
| text-2 | #A6A6AE | #52525B | secondary text (≥ 4.5:1) |
| text-3 | #8A8A93 | #6C6C75 | counts, durations, placeholders (≥ 4.5:1) |
| accent | #C8B6FF | #5B3FD6 | playing song, current section, focus, the one main button |
| on-accent | #1A1426 | #FFFFFF | text on accent |
| danger | #FF8A80 | #C62828 | errors, a failed download; text and icons only (≥ 4.5:1) |
| black theme | ground #000000, surface #0A0A0A, raised #141414 | | OLED |

- Accent is lavender, deliberately not Material You's default violet and never a gradient. It marks
  state (playing, current, focused, on) and the main action, nothing decorative. App name, sliders
  in rest and section titles are not accent.
- Type: Figtree (bundled; system font fallback), weights 400/500/600/700, tabular figures for times
  and counts. Sizes: 13 meta · 14–15 body · 17 group title · 28 page title · 40 album title
  (phone 24, TV ×1.4).
- Spacing on a 4 px grid; radius 6 (controls, covers), 10 (sheets, mini player), full (pills,
  play buttons). Touch targets ≥ 44 px (48 on Android), TV rows ≥ 64 px.
- Icons: Lucide, 1.75 stroke, one size per context (18 desktop, 22 phone). No emoji anywhere.
- Elevation only for things above the page (menus, sheets, TV focus); everything else is flat and
  separated by space or a 1 px line, not by cards inside cards.
- Motion: 120–200 ms, only for state changes (open, close, move, focus). No parallax, glow, pulsing
  or shimmer. Loading shows the list's shape, not a spinner in the middle.

## Layout

Every screen works at any window size and aspect ratio: windows are resized, phones turn, tablets
split, TVs are wide. The layout follows the width it has, not the kind of device.

- **Compact**, below 600 px: one column, bottom bar, mini player above it, the player as a full
  sheet.
- **Medium**, 600 to 1024 px: a rail with icons instead of the bottom bar, two columns where a list
  and its detail fit side by side.
- **Expanded**, from 1024 px: the sidebar with names and album lists, the player bar at the bottom.
- A player bar keeps play and the position in its middle: the song at the left and the buttons at
  the right get the same room, and a long title ends in an ellipsis rather than pushing them aside.
- Grids fill the width with covers of at least 160 px (desktop, web) or 140 px (phone) instead of a
  fixed number of columns. Text that does not fit ends in an ellipsis and shows in full on hover or
  focus.
- Wide and low (phone in landscape, a short window): the player puts cover or visualizer on the
  left and the controls on the right instead of shrinking both.
- Resizing keeps the scroll position, the selection and the focus. Nothing reloads.
- The visualizer fills whatever area it gets; presets render at any aspect ratio.
- The desktop window can shrink to 360 × 480 px. Screenshot tests cover a compact, a medium and an
  expanded width.

## Behaviour ([features.md](features.md): UX-*)

- Back restores a list as it was left: scroll position and all loaded items.
- Lists load on scroll; no "Load more".
- Opening a page by remote or keyboard moves the focus into its content. On TV the focused row is
  filled with the accent and slightly raised; the section rail stays visible but dimmed.
- Empty states say what is missing and offer the one action that fixes it, in one line.
- Badges only for exceptional states (offline, error, downloading 3 of 40). Normal states have none.

## Smell check before every UI change

- No uppercase, letter-spaced "eyebrow" labels above titles.
- No badges, dots or pills for normal, permanent states.
- No copy that explains the stack or praises the app.
- Accent used for state or the main action only; no gradients, glows, blurred blobs.
- No card around content that whitespace or a divider can separate.
- Icon-only buttons have a label for screen readers and a tooltip on desktop.
- Contrast: text ≥ 4.5:1, large text and icons ≥ 3:1, in both themes.

## Slint without the clunk

- No stock `std-widgets` style for visible controls: a small own component set (Button, IconButton,
  Switch, Segmented, ListRow, Field, Slider, Menu) built on the tokens, with hover, pressed, focus
  and disabled states, used everywhere.
- Bundle Figtree and compare text rendering with the web player early (Skia renderer first);
  covers are decoded and scaled off the UI thread.
- Virtualised `ListView` for long lists, fixed row heights, no layout jumps while covers load
  (cover slots have their size from the start).
- Screenshot tests of the main views in both themes, compared in CI like Android's.
