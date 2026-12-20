# Vendored crates

These are crates from [fastframe](https://github.com/crmne/fastframe) v0.19.0
(commit `f90acaa`), by Carmine Paolino, MIT. They are copied here so that
Chirpy depends on no external fastframe crate and can follow its own line
(docs/ARCHITECTURE.md, docs/DECISIONS.md).

| Here | Upstream |
|---|---|
| `ff-log` | `crates/fastframe-log` |
| `ff-audio` | `crates/fastframe-audio` |
| `ff-desktop` | `crates/fastframe-desktop` |
| `ff-update` | `crates/fastframe-update` |
| `ff-dirs` | `crates/fastframe-dirs` |
| `ff-theme` | `crates/fastframe-theme` |
| `ff-tray` | `crates/fastframe-tray` |
| `ff-dock` | `crates/fastframe-dock` |
| `ff-instance` | `crates/fastframe-instance` |
| `ff-autostart` | `crates/fastframe-autostart` |
| `ff-power` | `crates/fastframe-power` |
| `ff-file` | `crates/fastframe-file` (what `ff-autostart` writes its entry with) |

Changes from upstream: the `fastframe_` prefix is now `ff_`, workspace-inherited
manifest fields are written out, `publish = false`, and example entries whose
files were not copied are gone. Each crate keeps upstream's `LICENSE` and a
header naming where it came from. `clippy.toml` is upstream's, so the copied
tests keep their `unwrap`s.

`chirpy-core` uses `ff-audio` and `ff-update` (which reads `ff-dirs`); the
window uses `ff-log`, `ff-desktop`, `ff-theme`, `ff-tray`, `ff-dock`,
`ff-instance`, `ff-autostart` and `ff-power`. `ff-i18n` was replaced by
`crates/chirpy-l10n`; `chirpy-core` writes files through
`chirpy_core::platform::fs`, and `ff-file` is here only for `ff-autostart`.
The six crates added last were copied by script from the same commit: their
workspace-inherited dependencies are written out at the workspace's versions
with the features each crate asked for, and `[lints] workspace = true` is
replaced by the workspace's lints; the examples were not copied.
`ff-theme` differs more, since it exists to drop the egui dependency (GPUI
cannot resolve with egui in its graph, docs/DECISIONS.md Phase 7):
`egui::Color32` is replaced by the crate's own `Rgba` (8-bit channels, straight
alpha, with `from_rgb`, `from_rgba_unmultiplied`, `to_array` and `BLACK`,
`WHITE`, `RED`), serialised as `{r,g,b,a}` instead of egui's `[r,g,b,a]`;
`transition.rs` (the egui painting that reveals a change of colours) and its
`Transition` and `Reveal` exports are removed, along with the README section on
them; the doc examples and tests use `Rgba`; `serde` is written with its
`derive` feature, which the workspace enabled for it. The palette files, the
catalogue, the shared presets, Omarchy following and the notify watcher are
unchanged.

Fixes worth having upstream go to crmne/fastframe as well.
