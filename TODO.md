# TODO

The work that follows from [`docs/features.md`](docs/features.md) and
[`docs/design.md`](docs/design.md), cut so that each item is one branch and one pull request.
Items of the same stage can run at the same time unless **after** says otherwise. Whoever starts
an item writes their branch behind it; the pull request that finishes it removes it. IDs in
brackets are those of the catalogue.

## Stage 1: the shared core

Done.

## Stage 2: the players in the new structure

Each of these shows Fiona mockups first where it brings new screens, and screenshots dark and
light in its pull request.

- **responsive**: compact, medium and expanded layouts on Android, phone landscape for the
  player, screenshot tests at three widths, as the web player has them. (UX-responsive)

## Stage 3: the desktop app

- **desktop-spike**: Slint 1.19 with wgpu 30 shared with lactea: a window, the own component set
  on the tokens (`design/tokens.slint`), the visualizer as a texture in the UI, audio through cpal,
  a screenshot test.
- **desktop-app**: albums, album page, player bar, settings, local folders, on the shared crates;
  packages for Linux, macOS and Windows in CI. **After** desktop-spike.
