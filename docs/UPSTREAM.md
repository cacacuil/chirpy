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

## Tracking (monthly)

```sh
git fetch upstream
git log --oneline 88786e7..upstream/main -- src/backend* src/archive* src/model.rs src/calls.rs src/call_audio Cargo.toml
```

Cherry-pick bug fixes by hand (backend, archive, protocol, calls). Never
merge upstream wholesale: the interface is being replaced, and names,
identifiers and data folders differ. Record every pick below.

## Cherry-picks

| Date | Upstream commit | Chirpy commit | What |
|---|---|---|---|
| | | | |
