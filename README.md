<p align="center">
  <img src="docs/assets/images/logo.svg" alt="Chirpy logo" width="88" height="88">
</p>

<h1 align="center">Chirpy</h1>

<p align="center"><strong>All your WhatsApp numbers. One fast, native window.</strong><br>
An open-source desktop client written in Rust, for macOS, Windows and Linux.</p>

<p align="center">
  <a href="https://github.com/cacacuil/chirpy/releases"><strong>Download</strong></a> ·
  <a href="docs/_guide/getting-started.md">Getting started</a> ·
  <a href="docs/_guide/using-chirpy.md">User guide</a> ·
  <a href="docs/_reference/benchmarks.md">Benchmarks</a> ·
  <a href="CONTRIBUTING.md">Contribute</a>
</p>

> **Unofficial client.** Chirpy is not affiliated with, endorsed by or
> connected to WhatsApp or Meta. Using an unofficial client may break
> WhatsApp's terms of service and can get a number banned. **Test with a
> burner number**, never your personal or business number.

## Why Chirpy

WhatsApp's desktop apps are web pages in a wrapper, one number per window.
Chirpy has no browser engine. It links to your phone as a companion device,
keeps an encrypted archive on your computer, and puts every number you use in
one window.

- **Several numbers, one inbox.** Each number has its own colour and name in
  the sidebar (WhatsApp's name, or one you give it), a unified inbox shows
  them all, and a number can be hidden for privacy.
- **Replies never go out from the wrong number.** A chat answers from the
  number that owns it; switching sender is explicit and visible.
- **Keyboard first.** `Ctrl+K` (`⌘K` on macOS) finds any chat, contact or
  message across every number.
- **Light.** 181 MB idle with linked numbers on a MacBook Air, and photos no
  longer pile up in memory. See [the measurements](docs/_reference/benchmarks.md).

## Status

**Beta.** The native GPUI window is complete and replaces ZapFast's; the
latest release is
[0.1.0-beta.2](https://github.com/cacacuil/chirpy/releases/tag/v0.1.0-beta.2).
Expect rough edges, and use a burner number.

What works: chats, replies, edits, reactions, forwards, media, stickers,
GIFs, polls, voice messages, status updates, 1:1 voice and video calls
(group calls as an experiment), labels, mentions, search, notifications and
a tray icon, an encrypted local archive (key in the OS keyring), export, app
lock and locked chats. What does not yet:
[current limitations](docs/_guide/what-is-chirpy.md#what-it-does-not-do-yet).

## Install

Download the latest build from
[Releases](https://github.com/cacacuil/chirpy/releases):

| Platform | File |
|---|---|
| macOS (Apple silicon and Intel) | `chirpy-vX.Y.Z-macos-universal.dmg` |
| Windows x64 | `chirpy-vX.Y.Z-x86_64-pc-windows-msvc.msi` (installer) or `.zip` (portable) |
| Windows on Arm | `chirpy-vX.Y.Z-aarch64-pc-windows-msvc.msi` or `.zip` |
| Linux | `.deb`, `.rpm`, AppImage, Flatpak or a tarball, for `x86_64` and `aarch64` |

Builds are not code-signed yet:

- **macOS:** drag Chirpy to Applications, then right-click it and choose
  **Open** the first time (or run `xattr -dr com.apple.quarantine /Applications/Chirpy.app`).
- **Windows:** if SmartScreen stops the installer, choose **More info** →
  **Run anyway**.

Update checks are off by default. Chirpy makes no network request of its own
beyond WhatsApp's servers, link previews you allow and media you open.

## Link your phone

1. Open Chirpy. It shows a QR code.
2. On your phone, open WhatsApp → **Settings** → **Linked devices** →
   **Link a device**, and scan the code. Or click **Link with phone number**
   and enter the eight-character code on your phone.
3. Recent chats arrive from the phone. Older messages follow as you scroll.

WhatsApp unlinks companion devices when the phone has been offline for about
14 days. Open WhatsApp on the phone now and then.

## Build from source

Rust 1.100.1 (pinned in `rust-toolchain.toml`). On Debian or Ubuntu first install:

```sh
sudo apt-get install -y libxkbcommon-dev libxkbcommon-x11-dev libxcb1-dev libwayland-dev libfontconfig-dev libvulkan-dev libasound2-dev libpipewire-0.3-dev clang libclang-dev cmake perl
```

Then:

```sh
cargo run --release
```

To try the interface without a WhatsApp account, with synthetic data only:

```sh
cargo run -- --demo
```

The code is a workspace: `crates/chirpy-core` holds the link, the archive and
the domain, with no interface toolkit; `crates/chirpy-gpui` is the window,
built with GPUI, and its binary is `chirpy`. See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).

## Roadmap

| Phase | What |
|---|---|
| 0 | Fork and rebrand ✅ |
| 1 · 1b | Extract a UI-free `chirpy-core` crate behind the `Command`/`Event` boundary ✅ |
| 2 | Multi-account runtime and a protocol seam (`WaClient`) ✅ |
| 3 · 4 · 5 | GPUI app shell, linking and managing numbers, chats and conversation ✅ |
| 6 | Unified inbox, mentions, labels, search, ⌘K command palette ✅ |
| 7 · 8 | Media, notifications, tray, calls; the egui app is removed ✅ |
| 9 | Polish, accessibility, packages for all three systems (code signing pending) |
| 10 | Following ZapFast and whatsapp-rust upstream (ongoing) |

Chirpy will never ship bots, a message-sending API, scripting, telemetry or
a server of its own.

## Derived from ZapFast

Chirpy is a hard fork of [ZapFast](https://github.com/crmne/zapfast) by
Carmine Paolino (MIT), taken at tag `v0.22.1`, commit
[`88786e7`](https://github.com/crmne/zapfast/commit/88786e7fb1038f4ac7b9286ac9850611cefb83ff).
Upstream history is kept, and bug fixes are cherry-picked by hand; see
[docs/UPSTREAM.md](docs/UPSTREAM.md). Issue numbers such as `#1087` in code
comments from before the fork refer to the ZapFast tracker.

It builds on [whatsapp-rust](https://github.com/oxidezap/whatsapp-rust),
[GPUI](https://github.com/zed-industries/gpui) and
[GPUI Kit](https://github.com/longbridge/gpui-kit) (Apache-2.0),
[fastframe](https://github.com/crmne/fastframe),
[Lucide](https://lucide.dev) icons (ISC) and [Pidgin](https://pidgin.im)'s
notification sounds (GPL-2.0, see `assets/sounds/`). See
[THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).

WhatsApp is a trademark of WhatsApp LLC.

## License

[MIT](LICENSE). The original ZapFast copyright notice is kept.
