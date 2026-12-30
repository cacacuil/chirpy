---
title: Settings & Files
description: Settings and paths for the archive, configuration, caches, and logs.
nav_order: 0
---

## File locations

Chirpy follows each platform's conventions. Each linked number has its own
folder, `<id>` below, so files, caches, and keys never mix between numbers.
On Linux:

| What | Where | Notes |
| --- | --- | --- |
| Preferences | `~/.config/chirpy/window.json` | JSON: the palette, wallpaper, sidebar, info panel width, window size and place, download folder, proxy, sounds, and the other switches under [Settings](#settings). The app lock password and the locked-chats code are kept only as salted verifiers |
| Linked numbers | `~/.config/chirpy/roster.json` | Which numbers are linked here, in what order, and each one's label, colour, notification, read-receipt and hidden switches. A `accounts.json` from an older install gives the first order |
| Themes | `~/.config/chirpy/themes/` | Your own palettes. See [Making a theme](themes.md) |
| Session keys | `~/.local/state/chirpy/accounts/<id>/session.db` | Deleting it unlinks that number |
| Message archive | `~/.local/state/chirpy/accounts/<id>/archive.db` | Encrypted; the only copy of history WhatsApp will not send again |
| Stickers and packs | `~/.local/state/chirpy/accounts/<id>/stickers/` | Plain WebP files; each pack is a folder |
| Wallpaper image | `~/.local/state/chirpy/accounts/<id>/wallpaper.jpg` | Copy of the picture chosen for that number (or `.png`, `.webp`, `.gif`) |
| Attachments, avatars | `~/.cache/chirpy/accounts/<id>/` | Safe to delete; available files download again when viewed |
| Last run's log | `~/.local/state/chirpy/chirpy.log` | `--verbose` for more |
| The run before's log | `~/.local/state/chirpy/chirpy.previous.log` | Kept for one more start |
| Crash log | `~/.local/state/chirpy/panic.log` | Safe to delete |

Back up the archive if you need its history. WhatsApp sends only recent
history to a new device, although Chirpy can request some older messages from
the phone. Clearing the media cache makes Chirpy download attachments again.
A message deleted for everyone, or deleted for you, takes its downloaded file
out of the media cache, unless another message uses the same file; a deleted
for everyone message also keeps no copy of its original in the archive. Files
in a download folder you chose stay.
Expired attachments may still be available through the phone.
If a downloaded file has gone when you try to open it, Chirpy says so and its
message offers the download again, without a restart.
A download is reported as complete only after its local path is recorded in
the archive. If that write fails, the attachment shows a failure instead;
the downloaded file is kept in its destination.
**Settings > Storage** shows how much space each number has in its media cache.
**Clear…** beside a number deletes that number's cached attachments after
asking: its messages, its other caches, and the other numbers' files stay, and
so do files in a download folder you chose.
**Settings > Storage > Change…** sends new downloads to another folder for
every number, leaving earlier ones in place; **Open folder** shows it and
**Use default** goes back to each number's cache. New downloads use one fixed layout inside that folder:
`<account>/<chat name>/file`, where the account folder is the account's phone
number, such as `+15550001111` (`Account 1` until the number is known). Chat
names stay readable, with filesystem-unsafe characters replaced and long names
shortened. When two chats of one account would share a folder, the first keeps
it and the others become `Name (2)`, `Name (3)`, and so on; each chat keeps its
folder. New downloads use the current name; existing files are not moved.
The downloaded file itself goes there, without a second copy in the cache.
If the destination is unavailable, downloads fall back to the account's normal
cache as before. This also applies when the folder cannot accept new files or
publishing the downloaded file fails. Restarting removes unfinished downloads
from that account's chat folders, without following linked folders.
If an account or chat folder is a symbolic link, new downloads use the cache
instead.
Documents keep the name they were sent with; a
file already in the folder is never replaced, and the download becomes
`name (1).pdf`, `name (2).pdf`, and so on. Characters a file system refuses
become `_`.

On macOS, preferences, state, and the logs are in
`~/Library/Application Support/io.github.cacacuil.chirpy` and the caches in
`~/Library/Caches/io.github.cacacuil.chirpy`. On Windows, settings are in
`%APPDATA%\cacacuil\chirpy\config`, state and the logs in
`%LOCALAPPDATA%\cacacuil\chirpy\data`, and the caches in
`%LOCALAPPDATA%\cacacuil\chirpy\cache`.

Chirpy never reads or moves ZapFast's or FastsApp's directories, so both can
be installed side by side. A single-number setup from before 0.19 moves into
`accounts/1/` on first start, keyring key included; if that cannot finish (a
locked keyring, or a folder already in the way), Chirpy stops without moving
anything and says why on stderr, in a message box on Windows, and in its log. If `accounts/1/` already holds a linked
session, Chirpy uses it and leaves any older files beside it alone; an older
Chirpy still installed can leave such files.

On Linux and macOS, Chirpy restricts its configuration, state, and cache
directories to your user (`0700`) and stops at startup if it cannot. Windows
uses the permissions inherited from your user profile.

## Archive encryption

The message archive is a SQLCipher database. Its key is a random 256-bit
secret in the OS credential store: Secret Service on Linux (GNOME Keyring, or
KeePassXC with Secret Service enabled), Keychain on macOS, or Windows
Credential Manager. Back up both the archive and its keyring entry: copying
only `archive.db` to another computer is not enough.

If the keyring is locked or unavailable, unlock it and choose **Try again** on
the number's banner above the chat list (or start Chirpy again);
Chirpy keeps the archive intact and does not connect that number meanwhile.
It never saves a replacement plaintext archive.

A missing key is different from a locked keyring. Restore the original
credential store or profile location if you can. Deleting the archive or
creating new credentials will not help: neither can decrypt the existing
archive. If the key cannot come back, choose **Start over…** on the number's
banner above the chat list: Chirpy keeps the unreadable archive as a separate
file, starts a new one and asks you to link again, and linking brings recent
history back from your phone. Remove the old Chirpy entry under **Linked devices** on
the phone afterwards.

Only the archive and its SQLite journal are encrypted. Session keys,
downloaded media, profile pictures, stickers, and settings are ordinary files;
use full-disk encryption for those, and for swap and backups. Keyring
unlocking does not protect against software running as you while you are
logged in.

When asking for help, report the OS, the app version, whether the profile was
moved or restored, and the error text with personal paths removed. Never
attach the archive, keys, or full logs from older releases.

## Settings

**Settings** opens from the sidebar's foot (`Ctrl+,`, Command+, on macOS). It
is one page with a heading per group. A change is saved to `window.json` or
`roster.json` as soon as you make it. Chirpy keeps few settings on purpose:
where a good default exists, there is no switch.

**Appearance**

On macOS and Windows the sidebar is translucent: the desktop behind the window
shows through it, blurred, as in the system's own apps. macOS draws it solid
while **Reduce transparency** is on in its Accessibility settings. On Linux the
window stays opaque, since not every desktop can blur behind it.

- **System**, **Dark** and **Light**, followed by every palette Chirpy knows:
  the live Omarchy palette first (Linux), the built-in palettes, and the JSON
  files in your themes folder. **Open themes folder** opens that folder. See
  [Making a theme](themes.md).
- **Language**: **System** follows the desktop's language, or pick any of the
  languages Chirpy is translated into, each named in itself. It applies at
  once.
- **Zoom**: **Smaller**, **Larger** and **Reset zoom** change the size of the
  whole window from 60% to 200%, and the level is kept. `Ctrl+Plus`,
  `Ctrl+Minus` and `Ctrl+0` do the same anywhere (Command on macOS).
- **Wallpaper**: **Add doodles** turns the pattern over the chat background on
  or off, and the colour swatches pick the background colour, separately for
  the light and the dark palette (**Theme** follows the window).
- **Keep chats archived**: on, a new message leaves an archived chat in
  **Archived**; off, it brings the chat back to the list. Your phone has the
  same setting, and once it has synced the phone's choice is the one followed.
- **Fetch older history**: off by default. On, Chirpy asks your phone in the
  background for older messages of the open chat, the pinned chats and the ten
  most recent ones, so they are already here when you scroll up. It uses the
  phone's connection and battery, and the archive grows.

**Linked numbers**

Each linked number has a row with its label, a colour, a **Notifications**
switch (desktop notifications for that number), a **Read receipts** switch
(whether Chirpy sends read receipts for that number), a **Hidden** switch, its
link state, and **Unlink…**, which asks first and deletes that number's local
data. An empty label shows the number's WhatsApp profile name.

A hidden number stays linked and keeps syncing, but leaves the sidebar, the
Inbox and Mentions, the unread counts on the Dock, launcher and tray, search,
the Calls and Updates pages, and its notifications and ringing stop (a call
to it still opens the call screen, silently). `Ctrl+Shift+H` (Command+Shift+H
on macOS) lists hidden numbers in the sidebar to open one without showing it
again, and takes them out again. Turn **Hidden** off here to bring a number
back. It hides the number from view, not its data: anyone at the window can
open it, so lock the app too
(**App lock**) if that matters. **Link a
number** adds another. Drag a row to change the number's place in the sidebar.

Beneath the list, **Number settings** shows one number at a time (pick it with
the button for that number):

- Your own **name**, **About** and picture, with a pencil to edit the text and
  **Change profile picture**. Chirpy sends only what changed.
- **Account privacy**: last seen, online, profile photo, About, groups, read
  receipts, and calls, as your phone reports them. They change while that
  number is connected.
- **Blocked contacts**: the number's blocked people, each with **Unblock**.
- **Labels**: create, rename, recolour and delete the number's labels.
- **Quick replies**: add, change and delete the number's quick replies, which
  sync with your phone.
- **Wallpaper**: **Choose image…** and **Remove image** for that number.

**Notifications**

- **Message sound** and **Mention sound**: Pidgin's sounds, **System
  default**, **None**, or an audio file, each with **Play**. A chat's own
  **Notification sound** is in its menu. None silences only Chirpy's own
  sound, not the desktop's.

**Privacy**

- **Show who wrote and what in notifications**: on by default. When off, every
  notification says only "New message", without the chat, the sender or the
  text, as behind the app lock. Clicking one still opens the message. Applies
  to every number.
- **Group calls (experimental)**: off by default. Off, a group has no call
  button and its calls ring on your phone only.
- **App lock**: hide Chirpy behind a password. See [App lock](#app-lock).

**Storage**

- The **download folder** (**Change…**, **Open folder**, **Use default**) and
  the **media cache** of each number. See [File locations](#file-locations).

**Network**

- **Proxy**: for the WhatsApp connection, media, profile pictures, GIF search,
  Signal sticker imports, link previews for the messages you write, and update
  checks. It accepts `socks5h://host:port` (the proxy resolves names, as Tor
  expects), `socks5://host:port`, and `http://host:port`, each with an optional
  `user:password@`; a bare `host:port` is an HTTP proxy. Changing it reconnects
  every number at once. Empty uses `ALL_PROXY` or `HTTPS_PROXY` from the
  environment and honors `NO_PROXY`. A call's signaling goes through the proxy,
  but its audio and video do not: they travel over UDP straight to WhatsApp's
  call relays, which see this computer's address.

**Behaviour**

- **When a message arrives in a number that is not on screen**: **Notify
  only** leaves the window where it is; **Switch to that number** shows that
  number's chats.
- **Always reply from the number that owns the chat**: on by default. Off,
  a chat with one person lets you pick another number in the composer.
- **Start at login** (where the installation can do it): start with your
  session, with the window minimized (hidden with the app on macOS). On macOS
  this is a login item under System Settings > General > Login Items, which
  macOS may ask you to allow there; inside a Flatpak the desktop's background
  portal asks first.
- **Pause other media while recording or playing** (Linux and Windows): pause
  music and videos in other apps while you record, while a voice message,
  audio or video with sound plays, or during a call, and resume them
  afterwards.

**Updates**

- **Check for updates**: off by default. On, Chirpy asks GitHub once a day
  whether a newer release exists, sending only its version. See
  [Updates](#updates).

**Troubleshooting**

- **Log**: **Open** shows the current run's log. See [The log](#the-log).

Under it, Settings shows the version and platform this copy is, and **About
Chirpy** opens a page with the same, **Copy version info** for a bug report,
who makes Chirpy and what it is built on, and links to its source code, release
notes, issue tracker, licence and third-party notices. The command palette and,
on macOS, the application menu open it too. It reads nothing from the network.

Some choices are made where they are used and remembered in `window.json`:
the emoji you used last, the GIPHY key pasted
into the GIF tab, and where the window was left (its size, position and
whether it was maximized; Wayland gives no position, so only the size returns
there).

Chirpy has no setting for sending with Enter, typing indicators, or automatic
downloads: Enter sends and Shift+Enter adds a line,
and attachments up to 64 MiB download as they come into view (larger ones, and
videos, on a click).

Labels are kept in the message archive, next to your chats, and never leave
this computer. Quick replies are kept there too, and also go to your phone
through WhatsApp, as the phone's own do. Names from your address book come before public profile names.

## App lock

Like WhatsApp Web's screen lock, **Settings > Privacy > App lock** hides
Chirpy behind a password of at least six characters. Choose **Set a
password** and **Turn on**. Chirpy then starts locked, and locks again after
15 minutes without input. **Lock now** in Settings, **Lock Chirpy** in the
tray menu and `Ctrl+L` (Command+L on macOS) lock it at once.

While locked, the window shows only the lock screen. Messages keep arriving
but stay unread, and notifications say only "New message", without the chat,
sender, text, or picture. Clicking one opens the message after you unlock.

After three wrong passwords each try has to wait, up to half a minute. There is
no way back in without the password except unlinking every number from your
phone and linking again, which deletes the chats stored here.

The app lock keeps people using this computer out of your chats; it encrypts
nothing beyond the archive, and someone who can edit your files can remove it
from `window.json`, which keeps only a salted PBKDF2 verifier of the
password. It is independent of the locked-chats code: unlocking one never
opens the other.

## Updates

With **Check for updates** on, Chirpy asks GitHub once a day for a newer
release and shows a banner at the top of the chat list (a beta is offered
the next beta, a stable version only stable ones). **Download update**
downloads and verifies it, and **Restart to update** installs it when
convenient. **Release notes** opens the release page. Downloads are checked
against the release's SHA-256 checksums, whose manifest must carry a valid
Ed25519 publisher signature; a missing or invalid signature stops the update.
The updater keeps a backup and restores it if the new version cannot start.
Release builds also carry GitHub provenance attestations
(`gh attestation verify FILE -R cacacuil/chirpy`). Releases are signed with
Chirpy's own key from 0.1.0-beta.9 on. A copy older than that cannot verify
them: install beta.9 or later once from the
[Releases page](https://github.com/cacacuil/chirpy/releases), and it updates
itself from then on.

The in-app updater handles portable downloads (keep `chirpy-portable.txt`
beside the executable), the Windows installer, and the macOS app in
Applications. AUR, DEB, RPM, Flatpak, Nix, Cargo, and Homebrew installations
update through their package manager, and the banner says so; an AppImage is
replaced by downloading the new one.

## The log

Each run starts `chirpy.log` afresh and records warnings and errors, never
message contents, phone numbers, or keys. Include the end of this file when
reporting an issue. **Settings > Troubleshooting > Log > Open** shows it. The run before
is kept beside it as `chirpy.previous.log`: if Chirpy froze and you had to
restart it, that file holds what happened.

During a call the log also records the call's numbers every few seconds: the
video rate, loss and keyframes in each direction, and the audio devices'
health. They are counts and sizes only.

### Linking as another kind of device

Chirpy links a number as a desktop app, which is the computer icon under
**Linked devices** on the phone. To find out whether WhatsApp serves something
(a business catalog, say) only to another kind of device, start Chirpy with
`CHIRPY_DEVICE_TYPE` set to `unknown` (the protocol library's own default) or
`chrome`, then link the number. WhatsApp reads the kind only while a number is
linked, so a number linked earlier has to be unlinked and linked again, and it
keeps the kind it was linked as after the variable is gone. Without the
variable nothing changes.

### Saving a call's video for diagnosis

To work on a video call's picture quality, start Chirpy with
`CHIRPY_CALL_VIDEO_DUMP` set to a folder. Each video call then writes the
video it sends and the video it receives there, as raw H.264
(`<time>-<call>-sent.h264` and `-received.h264`), which `ffmpeg` and media
players read. Nothing is written without the variable. The files are the
picture of both people on the call, so only set it for a call whose other side
agreed, and delete the files when you are done.

### Saving a call's audio for diagnosis

To work on echo cancellation, start Chirpy with `CHIRPY_CALL_AUDIO_DUMP` set
to a folder. Each call's microphone stream then writes four files there,
`<time>-<stream>-reference.wav` (the other side's voice as your speaker played
it), `-microphone.wav` (your microphone before any processing), `-output.wav`
(what was sent after echo cancellation, noise suppression and level control),
all mono 16 kHz, and `-order.csv`, which lets a developer replay the recording
through the echo canceller exactly as the call ran it
(`cargo run --release --example aec_replay -- <folder>/<time>-<stream>-reference.wav`,
with the options listed at the top of `examples/aec_replay.rs`).
Nothing is written without the variable. The files are both people's voices,
so only set it for a call whose other side agreed, and delete the files when
you are done.

## Chat exports

Choose **Export chat…** from a conversation's menu to save all of its locally
stored messages as a UTF-8 text file. **Include downloaded attachments (ZIP)**
adds the existing files and `_chat.txt` to one ZIP. The text uses UTC timestamps
and preserves multiline messages and captions. Missing attachments are listed as
unavailable; this never downloads files or requests older history from the phone.

Exports are unencrypted. Locked chats cannot be exported. Cancel stops the job;
locking the app, clearing/deleting the chat or unlinking the account also cancels
it. A cancelled or failed export removes its partial files and preserves an
existing destination. Completed exports remain where you chose to save them.
