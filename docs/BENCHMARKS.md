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

## Memory at idle

**Target:** at most 250 MB with one linked number and at most 400 MB with three, measured as
PSS (Phase 7). Not measured yet: it needs linked burner numbers and the
real conversation view.
