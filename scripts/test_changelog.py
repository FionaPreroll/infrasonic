#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
"""Tests of scripts/changelog.py, on a changelog and snippets in a temporary folder. CI runs them
beside `changelog.py --check`."""
import io
import os
import subprocess
import sys
import tempfile
import unittest
from contextlib import redirect_stderr, redirect_stdout
from pathlib import Path
from unittest import mock

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parent))
import changelog  # noqa: E402

HEAD = """# Changelog

Intro.

## [Unreleased]
"""
OLD = """
## v0.1.0 - 2026-12-01

### Added

- Desktop player: the first version.
"""


class Repo:
    """A temporary folder standing in for the repository."""

    def __init__(self, unreleased, snippets, later=OLD):
        self.dir = tempfile.TemporaryDirectory()
        self.root = Path(self.dir.name)
        (self.root / "changelog.d").mkdir()
        (self.root / "changelog.d" / "README.md").write_text("Not a snippet.\n")
        (self.root / "CHANGELOG.md").write_text(HEAD + unreleased + later)
        for name, text in snippets.items():
            (self.root / "changelog.d" / name).write_text(text)
        self.patch = mock.patch.multiple(changelog, ROOT=self.root,
                                         SNIPPETS=self.root / "changelog.d",
                                         CHANGELOG=self.root / "CHANGELOG.md")

    def __enter__(self):
        self.patch.start()
        return self

    def __exit__(self, *_):
        self.patch.stop()
        self.dir.cleanup()

    def run(self, *args):
        out, err = io.StringIO(), io.StringIO()
        with mock.patch.object(sys, "argv", ["changelog.py", *args]), \
                redirect_stdout(out), redirect_stderr(err):
            code = changelog.main()
        return code, out.getvalue(), err.getvalue()

    def changelog(self):
        return (self.root / "CHANGELOG.md").read_text()

    def snippets(self):
        return sorted(p.name for p in (self.root / "changelog.d").iterdir())


UNRELEASED = """
### Added

- Terminal player: an old entry.

### Fixed

- Web player: an old fix,
  over two lines.
"""


class Check(unittest.TestCase):
    def errors(self, text, name="some_branch.md"):
        with Repo(UNRELEASED, {name: text}) as repo:
            code, _, err = repo.run("--check")
        self.assertEqual(code, 1 if err else 0)
        return err

    def test_well_formed(self):
        self.assertEqual(self.errors(
            "### Added\n\n- Desktop player: a.\n  More of a.\n- Android: b.\n\n"
            "### Security\n- All players: c.\n- Terminal player and Android: d, é, `ü`.\n"
            "- `infrasonic-headless`: e.\n- Web player: f.\n"), "")

    def test_the_repository_itself(self):
        self.assertEqual(changelog.check(), [])

    def test_mistakes(self):
        for text, error in [
            ("", "is empty"),
            ("\n\n", "is empty"),
            ("- Android: no heading.\n", "starts with a heading"),
            ("## Added\n- Android: a.\n", "is not one of"),
            ("### Improved\n- Android: a.\n", "is not one of"),
            ("### Added\n- Android: a.\n### Added\n- Android: b.\n", "a second time"),
            ("### Added\n", "has no entries"),
            ("### Added\n- No part named.\n", "starts with its part"),
            ("### Added\n- Destkop player: a typo.\n", "starts with its part"),
            ("### Added\n- Android: \x1b[31mred.\n", "U+001B"),
            ("### Added\n- Android: a.\n  b\tc.\n", "U+0009"),
            ("### Added\n- Android: \u202eb.\n", "U+202E"),
            ("\ufeff### Added\n- Android: a.\n", "U+FEFF"),
            ("### Added\n- Android: a\x00.\n", "U+0000"),
            ("### Added\n-Android: a.\n", "neither an entry"),
            ("### Added\n- Android: a.\n\tmore\n", "neither an entry"),
            ("### Added\n  - Android: indented.\n", "neither an entry"),
            ("### Added\n- Android: a.\nmore\n", "neither an entry"),
        ]:
            with self.subTest(text=text):
                self.assertIn(error, self.errors(text))

    def test_names(self):
        for name in ["Big.md", "with-dash.md", "feature_x.txt", "a__b.md", "_a.md"]:
            with self.subTest(name=name):
                self.assertIn("named like the branch", self.errors("### Added\n- Android: b.\n", name))

    def test_links_are_no_snippets(self):
        with Repo(UNRELEASED, {}) as repo:
            (repo.root / "changelog.d" / "link.md").symlink_to(repo.root / "CHANGELOG.md")
            self.assertIn("named like the branch", repo.run("--check")[2])

    def test_no_unreleased(self):
        with Repo("", {}) as repo:
            (repo.root / "CHANGELOG.md").write_text("# Changelog\n")
            self.assertIn("Unreleased", repo.run("--check")[2])


class Fold(unittest.TestCase):
    def test_nothing_to_fold_changes_nothing(self):
        for unreleased in [UNRELEASED, "", "\n### Added\n\n- Android: b.\n\n\n"]:
            with self.subTest(unreleased=unreleased), Repo(unreleased, {}) as repo:
                before = repo.changelog()
                self.assertEqual(repo.run("--fold")[0], 0)
                self.assertEqual(repo.changelog(), before)

    def test_the_repository_itself_stays_as_it_is(self):
        lines = changelog.CHANGELOG.read_text(encoding="utf-8").splitlines()
        self.assertEqual(changelog.fold(lines, []), lines)

    def test_entries_go_on_top_of_their_heading_and_snippets_go(self):
        with Repo(UNRELEASED, {
            "one.md": "### Fixed\n\n- Android: fix one.\n\n### Added\n- Desktop player: one,\n"
                      "  two lines.\n",
        }) as repo:
            self.assertEqual(repo.run("--fold")[0], 0)
            self.assertEqual(repo.changelog(), HEAD + """
### Added

- Desktop player: one,
  two lines.
- Terminal player: an old entry.

### Fixed

- Android: fix one.
- Web player: an old fix,
  over two lines.
""" + OLD)
            self.assertEqual(repo.snippets(), ["README.md"])

    def test_missing_headings_come_in_their_order(self):
        with Repo(UNRELEASED, {
            "a.md": "### Security\n- All players: s.\n### Changed\n- Android: c.\n",
            "b.md": "### Removed\n- Web player: r.\n",
        }) as repo:
            repo.run("--fold")
            self.assertEqual(repo.changelog(), HEAD + """
### Added

- Terminal player: an old entry.

### Changed

- Android: c.

### Removed

- Web player: r.

### Fixed

- Web player: an old fix,
  over two lines.

### Security

- All players: s.
""" + OLD)

    def test_into_an_empty_unreleased_at_the_end(self):
        with Repo("", {"a.md": "### Fixed\n- Android: f.\n"}, later="") as repo:
            repo.run("--fold")
            self.assertEqual(repo.changelog(), HEAD + "\n### Fixed\n\n- Android: f.\n")

    def test_newest_snippet_first(self):
        with Repo(UNRELEASED, {}) as repo:
            git = ["git", "-C", str(repo.root), "-c", "user.name=t", "-c", "user.email=t@t",
                   "-c", "commit.gpgsign=false"]
            subprocess.run(git[:3] + ["init", "-q"], check=True)
            for name, when in [("older.md", "1700000000"), ("newer.md", "1800000000")]:
                (repo.root / "changelog.d" / name).write_text(f"### Added\n- Android: {name}\n")
                subprocess.run(git + ["add", "."], check=True)
                subprocess.run(git + ["commit", "-qm", name], check=True,
                               env=os.environ | {"GIT_COMMITTER_DATE": f"{when} +0000",
                                                 "GIT_AUTHOR_DATE": f"{when} +0000"})
            (repo.root / "changelog.d" / "uncommitted.md").write_text(
                "### Added\n- Android: uncommitted.md\n")
            code, out, _ = repo.run()
            self.assertEqual(code, 0)
            self.assertIn("- Android: uncommitted.md\n- Android: newer.md\n- Android: older.md\n"
                          "- Terminal player: an old entry.", out)
            self.assertTrue(out.startswith("## [Unreleased]\n"))
            self.assertNotIn("v0.1.0", out)
            self.assertIn("newer.md", repo.snippets())

    def test_a_shallow_clone_folds_nothing(self):
        with Repo(UNRELEASED, {"a.md": "### Added\n- Android: a.\n"}) as repo:
            before = repo.changelog()
            with mock.patch.object(changelog, "shallow", return_value=True):
                code, _, err = repo.run("--fold")
                self.assertEqual(code, 1)
                self.assertIn("git fetch --unshallow", err)
                self.assertEqual(repo.changelog(), before)
                self.assertEqual(repo.snippets(), ["README.md", "a.md"])
                code, out, err = repo.run()
                self.assertEqual(code, 0)
                self.assertIn("warning", err)
                self.assertIn("- Android: a.", out)

    def test_shallow_is_what_git_says(self):
        with Repo(UNRELEASED, {}) as repo:
            self.assertFalse(changelog.shallow())  # no repository at all
            source = repo.root / "source"
            git = ["git", "-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false"]
            subprocess.run(git + ["init", "-q", str(source)], check=True)
            for n in range(2):
                (source / "f").write_text(str(n))
                subprocess.run(git + ["-C", str(source), "add", "f"], check=True)
                subprocess.run(git + ["-C", str(source), "commit", "-qm", str(n)], check=True)
            for depth, expected in [([], False), (["--depth", "1"], True)]:
                clone = repo.root / f"clone{len(depth)}"
                subprocess.run(["git", "clone", "-q", *depth, source.as_uri(), str(clone)],
                               check=True)
                with mock.patch.object(changelog, "ROOT", clone):
                    self.assertEqual(changelog.shallow(), expected)

    def test_a_malformed_snippet_folds_nothing(self):
        with Repo(UNRELEASED, {"good.md": "### Added\n- Android: b.\n", "bad.md": "nothing\n"}) as repo:
            before = repo.changelog()
            code, _, err = repo.run("--fold")
            self.assertEqual(code, 1)
            self.assertIn("bad.md", err)
            self.assertEqual(repo.changelog(), before)
            self.assertEqual(repo.snippets(), ["README.md", "bad.md", "good.md"])

    def test_usage(self):
        with Repo(UNRELEASED, {}) as repo:
            self.assertEqual(repo.run("--release")[0], 2)


if __name__ == "__main__":
    unittest.main()
