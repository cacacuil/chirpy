# Architecture

Chirpy is a Cargo workspace. The core knows WhatsApp, the archive and the
domain; an interface crate draws it. Today the interface is the egui window
inherited from ZapFast; the GPUI shell replaces it from Phase 3.

## Crates

| Crate | What it is | Depends on |
|---|---|---|
| `crates/chirpy-core` | The link (whatsapp-rust), the encrypted archive, calls, audio, media, the domain model, the `Command`/`Event` boundary | whatsapp-rust, tokio, rusqlite (SQLCipher), `chirpy-l10n`, `vendor/ff-audio`; **no** interface toolkit |
| `crates/chirpy-l10n` | Languages, detection and the Fluent catalogs in `assets/locales/`, for every interface | fluent-bundle, sys-locale |
| `crates/chirpy-egui` | The current window, tray, notifications, themes and self-updater; binary `chirpy` | `chirpy-core`, egui/eframe, the fastframe UI crates, `vendor/ff-{log,update,dirs}` |
| `vendor/ff-*` | fastframe v0.19.0 crates, renamed and vendored | see `vendor/README.md` |

The rule that keeps the split honest:

```sh
cargo tree -p chirpy-core | grep -cE "egui|eframe|fastframe"   # must print 0
```

## The boundary

An interface owns one `chirpy_core::Backend` per linked account. The backend
runs a tokio runtime on a thread of its own and talks to the interface only
through two queues:

- `Command`: interface to runtime (send a message, open a chat, download…).
- `Event`: runtime to interface (link state, chats, messages, progress…).
  `Backend::poll` drains them.

The host also hands each backend a `Dialogs` handle: when work needs a file
chooser (a picture to send, a folder to save into), the core describes it in a
`FileRequest` and the host shows it with its own toolkit, from the core's
blocking task.

Whenever something is queued, the core calls the host's `Notify`
(`chirpy_core::Waker` holds it). A window asks for a frame; a headless loop
ends its sleep; a test does nothing. Players, recorders, decoders and the
camera wake the host the same way.

Pictures cross the boundary as `chirpy_core::image::Rgba`: premultiplied
RGBA8 in an `Arc<[u8]>`, cheap to clone between threads. The interface turns
them into textures (`chirpy-egui`'s `bitmap::color_image`).

The runtime waits for a startup permit (`Backend::take_startup`) before it
opens the archive: a window grants it after its first frame, so a failed
update can still roll back before anything migrates. A headless host grants
it at once (`examples/link_status.rs`).

## Features of `chirpy-core`

- `test-support`: fixtures and helpers other crates' tests use
  (`archive::testing`, `backend::testing`, recording backends, fixed clocks).
  Never enabled in a shipping build.
- `demo`: synthetic data for the demo mode and layout tests.

## Phase 1 cuts

Each cut is one commit that compiles and keeps behaviour.

| Cut | Before | After |
|---|---|---|
| Waking the host | `fastframe_shell::Waker` / `egui::Context` inside the worker, players and camera | `wake::Notify` trait and `Waker` in core; `chirpy-egui`'s `repaint::{shell, window}` adapt |
| Pictures | `egui::ColorImage` in call frames, camera previews, picture editing, animation frames | `image::Rgba`; conversion in `chirpy-egui`'s `bitmap.rs` |
| Shared helpers | Constants and types the worker used lived in window modules (`PAGE`, `AttachmentId`, `ComposerMention`, `NotificationSound`, `Delivery::in_flight`, `hex`/`unhex`, `fill`) | `model.rs`, `util.rs`, `i18n.rs` in core |
| Markup | Parser and the egui `LayoutJob` builder in one file | `text_markup.rs` (parser, core); `markup.rs` (layout, window) |
| MP4 and wallpapers | Decoding and file handling inside window modules | `mp4_video.rs`, `wallpaper_file.rs` in core |
| Links and image URIs | egui link plugin and `bytes://` URIs inside `opener.rs`/`util.rs` | `links.rs`, `bitmap.rs` in the window |
| Icons | App and tray icon rasterizing in `util.rs` | `app_icon.rs` in the window |
| Actions | `model::Action` (view to app) in the shared model | `action.rs` in the window; the window's `model` re-exports both |
| fastframe | Git dependency on crmne/fastframe | `vendor/ff-*`, path dependencies |

## Phase 1b cuts

| Cut | Before | After |
|---|---|---|
| Logging | `log` macros, `ff_log::redact` | `tracing` macros (with its `log` bridge, so a host without a subscriber still gets the lines); `chirpy_core::redact` |
| Files and desktop | `ff_file::write`, `ff_desktop::{is_gnome, setting}` | `chirpy_core::platform::{fs, desktop}` |
| Self-update | `Command::{CheckForUpdates, InspectUpdate, DownloadUpdate, InstallUpdate}` and five `Event`s on each account's worker | `chirpy-egui`'s `updates::Tasks`, the process's business |
| File choosers | `rfd` inside the worker | `dialogs::{Dialogs, Choose, FileRequest}`; `chirpy-egui`'s `file_dialogs` shows them with rfd |
| Translation | gettext catalogs compiled by `ff-i18n` in core's build script | Fluent catalogs in `chirpy-l10n`, ids derived from the English source; `scripts/l10n.py` keeps the English catalog in step |
| Public API | everything `pub`, undocumented | `#![warn(missing_docs)]`, every public item documented; modules no interface uses are `pub(crate)` |

## Still in the core, on purpose

- **Audio devices: `vendor/ff-audio`.** It is cpal and rodio underneath, plus
  what a call needs from the system: following the default device, stream
  roles so the system can duck other sound, real-time scheduling (MMCSS) on
  Windows, and the output clock the echo canceller aligns to. Rewriting it
  could not be checked here (no audio hardware), and a call's echo
  cancellation depends on its timing. See DECISIONS.
- **Translated strings in events.** The core still renders its notices and
  errors through `chirpy-l10n` and sends text. Turning each into a typed key
  is done event by event as the GPUI views that show them are written.
