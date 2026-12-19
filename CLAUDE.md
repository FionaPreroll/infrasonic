# Notes for Claude

The [README](README.md) is for users: what infrasonic is, how to install and update each player.
Everything for developers is in [CONTRIBUTING.md](CONTRIBUTING.md) and [docs/](docs/README.md):
the architecture, building, testing, CI and releases, the configuration, the feature catalogue
and the design language. Follow CONTRIBUTING.md in every session; these rules come on top.

## Working with Fiona

- Answer Fiona in German. Code, comments in code, the documentation, the changelog and commit
  messages are in English.
- What Fiona decided stays decided until she decides otherwise.
- New screens and larger reworks go to Fiona as mockups before they are built.
- A new version is made only when she asks for one ([docs/ci.md](docs/ci.md#releases)).

## Branches and other sessions

- Every change goes through a branch `feature/<name_in_snake_case>` or
  `fix/<name_in_snake_case>` off `origin/main` and one pull request, also when the session
  suggests another branch name, such as `claude/…`. Nobody pushes to `main`.
- Several sessions may work at the same time. Before every push, `git fetch origin main` and
  rebase onto it, tell the other sessions that touch the repository, and push one after
  another. Who changes a file another session is working on says so first.
- After a push, follow its CI run until it is green; a red `main` is fixed before anything else.
  On a pull request, `ci.yml` cancels the run of the previous push, so pushes in quick
  succession only get the last one checked. On `main` a run that has started finishes, but of the
  merges that wait behind it only the newest runs, so merges in quick succession are checked
  together.

## Keeping the documentation true

A change to how a player is installed, updated or configured, or to what it can do, updates the
README, `docs/CONFIG.md` or `docs/features.md` in the same pull request; a change to the build,
the tests or CI updates the page in `docs/` that describes it.
