# Developing with the demo

`chirpy --demo` opens the window on made-up numbers, chats, calls and status
updates, with no network and no linked account. It is for development,
screenshots and measurements. `AGENTS.md` describes the architecture and the
rules for changes; `CONTRIBUTING.md` lists the checks.

```sh
cargo run -- --demo                    # three made-up numbers, no connection
cargo run -- --demo --demo-numbers 1   # only the first of them
cargo run -- --demo-long               # one chat holds ten thousand messages
cargo run -- --demo --startup-time     # print the time to the first frame, then quit
cargo run -- --demo-long --frame-times # print the gaps between frames on quit
```

The demo is part of every build (the `demo` feature, on by default, adds its
simulated microphone and camera). It does not open your linked numbers, read
an archive or connect to WhatsApp, and it runs beside a real Chirpy: it takes
no part in the single-instance check, its calls and videos are silent, and it
does not remember where its window was. It does read and write the window's preferences
(`window.json`: the palette, the sidebar, the locks), so use a throwaway home
when that matters:

```sh
HOME=$(mktemp -d) cargo run -- --demo
```

To include a default GIPHY key for GIF search, set it at build time. A key
pasted into the GIF tab overrides it:

```sh
CHIRPY_GIPHY_KEY=your-key cargo build --release
```

CI checks the lockfile with `cargo deny` (RustSec advisories, licenses,
sources).

## Screenshots and recordings

Capture only the demo, never real chats. The egui window's scripted tour and
its `--demo-page`, `--demo-shot` and `--demo-hover` flags went with that
window; the GPUI demo is driven by hand or from the display.

On Linux without a screen, a virtual display works (software rendering, so
it is slow and animations are not smooth):

```sh
Xvfb :99 -screen 0 1600x1000x24 &
DISPLAY=:99 HOME=$(mktemp -d) target/debug/chirpy --demo &
DISPLAY=:99 xdotool key ctrl+comma            # for example: open Settings
DISPLAY=:99 import -window root settings.png  # ImageMagick
```

A bare X server has no window manager, so GPUI treats the window as inactive:
animated stickers and GIFs hold their first frame and nothing is marked read.
Run a window manager on the virtual display, or capture on a real desktop,
when the picture needs motion or focus.

Screenshots made for a review go in the pull request, never the repository;
release pictures are uploaded as assets of the GitHub release (AGENTS.md).
