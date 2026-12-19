# Phase 4 report: linking and the linked numbers

## 1. Acceptance criteria

The prompt's AC: link 2 burner numbers, rename, recolour, reorder, mute one and unlink one, and the state survives a restart.

**Not run with real numbers.** This container has no phone or burner SIM. WhatsApp's servers are also not on its network allowlist, and it has no OS keyring. Every step was run against the `--demo` accounts and against the core with mock clients. One live start, on a throwaway profile, checked the parts that need no phone. Linking two burner numbers on a real machine is still owed (see Risks).

All runs were on Linux under Xvfb with llvmpipe. macOS and Windows were not run.

| Step | Result | Evidence |
|---|---|---|
| Link a number (QR) | **Pass in the demo; live QR not seen** | "Link a number" (sidebar, rail, Settings) opens the flow:<br>• a QR drawn from `LinkStatus::Unlinked { qr }`, with "A new code in 59 seconds" counting down<br>• the three steps<br>• a label field and a notifications switch<br>• the unofficial-client warning advising a number you can afford to lose<br>Live, WhatsApp was unreachable and the keyring missing, so no QR came, and the panel showed the worker's own reason ("Unlock your OS keyring and restart Chirpy: …") |
| Link a number (pairing code) | **Pass in the demo** | The Phone number tab, a number typed and Enter (or "Get a code") sends `Command::PairWithPhone(digits)`, and the code shows large with its three steps. The demo links six seconds later. The flow then closes on "Side project · Chats", with the label and the next free colour (purple) applied |
| Empty roster opens the flow | **Pass (live)** | A live start on an empty throwaway profile opened "Link a number" at once |
| Leaving the flow removes the half-made number | **Pass (live and demo)** | Escape from inside the label field, Cancel, or a click outside sends `RemoveAccount`. The roster went back to `"accounts": []`, and `state/…/accounts/1` and `cache/…/accounts/1` were deleted. Live, this needed a core fix (below) |
| Rename | **Pass** | Typing in a number's label field in Settings renames it in the sidebar and in the inbox's number chips as you type |
| Recolour | **Pass** | The four colour dots (zinc, blue, amber, purple) recolour the avatar ring and chips |
| Reorder | **Pass** | Dragging Shop's row onto Personal's moved Shop first. The sidebar, ⌃1–⌃3 and the label list followed |
| Mute one | **Pass (stored); notifications themselves are Phase 7** | Shop's Notifications switch turned off and was saved to the roster. Read receipts work the same way |
| Unlink one | **Pass in the demo** | "Unlink…" opens "Unlink Shop?", which says what is deleted here and that the phone keeps everything. Unlink removes it, then Settings comes back with two numbers |
| State survives a restart | **Pass (core test); demo does not save** | `accounts::tests::switches_default_on_shift_moves_one_place_and_survive_a_restart` writes the roster, edits, reorders and reloads it. It also checks that a pre-Phase-4 roster reads the switches as on and that an edit cannot change an id. `--demo` saves no roster on purpose. `window.json` (behaviour settings) round-trips in `prefs::tests` |
| 7-day warning | **Pass** | Work (phone away 9 days) shows the warning inline in its row: "WhatsApp unlinks this number if it stays away 5 more days" |
| Status, last sync, archive size | **Pass, with a stand-in for "last sync"** | Each row reads "+1 555 010 0002 · Reconnecting… · phone seen 10 Dec 2026". Archive size is the file size of `archive.db` (`util::bytes`), so it is absent in the demo. "Last sync" is shown as when the phone was last heard from (see Open questions) |
| Default behaviour settings | **Pass (stored)** | "Notify only" (default) or "Switch to that number", and "Always reply from the number that owns the chat" (on), saved in `window.json` |
| Stop accounts with a deadline on quit | **Pass** | Ctrl+Q, or closing the last window, runs `AccountManager::quit(now + 3 s)`. A live run exited 17 ms after Ctrl+Q and logged "accounts stopped, 0 still busy" |

### Fixes found while testing

- **A number whose keyring is locked could never be removed.** The worker waiting for its archive ignored `RemoveAccount`. It now answers `AccountRemoved` as its normal path does when it has no client. This also fixes the egui window. New test: `an_account_whose_archive_will_not_open_can_still_be_removed`.
- **Keys stopped working after an overlay closed.** The dropped input's focus handle still counted as focused. The shell now takes focus back whenever no overlay is open and focus is outside it.
- **The demo client never woke the window.** It now wakes the window, as a real backend does, instead of the shell polling after its own commands.

## 2. Not done, on purpose

- **What the switches do.** Notifications, read receipts, "switch to that number" and the reply lock are stored but not yet acted on. Notifications arrive in Phase 7. Read receipts and the composer's sender arrive in Phase 5. Each is a field read in one place.
- **"Unlink but keep the archive".** Unlink always removes the account's local data. An archive with no link cannot be read into again, and AGENTS.md asks for fewer settings.
- **Keyboard reordering.** Drag only for now. `AccountManager::shift` exists for a keyboard path in Phase 9's accessibility pass.
- **A number left unlinked by a quit mid-flow.** Quitting while "Link a number" is open keeps that account, which shows as "New number" and "Waiting to be linked". Settings can unlink it. Reopening its link flow from its row is Phase 9 polish.
- **Exact QR timeouts.** The countdown assumes 60 seconds for the first code and 20 for each later one (see DECISIONS).

## 3. Open questions

- **"Last sync".** The design names a last-sync time. The core knows when the phone was last heard from (`Event::PhoneSeen`) but not when the archive last took in history. Is "phone seen" enough, or should the worker report the last history chunk's time as well?
- **New settings.** AGENTS.md asks for maintainer approval before adding a setting. The four added here (two per number, two window-wide) come straight from the agent prompt's Phase 4 spec, so they are treated as approved.
- Carried over from earlier phases:
  - the update signing key
  - code signing (deferred)
  - the reverse-DNS id
  - the Stitch ⌘K screen
  - the second toolchain

## 4. Risks

- **No live link yet.** The QR and pairing-code paths are whatsapp-rust's, unchanged since ZapFast, which links in production. But the GPUI flow has only met the demo client and a worker that failed early. The first burner run should check four things:
  - the QR scans from the drawn quads at 232 px
  - the countdown roughly matches WhatsApp's rotation
  - the flow closes on `Connected`
  - Cancel during a live link removes cleanly
- **Drag and drop on macOS and Windows.** It was tested only on X11 with xdotool.
- **The monospace pairing code.** The font is requested as `monospace`. Under Xvfb it fell back to DejaVu Sans, so the code is legible but not fixed-width. Bundling Inter and a mono face is Phase 9.

## 5. Line counts and dependency proof

| `crates/chirpy-gpui/src` file | Lines |
|---|---|
| `shell.rs` | 1,188 (was 1,301, with the shared pieces moved out) |
| `settings.rs` | 522 |
| `link.rs` | 512 |
| `demo.rs` | 377 |
| `widgets.rs` | 324 |
| `theme.rs` | 232 |
| `main.rs` | 104 |
| `prefs.rs` | 103 |
| Total | 3,362 |

- `chirpy-core/src/accounts.rs` is 586 lines. It adds `Profile::new`, `edit`, `shift`, `archive_size` and `quit`, plus `WaClient::request_stop` and `wait_until`.
- **New dependency:** `qrcode` 0.14 (default features off) in `chirpy-gpui`. It was already in the root lock for the egui window. Only `qrcode` was added to `crates/chirpy-gpui/Cargo.lock`.
- `chirpy-gpui` still names no `whatsapp-rust` (`grep whatsapp crates/chirpy-gpui/Cargo.toml` prints nothing).
- Checks on the shell (Rust 1.100.1):
  - `cargo fmt --check` passes.
  - `cargo clippy --locked --all-targets -D warnings` passes.
  - `cargo test --locked`: 9 tests pass.
- Checks on the root (Rust 1.98):
  - fmt passes.
  - clippy with and without `--all-features` passes.
  - `cargo test --locked --all-targets --all-features`: 2,925 tests pass, none fail.
  - `cargo doc` with `-D warnings` passes.
- `l10n.py sync` added 33 strings (1,462 in the English catalog), and `l10n.py check` passes.

## 6. First steps for Phase 5

1. Make the conversation real. Add a message list per `ChatKey`, read from that account's archive through the manager (paged, newest last), with day separators and bubbles. Keep the info panel resizable.
2. Add the composer with "Reply as". Sending always uses `AccountManager::send_in_chat`, so a reply goes out from the owning number. With `lock_replies` off, add an explicit, visible sender switch, and name the sender on the send button.
3. Mark chats read on open through `Command::MarkRead { receipts: profile.read_receipts }`.
4. Virtualise the chat list (gpui's `uniform_list`) before real accounts with thousands of chats arrive.
