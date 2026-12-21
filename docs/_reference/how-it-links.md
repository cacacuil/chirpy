---
title: How it links
description: How Chirpy links, when it needs the phone, and what it stores locally.
nav_order: 1
---

## A companion device

Chirpy registers as a linked device through
[whatsapp-rust](https://github.com/oxidezap/whatsapp-rust). Messages are
end-to-end encrypted for each device. Pair with a QR code or phone-number
code. Chirpy appears under **Linked devices** on the phone, where you can
unlink it at any time.

WhatsApp answers a limited number of QR codes on one connection and then ends
it. Chirpy opens a fresh connection for a new set, so the linking screen keeps
showing a current code until you scan it.

Each linked device can have one connection. Two clients using the same device
keys will disconnect each other. A second Chirpy launch reopens the existing
window instead of starting another instance.

**Development builds:** when WhatsApp identifies a contact previously known
by a private id, Chirpy merges that chat into the contact's phone-number
chat. Messages keep their stars, pins, and motion-photo clips. Newer star and pin
changes take precedence, including removing a star or pin.

## What the phone is for

- **History.** WhatsApp replays only recent history to a fresh device.
  Chirpy archives new messages and asks the phone for older messages when
  you scroll past the archive. The phone must be online for these requests
  and to re-upload expired attachments.
- **Other features.** Sending, receiving, receipts, and presence go through
  WhatsApp's servers directly; the phone can be offline for all of it.

## What stays local

The message archive, media, and session keys stay on your computer.
[Settings & Files](settings-and-files.md) lists their paths. Chirpy connects
to WhatsApp's servers, GIPHY for the GIF picker and search, and Signal's sticker
CDN when you import a Signal sticker pack. **View catalog** under
**Settings > Business tools** reads your own WhatsApp Business catalog from
Meta's catalog service (`graph.facebook.com`, as WhatsApp's own apps do) and
downloads its product pictures from Meta's servers. While you write a link in a new text
message, it also contacts that link's site, and whichever site the page names
for its picture, to build a [preview](../_guide/using-chirpy.md#writing). It has no
telemetry. If you turn on **Check for updates** in Settings, it also asks
`api.github.com` once a day whether a newer release exists, and sends only
the Chirpy version; it is off by default. Downloading an update fetches
release files from GitHub.

Unlinking from Settings tells the phone to forget the device and deletes
the local archive and caches, after you confirm.
