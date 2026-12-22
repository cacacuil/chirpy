#!/usr/bin/env python3
"""What changed upstream since Chirpy last read it.

Chirpy follows two upstreams by hand (docs/UPSTREAM.md): ZapFast, which it
was forked from, and whatsapp-rust, which speaks the protocol. This fetches
both and prints, as Markdown, the commits after the ones docs/UPSTREAM.md
names as last read, the ones most likely to matter first.

    python3 scripts/upstream.py

It changes nothing in the tree. After reading the commits, record each
decision in docs/UPSTREAM.md and move its "Last ... commit read" line; the
next run starts from there. Under GitHub Actions it also writes `new=<count>`
to the step's outputs.
"""

import os
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
NOTES = ROOT / "docs" / "UPSTREAM.md"
CORE = ROOT / "crates" / "chirpy-core"

ZAPFAST = "https://github.com/crmne/zapfast"
WHATSAPP_RUST = "https://github.com/oxidezap/whatsapp-rust"
# whatsapp-rust's history, without file contents; never part of the tree.
LIBRARY = ROOT / ".cache" / "upstream" / "whatsapp-rust.git"

# What docs/UPSTREAM.md says to read first in a whatsapp-rust commit.
FIRST = re.compile(
    r"version|outdated|\blid\b|history|app.?state|pair|voip|call|breaking|!:",
    re.IGNORECASE,
)


def git(*args, cwd=ROOT):
    return subprocess.run(
        ["git", *args], cwd=cwd, check=True, capture_output=True, text=True
    ).stdout


def last_read(name):
    """The commit docs/UPSTREAM.md names as the last one read of `name`."""
    found = re.search(rf"Last {name} commit read: `([0-9a-f]{{7,40}})`", NOTES.read_text())
    if not found:
        sys.exit(f"docs/UPSTREAM.md has no 'Last {name} commit read' line")
    return found.group(1)


def commits(since, until, cwd):
    """`(hash, date, subject, files)` of each commit after `since`, oldest first."""
    layout = "--format=%x01%h%x09%ad%x09%s"
    log = git("log", "--reverse", "--date=short", "--name-only", layout, f"{since}..{until}", cwd=cwd)
    for entry in log.split("\x01")[1:]:
        head, *files = entry.strip().split("\n")
        yield *head.split("\t", 2), [file for file in files if file]


def listed(entries, url):
    return [
        f"- [`{commit}`]({url}/commit/{commit}) {date} {subject}{note}"
        for commit, date, subject, note in entries
    ]


def folded(title, lines):
    return ["", f"<details><summary>{title}</summary>", "", *lines, "", "</details>"]


def zapfast():
    """ZapFast: commits that touch a file Chirpy's core still has come first."""
    since = last_read("upstream")
    git("fetch", "--quiet", ZAPFAST, "+refs/heads/main:refs/upstream/zapfast")
    core, other = [], []
    for commit, date, subject, files in commits(since, "refs/upstream/zapfast", ROOT):
        kept = [file for file in files if file.startswith("src/") and (CORE / file).exists()]
        note = f"\n  - in chirpy-core: {', '.join(f'`{file}`' for file in kept)}" if kept else ""
        (core if kept else other).append((commit, date, subject, note))
    lines = [f"## ZapFast: {len(core) + len(other)} new since `{since}`"]
    if core:
        lines += ["", "Touching code Chirpy's core still has (read these):", ""]
        lines += listed(core, ZAPFAST)
    if other:
        lines += folded(f"{len(other)} on the egui window, docs or packaging", listed(other, ZAPFAST))
    if core or other:
        lines += ["", f"[Compare]({ZAPFAST}/compare/{since}...main)"]
    return lines, len(core) + len(other)


def whatsapp_rust():
    """whatsapp-rust: commits whose subject names what a pin move must check come first."""
    since = last_read("whatsapp-rust")
    # A crates.io version, whose tag is `v<version>`, or a pinned git revision.
    manifest = (CORE / "Cargo.toml").read_text()
    pin = re.search(r'whatsapp-rust = \{[^}]*\b(?:rev|version) = "([^"]+)"', manifest)
    if not LIBRARY.exists():
        LIBRARY.mkdir(parents=True)
        git("init", "--quiet", "--bare", ".", cwd=LIBRARY)
    branch = "+refs/heads/main:refs/heads/main"
    git("fetch", "--quiet", "--filter=blob:none", "--tags", WHATSAPP_RUST, branch, cwd=LIBRARY)
    first, rest = [], []
    for commit, date, subject, _ in commits(since, "main", LIBRARY):
        (first if FIRST.search(subject) else rest).append((commit, date, subject, ""))
    lines = [f"## whatsapp-rust: {len(first) + len(rest)} new since `{since}`", ""]
    pinned = "Chirpy's whatsapp-rust version is not in crates/chirpy-core/Cargo.toml."
    if pin:
        used = pin.group(1)
        at = used if re.fullmatch(r"[0-9a-f]{40}", used) else f"v{used}"
        behind = git("rev-list", "--count", f"{at}..main", cwd=LIBRARY).strip()
        release = git("describe", "--tags", "--abbrev=0", "main", cwd=LIBRARY).strip()
        pinned = f"Chirpy uses `{used[:12]}`, {behind} commits behind `main`; the latest release is `{release}`."
    lines += [pinned]
    if first:
        lines += ["", "Client version, LID, history, app state, pairing or calls (read these):", ""]
        lines += listed(first, WHATSAPP_RUST)
    if rest:
        lines += folded(f"{len(rest)} others", listed(rest, WHATSAPP_RUST))
    if first or rest:
        lines += ["", f"[Compare]({WHATSAPP_RUST}/compare/{since}...main)"]
    return lines, len(first) + len(rest)


def main():
    fork, fork_new = zapfast()
    library, library_new = whatsapp_rust()
    new = fork_new + library_new
    intro = ["# Upstream changes to read", "", "How to read and record them: `docs/UPSTREAM.md`.", ""]
    print("\n".join([*intro, *fork, "", *library]))
    if output := os.environ.get("GITHUB_OUTPUT"):
        with open(output, "a") as file:
            file.write(f"new={new}\n")


if __name__ == "__main__":
    main()
