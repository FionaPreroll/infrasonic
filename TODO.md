# TODO

The work that follows from [`docs/features.md`](docs/features.md) and
[`docs/design.md`](docs/design.md), cut so that each item is one branch and one pull request.
Items of the same stage can run at the same time unless **after** says otherwise. Whoever starts
an item writes their branch behind it; the pull request that finishes it removes it. IDs in
brackets are those of the catalogue.

## Stage 1: the shared core

Done.

## Stage 2: the players in the new structure

Done.

## Stage 3: the desktop app

- **desktop-packages**: packages of `crates/desktop` for Linux, macOS and Windows in CI.
- **desktop-servers**: server profiles in the desktop player (CON-*), with the library of the
  server beside the local one, artists and genres (LIB-*), the queue and lyrics.
