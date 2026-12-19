# Download

Chirpy's builds are on the
[Releases page](https://github.com/cacacuil/rust2wa/releases). Each release
lists `SHA256SUMS.txt` to check a download against.

## macOS

Download `chirpy-vX.Y.Z-macos-universal.dmg` (Apple silicon and Intel, macOS
11 or newer), open it and drag **Chirpy** to **Applications**.

The app is ad-hoc signed, not notarized, so Gatekeeper stops the first
launch. Right-click Chirpy in Applications and choose **Open**, or run:

```sh
xattr -dr com.apple.quarantine /Applications/Chirpy.app
```

## Windows

- `chirpy-vX.Y.Z-windows-x64.msi`: installer for most PCs.
- `chirpy-vX.Y.Z-windows-arm64.msi`: installer for Arm PCs.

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

There are no Linux packages yet; they come with Phase 9. Build from source:
see [Getting started](getting-started.md).

## Nix

The flake builds Chirpy from source:

```sh
nix profile install github:cacacuil/rust2wa
```

## Updates

Chirpy does not check for updates unless you turn it on in **Settings**.
Until Chirpy's releases are signed with its own key (see
[docs/DECISIONS.md](../DECISIONS.md)), download new versions from the Releases
page by hand.
