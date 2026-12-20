#!/usr/bin/env python3
"""Write the Homebrew cask and the winget manifests for a release.

    python3 packaging/manifests.py v1.2.3 checksums.txt YYYY-MM-DD OUTPUT_DIR

Fills packaging/homebrew/*.rb.in and packaging/winget/*.yaml.in with the
version, the release date and the hashes in the release's checksums.txt.
The cask lands in OUTPUT_DIR/Casks/chirpy.rb (a tap's layout) and the winget
manifests in OUTPUT_DIR/manifests/c/cacacuil/Chirpy/1.2.3 (winget-pkgs').
Nothing is submitted anywhere: see PACKAGING.md.
"""

import re
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
ASSETS = {
    "MACOS_SHA256": "chirpy-{tag}-macos-universal.dmg",
    "X64_SHA256": "chirpy-{tag}-x86_64-pc-windows-msvc.msi",
    "ARM64_SHA256": "chirpy-{tag}-aarch64-pc-windows-msvc.msi",
}


def checksums(text):
    """`sha256sum` lines: hash, spaces (and a `*` in binary mode), name."""
    sums = {}
    for line in text.splitlines():
        match = re.fullmatch(r"([0-9a-fA-F]{64})\s+\*?(\S+)\s*", line)
        if match:
            sums[match.group(2)] = match.group(1)
    return sums


def render(template, values):
    text = template.read_text()
    for key, value in values.items():
        text = text.replace(f"@{key}@", value)
    leftover = sorted(set(re.findall(r"@[A-Z0-9_]+@", text)))
    if leftover:
        sys.exit(f"{template.name}: no value for {', '.join(leftover)}")
    return text


def main(argv):
    if len(argv) != 5:
        sys.exit(__doc__.strip().splitlines()[2].strip())
    tag, sums_path, date, output = argv[1], Path(argv[2]), argv[3], Path(argv[4])
    if not re.fullmatch(r"v\d+\.\d+\.\d+", tag):
        sys.exit("Homebrew and winget take stable releases only: a tag such as v1.2.3")
    if not re.fullmatch(r"\d{4}-\d{2}-\d{2}", date):
        sys.exit(f"not a date: {date}")
    version = tag[1:]
    sums = checksums(sums_path.read_text())
    values = {"VERSION": version, "RELEASE_DATE": date}
    for key, name in ASSETS.items():
        filename = name.format(tag=tag)
        if filename not in sums:
            sys.exit(f"{sums_path.name} has no {filename}")
        # winget wants upper case; Homebrew takes either.
        values[key] = sums[filename].upper() if key != "MACOS_SHA256" else sums[filename]

    written = []
    cask = output / "Casks" / "chirpy.rb"
    cask.parent.mkdir(parents=True, exist_ok=True)
    cask.write_text(render(HERE / "homebrew" / "chirpy.rb.in", values))
    written.append(cask)
    winget = output / "manifests" / "c" / "cacacuil" / "Chirpy" / version
    winget.mkdir(parents=True, exist_ok=True)
    for template in sorted((HERE / "winget").glob("*.yaml.in")):
        path = winget / template.name.removesuffix(".in")
        path.write_text(render(template, values))
        written.append(path)
    for path in written:
        print(path)


if __name__ == "__main__":
    main(sys.argv)
