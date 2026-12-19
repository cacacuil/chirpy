# Phase 3 report: the GPUI shell

## 1. Acceptance criteria

All of this was run on Linux under Xvfb, with Mesa's software Vulkan (llvmpipe). macOS and Windows were not run. The new CI `gpui` job builds and tests on both from `main`.

| AC | Result | Evidence |
|---|---|---|
| Launches with mock store data matching screen 4 | **Pass** | `chirpy-gpui --demo` opens three made-up accounts: Personal (zinc), Work (blue) and Shop (amber). The sidebar shows:<br>• Inbox (5 unread) and Mentions (1)<br>• ACCOUNTS: avatar with tint ring, label, number, unread badge, a status dot (connected or reconnecting) and ⌃1 to ⌃3<br>• the active account's nested Chats, Groups, Archived and Starred<br>• a 9-day phone-away warning on Work<br>• LABELS with colour dots<br>• the footer "3 numbers · 1 reconnecting" and Settings<br>The inbox mixes accounts and shows a number chip on each row. Screenshots were taken and checked, but are review evidence and not committed |
| Sidebar collapse and expand work and persist | **Pass** | Ctrl+B, sent with xdotool, narrows the 240 px sidebar to the 64 px rail. `config/window.json` then held `"sidebar_collapsed": true`. A restart opened on the rail, and Ctrl+B widened it again. `prefs::tests` covers saving, loading and a damaged file |
| Theme switch dark, light and system works | **Pass** (system partly) | Choosing Dark in Ctrl+, repaints every view and gpui-component's controls, and the choice is saved and restored. Light is the same. System follows `window.appearance()` and re-applies when the window reports a change (`observe_window_appearance`). A live system change could not be made under Xvfb |
| First window in under 300 ms on a mid-range machine | **Pass here; not yet measured on the target hardware** | Release build, ten runs: median **234 ms**, cold first run 525 ms. Measured on a 4-vCPU container that renders on the CPU, which is worse than a mid-range GPU. Method and numbers are in `docs/BENCHMARKS.md` |

The work items:

- **Pins:** `gpui` 0.3.0, `gpui_platform` 0.3.0, `gpui-component` 1.0.0 and `gpui-kit-assets` 1.0.0, all from crates.io. Both lockfiles are committed.
- **Theme:** `theme.rs` holds the design's dark and light tokens and pushes them into gpui-component's theme. No view names a colour of its own.
- **Layout:**
  - title bar (gpui-component's)
  - sidebar, 240 px expanded or a 64 px rail
  - chat list, 320 px
  - conversation, with a "Reply as" chip naming the owning number
  - info panel, toggled with Ctrl/⌘+I or by clicking the conversation header
- **Navigation:** `chirpy_core::store::Selection`. The chat list is `Store::chats(&selection)`. Badges, counts and status are derived from the store on every frame.
- **Shortcuts:** these work on Linux.
  - ⌘B / Ctrl+B: sidebar
  - ⌃1 to ⌃9: switch account (Ctrl+2 and Ctrl+3 were tried)
  - ⌘K: palette stub
  - ⌘, : settings
  - Esc: close the overlay
- **Copy:** every string goes through `translated(locale, "…")`, and the English catalog is synced. The settings overlay carries the notice that this is an unofficial client, not affiliated with Meta.

## 2. Not done, on purpose

- **Resizable info panel:** it has a fixed width for now. Resizing comes with the real conversation view in Phase 5.
- **Command palette:** ⌘K shows an overlay saying the palette is not ready. The palette itself is Phase 6.
- **Settings:** the overlay offers the appearance choice and nothing else. Phase 4 builds Settings › Linked numbers.
- **Quitting:** the shell does not wait for accounts to stop. Their archives are SQLite, so a write cut short rolls back. Waiting with a deadline, as the egui window does, comes with real accounts in Phase 4.

## 3. Open questions

- **Design source:** the Stitch project still lacks screen 6 (⌘K). This is needed before Phase 6.
- **Second toolchain:** is it acceptable to run Rust 1.100.1 for the shell next to 1.98 for the root until Phase 7? The alternative is to move the root to 1.100 now. That means re-checking the egui crate's lints on the newer clippy, which is unrelated churn.

## 4. Risks

- **Two workspaces until Phase 7:** a core change has to build in both. CI runs both jobs.
- **Fonts:** under Xvfb, gpui-component reports that the system UI font resolves to a placeholder name, while text still renders through fontconfig. Inter is in the design. Bundling it (as the egui window does for tests) is a Phase 9 polish item.
- **Binary size:** the release binary is 140 MB unstripped. It includes all of Lucide (`AllAssets`), wgpu and the whole core. Stripping and icon trimming are Phase 9 work.
- **Unverified platforms:** nothing has run on macOS or Windows yet. gpui's title bar, traffic lights and Mica handling are untested here.

## 5. Line counts and dependency proof

| `crates/chirpy-gpui/src` file | Lines |
|---|---|
| `shell.rs` | 1,301 |
| `demo.rs` | 259 |
| `theme.rs` | 232 |
| `main.rs` | 94 |
| `prefs.rs` | 68 |
| Total | 1,954 |

- `chirpy-gpui` depends on `chirpy-core` and the GPUI crates, not on `whatsapp-rust` directly: `grep whatsapp crates/chirpy-gpui/Cargo.toml` prints nothing.
- `cargo tree -p chirpy-core` still holds no egui, eframe or fastframe crate.
- Checks run on the shell:
  - `cargo fmt --check` passes.
  - `cargo clippy --all-targets -D warnings` passes.
  - `cargo test`: 6 tests pass.
- Checks run on the root:
  - fmt passes.
  - clippy with `--all-features` and `-D warnings` passes.
  - The core's accounts tests pass.
  - `l10n.py check` and the policy scripts pass.

## 6. First steps for Phase 4

1. Make an empty roster open the "Link a number" flow (screen 2), and add the same flow to the sidebar. It needs a QR tab and a pair-code tab, a label, a notifications switch, a refresh countdown, and the unofficial-client warning with burner advice. It runs `AccountManager::add` and reads `LinkStatus::Unlinked { qr, pair_code }`.
2. Build Settings › Linked numbers (screen 5) on `Roster`:
   - reorder, rename and recolour
   - status, last sync and archive size
   - notifications and read-receipt switches
   - unlink with a confirmation
   - the 7-day phone warning
3. Add the default-behaviour settings: on a new message, notify only or switch to that number; and "lock replies to owning number", on by default.
4. Stop accounts with a deadline when the shell quits.
