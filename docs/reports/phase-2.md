# Phase 2 report: many accounts and the protocol seam

## 1. Acceptance criteria

| AC | Result | Evidence |
|---|---|---|
| A headless test with two or more simulated accounts (mock `WaClient`) proves tagging, unified ordering, unread and mention derivation, and reply-owner lookup | Pass | `chirpy-core/src/accounts/tests.rs`: 12 tests, two mock accounts ("Personal" and "Work") that share one contact, run with no network, keyring or window. Tagging: `every_event_is_tagged_with_its_account`. Ordering: `the_inbox_mixes_accounts_by_latest_activity`, `reordering_accounts_reorders_ties_and_the_roster`, `an_account_folder_puts_pins_first`. Unread and mentions: `unread_and_mentions_are_counted_per_account_and_everywhere`. Reply owner: `a_reply_goes_out_from_the_account_that_owns_the_chat`. Phone away: `the_phone_away_warning_counts_whole_days` |
| No UI crate depends on `whatsapp_rust` directly | Pass | The dependency is gone from `crates/chirpy-egui/Cargo.toml`. `cargo tree -p chirpy-egui -e normal --depth 1 \| grep -c whatsapp` prints 0. The egui crate's only use, a presence-builder test, moved to `chirpy-core/tests/presence.rs` |

The work items:

- **`AccountManager`:** done (`accounts.rs`). It holds an `IndexMap<AccountId, Client>` and supports add/start, stop, unlink, remove (stop and delete files once the worker confirms), label, tint and reorder. The roster is saved to `config/roster.json` and adopts the egui `accounts.json` order once.
- **Tagged, merged events:** `poll()` answers `(AccountId, Event)` in account order, after applying each pair to the store. All accounts share the host's `Waker`.
- **Store:** `store.rs`. Chats are keyed by `(AccountId, ChatId)`. It answers:
  - folder queries for Chats, Groups, Archived and Starred
  - the unified inbox
  - mentions
  - labels
  - unread counts per account and everywhere
  - link status per account
  - phone-away days
- **Protocol seam:** `WaClient` (`send`, `poll`, `start`, `stop`) with `WhatsappRustClient = Backend` as its only real implementation. It sits at the `Command`/`Event` boundary, and DECISIONS explains why.
- **Phone inactivity:** `Event::PhoneSeen`. The primary phone (our own device 0) counts as seen when it sends a message, a receipt or a history chunk. The event is throttled to once a minute and persisted in the archive meta, so it survives a restart. The store warns from 7 days; WhatsApp unlinks at 14.
- **DRY:** deleting a removed account's folders and keyring key is now one function, `accounts::delete_account_files`, shared by the manager and the egui window.

## 2. Not done, on purpose

- **A finer protocol trait inside the worker.** All `whatsapp_rust::` calls stay inside the core's worker, behind `Backend`. Splitting a trait out of 20,000 lines without a second implementation to shape it would be speculative (DECISIONS).
- **Moving the egui window onto `AccountManager`.** The window is deleted in Phase 7, and both read the same account folders.
- **The interface for the 14-day warning.** This phase was out of scope for UI.

## 3. Open questions

- **How "phone last seen" is measured.** It is inferred from traffic, because whatsapp-rust exposes no direct signal. A phone that is online but quiet looks away. Is a softer warning wording enough, or should we ask upstream for a signal?

## 4. Risks

- **False phone-away warnings.** On a quiet account, the 7-day warning may show while the phone is fine. The wording should say "not heard from" rather than "offline".
- **Two roster files.** egui's `accounts.json` and the new `roster.json` coexist until Phase 7. Adding an account in the egui window after `roster.json` exists does not reach the new roster. This only matters for someone running both interfaces before the switch.
- **No live testing.** Nothing here was run against a live account on a burner number.

## 5. Line counts and dependency proof

| | Lines of Rust |
|---|---|
| `chirpy-core` | 100,407 (new: `store.rs` 313, `accounts.rs` 503, its tests 370) |
| `chirpy-l10n` | 1,226 |
| `chirpy-egui` | 145,686 |
| `vendor/` | 20,946 |

- `cargo tree -p chirpy-core | grep -cE "egui|eframe|fastframe"` prints 0.
- `grep -c whatsapp-rust crates/chirpy-egui/Cargo.toml` prints 0.
- `cargo fmt --check` passes.
- Both clippy runs (with and without `--all-features`) pass with `-D warnings`.
- `RUSTDOCFLAGS=-D warnings cargo doc --workspace --all-features` passes.
- `cargo test --workspace --all-targets --all-features`: 3,230 passed, 0 failed.
- `scripts/l10n.py check` and the dependency-source and review-evidence policy scripts pass.

Everything ran on Linux. Windows and macOS were neither compiled nor run here; CI covers them.

## 6. First steps for Phase 3

1. Pin `gpui` and `gpui-component` (crates.io where released, else a commit), check their licenses, and record them in THIRD-PARTY-NOTICES.
2. Create `crates/chirpy-gpui` with a window that owns an `AccountManager<BackendFactory>`. Its `Waker` should notify the GPUI app, and it should poll on wake.
3. Theme tokens from the design source; a sidebar at 240 and 64 points, toggled by ⌘B and persisted; navigation by `store::Selection`.
4. Measure the time to the first window and start BENCHMARKS.md.
