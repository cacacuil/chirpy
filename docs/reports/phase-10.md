# Phase 10 report: tracking upstream and the protocol library

Phase 10 is ongoing work, not a feature with an end. The prompt has four parts:
- monthly upstream tracking, logged in `docs/UPSTREAM.md`
- deliberate whatsapp-rust pin moves, with the burner suite run first
- a second `WaClient` once an in-house protocol library exists
- later features, each needing a decision first

This phase sets up each part and runs the first round of tracking.

## 1. Acceptance criteria

The prompt gives no AC for Phase 10. Each item below is checked against what the prompt asks for.

| Item | Result | Evidence |
|---|---|---|
| Upstream tracking, logged in UPSTREAM.md | **Done, first round** | `git fetch upstream` found 3 commits on ZapFast's `main` after the fork commit `88786e7`: `b50a6be` (fastframe 0.20), `37d31b5` (About credit) and `1926cd8` (saved call devices). None is a backend fix, so none was cherry-picked. Each is logged with the reason. The log records the last commit read, so next month's review starts there |
| whatsapp-rust: bump deliberately, burner suite before merging | **Trial done, not merged** | The pin (`8d17998`, 2026-12-09) is an ancestor of 0.9.0, released on crates.io on 2026-12-18, 152 commits later. `whatsapp-rust = "0.9.0"` was tried in the root workspace. `chirpy-core` compiled with 0 errors and 0 warnings, and clippy `-D warnings` was clean. `cargo test --all-targets` passed 2,945 tests, 0 failed, the same as on the pin. cargo-deny passed, with 24 new lockfile packages, mostly libcrux ML-KEM. The burner suite could not run here, so the move was reverted and documented as ready (UPSTREAM.md, Trial). The commits in range were read for client-version (405) and LID changes: none changes the client version; #2405 and #2344 fix LID handling and #2370 speeds up phone-to-LID lookups |
| Protocol independence: a second `WaClient` behind a feature flag | **Documented, not built** | There is no in-house library yet. The seam already has three implementations (`Backend`, the test `Mock`, GPUI's `DemoClient`), and no interface crate names whatsapp-rust. UPSTREAM.md gives the steps for adding one: `ClientFactory` behind `protocol-next`, a fresh link per account, both run against the same burners, then the default switches |
| Later features need a decision first | **Listed as open questions** | DECISIONS.md, open questions 8 to 11: saved call devices (from upstream), status and channels in GPUI (already in the core), screen sharing (whatsapp-rust signals the state; the media path and capture per platform are unchecked), multi-window chats |

## 2. Not done, on purpose

- **The pin move itself.** It needs the burner suite: link by QR and pair code, messages both ways, a group, history sync, a voice and a video call, unlink. No number or device is available here.
- **The `protocol-next` feature.** A feature flag with nothing behind it is dead code (KISS). It is described, not added.
- **Upstream's device picker (#1214).** It is a feature that adds a setting, which needs the maintainers' approval.
- **fastframe 0.20.** Bumping it alone brings nothing Chirpy needs. It goes with the next fastframe change that does.

## 3. Open questions

- **Who runs the burner suite, and when?** Both the 0.9.0 move and every later pin move wait on it. It needs two burner numbers, a phone for each, and one machine per OS for the call part.
- **0.9.0 or a later rev?** Several fixes landed on whatsapp-rust's `main` after 0.9.0: app-state sync past a snapshot integrity failure, retransmissions to our own devices, voip hardening. Take 0.9.0 now and 0.9.1 later, or pin a rev?
- DECISIONS.md, open questions 8 to 11: saved call devices, status and channels in GPUI, screen sharing, multi-window chats.

## 4. Risks

- **A stale pin.** WhatsApp rejects old client versions with 405, which Chirpy files as "WhatsApp rejected this version of Chirpy". The pin is 11 days old and the library did not change its version handling since, but the longer the pin stays, the closer that gets. Monthly tracking is the guard.
- **Post-quantum Noise in 0.9.0.** libcrux's ML-KEM joins the handshake. It is new code on the connection path that only a burner run exercises.
- **Two lockfiles.** The GPUI workspace has its own `Cargo.lock`. A pin move must update both, or the two windows run different protocol versions. The steps in UPSTREAM.md say so.
- **Upstream drift.** ZapFast moves its calls and settings code (`1926cd8` touched 22 files). The longer a fix waits, the harder it is to port by hand into `chirpy-core`.

## 5. Line counts and dependency proof

- Changed: `docs/UPSTREAM.md` (cherry-pick log, whatsapp-rust section, protocol independence), `docs/DECISIONS.md` (Phase 10 section, open questions 8 to 11), this report. No code changed.
- Line counts are unchanged from Phase 9: `chirpy-gpui/src` 14,179, `chirpy-core/src` 101,774, `chirpy-egui/src` 144,587.
- The dependency proof is unchanged: no interface crate depends on whatsapp-rust, `chirpy-core` has no egui, eframe or fastframe interface crate, and `chirpy-gpui` has no egui or eframe.

## 6. Next steps

1. Run the burner suite on 0.9.0, or on the latest release by then. Move the pin in both workspaces in one commit and log it in UPSTREAM.md's table.
2. Next month's ZapFast review starts from `1926cd8`.
3. Answer DECISIONS.md's open questions 8 to 11. Then take the PARITY.md ❌ rows in order, so the egui crate can go and GPUI becomes the shipped `chirpy`.
4. Before the first public release: make the update key, then signing once the certificates exist (open questions 1 and 2).
