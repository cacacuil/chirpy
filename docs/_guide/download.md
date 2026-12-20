# Download

Chirpy's builds are on the
[Releases page](https://github.com/cacacuil/chirpy/releases). Each release
lists `checksums.txt` to check a download against.

## macOS

Download `chirpy-vX.Y.Z-macos-universal.dmg` (Apple silicon and Intel, macOS
11 or newer), open it and drag **Chirpy** to **Applications**.

The app is ad-hoc signed, not notarized, so Gatekeeper stops the first
launch. Right-click Chirpy in Applications and choose **Open**, or run:

```sh
xattr -dr com.apple.quarantine /Applications/Chirpy.app
```

## Windows

- `chirpy-vX.Y.Z-x86_64-pc-windows-msvc.msi`: installer for most PCs.
- `chirpy-vX.Y.Z-aarch64-pc-windows-msvc.msi`: installer for Arm PCs.

The installer is per user, needs no administrator rights, and adds Chirpy to
the Start menu. It is not code-signed yet: if SmartScreen warns about an
unknown publisher, choose **More info**, then **Run anyway**.

To run Chirpy without installing it, extract
`chirpy-vX.Y.Z-x86_64-pc-windows-msvc.zip` (or the `aarch64` one for Arm) and
open `chirpy.exe`.

Chirpy draws with OpenGL and needs a graphics driver with OpenGL 2.1 or
newer. On a PC whose driver lacks it (some virtual machines and very old
graphics chips), Chirpy says so instead of starting. Install the driver from
the maker of your graphics chip.

## Linux

Each release has, for `x86_64` and `aarch64` (Arm):

- `chirpy-vX.Y.Z-<arch>-unknown-linux-gnu.deb`: Debian, Ubuntu and their
  relatives (Debian 12, Ubuntu 22.04 or newer). Install it with
  `sudo apt install ./chirpy-….deb`.
- `chirpy-vX.Y.Z-<arch>-unknown-linux-gnu.rpm`: Fedora, openSUSE and their
  relatives (`sudo dnf install ./chirpy-….rpm`).
- `chirpy-X.Y.Z-<arch>.AppImage`: any distribution with glibc 2.35 or newer.
  Make it executable and run it. It uses the system's sound, OpenGL and
  window libraries rather than carrying its own.
- `chirpy-vX.Y.Z-x86_64-unknown-linux-gnu.flatpak` (x86_64 only):
  `flatpak install --user ./chirpy-….flatpak`. It needs the Freedesktop
  26.08 runtime from Flathub.
- `chirpy-vX.Y.Z-<arch>-unknown-linux-gnu.tar.gz`: the binary alone.
  `./packaging/install-user.sh ./chirpy` inside it installs it for you
  with a launcher entry.

Or build from source: see [Getting started](getting-started.md).

## Nix

The flake builds Chirpy from source:

```sh
nix profile install github:cacacuil/chirpy
```

## Updates

Chirpy does not check for updates unless you turn it on in **Settings**.
Until Chirpy's releases are signed with its own key (see
[docs/DECISIONS.md](../DECISIONS.md)), download new versions from the Releases
page by hand.
