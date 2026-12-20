# Phase 9 report: polish, accessibility, translations, packaging

## 1. Acceptance criteria

The prompt's AC for Phase 9 has three parts:
- clean installs on all three operating systems
- CI green
- cargo-deny passes

Only some of this can be shown from this container. It runs Linux with no macOS or Windows machine. CI runs only on `main` and on pull requests, and this work is on `claude/amazing-hypatia-fzezwa`. There are no signing certificates or update key. Everything below ran on Linux. Screens were checked under Xvfb with llvmpipe, against the demo's made-up accounts.

| Criterion | Result | Evidence |
|---|---|---|
| cargo-deny passes | **Passes here** | `cargo deny check licenses advisories bans sources` with cargo-deny 0.22.3, on both the root workspace and `crates/chirpy-gpui`: `advisories ok, bans ok, licenses ok, sources ok`. The only warnings are yanked versions (below, under Risks). CI runs the same command on both workspaces |
| CI green | **Not shown** | The branch runs no CI. Instead every job was reproduced here: fmt, clippy `-D warnings` (default and all features), the test suites, cargo-deny, and actionlint on `ci.yml` and `release.yml` (clean). The two repository checks also pass: `check-dependency-sources.py` and `check-review-evidence.py` |
| Clean install, Linux | **Partly shown** | A debug build was packaged by `packaging/linux/package.sh` into a tarball, `.deb`, `.rpm` and AppImage. The `.deb` installed with apt on Ubuntu 24.04, and `/usr/bin/chirpy --version` printed `chirpy 0.1.0`; it was then removed cleanly. The AppImage ran `--version`. The `.rpm`'s metadata and requirements were read, and `readelf` showed every NEEDED library covered by a package dependency. The `.rpm` was not installed on Fedora. The Flatpak was not built |
| Clean install, macOS and Windows | **Not run** | No machines here. The release workflow builds the `.dmg`, `.zip` and `.msi` as it did in Phase 0; nothing about them changed except the MSI's name |

### Features in the spec, as built

| Spec item | State | Notes |
|---|---|---|
| Light theme parity, system theme follow | **Done** | Every GPUI screen was walked in light and dark, call screen and settings included. Light colours were darkened so that text clears WCAG AA. A test enforces it on every surface of both palettes: 4.5:1 for text on background, panel, muted and selected, and 3:1 for the selected row on its list. Following the system was already wired in Phase 3 |
| Keyboard focus everywhere, visible focus rings | **Done** | One trait, `widgets::Reachable`, puts every clickable control in the tab order with a button role and a 2 px ring that shows only on keyboard focus. The ring is the accent colour, or the foreground on an accent fill. Tab and Shift+Tab move focus; Enter and Space press the focused control. Tested under Xvfb on the sidebar, number pills, chat rows, the header, the composer and settings |
| Screen-reader labels | **Partly** | Every control has a role, and icon-only buttons have an `aria_label` that doubles as a tooltip. GPUI 0.3 exposes these through AccessKit. **Not tried with a real screen reader** (Orca, VoiceOver, Narrator). Gaps are listed in PARITY.md: message bubbles are not announced as list items, and live regions (new messages, toasts) are not announced |
| Reduced motion | **Done** | `motion::system_reduces_motion()` reads each platform's own setting at start: GNOME's `enable-animations`, then KDE's `AnimationDurationFactor`; macOS's `reduceMotion`; Windows' `SPI_GETCLIENTAREAANIMATION`. It hands the result to GPUI's `set_reduce_motion`. The Windows code was compile-checked against `x86_64-pc-windows-gnu`. The parsers have tests |
| Localization: en, id, jv, su | **Done, review owed** | Indonesian, Javanese and Sundanese now carry all 1,548 strings, beside the twelve languages ZapFast shipped. The translations are machine-assisted. A native speaker should review all three before a release says so |
| First-run onboarding | **Done** | With no number linked, the window shows a welcome instead of opening linking on its own. It says what Chirpy is and that it is unofficial, with one "Link a number" button. Cancelling linking returns to it, and an empty roster hides the sidebar's count |
| Error states: offline, phone offline, logged out, version too old | **Done** | A banner per number, above the chat list, names the number and the trouble. Offline and phone away use the warning tone; a failed link and a logged-out number use the danger tone. A logged-out number gets "Link again", which relinks the same account in place. "Version too old" is the core's `ClientOutdated`: it shows as a failed link saying WhatsApp rejected this version of Chirpy and the app needs updating |
| Packaging, macOS: signed, notarized `.dmg`, Homebrew cask | **Built, not signed** | The `.dmg` comes from the existing release job. `packaging/homebrew/chirpy.rb.in` is filled by `packaging/manifests.py` from the release's `checksums.txt`. Signing and notarization wait for an Apple Developer ID, which the user deferred |
| Packaging, Windows: signed MSI or MSIX, winget | **Built, not signed** | The MSI is now named `chirpy-vX-<target>.msi`, the name the updater looks for. Manifests for winget are generated from templates in `packaging/winget/`. Signing waits for a certificate |
| Packaging, Linux: AppImage, Flatpak, `.deb`, `.rpm` | **Done** | A `linux` release job builds all four for x86_64 and aarch64 with pinned, checksummed nfpm and appimagetool, then installs the `.deb` and runs it. A `flatpak` job builds a bundle. A Flathub-style source manifest sits beside it for a later submission |
| Opt-in, signed update checks only | **Done, key owed** | Update checks stay off until the person turns them on. The release's `publish` job writes `checksums.txt` and, once the maintainer adds the key, signs it with Ed25519 (`packaging/sign-checksums.sh`). It checks that the signature verifies against the public key the app carries, and attests build provenance. Without the key, releases still publish and the updater refuses them, as it should |
| CI: fmt, clippy, tests, three-OS matrix, cargo-deny | **Done** | `ci.yml` had fmt, clippy, tests and the three-OS build since Phase 0. `cargo audit` was replaced by a cargo-deny job over both workspaces (`deny.toml`) |

### Verified in the demo (Xvfb, screenshots not committed)

- `--demo-numbers 0` opened on the welcome. "Link a number", then Cancel, came back to it.
- The demo's Work number showed the offline banner above the chat list. The logged-out banner and its "Link again" were not brought up in the demo; `states.rs`'s tests cover which trouble each link status maps to.
- Tab from the window's start reached the rail, the number pills and the chat rows in order, each with a ring; Enter on a pill switched numbers, and Enter on a row opened the chat.
- In dark and light, the main screen, settings and the call screen kept their contrast. The danger colour replaced GPUI's stock red on hang-up and recording.

### Fixes found while testing

- **The welcome never appeared.** Linking opened on its own at first start and added a provisional account, so the roster was never empty. It no longer opens by itself.
- **The welcome's points did not wrap.** They overflowed the column; each point now takes the column's width.
- **The focus ring filled the whole control.** Under llvmpipe, GPUI's box shadow, both outer and inset, paints under the element. The ring is now an outer spread with the control's own fill painted over it.
- **The waveform's bars were tab stops.** Sixty-four stops per voice message; they are click targets only now.

## 2. Not done, on purpose

- **Signing and notarization** for macOS and Windows: the certificates cost money, and the user deferred them.
- **Chirpy's update-signing key.** The private key must never pass through an agent or CI logs. `packaging/UPDATE_SIGNING.md` gives the maintainer the commands to make it and where to put each half.
- **Store submissions.** Homebrew, winget and Flathub take pull requests to their own repositories. The manifests are generated, but sending them is the maintainer's call, after the first signed stable release.
- **A screen-reader test.** None runs here.
- **Making GPUI the shipped binary.** It stays the egui window until PARITY.md is all ✅ (DECISIONS, Phase 7). The packages ship `chirpy`, the egui build, so every package above already installs the window people use.
- **BENCHMARKS.md** is unchanged: nothing in this phase touches start-up, memory or the frame budget.

## 3. Open questions

- **The update key.** Who makes it, and when? Until it exists, the updater refuses every release, which is safe but means no one gets updates.
- **Code signing.** Apple Developer ID and a Windows certificate are deferred. Unsigned builds warn on first open (Gatekeeper, SmartScreen). Should the download page say so until then?
- **Translations.** Who reviews Indonesian, Javanese and Sundanese? Javanese and Sundanese have registers (krama/ngoko, lemes/loma); the catalogs use the everyday one.
- **Flathub.** The source manifest needs every crate vendored for an offline build (`flatpak-cargo-generator`). Is Flathub a goal, or is the release's bundle enough?

## 4. Risks

- **Yanked crates.** cargo-deny warns that the locked versions of serde, serde_core, serde_derive and pin-project-lite were yanked, and owned_ttf_parser in the root workspace. None is an advisory, so the check passes; a lockfile update should move off them.
- **Untried release jobs.** The `linux` and `flatpak` jobs, the attestation step and the signing step have not run on GitHub. actionlint passes, and every script they call ran here, but the Flatpak runtime (26.08 in the source manifest, 25.08 in the bundle's container) and the container tag were not pulled.
- **AppImage and system libraries.** The AppImage bundles no libraries, so it needs the same system libraries as the tarball: ALSA, PipeWire, Wayland or X11, and fontconfig. It was built on Ubuntu 22.04 for glibc 2.35 and should run on anything newer, but only Ubuntu was tried.
- **Machine-assisted translations** may read oddly to native speakers.
- **Accessibility under GPUI 0.3.** AccessKit support in GPUI is young. Roles and labels are set, but what a screen reader announces has not been heard.

## 5. Line counts and dependency proof

- New in `chirpy-gpui`: `states.rs` (284 lines: welcome and banners) and `motion.rs` (128, 3 tests). Since Phase 8, 17 files changed in `crates/chirpy-gpui/src`, +713 and −70 lines. `crates/chirpy-gpui/src` is 14,179 lines (13,536 at the end of Phase 8). `crates/chirpy-core/src` is 101,774 and `crates/chirpy-egui/src` 144,587, both unchanged.
- New packaging files: 518 lines (`packaging/linux/`, `packaging/flatpak/`, `packaging/homebrew/`, `packaging/winget/`, `manifests.py`, `sign-checksums.sh`), plus `deny.toml`.
- One new dependency, on Windows only: `windows-sys` 0.61 with `Win32_UI_WindowsAndMessaging`, for the reduced-motion setting. It was already in the lockfile through GPUI.
- `chirpy-core` still has no egui, eframe or fastframe interface crate in its tree, and `chirpy-gpui` has no egui or eframe (`cargo tree` greps: 0 matches each).
- Checks:
  - The root workspace passes `cargo fmt --all --check` and `cargo clippy --all-targets -- -D warnings`. `cargo test --all-targets` passes 2,945 tests, 0 failed, the same as Phase 8, since the core and egui did not change. The `--all-features` variants were not rerun in this phase.
  - `chirpy-gpui` passes fmt, and clippy with and without the demo feature. Its 43 tests pass, among them the WCAG contrast test.
  - `chirpy-l10n` passes 36 tests.
  - `python3 scripts/l10n.py sync` reports 1,548 English strings.

## 6. First steps for Phase 10

1. Write `docs/UPSTREAM.md`'s tracking procedure for ZapFast's releases after v0.22.1: what to read, what to port, and where each decision goes.
2. Record the whatsapp-rust pin, and the steps to move it: read the changelog, build both workspaces, run the core's tests and a burner-number smoke test.
3. Describe the seam a second protocol implementation would plug into (`WaClient` over the worker's use of `Client`), without building it.
4. List the later features that each need a decision, rather than starting any.
