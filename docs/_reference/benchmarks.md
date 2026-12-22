---
title: Memory and startup measurements
description: How much memory Chirpy uses and how fast it opens, measured, with the method to repeat it.
nav_order: 10
---

Chirpy is meant to be small: one native process, no browser engine. This page
holds what has actually been measured, where, and how, so anyone can check it
or add a row. [Against WhatsApp Web](#against-whatsapp-web) sets them beside
the figures ZapFast published for WhatsApp Web.

MB are decimal (1,000,000 bytes) throughout.

## Results

| Measurement | Chirpy | Where |
|---|---|---|
| Idle memory, linked numbers | **132 MB** | A MacBook Air (Apple silicon), an installed release with the picture fix of 0.1.0-beta.5, `phys_footprint` (181 MB in beta.1) |
| Idle memory, demo with one number | **225 MB** | Linux container without a GPU, PSS, median of three, before 0.1.0-beta.5 (220 MB in beta.2) |
| The same after using the new pages | **237 MB** | Same container, the picture editor, business tools and a chat full of media opened, then idle |
| Memory added by sixteen 3000×2000 photos | **131 MB**, bounded | Same container, 0.1.0-beta.2 (496 MB, never returned, in beta.1) |
| Process start to first window | **234 ms** | Same container, median of ten |

**The Mac figure is the one to read.** It is a real session with linked
numbers on ordinary hardware. The container's figures are dominated by its
software renderer, about 80 MB of the 225 MB, which a machine with a graphics
card does not load.

## Against WhatsApp Web

| Measurement | Chirpy | WhatsApp Web in Chromium |
|---|---:|---:|
| Idle memory | **132 MB** | 1,128 MB |
| Process start to first window | **234 ms** | 528 ms |

WhatsApp Web's figures are from
[ZapFast's benchmark](https://zapfast.rocks/benchmarks/) of 15 September
2026: Chromium 152 with a profile of its own, one WhatsApp Web page and no
extensions, on a Ryzen 5 7500F desktop running Arch Linux, medians of four
runs, memory as PSS summed over Chromium's fourteen processes. ZapFast is the
project Chirpy is forked from, and Chirpy measures the same way
([How we measured](#how-we-measured)).

The two columns come from different machines. Chirpy's memory is the Mac
reading above, and its start time is the Linux container's, a slower machine
than the desktop Chromium ran on. The current reading is about an eighth of
WhatsApp Web's memory, and every earlier one on this page, up to 263 MB
before pictures were bounded, stays under a quarter. WhatsApp's
apps for macOS and Windows have not been measured by either project.

## The runs

**macOS, December 2026.** Chirpy 0.1.0-beta.1, installed from the release,
with linked numbers, idle. One reading with `footprint chirpy`: 181 MB, of
which 83 MB small heap allocations, 49 MB graphics memory, 19 MB large
allocations and 12 MB window surfaces. The highest the session had reached
was 321 MB. This was before 0.1.0-beta.2 stopped photos from accumulating,
so a session that scrolled through many photos grew past it.

**Linux container, 19 and 20 December 2026.** A cloud container with 4 vCPU
(Xeon at 2.3 GHz) and no GPU, drawing with Mesa's software Vulkan (llvmpipe)
under Xvfb, window 1280×800. Release builds, the demo's made-up chats.

| Run | Readings | Median |
|---|---|---|
| Idle, demo, one number (PSS) | 219.7, 220.3, 220.6 MB | 220.3 MB |
| Idle, demo, three numbers (PSS) | 224.4, 225.3, 221.4 MB | 224.4 MB |
| Start to first window | ten runs, 229 to 525 ms (the first, cold) | 234 ms |

**Linux container, 21 December 2026.** The same container and method,
with the picture editor, labels, business tools and the new Settings: 224.9
MB idle with one number and 225.6 MB with three (medians of three). After
scrolling through a chat of stickers, GIFs and videos, opening Business tools
and the catalog, and the picture editor on a tall photo, it settled at 236.6
MB.

**Photos, 20 December 2026.** Same container, the demo with sixteen
3000×2000 pictures pasted and sent into one chat and scrolled through. With
0.1.0-beta.1 they added 496 MB, which stayed after leaving the chat. With
0.1.0-beta.2 they added 131 MB.

0.1.0-beta.2 decodes a picture no larger than 2048 pixels and lets it go
once out of sight for three seconds past a 64 MB budget, so the cost of
photos stops growing with the number scrolled past.

**macOS, 22 December 2026.** An installed release from before 0.1.0-beta.5,
with linked numbers, open for 22 hours. `footprint chirpy`: 263 MB, of which
82 MB graphics memory, 77 MB small heap allocations, 47 MB large allocations
and 42 MB window surfaces; the peak was 281 MB. The large allocations were
eleven decoded photos of 2 to 7 MB, each held a second time as a texture in
the graphics memory: about 94 MB of the total. A photo from WhatsApp is 1600
pixels at most, so the 2048-pixel limit never shrank one, and photos no longer
on screen stayed as long as they fitted the budget.

**After 0.1.0-beta.5.** A chat decodes a picture no larger than 1024 pixels
(3 MB for such a photo, in place of 7 MB); only the full-window preview and
a chat's wallpaper use 2048. A picture larger than a thumbnail is let go 30
seconds after it leaves the screen, whatever the budget, which is now 32 MB.
On Linux the app also keeps glibc returning large freed blocks to the system.
In the container (a debug build, the demo with one 1600×1200 photo): opening
the chat and scrolling through it ended at 251 MB where it had ended at 273
MB, the photo in the preview added 19 MB, and 41 seconds after leaving the
chat 15 MB of that was back. Not measured on macOS yet.

**macOS, 22 December 2026, after the picture fix.** The same Mac, an
installed release with the fix (0.1.0-beta.5 or beta.6), with linked numbers.
`footprint chirpy`: 132 MB, of which 79 MB small heap allocations, 27 MB
graphics memory, 10 MB window surfaces and 2 MB large allocations; the peak
was 300 MB. Against the reading before the fix, the large allocations fell
from 47 MB to 2 MB and the graphics memory from 82 MB to 27 MB: the decoded
photos and their textures are no longer held. One reading, and how long the
app had been open is not recorded.

## How we measured

- **Memory** is resident memory of every process the app runs, summed. On
  macOS that is `phys_footprint` as `footprint` reports it, the figure
  Activity Monitor shows as Memory. On Linux it is `Pss` from
  `/proc/PID/smaps_rollup`, which counts a page shared by several processes
  once, split between them.
- **Idle** means the chat list on screen, a chat open, nothing typed, for at
  least ten seconds before reading (sixty in the Linux runs).
- **Start to first window** uses `chirpy --demo --startup-time`, which prints
  the time from the start of `main` to the frame after the first, so the
  window has already shown its contents.

The exact commands, and every earlier reading, are in
[BENCHMARKS.md](https://github.com/cacacuil/chirpy/blob/main/docs/BENCHMARKS.md)
in the repository.

## What the numbers cover

- **Few machines.** One Mac and one Linux container. Windows has not
  been measured, and the Mac figure is a single reading, not a median.
- **The comparison crosses machines.** WhatsApp Web was measured by ZapFast
  on its machine, Chirpy by us on ours. A run of both on one machine with one
  account, and of WhatsApp's apps for macOS and Windows, would be better;
  [Measure it yourself](#measure-it-yourself) does it.
- **Memory changes with use.** More numbers, longer history and more pictures
  on screen cost more; the figures are a snapshot of one session each.
- **Resident memory only.** Memory the graphics card holds on its own, and the
  system's and compositor's share, are not counted separately.

The readings hold only counts and timings: no messages, names, numbers or
screenshots of chats.

## Measure it yourself

`scripts/idle-memory.sh` in the repository takes five readings a second apart
of one app and everything it started, and prints their median. It works on
macOS and Linux, and reads only memory figures.

```sh
scripts/idle-memory.sh LABEL PATTERN
```

To compare Chirpy with WhatsApp on a Mac, link the same account to each,
quit the others, and for each in turn open it, show the chat list with one
chat open, wait ten seconds, and run:

```sh
# Chirpy
scripts/idle-memory.sh Chirpy Chirpy.app
# WhatsApp for Mac
scripts/idle-memory.sh WhatsApp WhatsApp.app
# WhatsApp Web, in a Chrome profile of its own so other tabs are not counted
open -na "Google Chrome" --args --user-data-dir="$HOME/.cache/chirpy-bench-chrome" --app=https://web.whatsapp.com
scripts/idle-memory.sh "WhatsApp Web" chirpy-bench-chrome
```

Run each three times, alternating the order, and send the medians with the
Mac's model and macOS version in an issue; they will be added here.
