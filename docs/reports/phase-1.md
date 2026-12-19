# Phase 1 report: extract chirpy-core

## 1. Acceptance criteria

| AC | Result | Evidence |
|---|---|---|
| 1. `cargo tree -p chirpy-core \| grep -E "egui\|eframe\|fastframe"` empty | Pass | prints nothing (`grep -c` gives 0) |
| 2. `cargo test -p chirpy-core` passes | Pass | 1270 passed, 13 ignored (the ignored ones are benchmarks, as upstream) |
| 3. `cargo build -p chirpy-egui` builds and the app works end to end on a burner number | Builds; tests pass (1599 lib tests plus integration tests, including the headless layout test of every screen). **The live burner test was not run**: this container has no phone, display session or keyring | `cargo test --workspace --all-targets [--all-features]` green |
| 4. `docs/ARCHITECTURE.md` and `docs/DECISIONS.md` | Pass | both exist; ARCHITECTURE has the table of every cut |

Also: `cargo fmt --check`, `cargo clippy --workspace --all-targets [--all-features] -D warnings` and `RUSTDOCFLAGS=-D warnings cargo doc --workspace --all-features` are clean. The `link_status` example runs. Here it stops at "link: failed", because the container has no system keyring for the archive key.

## 2. Not done, on purpose

- The worker still opens `rfd` file dialogs itself (Phase 1b).
- The core's former `pub(crate)` items are `pub` (Phase 1b narrows them).
- The translation template's `#:` references were not regenerated. That needs gettext 0.24 or newer; this machine has 0.21.

## 3. Open questions

- None new for the human. The departure from AGENTS.md's no-vendoring rule is recorded in DECISIONS.

## 4. Risks

- The whatsapp-rust pin is unchanged (rev 8d17998). Moving it is a separate task.
- The egui crate still depends on fastframe UI crates from git; they go when the egui app does (Phase 7).

## 5. Line counts

| Crate | Lines of Rust |
|---|---|
| chirpy-core | 98,228 |
| chirpy-egui | 145,682 |
| vendor/ff-* | 22,410 |

## 6. Next

Phase 1b: tracing instead of ff-log, the file and desktop helpers in core, updates out to the app, dialogs behind the interface, keys instead of translated strings, Fluent catalogs, a narrow documented API.
