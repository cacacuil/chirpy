# Architecture

Chirpy is a Cargo workspace. The core knows WhatsApp, the archive and the
domain; an interface crate draws it. Two interfaces exist side by side: the
egui window inherited from ZapFast (`chirpy`), and the GPUI shell that
replaces it (`chirpy-gpui`, built from `crates/chirpy-gpui`, which has its
own lockfile and toolchain until the egui window is deleted).

## Crates

| Crate | What it is | Depends on |
|---|---|---|
| `crates/chirpy-core` | The link (whatsapp-rust), the encrypted archive, calls, audio, media, the domain model, the `Command`/`Event` boundary | whatsapp-rust, tokio, rusqlite (SQLCipher), `chirpy-l10n`, `vendor/ff-audio`; **no** interface toolkit |
| `crates/chirpy-l10n` | Languages, detection and the Fluent catalogs in `assets/locales/`, for every interface | fluent-bundle, sys-locale |
| `crates/chirpy-egui` | The current window, tray, notifications, themes and self-updater; binary `chirpy` | `chirpy-core`, egui/eframe, the fastframe UI crates, `vendor/ff-{log,update,dirs}`; **not** whatsapp-rust |
| `crates/chirpy-gpui` | The new window (Phase 3 on): title bar, sidebar and rail, chat list, conversation, over `AccountManager`; binary `chirpy-gpui`. A workspace of its own until the egui window goes | `chirpy-core`, gpui 0.3, gpui-component 1.0 |
| `vendor/ff-*` | fastframe v0.19.0 crates, renamed and vendored | see `vendor/README.md` |

The rule that keeps the split honest:

```sh
cargo tree -p chirpy-core | grep -cE "egui|eframe|fastframe"   # must print 0
grep -c whatsapp-rust crates/chirpy-egui/Cargo.toml             # must print 0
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

## Many accounts, one view

`chirpy_core::accounts::AccountManager` owns every account's client and is
what a new interface talks to (the egui window still keeps its own list of
`Backend`s and is not moved onto it):

- **Roster.** `Roster` lists the accounts in the person's order, each with a
  label and a colour (`Tint`: zinc, blue, amber or purple), in `config/roster.json`. Without that file it
  adopts the egui window's `accounts.json` order, so both open the same
  accounts. Ids are folder names and are checked before any path is built.
- **Clients.** A `ClientFactory` makes each account's `WaClient` and deletes a
  removed account's files. `BackendFactory` makes `Backend`s
  (`WhatsappRustClient`); tests use a mock. `add` starts a new account at
  once (pairing); `unlink` keeps the account; `remove` waits for the
  account's `Event::AccountRemoved`, then stops it and deletes its folders
  and keyring key.
- **One stream.** `poll` drains every account in roster order and answers
  `(AccountId, Event)` pairs, after applying each to the `Store`. All
  accounts share the host's `Waker`, so one wake covers them all.
- **Store.** `chirpy_core::store::Store` keys chats by `ChatKey { account,
  chat }` and answers what a chat list asks: one account's folder (Chats,
  Groups, Archived, Starred; pins first), the unified inbox (every account,
  latest activity first, ties by account order), mentions, a label's chats,
  unread counts per account and everywhere, link status, and how long each
  phone has been away (`phone_away`, from `Event::PhoneSeen`; a warning from
  7 days, WhatsApp unlinks at 14). Locked chats are never listed.
- **Reply safety.** `send_in_chat(key, command)` sends through the chat's own
  account (`Store::reply_owner`) and drops the command when that account is
  gone. Nothing in the manager picks a different sender.

The phone signal: the worker reports `Event::PhoneSeen` when the primary
phone (our own device 0) sends a message, a receipt or a history chunk, at
most once a minute, and remembers it in the archive's meta table so the
warning survives a restart.

## The GPUI shell

`crates/chirpy-gpui/src/`:

- `main.rs` builds an `AccountManager` (live, or `--demo`'s made-up
  accounts; `--demo-long` adds a 10,000-message chat, `--demo-numbers N`
  keeps the first N numbers) and opens the window;
  `--startup-time` prints the time to the first presented frame and quits,
  and `--frame-times` (`probe.rs`) prints the gaps between frames on quit.
- `shell.rs` is the root view. It reads the `Store` every frame: lists come
  from `Store::chats(&Selection)` and `Store::inbox`, badges and status from
  its counts and link states, never kept twice. Actions: ⌘B/Ctrl+B sidebar,
  ⌘1 to ⌘9 (Ctrl+1 to Ctrl+9) numbers, ⌥↑/⌥↓ (Alt) the next unread chat,
  ⌘K/Ctrl+K palette, ⌘, settings, ⌘I/Ctrl+I info panel, ⌘Q/Ctrl+Q quit
  (stopping the accounts with a deadline), Esc.
- `inbox.rs` lays out the chat list: the inbox's tabs and number filter,
  the Today, Yesterday and Earlier headings, the rows kept in step with the
  store without losing the scroll, and stepping to the next unread chat.
- `palette.rs` is the command palette: chats, people, messages (searched in
  each number's archive), commands and numbers, ranked and chipped by
  number, over gpui-component's `Command`.
- `link.rs` is the "Link a number" flow: it adds an account, shows its QR
  (`widgets::qr`) or pairing code, a label and a notifications switch, and
  removes the account again if the flow is left before the phone links.
- `conversation.rs` is the open chat (`Thread`): paging through the
  archive and the phone, the composer (reply, edit, drafts, "Reply as"),
  typing and presence, and the info panel. `bubble.rs` draws one message
  and holds what can be done to it (reply, react, edit, delete, star,
  copy); `markup.rs` turns the core's parsed markup into GPUI text.
- `media.rs` draws attachments inside bubbles (pictures, voice notes with
  waveform, seek and speed, documents, videos and GIFs as cards that open
  in the system's player, stickers, locations, contacts, view-once, polls,
  business buttons and lists) and the full-window picture viewer;
  `showcase.rs` is the demo's chat that shows every kind.
- `compose.rs` adds to the composer: recording a voice note, the poll
  form, and files staged by the picker or dropped on the chat.
  `forward.rs` is the forward picker.
- `calls.rs` is calls: the header's voice and video buttons, the prompt of
  a call that rings (naming the number it rings on, with Answer and
  Decline also on its notification), the call screen (picture, own
  preview, mute, camera, device pickers for this call only, length, hang
  up), the bar that returns to it, the Calls view and the call rows in a
  chat. Which update is the call on screen, the busy decline across
  numbers, the farewell and the tones are `chirpy_core::call_screen` and
  `chirpy_core::call_tones`, shared with egui; `demo_calls.rs` makes up
  calls for `--demo`.
- `notify.rs` turns `Event::Incoming` into system notifications and opens
  the message a click names; `tray.rs` is the tray or menu-bar icon and the
  dock badge (fastframe-tray, fastframe-dock).
- `lock.rs` is the app lock (password, idle lock, lock screen);
  `locked.rs` the Locked folders and their code. Both keep only a
  `chirpy_core::app_lock` verifier.
- `settings.rs` is Settings: appearance, Linked numbers (drag to reorder,
  rename, recolour, notifications and read receipts, status, phone last
  seen, archive size, the 7-day warning, unlink after a confirmation),
  Privacy (notification content, app lock), Storage (`storage.rs`: each
  number's media cache, measured and cleared) and the window's behaviour
  across numbers.
- `states.rs` is the first-run welcome (no number yet) and the banners
  over the chat list for a number that failed, was unlinked, is offline or
  whose phone has been away; an unlinked one links again through the same
  dialog (`link.rs`, `Command::Relink`).
- `widgets.rs` holds the small pieces every view shares, among them
  `Reachable`: what makes a control a tab stop with a focus ring, a button
  role and, for an icon, an accessible name. `motion.rs` reads the
  desktop's reduced-motion setting for GPUI.
- `theme.rs` holds every colour and size; `prefs.rs` the window's
  remembered choices (`config/window.json`); `demo.rs` the synthetic
  accounts. Per-number choices live in the account roster
  (`config/roster.json`).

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
