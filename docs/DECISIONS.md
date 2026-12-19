# Decisions

Decisions taken, and open questions for the maintainers. Newest first within
each section.

## Taken

### Phase 0: fork and rebrand (2026-12-19)

- **Name and identity.** App name **Chirpy**; crate, binary and data folder
  `chirpy`; reverse-DNS id `io.github.cacacuil.chirpy` (macOS bundle id,
  Windows AppUserModelID, notification id); keyring service
  `io.github.cacacuil.Chirpy`; `directories` project `("io.github",
  "cacacuil", "chirpy")`. No "WhatsApp", "ZapFast" or "Whats-" in any of them.
- **Version reset to 0.1.0.** Chirpy is a new product; release tags start at
  `v0.1.0`. The version is also what the linked device reports to WhatsApp as
  the companion's app version, so the phone now sees 0.1.0 instead of 0.22.1.
- **No coexistence hazards with ZapFast.** Removed on purpose, because each
  would let Chirpy touch an installed ZapFast:
  - adoption of the `fastsapp` / `fastwhatsapp` data folders (`paths.rs`);
  - the single-instance wire name `fastsapp` and the fixed loopback port
    47119 for pre-0.16 copies (`single_instance.rs`): a Chirpy launch would
    have surfaced a running ZapFast and quit;
  - the legacy `FASTSAPP_GIPHY_KEY` build variable and legacy updater names;
  - the MSI's Inno Setup takeover; the MSI has a fresh UpgradeCode and
    component GUIDs, so it can never upgrade or remove ZapFast.
- **Local message ids.** Rows Chirpy invents are prefixed `chirpy-call-`,
  `chirpy-timer-` (were `zapfast-…`). Archives are never shared with ZapFast,
  so nothing needs migrating.
- **Updates are opt-in** (`check_for_updates` defaults to `false`, hard
  rule 6) and point at `cacacuil/chirpy`. The embedded publisher keys are
  still ZapFast's, so no release verifies and nothing installs: effectively
  "pointed nowhere" until Chirpy has its own key (open question below).
- **Logo.** A monochrome bird that is also a speech bubble, near-white disc
  `#fafafa` and ink `#09090b` from the design tokens; the macOS icon inverts
  it on a `#09090b` squircle. No green, no WhatsApp glyph. The tray template
  constants in `util.rs` follow the new colours.
- **Distribution.** Releases are GitHub Releases for Windows (x64, arm64:
  MSI + ZIP) and macOS (universal DMG), unsigned for now. ZapFast's AUR, RPM,
  COPR, Flatpak, winget and Homebrew packaging, its website (`docs/` Jekyll
  site, `zapfast.rocks`), IndexNow, funding and triage automation were
  removed; Linux packaging returns in Phase 9. The product guides in
  `docs/_guide` and `docs/_reference` stay, now as plain Markdown.
- **CI.** fmt, clippy (`-D warnings`), rustdoc, tests and `cargo audit`;
  Linux on pull requests, Linux + macOS + Windows on `main`. Upstream's Nix,
  Debian 12 and Windows-arm64 check jobs were dropped with Linux packaging.
  Caching uses `Swatinem/rust-cache` instead of upstream's `mbx`.

## Open questions

1. **Update signing key.** Generate an Ed25519 key for Chirpy, store the
   private half as a release secret, replace `assets/update-public-key*.hex`,
   and add the signing step to `release.yml`? Until then the updater is inert.
2. **Code signing.** Deferred (2026-12-19): no Apple Developer ID or Windows
   signing certificate yet; both are paid and will be bought later. Until
   then releases ship unsigned: the macOS bundle is ad-hoc signed (Gatekeeper
   needs right-click, Open, or `xattr -dr com.apple.quarantine`) and the
   Windows MSI and zip trigger SmartScreen ("More info", "Run anyway"); the
   README's Install section says so. When the accounts exist, add the
   Developer ID + notarization step to `release.yml`'s macOS job and a
   signing step (a certificate, or Azure Artifact Signing) to its Windows
   job, with the secrets in the repository's Actions settings. The bundle id
   and installer UpgradeCode do not change, so signed builds upgrade
   unsigned ones in place.
3. **Repository name.** Decided (2026-12-19): the repository becomes
   `cacacuil/chirpy`; every URL in the tree already points there, and
   GitHub redirects the old `cacacuil/rust2wa` URLs.
4. **Reverse-DNS id.** `io.github.cacacuil.chirpy` is tied to the GitHub
   owner. If Chirpy gets its own domain, decide before the first public
   release: changing the bundle id later loses keychain entries and
   notification permission on macOS.
5. **Design source.** The Stitch project has 6 of the 7 screens listed in the
   agent prompt; the Command Palette (⌘K) screen is missing. Needed before
   Phase 6.
6. **Translations of the name.** The rename replaced "ZapFast" in every
   catalog. Polish inflected forms (ZapFasta, ZapFastem, …) became the plain
   "Chirpy"; translators may want to revisit.
7. **Screenshots in `docs/`.** They show ZapFast's old egui interface with its
   old logo (synthetic data). Replace once the GPUI interface exists.
