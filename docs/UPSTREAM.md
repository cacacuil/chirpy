# Upstream

Chirpy is a one-time hard fork of ZapFast.

| | |
|---|---|
| Upstream | <https://github.com/crmne/zapfast> (MIT, Carmine Paolino) |
| Fork point | tag `v0.22.1` (annotated tag object `978afeceba4a35b4c519e239dcb2ba37bced534c`) |
| Fork commit | `88786e7fb1038f4ac7b9286ac9850611cefb83ff` ("Show the current layout in the app screenshots"); `Cargo.toml` version `0.22.1` |
| Imported in | merge commit `df38be6` on this repository, which keeps upstream history |
| Remote | `upstream` → `https://github.com/crmne/zapfast` |

Issue and pull request numbers in code comments written before the fork
(`#1087`, `crmne/zapfast#144`, …) refer to ZapFast's tracker, not this one.

## Tracking

```sh
python3 scripts/upstream.py
```

It fetches ZapFast and whatsapp-rust and lists the commits after the two
"Last ... commit read" lines on this page, first the ZapFast commits that
touch a file `chirpy-core` still has and the whatsapp-rust commits about the
client version, LID, history, app state, pairing or calls. It changes
nothing. The `Upstream` workflow runs it every Monday and keeps one issue
labelled `upstream` with the list, which it closes once nothing is left to
read.

After reading, record each decision below and move the "Last ... commit
read" line, or the same commits are listed again.

Cherry-pick bug fixes by hand (backend, archive, protocol, calls). Never
merge upstream wholesale: the interface is being replaced, and names,
identifiers and data folders differ. Record every pick below.

## Cherry-picks

Nothing picked yet. Every upstream commit read is listed here, picked or not,
so the next review starts after the last one.

| Date read | Upstream commit | Decision | Why |
|---|---|---|---|
| 2026-12-20 | `b50a6be` Update fastframe to v0.20.0 (#1458) | Not picked | A dependency bump, not a fix. Chirpy's egui crate pins fastframe v0.19.0 and the GPUI crate uses only fastframe-tray and fastframe-dock. Move them with the next fastframe change Chirpy needs, not on its own |
| 2026-12-20 | `37d31b5` Name fastframe in About, with a link to it | Not picked | egui interface only. Chirpy credits fastframe in THIRD-PARTY-NOTICES and keeps the vendored crates' headers |
| 2026-12-20 | `1926cd8` Pick audio and video devices in Settings and from the call's buttons (#1214) | Not picked, needs a decision | A feature, not a fix: it adds a saved device choice, a new setting (AGENTS.md: a new setting needs the maintainer's approval). Chirpy's call pickers apply to the running call only, as ZapFast's did at the fork (DECISIONS, Phase 8). If wanted, port the core half (`settings.rs`, `call_audio.rs`, `backend/worker/calls.rs`) and draw it in GPUI |

Last upstream commit read: `1926cd8` (2026-12-14). Next review: from there.

## whatsapp-rust

The protocol is whatsapp-rust's (AGENTS.md). Chirpy names its
version in `crates/chirpy-core/Cargo.toml`; the lockfile follows.

| | |
|---|---|
| Version | 0.9.0 from crates.io (2026-12-18, tag commit `8574c261`), since 2026-12-22 |
| Before | git `oxidezap/whatsapp-rust` rev `8d17998a49e08ffbc3d7ff24ba0df88819928572` (2026-12-09, between 0.8.0 and 0.9.0), for fixes Chirpy needed after 0.8.0, all of them in 0.9.0 |

### Moving the pin

Move it on purpose, one move per commit, never as part of other work.

1. Read the library's commits since the pin. Look first for anything that
   changes the client version WhatsApp sees (a stale version gets the 405
   `ClientOutdated` that Chirpy files as "WhatsApp rejected this version"),
   LID and phone-number mapping, history sync, app-state sync, pairing, and
   voip.
2. Prefer a crates.io release over a git rev. Edit the dependency, then
   `cargo update -p whatsapp-rust`.
3. Run the full checks (AGENTS.md, Definition of done),
   and `cargo deny check` for new crates.
4. Run the burner suite before merging: link a burner number by QR and by
   pair code; receive and send text, a picture, a voice message and a
   reaction; read a group; let history sync finish; place and answer one
   voice and one video call; unlink. Both burner numbers and their devices
   stay outside the repository.
5. Record the move below.

### Trial: 0.9.0 (2026-12-20), merged 2026-12-22

0.9.0 is 152 commits past the pin, and `main` 17 more. Moving to
`whatsapp-rust = "0.9.0"` from crates.io was tried in the root workspace:

- `chirpy-core` compiled with no errors and no warnings. The API Chirpy
  uses did not change.
- `cargo clippy --all-targets -- -D warnings` was clean, and `cargo test
  --all-targets` passed 2,945 tests, 0 failed, the same count as on the pin.
- `cargo deny check licenses advisories bans sources` passed. The lockfile
  gains 24 packages, mostly libcrux's ML-KEM (post-quantum key exchange in
  the Noise handshake) and the hax-lib macros it uses.
- The library's new "telemetry" (#2394) is `metrics`-facade counters and
  `tracing` spans that only reach a recorder or subscriber the application
  installs. Chirpy installs none, and `tracing-pii` stays off.
- Fixes in 0.9.0 that matter to Chirpy: LID sender reading for hosted
  devices (#2405), group send fan-out (#2392), app-state retries (#2367,
  #2376), group roster recovery (#2374, #2368), read receipt settings
  (#2378, #2386), and RTCP feedback in calls (#2402).
- After 0.9.0, only on `main`: app-state sync past a snapshot integrity
  failure (#2436), retransmissions to our own devices (#2438, #2441), and
  voip hardening (#2437, #2439, #2440, #2443, #2445). Wait for 0.9.1 or
  pin a rev past them if a burner run shows these.

It was not committed then because step 4 could not run here (no burner
numbers or devices). It was merged on 2026-12-22 at the maintainer's request,
still without step 4: see the table below. `src/features/business.rs` is the
same in 0.9.0 as at the old pin, so the move changes nothing about reading a
catalog.

To send upstream: the catalog service answers GraphQL code 2498052 for a
number that has no catalog, which the library reports as a rejected request
(`BusinessError::CatalogGraphQl`). Chirpy reads that code as an empty catalog
(`backend/worker/business.rs`) until the library does. At `69741f2`
(2026-12-23) `main` still has no upload for a channel post's picture and
sends video repair packets in 1:1 calls only.

Last whatsapp-rust commit read: `69741f2` (2026-12-23), for the catalog,
channels and group video only; the full review is still owed from
`b05534fd` (2026-12-19). Next review: from there.

| Date | From | To | Burner suite | Chirpy commit |
|---|---|---|---|---|
| 2026-12-22 | git rev `8d17998a` | 0.9.0 (crates.io) | **Not run**: no burner numbers or devices here. Built, linted and tested on Linux only. Run `docs/LIVE-TESTS.md` on a build with it before the next release | "Move whatsapp-rust to 0.9.0" |

## Protocol independence

The seam is `chirpy_core::accounts::WaClient` (send a `Command`, poll
`Event`s, start, stop) and `ClientFactory`, which makes each account's
client. Three implementations exist: `Backend` (whatsapp-rust, behind its
worker), the test `Mock`, and the GPUI demo's `DemoClient`. No interface
crate names whatsapp-rust.

When an in-house protocol library is ready:

1. Implement `WaClient` and `ClientFactory` over it in `chirpy-core`,
   behind a cargo feature (`protocol-next`), leaving `BackendFactory` the
   default.
2. Each account keeps its own folder and keys; the new client must not read
   another implementation's `session.db`. Linking an account with it
   starts from a fresh link.
3. Run both against the same burner accounts with the suite above, and
   compare what each files in the archive.
4. Switch the default only after that comparison, and record it in
   DECISIONS.md.

Until a second implementation exists, the trait stays as it is: shaping it
without one would guess (DECISIONS, Phase 2).
