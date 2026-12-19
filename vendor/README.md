# Vendored crates

These are crates from [fastframe](https://github.com/crmne/fastframe) v0.19.0
(commit `f90acaa`), by Carmine Paolino, MIT. They are copied here so that
`chirpy-core` depends on no external fastframe crate and can follow its own
line (docs/ARCHITECTURE.md, docs/DECISIONS.md).

| Here | Upstream |
|---|---|
| `ff-i18n` | `crates/fastframe-i18n` |
| `ff-log` | `crates/fastframe-log` |
| `ff-audio` | `crates/fastframe-audio` |
| `ff-file` | `crates/fastframe-file` |
| `ff-desktop` | `crates/fastframe-desktop` |
| `ff-update` | `crates/fastframe-update` |
| `ff-dirs` | `crates/fastframe-dirs` |

Changes from upstream: the `fastframe_` prefix is now `ff_`, workspace-inherited
manifest fields are written out, `publish = false`, and example entries whose
files were not copied are gone. Each crate keeps upstream's `LICENSE` and a
header naming where it came from. `clippy.toml` is upstream's, so the copied
tests keep their `unwrap`s.

Phase 1b replaces some of them (`ff-log` with `tracing`, `ff-i18n` with
Fluent in the interface). Fixes worth having upstream go to crmne/fastframe
as well.
