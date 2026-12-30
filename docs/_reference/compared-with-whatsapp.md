---
title: Chirpy and WhatsApp, feature by feature
description: Every WhatsApp feature beside what Chirpy does with it, and what Chirpy adds.
nav_order: 11
---

The left column is what WhatsApp offers. The right says what Chirpy does with
it today, on `main`. WhatsApp keeps changing, and so does Chirpy; this page
was last checked in December 2026.

✅ works · 🟡 partly · ❌ not yet · 🚫 never, by design

Of the 78 WhatsApp features listed here, Chirpy does **71** in full and **3** in part. 2 are not there yet, and 2 it will never do, because they send messages without a person.

## What Chirpy adds

| | WhatsApp on a computer | Chirpy |
|---|---|---|
| Numbers in one window | One | As many as you link, in one inbox |
| Replying from the right number | One number, so no question | The chat's own number, named in the composer; switching is explicit |
| Jump to anything | Search in one account | `Ctrl+K` / `⌘K` across every number |
| Your messages on disk | In the browser's or app's storage | An archive encrypted with SQLCipher, its key in the system keyring |
| Memory, idle | 1,128 MB as WhatsApp Web | 132 MB |
| Linux | No app, the website only | Native packages for x86_64 and Arm |
| Look | Light and dark | Light, dark, twelve palettes, your own themes, a colour and a wallpaper per number |
| Export a chat | On the phone | From the desktop, to a file you keep |
| Telemetry | Meta's | None, and no server of ours |

Memory figures and their method are in
[the measurements](benchmarks.md).

## Linking and your account

| WhatsApp | Chirpy | |
|---|:-:|---|
| Link a computer with a QR code | ✅ | |
| Link with a phone number and a code | ✅ | |
| Your name, about and photo | ✅ | |
| Privacy: last seen, read receipts, who may add you to groups | ✅ | Synced with the phone |
| Block and unblock | ✅ | |
| Proxy | ✅ | SOCKS or HTTP, for every number |

## Chat list

| WhatsApp | Chirpy | |
|---|:-:|---|
| Pin, archive, mute, mark unread | ✅ | |
| Favourites | ✅ | Synced with the phone, in the phone's order |
| Unread filter | ✅ | Plus a Mentions filter |
| Search chats, contacts and messages | ✅ | A local index, across every number |
| New chat with a contact | ✅ | |
| New chat with a number not saved | ✅ | Also from a `wa.me` link |
| Delete or clear a chat | ✅ | Synced with the phone |
| Chat lock | ✅ | |
| Starred messages | ✅ | |
| Broadcast lists | 🚫 | Bulk sending is out, for the safety of your number |

## Messages

| WhatsApp | Chirpy | |
|---|:-:|---|
| Text formatting | ✅ | |
| Reply and forward | ✅ | |
| Edit | ✅ | |
| Delete for me, delete for everyone | ✅ | |
| Reactions | ✅ | |
| Mentions, including everyone | ✅ | |
| Pin a message | ✅ | |
| Message info: delivered and read, per person | ✅ | |
| Disappearing messages | ✅ | |
| Link previews | ✅ | Made here for what you send; the sender's picture for what you receive |
| Emoji, with skin tones | ✅ | |
| Polls: create, vote, see who voted | ✅ | |
| Contact cards | ✅ | View and save |
| Send a location | ✅ | A pin, read from a map link or coordinates |
| Live location | ✅ | Shown with its last position; sharing one starts on a phone, as with WhatsApp's own desktop apps |
| Select several messages: copy, forward, delete | ✅ | |
| Drafts | ✅ | Kept per chat |

## Photos, videos, voice

| WhatsApp | Chirpy | |
|---|:-:|---|
| Send photos, videos and files | ✅ | Picker, drag and drop, paste, caption |
| Albums | ✅ | |
| Edit a picture before sending | ✅ | Draw, write, add emoji and stickers |
| Photo viewer | ✅ | With Copy image |
| Videos that play in the chat | ✅ | At 1x, 1.5x or 2x. Formats other than H.264 MP4 open in the system player |
| GIFs: search, send, play | ✅ | |
| Stickers: send, packs, favourites | ✅ | Favourites synced with the phone |
| Make your own stickers | ✅ | From a picture, a GIF or a video |
| Voice messages: record, play, speed | ✅ | |
| Round video messages | ✅ | Played in their circle, and recorded from your camera |
| View once | ✅ | Send a photo to be seen once; one you receive opens on the phone |
| Shared media of a chat | ✅ | |

## Groups, communities, channels

| WhatsApp | Chirpy | |
|---|:-:|---|
| Create a group | ✅ | |
| Group name, photo, description, permissions | ✅ | |
| Add, remove, promote and demote members | ✅ | |
| Invite link: share, reset, join | ✅ | |
| Leave a group | ✅ | |
| Communities | ✅ | Browse, join their groups, create one, and add groups to yours |
| Channels | 🟡 | Follow, read, create and post text; pictures in a post are not there yet |

## Calls and status

| WhatsApp | Chirpy | |
|---|:-:|---|
| Voice and video calls, one to one | ✅ | With echo cancellation |
| Turn a voice call into video | ✅ | |
| Group calls | 🟡 | An experiment: audio works, video can stutter |
| Call links | ✅ | Create one for a voice or video call, and join one from a message |
| Screen sharing | ✅ | The screen you choose, in a video call (on Linux, in an X11 session) |
| Call history | ✅ | In the chat and on the Calls page |
| View status updates | ✅ | |
| Post a status | ✅ | To the audience your phone's privacy names |

## For business numbers

| WhatsApp Business | Chirpy | |
|---|:-:|---|
| A business's profile | ✅ | Theirs and your own |
| Labels | ✅ | Create, assign, filter; synced with the phone |
| Quick replies | ✅ | |
| Reply buttons and lists in a message | ✅ | |
| Catalog | ✅ | Your own, to read |
| Forms, shopping flows, carts, payments | ❌ | |
| Greeting and away messages | 🚫 | Automatic replies are out, for the safety of your number |
| Meta AI | ❌ | Not planned |

## The app

| WhatsApp | Chirpy | |
|---|:-:|---|
| End-to-end encryption | ✅ | WhatsApp's own, through the whatsapp-rust library |
| Notifications | ✅ | They name the number; a click opens the message |
| Unread badge | ✅ | Dock, taskbar and tray |
| App lock | ✅ | Password and idle lock |
| Light and dark | ✅ | |
| Chat wallpaper | ✅ | Per number |
| Languages | ✅ | Sixteen |
| Keyboard shortcuts | ✅ | |
| Start at login | ✅ | |
| Automatic updates | 🟡 | A check you turn on. Releases are signed from 0.1.0-beta.9, and a copy from then on installs the next one from inside the app |

What is missing in more words:
[current limitations](../_guide/what-is-chirpy.md#what-it-does-not-do-yet).
