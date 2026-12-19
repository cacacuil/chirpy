# Phase 5 report: chat list and conversation

## 1. Acceptance criteria

The prompt's AC has three parts:
- two burner numbers chat with each other through the app for 30 minutes with no desync
- Japanese and Chinese input (IME) works
- a 10,000-message chat scrolls at 60 fps or better

**Only the third could be run here.** This container has no phone or burner SIM, WhatsApp's servers are not on its network allowlist, it has no OS keyring, and it has no input method framework. Everything else was run against the `--demo` accounts and core tests.

All runs were on Linux under Xvfb with llvmpipe (software rendering). macOS and Windows were not run.

| Criterion | Result | Evidence |
|---|---|---|
| 30-minute burner chat with no desync | **Not run** | Needs two linked burner numbers. The send path is the core's unchanged `Command::SendText` through `AccountManager::send_from`; pages, live messages and updates fold in through `messages::merge`, the egui window's own merge, now shared |
| IME (Japanese, Chinese) | **Not run** | The composer is gpui-component's `Textarea`, which implements GPUI's input handler (the path Zed's own editor uses for IME), so composition events reach it. No IME framework (ibus or fcitx) exists in the container to prove it |
| 10,000-message chat at 60 fps | **Pass (software renderer)** | `--demo-long --frame-times`, release build, scrolling from the newest message to message #0. All 50 pages were loaded on the way. 2,676 frames: median and p95 gaps 16.0 ms, longest 76.2 ms (the frames that took in a new page). Method and rows in BENCHMARKS.md |

### Features in the spec, as built

| Spec item | State | Notes |
|---|---|---|
| Virtual chat list, rows 56–64 px | **Done** | `uniform_list`, 60 px rows. Each row has avatar, name, preview, time, unread badge, mention mark, pin, mute and the number chip. Typing and drafts replace the preview in the accent colour |
| Virtual message list, day separators | **Done** | GPUI `list`, bottom-anchored. Pages come from the archive, then the phone once |
| Bubbles per tokens | **Done** | Tinted for our messages, muted for others. Group sender names are coloured per person and named by `Store::person_name` |
| Quoted replies | **Done** | The quote shows who and what; clicking it scrolls to the original when it is loaded |
| Edits, deletes | **Done** | "edited ·" before the time. "This message was deleted" for revoked messages. Edit, Delete for everyone and Delete for me in the menu, within WhatsApp's windows |
| Reactions | **Done** | Chips with counts, ours outlined. Six quick reactions on hover; clicking ours takes it back |
| Receipts (green ticks) | **Done** | ✓ sent, ✓✓ delivered, accent ✓✓ read and played, ◷ pending, ! failed |
| Typing, presence | **Done** | "typing…", "{name} is typing…" and "recording audio…" in the row and header. "online" or "last seen …" for a person |
| Mentions | **Shown, not composed** | Mentions in received text are named and coloured. The composer has no mention picker (section 2) |
| Formatting | **Done** | Bold, italic, strikethrough, monospace (on a tinted ground, see DECISIONS), quotes and links. Links open in the browser |
| Link previews | **Shown** | The card WhatsApp attached (title, description, site) opens the link. The composer does not fetch previews for outgoing links |
| Jump to unread | **Done** | "N unread messages" marks where unread begins, and the chat opens scrolled to it |
| Scroll anchoring when history loads | **Done** | Older pages are spliced in at the top of the `list`, which keeps the visible row in place; the unread mark's index moves with them |
| Composer: multiline, Enter/Shift+Enter | **Done** | Grows to six lines |
| Reply/quote, edit last message | **Done** | Reply from the menu. Up in an empty composer edits our last message, and the button reads "Save". Escape or ✕ cancels |
| Mentions picker, emoji picker | **Not done** | See section 2 |
| Draft per chat | **Done** | Kept on leaving a chat and saved to the archive (`SaveDraft`, read back from `Event::Drafts`) |
| "Reply as: <number>" chip (rule 7) | **Done** | Locked to the owner by default. With the lock off, a one-to-one chat can switch sender. The switch is shown in words ("Sending from Work, not Personal, the number this chat belongs to.") and on the button ("Send as Work"). A quote or edit returns to the owner |
| Read state sync | **Done** | Opening an unread chat sends `MarkRead` with the number's read-receipt choice. New incoming messages in the open chat are marked too. The row menu marks read (without receipts) or unread |
| Mute, archive, pin | **Done** | Row menu: Pin/Unpin, Mute for 8 hours, Mute always, Unmute, Archive/Unarchive |
| Star | **Done** | Message menu Star/Unstar. ★ before the time. The starred list itself is Phase 7 |
| Colour emoji | **Partly** | See Risks: under this GPUI build on Linux, emoji inside text can come from the text face in black and white |
| RTL/bidi | **Not checked** | GPUI shapes text per run, without the Unicode bidi algorithm. See section 2 |
| Selection and copy across messages | **Not done** | "Copy text" copies one message |

### Verified in the demo (Xvfb, screenshots not committed)

- Sending a two-line message (Shift+Enter) gave an outgoing bubble with ✓. The composer emptied and the row moved to the top with a one-line preview.
- With the lock off, "Send as Work" in Personal's chat with Mara filed the message in a new Work chat, and the warning stayed up.
- Reply from the menu gave a quote bar over the composer. The sent bubble quoted the original as "You".
- Up edited "Leaving now" into "Leaving in five", which showed "edited · 21:27".
- A draft typed in Mara's chat showed as "Draft: half-written…" after switching to Sam Lee.
- The row menu pinned two chats (pin mark shown).
- The info panel's width was dragged to 412 and saved in `window.json`. In a narrower window the panel gives way: the conversation keeps 440 px.

### Fixes found while testing

- **A sent demo message showed as incoming** under a made-up sender. The demo now files it as ours.
- **A multi-line last message broke the chat row's height.** Previews are now one line (`widgets::one_line`).
- **The info panel could crush the composer.** It now shrinks to its minimum before the conversation drops below 440 px.
- **Up and Escape never reached the composer's handler.** The text box binds them to actions, so the composer now catches the actions in the capture phase.
- **Quotes showed raw markers** (`*photos*`). Quote and reply summaries now go through `text_markup::plain`.
- **A group showed "online".** Presence is shown only for one-to-one chats.
- **Two menu labels were missed by the string scanner** because they were not literal arguments of `translated`. All labels are now literal.

## 2. Not done, on purpose

- **Mention and emoji pickers in the composer.** Typing `@` does not open a member list, and there is no emoji panel. The emoji, GIF and sticker panel arrives with media in Phase 7. The mention picker needs the group's member list in the store. The core's `mentions` module already encodes them, so this is UI work.
- **Outgoing link previews.** The core can fetch one (`FetchLinkPreview`), but showing and sending it is composer work with privacy weight (it contacts the linked site), left for Phase 7 with media.
- **Selection across messages.** GPUI's `StyledText` is not selectable. The egui window's transcript copy (`transcript.rs`) needs a selection model GPUI does not provide; "Copy text" covers one message.
- **RTL and bidi.** GPUI lays text out without the bidi algorithm. Hebrew or Arabic renders, but mixed-direction lines are not reordered. Fixing it is upstream GPUI work; noted for Phase 9's accessibility pass.
- **Announcing online.** The egui window sends `SetOnline` while focused. The GPUI window does not yet, so contacts see this device as offline, and the phone keeps notifying. This belongs with notifications in Phase 7.
- **A "jump to latest" button** when scrolled up. Scroll position is not yet tracked; End is not bound.

## 3. Open questions

- **Pins in the unified Inbox.** The prompt asks for the Inbox merged by time. WhatsApp puts pins first within one account. Phase 2 kept pins first only in a number's own Chats folder. Should pinned chats lead the unified Inbox too?
- **Default mute choices.** The row menu offers 8 hours and always, without the phone's 1 week. Is that enough, or should it match the phone's three?
- Carried over from earlier phases:
  - the update signing key
  - code signing (deferred)
  - the reverse-DNS id
  - the Stitch ⌘K screen
  - the second toolchain
  - "last sync" versus "phone seen"

## 4. Risks

- **No live chat yet.** Everything here met only the demo client. The first burner run should check:
  - a real `Messages` page arrives and merges
  - receipts move from ✓ to ✓✓ to read
  - an edit and a revoke from the phone update the open chat
  - drafts come back after a restart
  - the "Send as" path files the message under the other number's chat
- **Colour emoji on Linux.** GPUI's font loader here could not load Noto Color Emoji (a CBDT bitmap font) by name. Emoji fell back to whatever face had the glyph; DejaVu Sans has some, in black and white. macOS and Windows use their system emoji faces and were not checked. The egui window solved this with fastframe-emoji. GPUI may need the same, or a COLRv1 emoji font bundled (Phase 9).
- **IME untested.** If composition fails on some platform, the fix is in gpui-component's text box, not here.
- **Frame pacing on real displays.** 60 fps was the ceiling under Xvfb. A 120 Hz display has never been measured.

## 5. Line counts and dependency proof

| `crates/chirpy-gpui/src` file | Lines |
|---|---|
| `shell.rs` | 1,259 |
| `conversation.rs` | 949 (new) |
| `demo.rs` | 839 |
| `bubble.rs` | 617 (new) |
| `settings.rs` | 520 |
| `link.rs` | 512 |
| `widgets.rs` | 312 |
| `theme.rs` | 251 |
| `markup.rs` | 138 (new) |
| `main.rs` | 115 |
| `prefs.rs` | 107 |
| `probe.rs` | 90 (new) |
| Total | 5,709 (was 3,362) |

Core changes:
- `chirpy-core/src/messages.rs` (new, 143 lines) holds `merge`, `sort`, `can_edit` and `can_revoke`, moved out of the egui window, which now calls them.
- `store.rs` gained contacts and `person_name`.
- `accounts.rs` gained `send_from`.

Dependencies and toolchain:
- **No new dependency** in either workspace. `Cargo.toml` and both lockfiles are unchanged.
- `chirpy-gpui` still names no `whatsapp-rust`.

Checks on the shell (Rust 1.100.1):
- `cargo fmt --check` passes.
- `cargo clippy --all-targets -D warnings` passes.
- `cargo test`: 13 tests pass (markup runs, reaction tally, one-line previews, long-demo paging, frame summary, and the earlier ones).

Checks on the root (Rust 1.98):
- fmt passes.
- clippy with and without `--all-features` passes.
- `cargo test --locked --all-targets --all-features`: 2,929 tests pass, none fail.
- `cargo doc` with `-D warnings` passes.
- `check-dependency-sources.py` and `check-review-evidence.py` pass.

`l10n.py sync` added 10 strings across the phase (1,472 in the English catalog). Most of Phase 5's labels already existed for the egui window.

## 6. First steps for Phase 6

1. Unified Inbox per screen 3: Today and Yesterday groups, the source-number badge on avatars, a filter by number, and Unread · Mentions · All tabs.
2. Keyboard: ⌘1–⌘9 jumps to numbers, and ⌥↑/⌥↓ moves to the next unread chat across numbers. Check that every unread chat is reachable from the keyboard alone.
3. Local labels: several per chat, coloured, with counts in the sidebar. The store already reads the phone's labels.
4. Full-text search over each archive (SQLite FTS), scoped per number or global, with the < 100 ms target on 100k messages measured as scrolling was.
5. The ⌘K palette per screen 6, with scopes, number chips and commands.
