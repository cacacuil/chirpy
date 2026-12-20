# Phase 8 report: calls

## 1. Acceptance criteria

The prompt's goal is reliable one-to-one voice and video calls, with group calls behind a flag. Its AC has two parts:
- 20 successful one-to-one calls between two burner devices, across macOS, Windows and Linux combinations
- no audio device leaks after hang-up

**Neither part could be run here.** A real call needs two linked burner numbers, WhatsApp's servers and real audio devices. This container has no phone, no SIM, no sound card or camera, and WhatsApp's servers are not on its network allowlist. Everything below ran on Linux under Xvfb with llvmpipe, against the demo's made-up calls (`demo_calls.rs`). macOS and Windows were not run.

| Criterion | Result | Evidence |
|---|---|---|
| 20 one-to-one calls between burner devices, across OS pairs | **Not run** | Needs two linked burner numbers and devices. The calls engine (`chirpy_core::calls`, whatsapp-rust's `voip`) is the one the egui window already ships; Phase 8 changed none of it |
| No audio device leaks after hang-up | **Not measured on devices** | No audio or camera devices here. In the demo, 10 video calls placed and hung up in a row: threads 38 before, 36 after; file descriptors 30 before, during and after; RSS 305.5 MB before, 314.4 MB after (about 0.2 MB per call after the first; each call adds two chat rows and a log entry). Each call's frame ticker ends and its pictures are dropped from GPUI's atlas. Opening and closing the devices is the core's `call_audio`, unchanged |

### Features in the spec, as built

| Spec item | State | Notes |
|---|---|---|
| Incoming call UI, ring per number, which number is called | **Done** | A prompt over the window names the caller, the kind of call and the number it rings on ("Ringing on · Work"), with Answer and Decline. The system notification carries the same two buttons. The ringtone plays unless the chat or number is muted |
| In-call window: mute, camera, device pickers, duration | **Done** | Full-window call screen: the peer's picture and our own preview on video, status or running length, mute, camera, a picker for microphone, speaker and camera (this call only, as in egui), hang up. "Back to chats" puts it away behind a bar that returns to it |
| Call history per chat | **Done** | Each `Content::Call` draws as a call row: direction, missed in warning colour, how it ended, length, and a call-back button |
| Calls view | **Done** | Sidebar and rail: every number's calls merged, newest first, with the number's chip, opening the chat, and call back |
| One call at a time across all numbers | **Done** | `chirpy_core::call_screen`. Placing a second call says "Hang up the current call first" |
| A second incoming call is declined with a visible missed-call entry | **Done** | Declined on the number it rang on; the worker files it in that chat; a toast and a notification say who called which number while you were on another call |
| Group calls: experimental toggle in settings | **Done** | Settings > Calls > "Group calls (experimental)", off by default, saved. Off: groups have no call buttons and a group's call rings on the phone only, with a notice. The toggle drives the core's own switch, so the worker follows it too |

### Verified in the demo (Xvfb, screenshots not committed)

- Sam Lee's header showed voice and video buttons. A video call went "Calling…", "Ringing…", then the running length, with the moving test picture and our own preview in the corner.
- Mute turned the microphone icon to the warning colour. Devices listed "System default" and two made-up devices per kind; picking "Headset microphone" moved the check.
- "Back to chats" showed the green bar "On a call with Sam Lee · 0:08" over the chats; clicking it returned to the call.
- With the Work call up, "call me" sent in Mara Okafor's chat (Personal) brought her call three seconds later. It was declined on Personal, a toast said "Mara Okafor called Personal while you were on another call", and her chat gained the call.
- "video call me" in Mara's chat rang the prompt naming Personal. Answer went straight to video; hang up after three seconds filed "Video call (3 s)" with a call-back button.
- The Calls view listed every call with its number and time.
- With group calls off, "call me" in a group brought the phone-only notice and no prompt. With the switch on, the group's header gained call buttons and `window.json` kept `"group_calls": true`.

### Fixes found while testing

- **A panic when the call screen opened.** The hang-up button set its hover style twice, which GPUI refuses. It is built on its own now.
- **The call layer let hovers through.** A header tooltip showed over the call screen; the screen and the prompt now occlude what is under them.
- **The picture painted over the device picker.** The picture area clips now, and the picker is a panel of its own.
- **A group rang as a one-to-one call in the demo** while group calls were off. The demo now does what the worker does.

## 2. Not done, on purpose

- **A tile per member on group calls.** The window shows the first member who sends a picture. egui's grid, the roster, who joined and our own tile need the per-member frames (`CallVideo::from`) laid out; they are listed as 🟡 in PARITY.md.
- **Call links and voice-to-video requests.** `JoinCallLink` and `video_requested` exist in the core; the GPUI window draws neither yet (PARITY.md ❌).
- **Saved device choices.** egui does not save them either: the system default is the default, and the AGENTS.md rule is fewer settings.
- **The 20-call matrix and device-leak measurement.** They need burner numbers and real devices (section 1).

## 3. Open questions

- **Who runs the call matrix?** 20 calls across macOS, Windows and Linux pairs need two burner numbers and at least two machines. Which devices, and who keeps the numbers?
- **Group calls in egui.** The egui window keeps `GROUP_CALLS_ENABLED` on, with no setting. The GPUI window has the setting, off. Should egui read the same setting, or does it go with egui?
- **The busy decline.** One call at a time is the spec, and declining is what egui does. WhatsApp's phone app offers "hold and answer" instead. Is declining still the wanted behaviour once both windows agree?

## 4. Risks

- **No real call has run through the GPUI window.** Every command it sends and every event it reads is the egui window's, through the same core, and `call_screen`'s tests port egui's call-update rules. Still, the first real calls will be the first time.
- **Video on the interface thread.** Each frame is copied and swapped from RGBA to BGRA on the interface thread. At 720p and 25 fps that is about 90 MB a second of copying, which a GPU-less machine may feel. The decoder could hand BGRA directly if it does.
- **Notifications with buttons.** Answer and Decline on a notification depend on the platform's support. GPUI documents that platforms without buttons show the notification without them; the in-window prompt always has them.
- **Two windows on one number.** Both windows can still run against the same accounts (Phase 7 risk). Two windows answering the same call would race.

## 5. Line counts and dependency proof

- New: `crates/chirpy-core/src/call_screen.rs` (582 lines, 11 tests), `crates/chirpy-gpui/src/calls.rs` (1,319, 3 tests), `crates/chirpy-gpui/src/demo_calls.rs` (414, 3 tests). Moved: `call_tones.rs` from egui to the core, unchanged. egui's call status wording moved to `call_screen` and egui now reads it from there.
- `crates/chirpy-gpui/src`: 13,536 lines (11,693 at the end of Phase 7). `crates/chirpy-core/src`: 101,774. `crates/chirpy-egui/src`: 144,587.
- One new direct dependency in `chirpy-gpui`: `image` 0.25, the version GPUI already depends on (`cargo tree -i image` shows gpui and chirpy-core using the same 0.25.10), to hand frames to `RenderImage`. No new crate in either lockfile.
- The core gained `calls::set_group_calls`, a process-wide switch that starts at `GROUP_CALLS_ENABLED`.
- Checks: the root workspace's `cargo fmt --all --check`, `cargo clippy --all-targets -- -D warnings` and the same with `--all-features` pass; `cargo test --all-targets` passes 2,945 tests, 0 failed (2,934 in Phase 7). `chirpy-gpui`'s fmt, clippy with and without the demo feature, and its 40 tests pass. `python3 scripts/l10n.py sync`: 1,541 English strings.

## 6. First steps for Phase 9

1. Light theme parity: walk every GPUI screen in light and dark under Xvfb, call screen included, and follow the system's appearance (already wired through `theme::apply`).
2. Accessibility: keyboard focus and visible focus rings on every control, Escape and Enter on the dialogs and the call prompt; list what GPUI cannot expose to screen readers yet.
3. Localization: `id`, `jv` and `su` catalogs through `scripts/l10n.py`, the new call strings included.
4. First-run and error states: no number linked, offline, phone offline, logged out, version too old.
5. Packaging and CI: the existing release workflow for macOS and Windows, then Linux formats, cargo-deny for licenses and advisories, and signed update checks that stay opt-in. Signing waits for the certificates.
