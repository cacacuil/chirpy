# Benchmarks

Measurements of the GPUI window (`chirpy-gpui`), with the method used, so
anyone can repeat them. Newest first within each section. Every number
names the machine it came from. Numbers from different machines are not
comparable.

## Time to the first window

**Target:** under 300 ms on a mid-range machine (Phase 3).

**Method.** Build a release binary, then run it ten times with
`--startup-time`. That prints the microseconds from the start of `main` to
the start of the frame after the first. The second frame starts only once
the first has been presented, so the figure is an upper bound on the time
until the window shows its contents. The run uses `--demo`, so no archive is
opened. Real accounts open their archives and link on threads of their own,
which never block the window's thread.

```sh
cd crates/chirpy-gpui
cargo build --release
for i in $(seq 10); do target/release/chirpy-gpui --demo --startup-time; done
```

| Date | Machine | Renderer | Median | Range | Notes |
|---|---|---|---|---|---|
| 2026-12-19 | Cloud container, 4 vCPU Xeon @ 2.3 GHz, no GPU | llvmpipe (Mesa software Vulkan) under Xvfb, 1280×800 | **234 ms** | 229 to 525 ms | The first, cold run (fonts and shaders not cached) took 525 ms; the other nine stayed between 229 and 244 ms |

So far this has only been measured on a CPU-rendered virtual display, which
is a worse case than a mid-range laptop with a GPU. Next, measure on macOS
and Windows hardware and add rows here.

## Scrolling a long chat

**Target:** a chat of 10,000 messages scrolls at 60 fps or better (Phase 5).

**Method.** Build a release binary and run it with `--demo-long`, which gives
the demo's "Noor Haddad" chat 10,000 messages in pages of 200 (as the
archive pages them), and `--frame-times`, which notes when each frame renders
and prints, on quit, the gaps between frames that followed one another
(closer than 100 ms, so idle time is not counted as a slow frame). Open the
chat, scroll with the wheel as fast as events can be sent until the first
message shows (every page is loaded on the way), then quit with Ctrl+Q.

```sh
cd crates/chirpy-gpui
cargo build --release
target/release/chirpy-gpui --demo-long --frame-times
# open Noor Haddad, scroll to the top (here: xdotool click --repeat 15000 --delay 2 4),
# scroll back down a while, Ctrl+Q
```

| Date | Machine | Renderer | Frames | Median gap | p95 gap | Longest | Notes |
|---|---|---|---|---|---|---|---|
| 2026-12-19 | Cloud container, 4 vCPU Xeon @ 2.3 GHz, no GPU | llvmpipe under Xvfb, 1280×800 | 2,676 | **16.0 ms** | **16.0 ms** | 76.2 ms | All 50 pages loaded on the way to message #0. The few long frames are the ones that took in a new page of 200 rows |

16.0 ms is the window's 60 Hz pacing on this display, so the list kept up the
whole way and the measure cannot show more than 60 fps here. A shorter run
(649 frames, scrolling 700 messages up and back) gave the same median and
p95 with an 80.2 ms longest frame.

## Searching the archive

**Target:** under 100 ms on a 100,000-message archive (Phase 6).

`archive::search_index::tests::search_index_bench` (ignored) fills an
in-memory archive with 100,000 synthetic messages across 50 chats, eight
common words each, and a rare word in five of them, then searches it as the
inbox does (200 hits at most, newest first). The messages are generated
text, never a real archive.

```sh
cargo test -p chirpy-core --lib search_index_bench -- --ignored --nocapture
```

| Date | Machine | Build | Rare word (5 hits) | Accented needle | Word in nearly every message (200 of ~100k) | Two letters (index scan) |
|---|---|---|---|---|---|---|
| 2026-12-19 | Cloud container, 4 vCPU Xeon @ 2.3 GHz | debug (SQLite unoptimised) | **0.6 ms** | 0.3 ms | **64 ms** | 39 ms |

Before the index the same search read every row's JSON: 213 ms for the
common word with the index used only to narrow, more without it. The
release build was not measured here (the container's disk could not hold
a second target); it can only be faster.

## Memory at idle

**Target:** at most 250 MB with one linked number and at most 400 MB with
three, measured as PSS (Phase 7).

**Method.** Build a release binary. Start it with fresh config and cache
folders, wait six seconds, open a chat through the palette (demo runs only),
leave it idle for 60 seconds, then read `Pss`, `Pss_Anon` and `Rss` from
`/proc/<pid>/smaps_rollup`. PSS counts each shared page once, split among
the processes that map it, so shared libraries are not counted in full.
Three runs each. The script used:

```sh
# measure.sh LABEL ARGS...
BIN=target/gpui/release/chirpy-gpui
XDG_CONFIG_HOME=$cfg XDG_CACHE_HOME=$cache $BIN "$@" &
pid=$!
sleep 6
xdotool key ctrl+k; xdotool type Mara; xdotool key Return; sleep 2; xdotool key Escape  # demo runs
sleep 60
grep -E '^(Pss|Pss_Anon|Rss):' /proc/$pid/smaps_rollup
kill $pid
```

Two kinds of run:

- **Demo** (`--demo`, and `--demo-numbers 1` for one number): the window,
  the store and the demo's synthetic chats, with no engine. It shows what
  the window costs.
- **Live, not linked.** A roster of one or three numbers that were never
  linked (`config/roster.json` seeded by hand). Each starts its real
  engine: the SQLCipher archive opened with a key from the OS keyring (a
  password-less test keyring from gnome-keyring, inside `dbus-run-session`)
  and whatsapp-rust trying to connect. This container's network refuses
  WhatsApp's servers, so the engines retry and never link. It shows what an
  engine costs before any history arrives.

| Date | Machine | Renderer | Run | PSS (3 runs) | Of which anonymous | RSS | Threads |
|---|---|---|---|---|---|---|---|
| 2026-12-19 | Cloud container, 4 vCPU Xeon @ 2.3 GHz, no GPU | llvmpipe under Xvfb, 1280×800 | Demo, 1 number | **218.8, 218.8, 219.2 MB** | 68.6 MB | 222 MB | 36 |
| 2026-12-19 | same | same | Demo, 3 numbers | **224.5, 222.2, 223.8 MB** | 72.3 MB | 227 MB | 36 |
| 2026-12-19 | same | same | Live, 1 number, not linked | **226.0, 226.6, 225.9 MB** | 65.7 MB | 230 MB | 45 |
| 2026-12-19 | same | same | Live, 3 numbers, not linked | **232.1, 233.4, 232.6 MB** | 71.5 MB | 236 MB | 51 |

Where the demo's 3-number PSS goes, from `/proc/<pid>/smaps` grouped by
mapping: libLLVM 54.5 MB, the Chirpy binary 44.2 MB, the heap 36.7 MB,
GPU-shared memory (`memfd`) 13.9 MB, Mesa's gallium 9.0 MB and lavapipe
7.3 MB, and about 12 MB more of Vulkan drivers for hardware this machine
does not have. **About 80 MB of the total is the software renderer.** A
machine with a GPU maps its own driver instead, which may cost more or less;
that has not been measured.

**What this does and does not show.** Every run stays under both targets,
and each engine adds only about 3 MB before it has history. But no run had
a linked number with a real archive: a linked number keeps its chat list,
avatars and the open chat's pictures in memory and syncs history after
linking. **The AC itself is therefore not yet measured.** That needs burner
numbers linked on a machine that can reach WhatsApp; the method above
applies unchanged, without the palette step if no chat named Mara exists.
