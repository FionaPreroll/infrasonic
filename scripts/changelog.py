#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
"""The changelog snippets of changelog.d/: each pull request that users notice adds one file there
instead of editing CHANGELOG.md, so that parallel pull requests do not collide in it.

A snippet is `changelog.d/<branch name without feature/ or fix/>.md`: a heading `### Added`,
`### Changed`, `### Removed`, `### Fixed` or `### Security`, then its entries as they would stand
in CHANGELOG.md (`- Part: ...`, continued with two spaces). One file may hold several headings,
each once.

Without arguments it prints `## [Unreleased]` of CHANGELOG.md as it reads with the snippets in.
--check only says which snippets are malformed (CI runs that). --fold writes them into
CHANGELOG.md, newest first at the top of their heading, and deletes them; a release runs it, in
a clone with the whole history (it refuses a shallow one, where it cannot tell the order)."""
import re
import subprocess
import sys
import unicodedata
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SNIPPETS = ROOT / "changelog.d"
CHANGELOG = ROOT / "CHANGELOG.md"
# In the order they stand under a version.
HEADINGS = ["Added", "Changed", "Removed", "Fixed", "Security"]
UNRELEASED = "## [Unreleased]"
NAME = re.compile(r"[a-z0-9]+(?:_[a-z0-9]+)*\.md")
ENTRY = re.compile(r"- ([^\s:][^:]*): \S")
# What an entry's part names, as in "- Terminal player and Android: ".
PARTS = ["All players", "Android", "Desktop", "Terminal", "Web player", "infrasonic-headless"]


def snippet_files():
    """The snippets: every file in changelog.d/ but its README."""
    if not SNIPPETS.is_dir():
        return []
    return sorted(p for p in SNIPPETS.iterdir() if p.name != "README.md")


def parse(path):
    """({heading: [entry lines]}, errors) of one snippet."""
    where = path.relative_to(ROOT)
    if path.is_symlink() or not path.is_file() or not NAME.fullmatch(path.name):
        return {}, [f"{where}: a snippet is a file named like the branch in snake case, "
                    "without feature/ or fix/, ending in .md"]
    try:
        text = path.read_text(encoding="utf-8")
    except UnicodeDecodeError:
        return {}, [f"{where}: is not UTF-8"]
    sections, errors, current = {}, [], None
    for n, line in enumerate(text.splitlines(), 1):
        line = line.rstrip()
        at = f"{where}:{n}"
        if not line:
            continue
        hidden = sorted({f"U+{ord(c):04X}" for c in line
                         if unicodedata.category(c) in ("Cc", "Cf")})
        if hidden:
            errors.append(f"{at}: has characters that do not show: {', '.join(hidden)}")
        if line.startswith("#"):
            name = line[4:] if line.startswith("### ") else None
            if name not in HEADINGS:
                errors.append(f"{at}: {line!r} is not one of "
                              + ", ".join(f"'### {h}'" for h in HEADINGS))
                current = None
            elif name in sections:
                errors.append(f"{at}: '### {name}' a second time")
                current = None
            else:
                current = sections[name] = []
        elif current is None:
            if not errors:
                errors.append(f"{at}: a snippet starts with a heading such as '### Added'")
        elif line.startswith("- "):
            part = ENTRY.match(line)
            if not part or not any(p in part[1] for p in PARTS):
                errors.append(f"{at}: an entry starts with its part, such as "
                              "'- Desktop player: ', naming one of " + ", ".join(PARTS))
            current.append(line)
        elif line.startswith("  ") and current:
            current.append(line)
        else:
            errors.append(f"{at}: neither an entry ('- ') nor its continuation (two spaces)")
    if not sections and not errors:
        errors.append(f"{where}: is empty")
    errors += [f"{where}: '### {h}' has no entries" for h, lines in sections.items() if not lines]
    return sections, errors


def check():
    errors = []
    for path in snippet_files():
        errors += parse(path)[1]
    errors += unreleased(CHANGELOG.read_text(encoding="utf-8").splitlines())[2]
    return errors


def added(path):
    """When git added the snippet, for newest first; one not committed yet is the newest."""
    try:
        out = subprocess.run(
            ["git", "log", "-1", "--no-renames", "--diff-filter=A", "--format=%ct", "--",
             str(path)],
            cwd=ROOT, capture_output=True, text=True, check=True).stdout.strip()
    except (OSError, subprocess.CalledProcessError):
        out = ""
    return int(out) if out else sys.maxsize


def shallow():
    """Whether git's history ends early, so that it cannot tell which snippet is older."""
    try:
        out = subprocess.run(["git", "rev-parse", "--is-shallow-repository"], cwd=ROOT,
                             capture_output=True, text=True, check=True).stdout.strip()
    except (OSError, subprocess.CalledProcessError):
        return False
    return out == "true"


SHALLOW = ("the clone is shallow, so the snippets' order would be wrong; "
           "run `git fetch --unshallow` first")


def unreleased(lines):
    """(start, end, errors): the lines of `## [Unreleased]`, without its own heading."""
    starts = [i for i, line in enumerate(lines) if line.rstrip() == UNRELEASED]
    if len(starts) != 1:
        return 0, 0, [f"CHANGELOG.md: needs '{UNRELEASED}' once"]
    start = starts[0] + 1
    end = next((i for i in range(start, len(lines)) if lines[i].startswith("## ")), len(lines))
    return start, end, []


def fold(lines, snippets):
    """CHANGELOG.md's lines with the snippets' entries at the top of their headings."""
    start, end, errors = unreleased(lines)
    if errors:
        raise ValueError(errors[0])
    # The section as the lines before its first heading, then [heading, its lines] in order.
    prelude, parts = [], []
    for line in lines[start:end]:
        if line.startswith("### "):
            parts.append([line[4:].rstrip(), []])
        else:
            (parts[-1][1] if parts else prelude).append(line)
    for name in HEADINGS:
        entries = [line for s in snippets for line in s.get(name, [])]
        if not entries:
            continue
        part = next((p for p in parts if p[0] == name), None)
        if part is None:
            # A new heading goes before the first one that comes after it in HEADINGS.
            later = HEADINGS[HEADINGS.index(name) + 1:]
            at = next((i for i, p in enumerate(parts) if p[0] in later), len(parts))
            part = [name, []]
            parts.insert(at, part)
        body = part[1]
        # After the blank line below the heading, before the entries there are.
        at = next((i for i, line in enumerate(body) if line.strip()), None)
        if at is None:
            body[:], at = [""], 1
        elif at == 0:
            body.insert(0, "")
            at = 1
        body[at:at] = entries
    section = prelude[:]
    for name, body in parts:
        if not section or section[-1].strip():
            section.append("")
        section += [f"### {name}"] + body
    if end < len(lines) and section and section[-1].strip():
        section.append("")
    return lines[:start] + section + lines[end:]


def main():
    args = sys.argv[1:]
    if args not in ([], ["--check"], ["--fold"]):
        print("usage: scripts/changelog.py [--check | --fold]", file=sys.stderr)
        return 2
    errors = check()
    if errors:
        print("\n".join(errors), file=sys.stderr)
        return 1
    if args == ["--check"]:
        return 0
    if shallow():
        if args == ["--fold"]:
            print(f"error: {SHALLOW}", file=sys.stderr)
            return 1
        print(f"warning: {SHALLOW}", file=sys.stderr)
    paths = sorted(snippet_files(), key=lambda p: (-added(p), p.name))
    lines = fold(CHANGELOG.read_text(encoding="utf-8").splitlines(),
                 [parse(p)[0] for p in paths])
    if args == ["--fold"]:
        CHANGELOG.write_text("\n".join(lines) + "\n", encoding="utf-8", newline="\n")
        for path in paths:
            path.unlink()
        print(f"folded {len(paths)} snippet{'' if len(paths) == 1 else 's'} into CHANGELOG.md")
    else:
        start, end, _ = unreleased(lines)
        print("\n".join([UNRELEASED] + lines[start:end]).rstrip())
    return 0


if __name__ == "__main__":
    sys.exit(main())
