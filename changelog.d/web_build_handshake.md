### Fixed

- Web player: a page opened before an update no longer plays silently with the workers of the
  new version. It reloads once by itself, and says so should the reload still bring the old
  page. Songs that fail to download are tried again by the same rules as in the other players
  (for up to two minutes without progress instead of 90 seconds).
