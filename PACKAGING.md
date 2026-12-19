# Packaging and releases

Chirpy ships through GitHub Releases. For now that means Windows and macOS;
Linux packages, code signing and notarization are Phase 9 work.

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
- publishes everything with `SHA256SUMS.txt`. A tag with a hyphen
  (`v0.2.0-beta.1`) becomes a draft prerelease.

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

## Not yet done

- **Windows code signing.** SmartScreen warns on the MSI until it is signed.
- **macOS Developer ID signing and notarization.** `bundle.sh` signs with a
  Developer ID when `CODESIGN_IDENTITY` is set and a certificate is in the
  keychain; the workflow does not import one yet, so releases are ad-hoc
  signed and Gatekeeper asks on first launch.
- **Update signing.** `assets/update-public-key*.hex` are still ZapFast's
  keys, so no Chirpy release verifies and the opt-in updater never installs
  anything. See `packaging/UPDATE_SIGNING.md` and docs/DECISIONS.md.
- **Linux.** `.deb`, `.rpm`, AppImage, Flatpak. Until then, build from source.
