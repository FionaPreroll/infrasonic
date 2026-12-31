# SPDX-License-Identifier: GPL-3.0-only
# The servers scripts/e2e-servers.sh runs the tests against, pinned to a digest so that a new
# server release cannot turn a pull request red. Nothing builds this file: the script reads the
# FROM lines, and Dependabot (.github/dependabot.yml) proposes a newer version and digest once a
# week in a pull request of their own, which CI tests. The nightly run in scheduled.yml tests the
# newest release before that.
FROM deluan/navidrome:0.66.0@sha256:3df0fca81d2b81d3ccff31ab654dff091f87925aaf88ff1724fc4a6baed2e04f
FROM sentriz/gonic:v0.23.0@sha256:7b2298d905149ecb7e57cdd3bf7a40082758b9bda2e24454b41c17c99bf25e8f
