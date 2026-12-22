# Packaging and releases

Chirpy ships through GitHub Releases, for Windows, macOS and Linux. Code
signing and notarization wait for the certificates (they cost money and
nobody holds them yet); the updater's own signature is ready to switch on.

## Cutting a release

1. Set `version` in `Cargo.toml` (and run `cargo check` so `Cargo.lock`
   follows). Commit it on `main`.
2. Optionally write `packaging/release-notes/vX.Y.Z.md`. Without it, the
   release uses GitHub's generated notes.
3. Tag and push:

   ```sh
   git tag vX.Y.Z && git push origin vX.Y.Z
   ```

`.github/workflows/release.yml` then:

- checks that the tag matches `Cargo.toml`;
- builds `x86_64-pc-windows-msvc` and `aarch64-pc-windows-msvc`, and packs a
  portable ZIP and a per-user MSI (`packaging/windows/msi.rb`, WiX 5) for each;
- builds a universal macOS binary, wraps it in `Chirpy.app`
  (`packaging/macos/bundle.sh`, ad-hoc signed) and a DMG
  (`packaging/macos/dmg.rb`);
- builds Linux on Ubuntu 22.04 (glibc 2.35) for `x86_64` and `aarch64`, and
  packs a portable tarball, a `.deb` and an `.rpm` (nfpm) and an AppImage
  (appimagetool) for each (`packaging/linux/package.sh`); on `x86_64` it
  installs the `.deb` and starts the binary and the AppImage;
- packs the `x86_64` binary into a Flatpak bundle
  (`packaging/flatpak/io.github.cacacuil.chirpy.bundle.yml`);
- publishes everything with `checksums.txt`, signed for the updater when the
  key exists (below), and leaves the Homebrew cask and the winget manifests
  for a stable tag as the `store-manifests` workflow artifact. A tag with a
  hyphen (`v0.2.0-beta.1`) becomes a draft prerelease.

Every package carries the one `chirpy` executable, built from
`crates/chirpy-gpui` by a plain `cargo build --release --locked` at the root
(the workspace's default members). On Linux it links ALSA, PipeWire, xcb and
xkbcommon, and opens Vulkan (or EGL where there is no Vulkan) and Wayland's
client libraries when it runs; `packaging/linux/nfpm.yaml` names them for the
`.deb` and the `.rpm`. The build needs their headers and fontconfig's
(`libxkbcommon-x11-dev libxcb1-dev libx11-xcb-dev libwayland-dev libfontconfig-dev
libvulkan-dev` beside the sound and clang packages, as release.yml installs
them). Since the move to GPUI only the Linux build has been run, in a
container; the Windows, macOS, AppImage, Flatpak and Nix recipes were edited
to match and still need a first run in CI.

Release files follow the updater's names (`vendor/ff-update`'s
`release.rs`): `chirpy-vX.Y.Z-<target>.zip|.msi|.tar.gz`,
`chirpy-vX.Y.Z-macos-universal.dmg` and `chirpy-X.Y.Z-<arch>.AppImage`.
Renaming one stops the updater finding it.

Running the workflow by hand (**Actions → Release → Run workflow**) builds the
same files as workflow artifacts and publishes nothing: use it to try a
change to packaging before tagging.

Release binaries never build from a restored cache.

## Identity

| What | Value |
|---|---|
| Binary | `chirpy` / `chirpy.exe` |
| macOS bundle id, Windows AppUserModelID, notification id | `io.github.cacacuil.chirpy` |
| Data folders | `chirpy` (Linux), `io.github.cacacuil.chirpy` (macOS), `cacacuil\chirpy` (Windows) |
| OS keyring service | `io.github.cacacuil.Chirpy` |
| MSI UpgradeCode | in `packaging/windows/chirpy.wxs`; never change it |

None of these overlap with ZapFast's, so both apps can be installed side by
side.

## Stores

Nothing is submitted automatically: each store needs an account or a
repository the maintainer controls.

- **Homebrew.** `store-manifests/Casks/chirpy.rb` goes in a tap
  (`cacacuil/homebrew-tap`, then `brew install --cask cacacuil/tap/chirpy`).
  The main Homebrew cask repository wants a notarized app first.
- **winget.** `store-manifests/manifests/c/cacacuil/Chirpy/X.Y.Z/` is the
  folder a pull request to `microsoft/winget-pkgs` adds. Its validation
  runs the MSI; an unsigned one passes but SmartScreen still warns users.
- **Flathub.** `packaging/flatpak/io.github.cacacuil.chirpy.yml` builds from
  source, the way Flathub wants. Its submission repository carries that
  manifest pinned to a tag plus `cargo-sources.json`
  (flatpak-cargo-generator over `Cargo.lock`).

`python3 packaging/manifests.py vX.Y.Z checksums.txt YYYY-MM-DD OUT` writes
the same files by hand from a release's `checksums.txt`.

## Update signing

`packaging/sign-checksums.sh` signs `checksums.txt` in the publish job when
the `release-signing` environment holds `CHIRPY_UPDATE_SIGNING_KEY`, and
checks the signature against `assets/update-public-key.hex` before anything
is published. That file is still ZapFast's key, so the step fails until the
maintainer makes Chirpy's own key: see `packaging/UPDATE_SIGNING.md`. Until
then releases publish unsigned and the opt-in updater refuses them.

## Not yet done

- **Windows code signing.** SmartScreen warns on the MSI until it is signed.
- **macOS Developer ID signing and notarization.** `bundle.sh` signs with a
  Developer ID when `CODESIGN_IDENTITY` is set and a certificate is in the
  keychain; the workflow does not import one yet, so releases are ad-hoc
  signed and Gatekeeper asks on first launch.
- **Chirpy's update key.** Generated by the maintainer, never by a build or
  an agent (`packaging/UPDATE_SIGNING.md`).
- **Linux on other distributions.** The `.deb` is installed and started in
  CI on Ubuntu; the `.rpm` is built and its requirements listed, but no
  Fedora or openSUSE install runs yet. The Flatpak bundle is built in CI
  only.
