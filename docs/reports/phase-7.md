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
