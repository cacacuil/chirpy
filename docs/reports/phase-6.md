# Phase 6 report: unified inbox, labels, search and the palette

## 1. Acceptance criteria

The prompt's AC has two parts:
- with three numbers linked, every unread chat is reachable from the keyboard alone
- search returns results across numbers in under 100 ms on a 100,000-message archive

**Both were run, against the `--demo` accounts and a synthetic archive.** No real number was linked: this container has no phone or burner SIM, and WhatsApp's servers are not on its network allowlist. Runs were on Linux under Xvfb with llvmpipe; macOS and Windows were not run.

| Criterion | Result | Evidence |
|---|---|---|
| Every unread chat reachable from the keyboard, 3 numbers | **Pass (demo)** | The demo links three numbers (Personal, Work, Shop) with five unread chats among them. From a window with no chat open, Alt+Down five times opened Mara Okafor (Personal), Design team (Work), Lena Fischer (Shop), Climbing crew (Personal) and Noor Haddad (Work), each marked read on opening. A sixth press had nothing left. Presses 2 to 5 came while the composer had focus. `Store::next_unread` is tested to reach every unread chat once in either direction and to wrap (`the_next_unread_chat_wraps_both_ways`) |
| Search across numbers < 100 ms on 100k messages | **Pass (debug build)** | `search_index_bench` (ignored test): 100,000 synthetic messages in 50 chats. A rare word answered in 0.6 ms, an accented needle in 0.3 ms, a word in nearly every message (200 newest hits of about 100,000) in 64 ms, two letters in 39 ms. That is a debug build with SQLite unoptimised; release was not built here (disk). Before the index the common word took 213 ms in the same build. One archive answers this; the palette asks every number's archive at once, each on its own worker thread, so the numbers search in parallel. Method in BENCHMARKS.md |

### Features in the spec, as built

| Spec item | State | Notes |
|---|---|---|
| Unified Inbox merged by time | **Done** (Phase 2 order) | `Store::inbox`. Pins do not lead it (Phase 5 decision) |
| Today / Yesterday groups | **Done** | Headings Today, Yesterday and Earlier, by local calendar day |
| Source-number badge on avatars and the chip | **Done** | A dot in the number's colour on each avatar, plus the chip, in the mixed inbox. Both go when the inbox is narrowed to one number |
| Filter by number | **Done** | Chips under the tabs: Every number, then each number |
| Tabs Unread · Mentions · All | **Done** | Counts on Unread and Mentions. The open chat stays in Unread and Mentions once read |
| ⌘1–⌘9 jump | **Done** | ⌘ on macOS, Ctrl elsewhere (was ⌃ on every platform). Opens the number's Chats |
| ⌥↑ / ⌥↓ next unread | **Done** | Alt elsewhere. Falls back to the whole inbox when the list on screen has no unread chat left |
| Mentions view across numbers | **Done** | The sidebar's Mentions and the inbox's Mentions tab are the same view |
| Local labels: several per chat, colours, sidebar counts | **Partly done** | Toggled from a chat's menu, with a check on each label it wears. The sidebar counts the chats wearing each label. Labels come from the phone (or the egui window): the GPUI window cannot make, rename or delete one yet. *Corrected in Phase 7: this row first said they were made in Settings, which confused labels with the numbers' own names* |
| Full-text search, per number or global | **Done** | FTS5 trigram index in each archive. The palette searches every number, or the one picked |
| Palette scopes All / Chats / Contacts / Messages / Commands / Numbers | **Done** | Chips, or Tab and Shift+Tab |
| Number chips on every result | **Done** | With more than one number linked |
| Commands | **Done** | Switch to {number}, New chat (switches to Contacts), Link a number, Toggle sidebar, Settings, Mark all as read in {number} (offered while that number has unread chats) |

### Verified in the demo (Xvfb, screenshots not committed)

- The inbox showed the three tabs with counts, the number chips, the Today and Earlier headings, and a coloured dot on every avatar.
- Alt+Down walked all five unread chats across the three numbers, as in the table above.
- Ctrl+K then "the" listed five messages from Work, Shop and Personal, each chipped and stamped. Down, Down, Enter opened Climbing crew at the message.
- Ctrl+K, Tab four times (Commands), then "mark" listed "Mark all as read in" for each number. Running it for Work cleared both Work chats' badges.
- The chat menu on Sam Lee (Work) listed Work's labels Clients and Urgent. Clicking Urgent put a check against it on the next opening.
- The Unread tab listed only the five unread chats. Ctrl+2 showed Work's Chats.

### Fixes found while testing

- **Tab never changed the palette's scope.** The window takes Tab for focus before key listeners run. Tab and Shift+Tab are now actions bound in the palette's own key context.
- **Common words searched slowly even with the index.** The first version narrowed with the index, then checked every candidate against the message JSON again, and sorted whole rows. The index now answers on its own (it holds the same folded text), and the newest hits are picked on their keys before their rows are read: 213 ms became 64 ms.
- **The sidebar's label counts vanished once chats were read.** They counted unread chats; they now count the chats wearing the label.

## 2. Not done, on purpose

- **Jumping to an old search hit.** A message picked in the palette is scrolled to when it is in the chat's newest page (200 messages). An older one opens the chat at its end. Loading the page around a message needs a "messages after" query the archive does not have; it is worth doing with the starred list in Phase 7, which needs the same jump.
- **Escape clears the query before closing.** gpui-component's palette clears a non-empty query on the first Escape. In this window the first Escape closes the palette at once, because the window's own Escape binding answers first. Typing over the query, or Ctrl+A, covers the case.
- **Starting a chat with a number that is not a contact.** "New chat" lists the number's known people. Typing a phone number that no contact has finds nothing. That needs the number checked on WhatsApp first (`IsOnWhatsApp`), which is protocol work.
- **Search within a chat.** The core has `SearchChatMessages`; the conversation has no search field yet. Phase 7, with the info panel's media and starred lists.
- **Labels in the unified sidebar across numbers.** Labels stay per number, as WhatsApp keeps them. Two numbers' "Family" labels show as two rows.

## 3. Open questions

- **Label counts.** The sidebar now counts the chats wearing a label. Should it count unread chats instead, as the folders do, or show both?
- **Palette default scope.** The palette starts on the number on screen when a number's folder is shown, and on every number from the inbox. Should it always start on every number?
- Carried over from earlier phases:
  - pins in the unified Inbox
  - default mute choices
  - the update signing key
  - code signing (deferred)
  - the reverse-DNS id
  - the second toolchain
  - "last sync" versus "phone seen"

## 4. Risks

- **The index on a large existing archive.** The first open after this update fills `message_search` from every message in one transaction. On a 100,000-message archive that took about 15 seconds in a debug build, together with writing the messages; release will be faster, but a very large archive will open slowly once. The window is responsive meanwhile only because the worker opens the archive on its own thread; this was not measured with a real archive.
- **Disk.** The trigram index adds roughly the size of the archive's text again. Media, which is most of a real archive's size, is not indexed.
- **Archive tools.** The index's triggers call `search_key`, a function Chirpy registers. An outside SQLite tool that writes messages would fail. Nothing should write to an archive but Chirpy.
- **Alt+arrow on macOS text fields.** In a text field, macOS uses ⌥↑/⌥↓ to move by paragraph. The window's binding takes them first, even in the composer. Checked only on Linux.
- **The palette's custom rows.** gpui-component measures its rows from a template; ours have a second line. They laid out correctly here, but a font change could crop them.

## 5. Line counts and dependency proof

| `crates/chirpy-gpui/src` file | Lines |
|---|---|
| `shell.rs` | 1,356 |
| `conversation.rs` | 949 |
| `palette.rs` | 876 (new) |
| `demo.rs` | 863 |
| `bubble.rs` | 617 |
| `settings.rs` | 520 |
| `link.rs` | 512 |
| `inbox.rs` | 334 (new) |
| `widgets.rs` | 312 |
| `theme.rs` | 251 |
| `markup.rs` | 138 |
| `main.rs` | 118 |
| `prefs.rs` | 107 |
| `probe.rs` | 90 |
| Total | 7,043 (was 5,709) |

Core changes:
- `chirpy-core/src/archive/search_index.rs` (new, 215 lines with tests) holds the trigram index and its triggers.
- `archive.rs`'s `search_messages` answers from the index.
- `store.rs` gained `InboxTab`, `Store::inbox`, `Store::next_unread` and `recency`, with tests in `accounts/tests.rs`.

Dependencies and toolchain:
- **No new dependency** in either workspace. FTS5 was already compiled into the bundled SQLCipher.
- `chirpy-gpui` still names no `whatsapp-rust`.

Checks on the shell (Rust 1.100.1):
- `cargo fmt --check` passes.
- `cargo clippy --all-targets -D warnings` passes.
- `cargo test`: 17 tests pass. New ones cover palette ranking, scope stepping, row splicing and day headings.

Checks on the root (Rust 1.98):
- fmt passes.
- clippy with and without `--all-features` passes.
- `cargo test --locked --all-targets --all-features`: 2,935 tests pass, none fail.
- `cargo doc` with `-D warnings` passes (after making a doc link to the private index module plain text).
- `check-dependency-sources.py` and `check-review-evidence.py` pass.
- `l10n.py check` passes; the English catalog has 1,482 strings.

## 6. First steps for Phase 7

1. **Media in bubbles.** Images, video, voice notes, documents and stickers, drawn from the core's `Content` and downloaded through the existing `Command::Download`. Thumbnails first, so the list keeps its frame times.
2. **Notifications.** Desktop notifications per number (the Phase 4 switch), with the number's name in the title. Plus `SetOnline` while the window has focus, which Phase 5 left out.
3. **Starred and media lists in the info panel**, and the jump to a message outside the loaded page that both they and search need.
4. **Delete the egui crate** once the GPUI window covers what people use daily, and write `PARITY.md` listing what moved, what changed and what is gone.
5. **Memory at idle** (BENCHMARKS.md): PSS with one and three numbers against the 250 MB and 400 MB targets, which needs linked burner numbers.
