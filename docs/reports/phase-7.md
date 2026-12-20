# Phase 7 report: media, notifications, the tray and the locks

## 1. Acceptance criteria

The prompt's AC has three parts:
- PARITY.md complete
- the egui crate removed
- idle memory: at most 250 MB of PSS with one number and 400 MB with three, method in BENCHMARKS.md

**One is met, one is not, and one is measured only in part.** No real number was linked: this container has no phone or burner SIM, and WhatsApp's servers are not on its network allowlist. Everything ran on Linux under Xvfb with llvmpipe; macOS and Windows were compiled only through CI, not run here.

| Criterion | Result | Evidence |
|---|---|---|
| PARITY.md complete | **Pass** | `docs/PARITY.md` lists every feature of the egui window by area, each ✅, 🟡, ❌ or ➖ with the command it needs. About 30 of the roughly 130 commands the egui window sends have a GPUI view |
| egui crate removed | **Not done, on purpose** | PARITY.md is far from all ✅: calls, groups, statuses, profile and privacy, and several message tools exist only in egui. Removing it would take them away from people. Decision in DECISIONS.md |
| Idle PSS ≤ 250 MB (1 number), ≤ 400 MB (3) | **Under target in every run made; the AC itself not measured** | Release build, 60 s idle, three runs each. Demo: 219 MB (1 number), 224 MB (3). Live engines that never linked (archive opened through a test keyring, whatsapp-rust retrying against a blocked network): 226 MB (1), 233 MB (3). About 80 MB of each is the software renderer. A linked number with real history was not measured (BENCHMARKS.md) |

### Features in the spec, as built

| Spec item | State | Notes |
|---|---|---|
| Images | **Done** | Inline at their aspect, full-window viewer |
| Files and documents as cards | **Done** | Name, size, pages; open with the system |
| Video: H.264 in-app, others external | **Partly done** | Every video is a card that opens in the system's player. In-window H.264 is not drawn yet |
| GIFs | **Partly done** | A video card, played externally |
| Stickers, Lottie and animated WebP | **Partly done** | Still pictures. Animation is not drawn |
| Voice notes: waveform, speed | **Done** | Waveform with seek, 1x, 1.5x, 2x |
| Recording voice notes | **Done** | Live level bars, cancel, sent with the open reply's quote |
| View-once | **Done** | "Open on your phone", never shown here, as egui does |
| Download limits | **Done** | The core's automatic limit; larger files download on a click |
| Media cache management | **Done** | Settings, Storage: each number's size, cleared after a second click |
| Reply buttons, lists, links, copy-code | **Done** | Buttons and list options send indices; the worker re-reads what to send |
| Unsupported actions disabled with a phone hint | **Done** | Never a guessed reply |
| Polls: create, vote, results | **Partly done** | Create and vote with counts. Who voted for what is not shown |
| Locations (static) | **Done** | A card that opens OpenStreetMap |
| Contacts | **Done** | A card |
| Native notifications per number, number in the title | **Done** | Silent for muted chats and numbers with notifications off |
| Quick open to the message | **Done** | Clicking a notification opens the message; while locked it waits for the unlock |
| Tray or menu-bar icon with unread count | **Done** | fastframe-tray: show, lock, quit; icon and tooltip follow the count |
| Dock or taskbar badge | **Done** | fastframe-dock |
| Per-number mute | **Done** | Each number's notifications switch (Phase 4) and per-chat mute |
| Hide content in notifications | **Done** | Settings, Privacy |
| App lock | **Done** | Password, 15-minute idle lock, Ctrl+L, lock screen, backoff after wrong tries |
| Locked chats | **Done** | Lock or unlock from the chat menu; a Locked folder per number, opened with a local code |
| Parity checklist | **Done** | `docs/PARITY.md` |

Beyond the spec list, the window also gained sending files (picker, drag and drop, caption) and forwarding. Both are everyday tools that parity needs.

### Verified in the demo (Xvfb, screenshots not committed)

- The showcase chat drew a picture, a voice note, a document, a location, a contact, a poll, business buttons and a list, a sticker, a video card and a view-once notice. Voting changed the counts. Opening the picture showed it at its own aspect in the viewer.
- Recording a voice note showed the clock and level bars; Send put a voice bubble in the chat. Writing a poll with one answer showed the refusal; with two it sent.
- "Pick a delivery slot" listed three options in two sections. Picking "Afternoon" sent it, and the demo answered.
- A message 3 s after a send raised a system notification over D-Bus titled "Dad · Personal", body "Got it, thanks!".
- With a password set, the window started locked, refused a wrong password and opened with the right one. Only a `pbkdf2-sha256$600000…` verifier was saved.
- The tray registered its item (no watcher under Xvfb, as expected) and the launcher badge showed 5.
- Settings, Storage showed Personal at 332.7 KB. Clear… asked again inline; Clear emptied it to 0 B with a "Media cache cleared" toast.
- Forward… on a message opened the picker of Personal's chats. Two picked, "2 of 5 chats", Forward: both chats got it, marked Forwarded.
- Lock chat on Dad took it out of Personal · Chats and showed a Locked row. Opening it the first time asked for a code and its repeat (a 3-character code was refused). With the code set, the folder listed Dad. Leaving and coming back asked again: a wrong code said "Wrong code.", the right one opened it. Only a verifier was saved.
- The paperclip showed its tooltip, but the system file picker cannot open under Xvfb without a desktop portal. The send path is covered by tests (`a_sent_picture_is_an_image_unless_it_goes_as_a_file`, `staging_skips_folders_and_files_already_there`).

### Fixes found while testing

- **Voice playback failures left the pause icon showing.** A failed clip now stops the player and says why in a toast.
- **The picture viewer stretched pictures.** GPUI's `object_fit` did not keep the aspect here; the viewer now sizes the picture from the message's own width and height.
- **Escape and Ctrl+L stopped working after the lock form closed.** Focus now returns to the window.
- **Notifications were titled "chirpy-gpui".** The app identity is set at start.
- **Corrected the Phase 6 report and decisions.** They said labels were made and renamed in Settings. Phase 4 renamed numbers, not labels; the GPUI window assigns labels but cannot make one yet.

## 2. Not done, on purpose

- **Deleting the egui crate.** See section 1. It goes once PARITY.md says nothing relevant is missing.
- **In-window video, animated GIFs and stickers.** The core decodes H.264 (`mp4_video`) and WebP frames, but drawing frames needs a texture path through GPUI's image cache. Opening them in the system player works meanwhile.
- **Keep running in the tray.** Closing the window quits. Staying resident needs fastframe-shell's loop around GPUI's own, which belongs with Phase 9's packaging work.
- **Poll voters, sending stickers and GIFs, pasting images, message pinning, group management, statuses, profile and privacy.** Listed as ❌ in PARITY.md, each with the command that already exists in the core.
- **A linked-number memory measurement.** It needs burner numbers and WhatsApp's servers.

## 3. Open questions

- **When to delete egui.** PARITY.md lists everything still missing. Which of the ❌ rows must be ✅ before the egui crate goes? Calls are Phase 8. Groups, statuses and profile settings have no phase of their own in the prompt.
- **Locked chats' code.** egui keeps its own chat-lock code in its settings; the GPUI window keeps a separate verifier in `window.json`. Someone switching windows sets the code again. Should the two share one?
- **Memory with a GPU.** The software renderer takes about 80 MB here. A machine with a GPU needs measuring on each platform.

## 4. Risks

- **Two windows, two sets of settings.** Settings the GPUI window keeps (notification content, app lock, locked-chats code) are not read by egui, and the other way round. Only egui claims the single-instance slot, so the GPUI window can be started beside it against the same accounts, and both would open the same archives.
- **Media files under the cache.** Clearing the cache while a viewer or player holds a file leaves it showing until it closes. The open chat's paths are forgotten, so nothing points at a missing file afterwards.
- **Notifications on macOS and Windows.** GPUI's system notifications were tested only over D-Bus. The tag format and click handling are the same code on each platform, but neither platform was run.

## 5. Line counts and dependency proof

- `crates/chirpy-gpui/src`: 11,693 lines (7,043 at the end of Phase 6). `crates/chirpy-core/src`: 100,878. `crates/chirpy-egui/src`: 144,998 (unchanged apart from moving `app_lock` and `app_icon` to the core and sharing `Content::can_forward`).
- Phase 7 commits (8): `1011deb` media and business messages, `12e3f94` the app lock verifier, icon and badge count in the core, `6b0e770` notifications, lock and tray, `b126f93` voice notes, polls and lists, `a225ea3` the media cache, `c3e1ec2` attachments, `c06cd04` forwarding, `f830158` locked chats. 29 files changed, 5,179 lines added, 209 removed under `crates/`.
- `cargo tree -e normal` for `chirpy-gpui` names no egui, eframe or fastframe-shell crate. Its direct dependencies: chirpy-core, gpui 0.3, gpui_platform, gpui-component 1.0, gpui-kit-assets, fastframe-tray and fastframe-dock (`github.com/crmne/fastframe`, tag v0.19.0, as egui already uses them), the vendored ff-desktop, async-channel, qrcode, serde, serde_json, log and env_logger.
- `cargo tree -p chirpy-core -e normal` names no egui or eframe crate. The core gained `resvg` (for the app icon, moved from egui).
- Checks: `chirpy-gpui` fmt, clippy with `-D warnings` and its 34 tests pass. The root workspace's fmt and clippy pass; the core's account tests pass with the new Locked folder.

## 6. First steps for Phase 8

1. Read `chirpy_core::calls` and the egui window's `app/calls.rs` and `ui/call.rs`: the phase machine, `Command::StartCall`, `AnswerCall`, `DeclineCall`, `HangupCall`, mute and device pickers already exist in the core.
2. Add a call bar and a call window in GPUI that draw `calls::Phase` and route actions to the call's own number, one call across every number, as egui does.
3. Ringing: the incoming notification and ringtone (`call_tones`) with Answer and Decline, declining another number's offer while one is up.
4. Video: draw `Event::CallVideo` frames through the same texture path in-window video needs (section 2), which serves both.
5. Measure: a call's CPU and memory in the demo, and say plainly that a real call needs two linked burner numbers.

## Addendum (2026-12-20): the egui window is deleted

This closes the two criteria section 1 left open. Sections 1 to 6 above are
the report as written on 2026-12-19 and are kept unchanged; where they say
the egui crate stays, this addendum replaces them.

### Acceptance criteria now

| Criterion | Result | Evidence |
|---|---|---|
| PARITY.md complete | **Pass, with open rows named** | Every row of `docs/PARITY.md` is ✅, 🟡 or ➖. Eleven rows are still 🟡. "Remaining gaps at egui's removal" classifies each as a platform or environment limit, or an accepted difference with its reason. No row is ✅ without a test or a demo run behind it |
| egui crate removed | **Pass** | `crates/chirpy-egui` is deleted. The workspace is `chirpy-core`, `chirpy-gpui`, `chirpy-l10n` and `vendor/ff-*`, and `cargo tree` names no egui, eframe or winit-fork crate |
| Idle PSS ≤ 250 MB (1 number), ≤ 400 MB (3) | **Under target in every run made; a linked number still not measured** | Release build of the merged `chirpy`, demo data, 60 s idle with a chat open, three runs each, process and children summed from `smaps_rollup`: median 220.3 MB with one number (219.7, 220.3, 220.6) and 224.4 MB with three (224.4, 225.3, 221.4). Method and caveats in `docs/BENCHMARKS.md` |

### What was done

- **The process's own duties moved to the GPUI binary.** An audit of what the egui binary did outside its views found these missing and added them: `--version` and `--help` (the update helper reads the version line), the `quit` verb, start at login, the wake from sleep reaching every number, the window's size and place kept across runs, the app's name in volume mixers, the move from a single-account layout, the engine's own lines in the log filter, pausing other media, a startup failure the person can read, the macOS application menu, and telling WhatsApp which number is being looked at (the GPUI window never sent `SetOnline` before). PARITY.md has a section, "The process", with a row for each.
- **Parity was classified, not declared.** The remaining 🟡 rows and every backend command the egui window sent and the GPUI window does not (sticker packs and making stickers, starred messages' own page, interface language and zoom settings, reloading history, and others) are listed in PARITY.md with the reason each is left. DECISIONS.md has the entry.
- **One workspace.** The GPUI crate joined the root workspace on Rust 1.100.1 and its binary is `chirpy`. The lock file is the GPUI workspace's lock plus `rodio` and `winresource` at the versions the old root lock held, so no dependency moved. The update and macOS packaging tests moved to the GPUI crate.
- **Deleted:** `crates/chirpy-egui` (about 145,000 lines), the egui and winit patches, the demo pictures, bundled fonts and icon SVGs only egui used. The English catalog shrank to the 963 messages the GPUI window uses, and the same ids were removed from the fifteen other catalogs (their translations stay in the history).
- **Shipping files:** CI is one workspace with one `cargo deny` job. `release.yml`, the Dockerfile, `flake.nix`, `mise.toml` and the deb and rpm dependencies name what GPUI needs (Vulkan, xcb, xkbcommon, Wayland). THIRD-PARTY-NOTICES carries GPUI's Apache-2.0 text.
- **Docs:** AGENTS.md, ARCHITECTURE.md, README, CONTRIBUTING, PACKAGING and DEMO describe the one app. AGENTS.md lost its egui pitfalls list and kept every product rule.

### Verified, and how

- All ten checks pass from the root: fmt, clippy and tests with default and all features, rustdoc with warnings denied, `cargo deny check`, `l10n.py check`, and the two policy scripts.
- Under Xvfb with llvmpipe, on Linux: `chirpy --version`, `chirpy quit` with and without a running copy, an unknown option (exit 2), `--start-hidden` against a running copy, the window's size and place across restarts, both new Settings switches, the XDG autostart entry written with `--start-hidden`, and the demo drawing in the debug and release builds.

### Not verified

- **macOS and Windows.** Nothing was compiled or run for either here. The code written for them in this step (the macOS menu and Dock icon, hiding at a hidden start, the Windows startup message box, icon resource and media-session pause) is behind `cfg` and has only been read, not built. The first CI run on those platforms is its first compile.
- **A real account.** No number was linked: this container has no phone and cannot reach WhatsApp. Presence, the wake from sleep and memory with a real archive and a live connection are untested against the service.
- **Sleep and wake, and a tray.** The power listener and the tray need a session bus with logind and a panel, which the container lacks. Their logic is unit tested; the events were never delivered.
- **Packages.** The deb and rpm dependency lists come from `ldd` and the names the binary opens at run time; no package was built or installed. `flake.nix`, the Flatpak and AppImage recipes and the AUR templates were edited or left as they were without a build.
- **The docs site.** `docs/_guide/using-chirpy.md` and other guide pages still describe the egui interface in places (the rail, settings the GPUI window does not have). Two pages got small fixes; the rest need a pass by someone looking at the new window.
- **Memory with a GPU.** About 80 MB of each figure is the software renderer.

### Risks

- People coming from an egui build lose what PARITY.md lists as accepted differences, the interface language and zoom settings among them. The window follows the system's language; no setting overrides it.
- The release profile's `panic = "abort"` now applies to the GPUI window, which was only ever run with unwinding before the merge. The demo and the measurements above ran with it.

### First next steps

1. Run CI on macOS and Windows and fix what the first compile there finds.
2. Link burner numbers on a machine that reaches WhatsApp: check presence, wake from sleep, and measure idle PSS with one and three linked numbers by the BENCHMARKS.md method.
3. Bring back the interface language and zoom settings, the two accepted differences most people will notice.
4. Rewrite the docs site's guide pages for the GPUI window, with new figures from the demo.
5. Build and install each package (deb, rpm, AppImage, Flatpak, AUR, Nix) once before a release.

## Follow-up (2026-12-20): next steps 1, 3, 4 and part of 5

- **Windows, cross-compiled.** With the `x86_64-pc-windows-gnu` target and mingw-w64 (posix threads), `cargo check` and `cargo clippy --all-targets --all-features -- -D warnings` for `chirpy-gpui` and everything under it pass, C build scripts included (SQLCipher, Opus, openh264). The first run found one lint only Windows sees (`is_same_file` in the worker, fixed). This is the GNU target, not MSVC, and nothing was linked or run: CI's `windows-latest` job remains the first real build. macOS still has no compile here (no Apple SDK in this container).
- **Interface language and zoom are back** (Settings > Appearance; `interface_language` and `zoom` in `window.json`, the egui window's field names). See PARITY.md and DECISIONS.md.
- **The docs site's guide and reference pages** now describe the GPUI window; egui screenshots no page uses were deleted.
- **Linux packages, built and installed once.** `packaging/linux/package.sh` with the pinned nfpm 2.43.0 and appimagetool 1.9.1 (checksums verified) made the tarball, .deb, .rpm and AppImage from the release build. `apt-get install ./chirpy-v0.1.0-x86_64-unknown-linux-gnu.deb` resolved every dependency on Ubuntu, `chirpy --version` and the AppImage's `--version` printed `chirpy 0.1.0`, and the installed `/usr/bin/chirpy --demo` drew its first frame in 665 ms under Xvfb. The .rpm was checked in a Fedora 45 container: `rpm -i --test` asks only for standard sonames (`libasound.so.2`, `libpipewire-0.3.so.0`, `libvulkan.so.1`, `libEGL.so.1`, the xcb, xkbcommon and wayland client libraries) that Fedora's own packages provide; dnf could not fetch them because Fedora's mirrors are outside this container's network, so it was not installed.
- **Nix, built and run.** `nix build .#chirpy` first failed: the merge raised the toolchain to 1.100.1 but `flake.lock` still pinned a rust-overlay from 2026-09-21 that does not know that release. The lock now pins rust-overlay `61811966` (its NAR hash computed from a git checkout, the method checked against the old pin's recorded hash). With that revision the package builds, `chirpy --version` answers, and the demo draws its first frame in 513 ms under Xvfb with Mesa's lavapipe from the same nixpkgs (`VK_ICD_FILENAMES`), as nixGL would provide on a non-NixOS host. GitHub's tarball host is blocked here, so the build used the same revision from a git clone (`--override-input`); the committed lock names the GitHub source as before.
- **Not built:** the Flatpak (its runtimes come from dl.flathub.org, which this container cannot reach). There are no AUR recipes in this repository: AGENTS.md's `packaging/arch/` is ZapFast's and was never carried over.

Still open: CI on macOS and Windows (needs the branch on `main` or a pull request), burner numbers for presence, wake and memory with real accounts, code signing, the Flatpak build, and AUR recipes if they are wanted.

## Follow-up (2026-12-20): first CI on macOS and Windows, and the 0.1.0-beta.1 release

With the work on `main`, CI ran on all three systems for the first time. It found three problems, each fixed on `main`:

- **macOS crashed at start** (`chirpy --demo` panicked in `gpui_platform_macos`, "platform ivar is missing"): the Dock icon was set before GPUI started, which made a plain `NSApplication` in place of GPUI's subclass. It is now set inside GPUI's run closure.
- **Windows tests** failed on the vendored crates' fixtures checked out with CRLF; `vendor/.gitattributes` keeps them LF, as fastframe's own rule does.
- **The release's Linux builds** failed to compile libspa 0.10 against Ubuntu 22.04's libpipewire; they run in Debian 12 again, as ZapFast's did.

Then CI passed on Linux, macOS (tests and the demo's start) and Windows, and a hand-run release workflow built every package: the macOS universal `.dmg`, the Windows x64 and Arm MSI and ZIP, Linux x86_64 and aarch64 tarballs, `.deb`, `.rpm` and AppImages (the `.deb` installed and `chirpy --version` run in Debian 12), and the Flatpak bundle.

The release commit (`Release 0.1.0-beta.1`, notes in `packaging/release-notes/v0.1.0-beta.1.md`) is on `main`. A hyphenated tag makes a draft prerelease, so nothing is public until a maintainer publishes it. Still not done by a person: running the macOS and Windows builds by hand, and linking a real number.
