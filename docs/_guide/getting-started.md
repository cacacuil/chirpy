---
title: Getting Started
description: Install Chirpy, link your phone, and load chat history.
nav_order: 2
---

## Install

The [Download page](download.md) has installers for macOS and Windows, and
packages for Linux.

Or build from source with a recent stable [Rust](https://rustup.rs):

```sh
git clone https://github.com/cacacuil/chirpy chirpy
cd chirpy
cargo install --path crates/chirpy-gpui
chirpy
```

On Linux, `cargo install` puts the binary on your `PATH` but does not add a
launcher entry. To get one (Chirpy under your application launcher, with its
own icon and no terminal), install a release build instead:

```sh
cargo build --release --locked
packaging/install-user.sh
```

This installs the binary, the icon, and a desktop file under `~/.local` (or
`$PREFIX`) and writes that desktop file's `Exec=` as the quoted full path to the
binary it just installed, so the entry works even when `~/.local/bin` is not on
the session's `PATH`. `install-user.sh` is Linux-only; on macOS and Windows a
source build has no launcher integration.

The build needs a C/C++ toolchain, CMake, and Perl (for the bundled
OpenSSL); `rust-toolchain.toml` pins the Rust version. On Linux it also needs
GPUI's development libraries (xkbcommon, xcb, Wayland, fontconfig, Vulkan),
ALSA, and PipeWire with clang (the PipeWire
output's bindings are generated at build time). libopus and the H.264 decoder
build from source. On Arch Linux:

```sh
sudo pacman -S --needed alsa-lib pipewire clang libxkbcommon libx11 wayland cmake perl
```

On Debian 13, Ubuntu 24.04 or newer:

```sh
sudo apt install build-essential cmake perl clang libclang-dev libasound2-dev libpipewire-0.3-dev libxkbcommon-dev libxkbcommon-x11-dev libxcb1-dev libx11-xcb-dev libwayland-dev libfontconfig-dev libvulkan-dev
```

With Nix, `nix develop` provides the toolchain and every native dependency,
and `nix run .#chirpy` builds and runs it.

The packaged desktop entry is `packaging/applications/chirpy.desktop`;
`packaging/install-user.sh` derives the user copy above from it.

## Link with your phone

On first launch, Chirpy follows your system appearance. Choose another theme
in **Settings > Chats**; Chirpy remembers your choice.

Chirpy links as a companion device, like WhatsApp Web. With no number linked,
the window offers to link one. Later, **Link a number** in the sidebar, in
**Settings** or in the palette (`Ctrl+K`) starts the same flow. You can give
the number a label such as "Personal" or "Work", and choose whether it
notifies you. Then use either tab:

- **QR code**: open WhatsApp on your phone, go to **Settings**, **Linked
  devices**, **Link a device**, and point the phone at the code. The phone's
  camera app also reads the code and opens **Linked devices** in WhatsApp.
- **Phone number**: type your number with its country code and choose **Get a
  code**. On the phone choose **Link with phone number instead**, and type the
  code Chirpy shows.

If you leave the flow before the phone links, Chirpy removes the half-linked
number again.

The link survives restarts. Your phone does not need to stay on the same
network or be online to read messages already stored in Chirpy. WhatsApp
unlinks a companion device whose phone has not been heard from for 14 days, so
the sidebar warns you under the number from the seventh day.

Several numbers can stay linked in one window. The sidebar lists them under
**ACCOUNTS**, each with its own folders (**Chats**, **Groups**, **Archived**,
**Starred**, and **Locked** while you have locked chats). **Inbox** at the top
of the sidebar reads the chats of every number together, newest first, with a
filter per number, and **Mentions** lists the chats where you were mentioned.
Each number keeps its own keys, archive, media, label, colour, and
notification and read-receipt switches (see **Settings > Linked numbers**).
Drag a number in Settings to change its place in the sidebar. `Ctrl+1` to
`Ctrl+9` (Command on macOS) show the chats of the first nine numbers.

A chat always answers from the number that owns it. If you let the composer
offer another number, **Reply as** in the message box names the number, and a
click on it moves to the next one; **Settings > General > Always reply from the number
that owns the chat** removes the choice. While the info panel is open, the
**Reply as** folds to the number's coloured dot to leave room for the
message; point at it to see the number.

## Message history

After linking, the phone sends recent history. The chat list appears within
seconds, and messages can take a few minutes to finish loading. Chirpy stores
new messages in its own archive. When you scroll past the stored history,
Chirpy asks your phone for older messages. The phone must be online. When an
older page arrives, the message you are reading stays where it is, so you can
keep scrolling up from the same spot.

## Try it in your own chat

Use WhatsApp's **Message yourself** chat to try messages, reactions, edits,
voice messages, and attachments privately.
