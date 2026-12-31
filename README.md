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
  <a href="docs/_reference/compared-with-whatsapp.md">Compared with WhatsApp</a> ·
  <a href="CONTRIBUTING.md">Contribute</a>
</p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/assets/images/chirpy-dark.png">
    <img src="docs/assets/images/chirpy-light.png" alt="Chirpy with three numbers in one inbox and a group chat open" width="880">
  </picture>
  <br><sub>The built-in demo. Every name, number and message in it is made up.</sub>
</p>

> **Unofficial client.** Chirpy is not affiliated with, endorsed by or
> connected to WhatsApp or Meta. Using an unofficial client may break
> WhatsApp's terms of service and can get a number banned. **Test with a
> burner number**, never your personal or business number.

## Three numbers, one window

You have a personal number, a work number, maybe a shop. Today that means
three browser profiles, or a phone in each hand. And one day, a reply to a
customer sent from your private number.

Chirpy puts every number in one window. One inbox, newest first, each chat
marked with the colour of the number it belongs to. A chat always answers from
the number that owns it, and the composer names that number before you type a
word.

There is no browser inside. It is Rust from the protocol to the pixels, so it
opens before you finish reaching for the mouse and stays out of the way of
everything else you run.

## The numbers

About an eighth of the memory of WhatsApp Web, and a window on screen in half
the time.

| | Chirpy | WhatsApp Web in Chromium |
|---|---:|---:|
| Memory, idle | **132 MB** | 1,128 MB |
| Launch to first window | **234 ms** | 528 ms |

And the rest: a **23 MB** installer on Windows (59 MB on macOS, Apple silicon
and Intel in one file), **1,600+** automated tests run on every change,
**16** languages, and **zero** browser engines, telemetry, accounts to create
or servers of ours.

<sub>[How these were measured](docs/_reference/benchmarks.md).</sub>

## What you get

**Every number at once**

- A unified inbox across numbers, a folder for each, and for every number
  its own colour and a name you can change. Hide a number when someone is
  looking over your shoulder.
- `Ctrl+K` (`⌘K` on macOS) jumps to any chat, contact or message in any
  number. Search reads a local index, never a server.
- A notification says which number it is for, and a click opens that chat.
- Replies never go out from the wrong number. Switching sender is a choice
  you make and can see.

**Everything a chat needs**

- Replies, edits, reactions, forwards, mentions and polls.
- Photos, videos that play inside the message, GIFs, stickers and voice
  messages at 1x, 1.5x or 2x, with each chat remembering its speed.
- Starred messages in one list, across every number. Select a few words of a
  message and copy just those. One click takes you back to the newest
  message.
- A picture editor before you send: draw, write, add emoji and stickers. A
  sticker maker for your own packs, moving stickers from a video included.
- Save the files of several messages into one folder, and watch a large file
  go out with a way to stop it.
- Status updates, channels and communities.
- Voice and video calls with echo cancellation, one to one. Group calls work
  as an experiment.
- For business numbers: your business profile, labels and quick replies.

**Yours, on your disk**

- The archive is encrypted with SQLCipher, and its key lives in the system
  keyring. Each number has its own archive and its own key.
- Nothing is sent anywhere but WhatsApp's servers, link previews you allow
  and media you open. Update checks are off until you turn them on.
- An app lock, locked chats, and chat export to a file you keep.
- A SOCKS or HTTP proxy, if you need one.

**At home on your system**

- macOS, Windows and Linux, on Intel and Arm.
- Light, dark or following the system, twelve palettes included, and themes
  of your own as small JSON files. A wallpaper per number.
- A tray icon, start at login, zoom from the keyboard.
- It updates itself. Turn the check on and Chirpy downloads the next
  version, verifies it against its own signature, and installs it on restart.

Every WhatsApp feature beside what Chirpy does with it:
[Chirpy and WhatsApp, feature by feature](docs/_reference/compared-with-whatsapp.md).

## What it will never do

No bots. No API. No scripting, no scheduled or bulk messages, no automatic
replies. Chirpy is for a person reading and writing their own chats by hand.
WhatsApp bans numbers for automation, and a feature that risks every user's
number is not a feature.

## Where it stands

**Beta.** The latest release is
[0.1.0-beta.10](https://github.com/cacacuil/chirpy/releases/tag/v0.1.0-beta.10).
Expect rough edges, and use a burner number.

Still on the way: a business number's own catalog on every account and
pictures in channel posts. The list is in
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

Update checks are off by default. Turn them on in **Settings** and Chirpy
installs each new version itself; you download a build by hand only once.
Chirpy makes no network request of its own beyond WhatsApp's servers, link
previews you allow and media you open.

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
sudo apt-get install -y libxkbcommon-dev libxkbcommon-x11-dev libxcb1-dev libx11-xcb-dev libwayland-dev libfontconfig-dev libvulkan-dev libasound2-dev libpipewire-0.3-dev clang libclang-dev cmake perl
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
