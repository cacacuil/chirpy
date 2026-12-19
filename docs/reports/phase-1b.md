# Phase 1b report: full detachment

## 1. Acceptance criteria

| AC | Result | Evidence |
|---|---|---|
| `vendor/` holds no fastframe-derived crate used by core | **Partly.** Only `ff-audio` remains in core's tree, kept on purpose (DECISIONS: forked cpal, device following, MMCSS, and the clock the echo canceller aligns to; it cannot be rewritten and verified without audio hardware) | `cargo tree -p chirpy-core \| grep ff-` prints only `ff-audio` |
| `cargo doc -p chirpy-core` has no missing-docs warnings | Pass | `#![warn(missing_docs)]` on the crate; `RUSTDOCFLAGS=-D warnings cargo doc --workspace --all-features` and both clippy runs `-D warnings` are clean |
| The egui app still works | Builds, and its 1,601 library tests and integration tests pass, including the headless layout test of every screen. **Not run live** on a burner number: no phone or display session here | `cargo test --workspace --all-targets [--all-features]` |
| All core tests pass | Pass | 1,241 core tests (the 36 i18n tests moved to chirpy-l10n, which passes); log bridge test passes |

Work items:
- **ff-log → tracing:** done. Core logs through `tracing`. A host without a subscriber still gets the lines through `log` (tests/log_bridge.rs). Redaction is core's own.
- **i18n → Fluent:** catalogs are in `assets/locales/*/chirpy.ftl`, read by `chirpy-l10n`. That covers all 15 languages, en, id, jv and su included. Comparing 76,256 lookups against the old catalogs found 0 differences. **The core still sends translated text, not typed keys** (DECISIONS says why and when).
- **Audio:** `ff-audio` is kept (above).
- **Power:** stays with the host (DECISIONS).
- **Public API:** everything is documented, and unused modules are private. The strict five-item API waits for the egui window to go.
- **Also:** file choosers sit behind a `Dialogs` host seam, and the self-updater moved out of the account worker into the app.

## 2. Not done, on purpose

- Typed keys for the core's ~430 notices and errors.
- Rewriting `ff-audio`.
- The five-item API.

## 3. Open questions

- None blocking. The translator workflow changed from PO to Fluent, which translators should hear about.

## 4. Risks

- `ff-audio` pins a cpal fork from git (crmne/cpal). It is allowed by the dependency policy, but it is a fork.
- Tests in `chirpy-egui` that call `i18n::detect()` follow the machine's language. Before the split they were forced to English. CI runs in English, so this is invisible there.

## 5. Line counts

| Crate | Lines of Rust |
|---|---|
| chirpy-core | 99,001 |
| chirpy-l10n | 1,226 |
| chirpy-egui | 145,778 |
| vendor/ff-* | 20,946 |

## 6. Next

Phase 2: a store over every account's chats keyed by account and chat, an
`AccountManager` with a persisted roster, tagged and merged events, the
`WaClient` seam, phone-away tracking, and a headless two-account test.
