---
title: What is Chirpy?
description: Why Chirpy exists, what it supports, and its current limitations.
nav_order: 0
seo:
  title: What is Chirpy? An Open-Source WhatsApp Client
---

## Why Chirpy

WhatsApp has no official Linux app, and its Windows and Mac apps are web
pages in a wrapper. Chirpy is an unofficial, native desktop client for
WhatsApp, written in Rust with [GPUI](https://github.com/zed-industries/gpui) and
[fastframe](https://fastframe.dev), the framework behind a family of native
desktop apps. It connects through
[whatsapp-rust](https://github.com/oxidezap/whatsapp-rust). Chirpy is a
single binary with no browser engine. Its window has a sidebar for your
numbers and folders, a chat list, and the open chat with an optional info panel.

## What it does

- **Stores your chats.** Chirpy links as a companion device and stores
  messages in an encrypted SQLite file per number. History remains after
  restart, and older messages are fetched from your phone as you scroll.
- **Sends common message types.** Send text, replies, edits, reactions,
  forwards, pictures, files, stickers, GIFs, polls, locations, and recorded
  voice messages. You can add a caption to a picture or file.
- **Makes calls.** Place and answer one-to-one voice and video calls, with
  mute, camera and a choice of microphone, speaker and camera, and see every
  call in its chat and on the Calls page. Group calls are an experiment and
  are off until you turn them on in Settings.
  [Calls](using-chirpy.md#calls).
- **Plays media in the chat.** Voice messages, videos, round video messages,
  GIFs and animated stickers play in place. H.264 videos in MP4 files play
  after downloading to the local cache; other formats open in your system
  player. [Download limits and playback controls](using-chirpy.md#videos-and-photos).
- **Uses interactive messages.** Business templates show their text, images,
  and options. Reply buttons and simple lists send the selected response with
  a quote, web links open in your browser, and copy-code buttons use the clipboard. [See examples and limitations](using-chirpy.md#interactive-messages).
- **Posts and reads status updates.** The Updates page shows the stories your
  contacts post for 24 hours and posts yours as text or a picture.
- **Keeps several numbers.** Link more than one WhatsApp number and read them
  together in one inbox, or one number at a time.
- **Keeps chats private on this computer.** The archive is encrypted with a
  key in your OS keyring, locked chats stay hidden behind a local code, and an
  optional app lock hides the whole window behind a password.
- **Runs in the background.** Notifications open the chat at the message they
  announced, and the tray or menu-bar icon and the app icon show the unread
  count. Closing the window keeps Chirpy running where the desktop shows a
  tray icon.

## What it does not do yet

These are current implementation limits, not permanent product exclusions.
Feature requests can be discussed within the project's
[product boundaries](https://github.com/cacacuil/chirpy/blob/main/CONTRIBUTING.md#before-opening-an-issue).
Chirpy does not currently support:

- Creating call links and screen sharing, creating new communities, and
  publishing to channels. Group calls work as an experiment (see the guide).
- Selecting text across several messages with the mouse. Copy one message's
  text from its menu, or select messages and copy them together.
- Turning a picture into a sticker, sending a picture as view-once, or
  choosing a skin tone for an emoji.
- Playing videos outside the supported H.264 MP4 format in the app; they open
  in your system player. Attachments over 64 MiB download only when you click
  them, never automatically.
- Interactive forms, payments, shopping flows, or carousel selections. Use these in WhatsApp Web or on your phone. Embedded
  videos, documents, and templates without readable text
  also need another client.
- A setting for the interface language or zoom: Chirpy follows the system
  language.

When reporting [an issue](https://github.com/cacacuil/chirpy/issues), include
what happened, what you expected, and when it happened. This helps match the
problem to the log in the state directory.

## Account safety

Chirpy is an **unofficial** client. Using it may be against WhatsApp's terms
of service. It uses WhatsApp's companion-device protocol, sends normal
receipts, and does not automate or send messages in bulk. WhatsApp may still
restrict accounts that use unofficial clients. Use an official client if you
cannot accept that risk.

## Prior art

Chirpy connects through
[whatsapp-rust](https://github.com/oxidezap/whatsapp-rust), which grew out
of the [whatsmeow](https://github.com/tulir/whatsmeow) lineage. WhatsApp
Web defines the companion-device model. Chirpy is a sibling of
[Spotifast](https://spotifast.rocks), a native client for Spotify. Both are
built on [fastframe](https://fastframe.dev); Chirpy's window is drawn with
[GPUI](https://github.com/zed-industries/gpui).

Chirpy is an independent project, not affiliated with or endorsed by
WhatsApp LLC or Meta. WhatsApp is a trademark of WhatsApp LLC.
