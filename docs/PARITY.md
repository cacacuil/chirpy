# Parity: the GPUI window against ZapFast

Chirpy started as ZapFast v0.22.1's egui window (`crates/chirpy-egui`). The
GPUI window (`crates/chirpy-gpui`) replaced it, and the egui crate was deleted
in Phase 7 once this page had no row left that only more window work in a
second toolkit would close. This page is the checklist that decision was made
on; it says what the GPUI window does, measured against what the egui window
did.

- ✅ done in GPUI
- 🟡 partly done: the note says what is missing
- ❌ not in GPUI
- ➖ left out on purpose, with the reason

Last checked: 2026-12-20, at the commit that deletes the egui crate. Notes
that say "shared with egui" or "as in egui" describe the code as it was while
both windows existed; the shared part lives in `chirpy-core`.

**Verdict: the egui crate is deleted.** No row is ❌. Every 🟡 that remains is
listed under "Remaining gaps at egui's removal" below with why it does not
hold the deletion back. Nothing here was run against a linked number, on
macOS, or on Windows: see that section and docs/reports/phase-7.md.

## Numbers and linking

| Feature | GPUI | Notes |
|---|---|---|
| Link a number by QR code | ✅ | `link.rs` |
| Link a number by pairing code | ✅ | |
| Several numbers in one window | ✅ | Unified inbox, a filter per number |
| Label, colour and order per number | ✅ | Settings, drag to reorder |
| Notifications and read receipts per number | ✅ | Settings |
| Unlink a number, deleting its local data | ✅ | After a confirmation |
| Phone-away warning before WhatsApp unlinks | ✅ | |
| Reply from the number that owns the chat; explicit, visible switch | ✅ | "Reply as", warning line, setting to lock it |
| Profile pictures | ✅ | `avatars.rs`: a person's, group's or number's picture is asked for once (`FetchAvatar`), drawn in the chat list, conversation header, info panel (full size), group members, message info, call screens, the New group chooser and the number avatars, with initials (a group's icon) until it arrives or when there is none; a chat opened again after 15 minutes asks WhatsApp for a newer one. The palette's chats and contacts, the mention list and the forward picker draw them too |
| Our own profile: name, about, picture | ✅ | Settings, Number settings (`number_settings.rs`): a button per linked number picks it, then its picture (a click asks the worker to pick and crop one, `PickProfilePicture`), name and About with a pencil to edit them (`SetProfile`, only what changed, the name never emptied, 25 and 139 characters). Our name and About come from `Event::Me`, kept by the core's `Store` |
| Account privacy (last seen, read receipts, groups) | ✅ | Settings, Number settings (`account_privacy.rs`): every category the phone reports (last seen, online, profile photo, About, groups, read receipts, calls) with the values it takes, per number; asked once per visit to Settings, editable only while that number is connected with a loaded snapshot, a pick shows at once and returns if WhatsApp refuses (`chirpy_core::privacy::AccountPrivacy`, shared with egui). A value the picker does not offer ("My contacts except…") is shown and left to the phone. With a number's read receipts off, its direct chats' read ticks and Message info stay at delivered (`privacy::display_delivery`, moved to the core) |
| Blocked contacts | ✅ | Settings, Number settings (`blocked.rs`): the number's blocked people (name, picture, "Locked chat" while hidden) each with Unblock, read once per visit to Settings and kept by the worker's `Event::Blocklist`; Block contact / Unblock contact in a chat's menu (row and header, people only: `blocking::eligible`). Every change asks first, is made only while the number is connected with a known list and nothing in flight, and failures toast as in egui. In a blocked person's chat the composer gives way to "You blocked this contact" and Unblock (`conversation.rs`, `composer_notice`), as do a channel, a group we left and one where only admins post, each in egui's words |
| Proxy | ✅ | Settings, Network; checked by `Proxy::parse`, applied to every number (which reconnects) and to the updater, and kept in `window.json` |

## Chat list

| Feature | GPUI | Notes |
|---|---|---|
| Inbox across numbers, Unread and Mentions tabs | ✅ | |
| Per-number folders: Chats, Archived, Starred | ✅ | |
| Pin, archive, mute, mark unread | ✅ | Chat menu |
| Labels: filter and assign | ✅ | |
| Labels: create, rename, delete | ✅ | Settings, Number settings (`label_settings.rs`), per number: a New label row with the ten preset colours, then each label with its chat count, a pencil (rename, recolour, Enter or Save) and a bin (no confirmation, as in egui; its chats keep their messages). Names are used once, at most 20 labels; colours, name checks and the limit are `chirpy_core::label_edit`, now shared with egui |
| Labels sync with the phone | ✅ | GPUI's own (egui kept them local): `backend/worker/labels_sync.rs` files the phone's `LabelEditUpdate`s (custom, predefined and untyped labels; system lists left out) and `LabelAssociationUpdate`s, and tells the phone each change made here through `client.labels()` (guarded write, delete, chat-label batch) while connected. A label made here has a `label-` id until the next connection writes it under the next free number with its chats (`Command::LabelPushed`, `Archive::rename_label`). Colours map to the ten presets by WhatsApp's colour number (`label_edit::color_of_index`). Tests: filing, early associations, the rename, the colour mapping, the next id. Not seen against a real phone here (no burner number in this environment) |
| Favourites | ✅ | "Add to favorites" / "Remove from favorites" in both chat menus (row and header ⋯), sent as `SetFavorite` and synced with the phone by the worker; listed in the Starred folder. Channels never get the entry (`chat_admin::favorite_item`). Not carried over: the egui Favorites chip in the list header, which orders by the phone's list |
| Search chats, people and messages | ✅ | Palette (⌘K) and archive search |
| Start a new chat from a contact | ✅ | Palette |
| Start a chat with a number not in contacts | ✅ | The + in the chat list header or the palette's "Chat with a number": a number in any formatting (`target::parse`), the number to start from (the one on screen by default); the chat exists in that number's archive until the first message (`AccountManager::ensure_chat`) |
| Delete or clear a chat | ✅ | Chat row menu and the conversation's ⋯ menu, each behind the egui window's confirmation; the chat leaves this computer only once the phone agreed (`ChatRemoved`, `ChatCleared`), and a refusal shows as a toast |
| Export a chat | ✅ | The ⋯ menu: text, or a ZIP with the downloaded attachments; the worker opens the save dialog, progress counts show in the dialog, and locking the window takes the permission back (`SetChatExportAllowed`) |
| Locked chats | ✅ | Lock and unlock from the chat menu; a Locked folder per number, opened with a local code kept as a verifier; hidden again on leaving it or locking the window |
| Communities | ✅ | `RefreshCommunities`, `JoinCommunitySubgroup`. A Communities page (sidebar and rail entry, in the chat list's place, as Calls and Updates are) lists every connected number's communities with their groups: groups you are in, Announcements among them (open the chat), groups you can join (Join, then the chat opens), and a search field over community and group names ("No matching communities"). A community's group has the community's name (or Announcements) under its name in the conversation header and a community button beside Search: a menu of the community's groups (the open one ticked, a group not yet joined offering Join) and View community, which opens the page on that community alone (All communities brings the rest back). The info panel shows a Community card (size, description, Open Announcements, up to six other groups, View community). A community's parent shell is left out of every chat list, count and label by `chirpy_core::store` (`is_parent_group`), tested there and in the demo; `CommunityInfo::of_chat` and `is_announcements` are shared with egui. Seen in the demo: header line and switcher, the page's search, the info card, no shell in the inbox. A community's group wears its community's name (or Announcements) as a small pill beside its name in the chat list |
| Creating a community, and a group inside one | ✅ | "+" on the Communities page opens the New channel form as New community (name, optional description) for the number chosen: `Command::CreateCommunity`, `community().create`, then the communities are read again. On the card of a community we run, "+" opens New group with `Draft::community` set, sent as `CreateGroup { community }` (`GroupCreateOptions::linked_parent`) |

## Conversation

| Feature | GPUI | Notes |
|---|---|---|
| Paging through the archive, then the phone | ✅ | |
| Unread marker, read receipts sent while focused | ✅ | Never while locked or unfocused |
| Typing and presence | ✅ | |
| Text markup, links, mentions shown | ✅ | |
| Reply, edit, delete for me, delete for everyone | ✅ | |
| React | ✅ | |
| Star | ✅ | |
| Forward | ✅ | Within the message's own number, up to the worker's limit |
| Select several messages | ✅ | "Select" in a message's menu starts it: each row gets a check box, a click ticks it and Shift-click ticks the run since the last one, and Escape or the X ends it. A bar replaces the composer with the count, Forward… (one picker for all, in the chat's order), Delete for everyone (only when every message is ours and within the window) and Delete for me, each behind a confirmation. Not selectable, as in egui: deleted messages, notices, calls, polls and anything only the phone shows. Dragging across rows to sweep is not supported |
| Pin a message | ✅ | "Pin message" in a message's menu (three at a time, refused here when full) and a bar under the header: one pin at a time, newest first, a click goes to it and on to the next (`archive::{live_pins, shown_pin, next_pin}`, now shared with the egui window); a pin mark on the bubble; the pin is written only once WhatsApp accepted it |
| Message info (who read it) | ✅ | "Message info" in the menu of our own sent messages: a direct chat shows when it was delivered and read (or played), a group follows each person's receipts while the panel is open and stops when it closes |
| Drafts kept per chat | ✅ | |
| @-mention completion while typing | ✅ | `@` in a group lists members (and `@all` where allowed); Up/Down, Enter or a click picks; the send goes through `chirpy_core::mentions::encode`. A draft restored later keeps the `@Name` text but not the pick, so it sends as plain text |
| Link previews while typing | ✅ | After a half-second pause the first link is asked for; the card (picture, title, description, X to drop it) rides with the message when ready, and a still-loading one is not waited for. Off while the phone has previews off, while editing, and with files staged |
| A received link's card | ✅ | The larger picture across the card (360 px, cut to 1.91:1), fetched once from WhatsApp's servers as the library's `LinkThumbnail` media and cached (`Command::DownloadLinkPicture`); until then, and without one, the 64 px picture from inside the message beside the title, a line of description and the site. A click opens the link |
| Emoji picker | ✅ | Composer button: search, and one grid of Recent and every category under its name, of which only the rows in view are laid out (`sections.rs`); the category row jumps to one, and an X closes the panel. The sticker tab lists its shelves the same way; `:name` completes in the composer. Both read `chirpy_core::emoji_set`, capped at the bundled font's emoji version. A hand beside the search chooses one of six skin tones (`emoji_set::TONES`, kept in the window's preferences as `emoji_tone`, not a setting), applied to the groups and search results; Recent keeps what was picked. Flags draw only where the system font joins them (GPUI has no bundled emoji font) |
| Disappearing messages timer | ✅ | The conversation's ⋯ menu: Off, 24 hours, 7 days, 90 days, the current one checked; offered only where the chat has a timer to set (not a channel, not a chat we left, a group only to those who may edit its info) and waits on WhatsApp's answer (`TimerSaving`). The info panel shows the current setting |
| Search inside one chat | ✅ | The 🔍 in the conversation header opens a bar with the archive's matches, newest first; a match takes the chat to its message, loading older history toward it (`LoadUntil`), which also makes quote and palette jumps reach old messages. A calendar button beside the field opens a month grid (Monday first, localized names from `chirpy_core::util`, future days not pickable, `month_step` shared with egui): a picked day limits the matches to that local day (`day_bounds`, sent as `from`/`until` of `SearchChatMessages`) with or without text, shows as a chip with a clear button, and a second click on the day clears it. Escape folds the grid, then the day, then the bar. Seen in the demo: the grid, picking today, the chip and that day's matches; a test covers the range search |
| Copy with the phone's transcript format | 🟡 | Copy in the selection bar puts `[time, date] Name: text` lines on the clipboard, in chat order, with markers such as `[photo]`, the reply context and the reactions, built by `chirpy_core::transcript` (shared with the egui window). Our own lines are headed by our profile name (`chirpy_core::transcript::own_name`, "You" only while there is none; a quoted sender of ours still says "You"), tested. Not carried over: dragging across bubbles to copy text with those headers is not supported (the GPUI text is not selectable across messages); one message's "Copy text" stays plain text |

## Media

| Feature | GPUI | Notes |
|---|---|---|
| Images inline, full-window viewer | ✅ | Right-click in the viewer copies the picture (`Command::PrepareClipboardImage`, written with arboard: GPUI's Linux backends put only text on the clipboard). |
| Documents as cards, open with the system | ✅ | |
| Videos | ✅ | Play in the bubble (`video.rs`, over `chirpy_core::video`, the decoder, AAC sound, speed stretch and clock moved out of egui's `video.rs`, which now calls it): a click downloads if needed and plays, again pauses; a bar over the foot has a seek track (24 cells), the clock, the sound switch and the 1x, 1.5x, 2x speed chip; one video at a time (a voice note or another video stops it); it pauses once its message has been off screen for 1.5 s and stops on leaving the chat; a file the decoder refuses opens in the system player. Round video notes are the same picture cropped to a circle. Seen in the demo (3 s clip: poster, playing frames with the running clock, pause, 1.5x, seek, back to the poster at the end, a note as a circle). Covered by the core's player tests (clock, seek, sound at 2x, handing a clip over, unreadable file) and a test that the demo clip decodes. The demo is silent (no audio device), so the sound was only tested in the core, not heard. A started round note has a progress ring round it, a faint track and the played part from twelve o'clock clockwise (`chirpy_core::video::ring_offsets`, shared with egui's ring and tested), drawn in the stage so the Shared media viewer's clips share it. The S shortcut cycles 1x, 1.5x and 2x where GPUI has an expanded clip: the Shared media viewer (clips play there in place) and a status's video card (seen in the demo: the 1.5x chip after S in Shared media). Not carried over: the larger decode while a video covers the window (GPUI has no full-window video view, so the bubble's own clip has no S shortcut), and the ring was only seen as an arc in a still frame, not stepped through |
| GIFs | 🟡 | A poster with a play icon and a GIF chip until downloaded (click), then the clip loops muted in the bubble: `chirpy_core::animation` (shared with egui) decodes every frame off the UI thread and GPUI's `img` plays them, holding still under reduce motion. Seen in the demo: the poster card, and the loop once the window was given the keyboard focus (successive captures differ; before 0.1.0-beta.6 they did not, on any system: GPUI advances frames only for an `img` with an element id, and these had none). Tests cover frame order, delays and the clip's decode. A GIF now downloads on its own within the automatic size limit (a test covers the rule). Not yet: a click still opens the system player
| Stickers | 🟡 | Animated WebP, GIF and Lottie (`.was`) stickers decode through `chirpy_core::animation` (shared with egui) on a background thread and play in the bubble through GPUI's `img`; a window that is not in front decodes and draws only the poster (first frame), the rest once it is. Seen moving in the demo with the window focused (see GIFs); the decoded frames and poster rule are tested. An audio sticker carries a speaker badge: a click fetches the sound if needed and plays it through the voice player at normal speed, with no played receipt and no voice run, a second click stops it. Seen in the demo (the fetch and the play call; the sandbox has no sound device, so the toast said so). Not yet: the sticker viewer stays still
| Voice notes: waveform, seek, playback speed | ✅ | |
| Record and send a voice note | ✅ | Live level bars, cancel, quote kept |
| View-once | ✅ | A card saying what it was and "Open it on your phone"; WhatsApp keeps them for the phone alone |
| Sending a photo to be seen once | ✅ | With one photo staged alone (a pasted picture, or one JPEG, PNG or WebP file not sent as a file), a "View once" switch under the strip sets `view_once` on `SendFiles` / `SendImage` (`Attached::sends_once`). Never offered in a channel. The worker refuses anything else (`Refusal::UnsupportedViewOnce`) |
| Automatic download limit; click to download larger files | ✅ | The core's 64 MiB limit |
| Send files and photos: picker, drag and drop, caption | ✅ | As media, or as documents in original quality |
| Paste an image from the clipboard | ✅ | Ctrl/Cmd+V with a picture (or copied files) and no text stages it above the composer, with a thumbnail; the send goes as `SendImage` with the text as its caption. Not yet: view-once |
| Send stickers and GIFs; sticker packs | 🟡 | The composer's panel has Stickers (Recent, Favorites, Received and every pack, search by emoji, word or pack) and GIFs (trending or searched through GIPHY, Load more), each sent on a click. The key comes from the build or is pasted into the GIF tab, and the tab says so while there is none. Right-click a sticker for add to or remove from favorites, remove from recents and add to or remove from each of your own packs (the worker's `SaveSticker`, `ForgetSticker`, `RemoveRecentSticker`, `SetStickerPack`); a plus tab imports a pack (a pasted signal.art link imports at once, Find packs opens signalstickers.org, Open file takes a `.wastickers`/`.zip`) and makes your own (`CreateStickerPack`); a pack's header sends it to the chat (`SendStickerPack`) and removes it after a confirm. Sticker tiles play while hovered and GIF tiles play (poster while the window is not in front), through `animation.rs`. Seen in the demo: the right-click menu, Added to favorites, the plus page, creating a pack and its empty page. Tile motion was not seen (see GIFs); a test drives the demo client's library commands. Turning a picture into a sticker (`sticker_maker.rs`): **Make a sticker from a picture…** on the plus page picks a picture (`PickStickerPicture`), the dialog shows it with the square that becomes the sticker (dragged to move, sized by a slider down to an eighth of the shorter side), Keep the transparent background when it has see-through pixels, and the emojis it is found by; Send or Add to favorites hand it to the worker's `MakeSticker`, as in egui. Seen in the demo: the dialog, the square moved and shrunk, the sticker sent
| Edit a picture before sending | ✅ | A crop button on a staged picture (pasted, or a picture file) opens "Edit picture": drag an edge or corner to resize the kept region, drag inside to move it, Turn left and Turn right carry it round, Reset, Done. WhatsApp's own markup tools are there too (GPUI's own; egui had none): Draw (freehand lines in seven colours and three thicknesses), Text (plain, or on a rounded box of its colour with black or white text, `model::contrast`), Emoji and Stickers (the number's favourites, recent, packs and received ones from `Event::Stickers`, drawn as a still picture; all placed in the middle of the region and dragged to move), and Undo. Marks live in the turned picture's pixels (`chirpy_core::model::PictureMark`), turn with it (text stays upright) and are written by the worker as SVG through resvg in the system's fonts, colour emoji included (`picture_edit::draw_marks`). The arrow keys move the region (a hundredth of the longer side) and Shift with an arrow resizes it from its bottom right corner (`crop::nudged`, tested; GPUI's own, egui has no keyboard nudging). The worker writes the result (`ApplyPictureEdit`) and it replaces the staged picture, which shows its cropped thumbnail in the strip. Editing a cropped file again opens on the original (its file, or the pasted pixels) with the crop and turns it had, so no second lossy pass stacks (`Attached::origins`, as egui's `picture_origins`). Seen in the demo with a pasted picture: arrow and Shift+arrow nudging, Keep, the thumbnail, reopening on the earlier crop. Tests cover the nudge and the thumbnail's region |
| Save an attachment elsewhere, show in folder | ✅ | "Save as…" and "Show in folder" in the menu of a message whose file is downloaded (pictures, videos, voice notes, documents, stickers, carousel cards): the worker opens the save dialog, copies, and says "Saved …" or why not in a toast (`Event::Info` and `Event::Error` now toast); a file gone from this computer downloads again as in egui. The suggested name (`chirpy_core::messages::attachment_name`) is the sender's for documents, cleaned of separators and invisible controls. Not carried over: Save all attachments of a selection; instead "Save all…" in the shared media panel copies every downloaded attachment of the chat (`Command::SaveChatAttachments`, `Archive::chat_attachment_files`) into one folder and counts the ones not downloaded |
| Media cache: size per number and clearing it | ✅ | Settings, Storage |
| Chosen download folder | ✅ | Settings, Storage: Change, Open folder, Use default; one choice for every number, also those added later (`AccountManager::set_download_folder`) |
| Shared media of a chat | 🟡 | "Media" in the chat's ⋯ menu (header or row menu; disabled for a locked chat) opens three tabs with counts, as egui's info panel has them (`shared_media.rs`). Media: a grid of its photos and videos, newest first, from the stored previews; "Show older" pages back past the newest 200. Docs and Links come from the worker's `ListChatShared` (re-asked on `ChatSharedChanged`): a document row (icon, name, pages, size, day) goes to its message, a link row (title or address, site, day) opens through the app's link handling; each has egui's empty state, and a cut list says "Only the newest items are listed." A tile opens large inside the panel (downloaded first if needed): the arrow keys or the side arrows step through the album, stopping at either end, with the position (`3 / 24`) and day above; a video plays in place through the bubbles' player (bar, sound, speed; space pauses, M mutes, S cycles 1x, 1.5x, 2x) and stepping away stops it; Escape or Back returns to the tabs. Seen in the demo: the three tabs, stepping with Left and the arrow, a clip playing with its running clock and the 1.5x chip after S. Tests: the demo lists a chat's documents and links, and `domain` (the link row's site, moved to `chirpy_core::util` from egui's info panel) keeps its two. A photo clicked in a chat opens the same viewer on the chat's album around it (`view_in_album`, `LoadChatMedia` with `around`), filling the window: sender and time, Save as, Star, Forward, Delete for me, the side arrows, a strip of thumbnails, All media, react, Reply and Done. Seen in the demo: opening on Priya's photo, stepping, the reactions, All media and Escape |

## Business messages, polls, locations, contacts

| Feature | GPUI | Notes |
|---|---|---|
| Reply buttons | ✅ | Sent by index; the worker re-reads what to send |
| Lists | ✅ | Sections and options in a panel |
| Links and copy-code buttons | ✅ | Local only |
| Unsupported actions | ✅ | Shown disabled with "use your phone"; nothing is guessed |
| Business profile of a contact | ✅ | GPUI's own (egui had none): the info panel of a phone-number chat asks `client.get_business_profile` once a session (`Command::FetchBusinessProfile`, `backend/worker/business.rs`) and, for a business, shows the description, categories, address, opening hours (folded to whether it is open now and until when, by the profile's own time zone through jiff, the week on a click), email and websites (`business.rs`). Seen in the demo (Noor Haddad). Tests: the profile's days in order, blanks dropped, the week's hours text, open now across split, overnight and appointment days |
| Our own business profile and catalog | 🟡 | The catalog is a page of the sidebar (Catalog, under Communities, drawn only while a linked number answers as a business; a product opens beside the list), which View catalog in Settings also opens. Settings > Business tools: the number's profile, edited in place (description, address, email, two websites) through `business().update_profile`, each field replacing what is there; View catalog reads our own catalog's first 60 products (`business().get_catalog`, owner token, `graph.facebook.com`) with their first picture downloaded small into the media cache. Seen in the demo (Corner Shop: edit, save, catalog). Not done: categories and hours editing, other businesses' catalogs (the library needs a catalog visitor application token, which Chirpy does not have), collections, orders. No greeting or away messages, ever (AGENTS.md: no automation) |
| Polls: vote and see the counts | ✅ | |
| Polls: create | ✅ | Checked by core's `PollDraft` |
| Polls: who voted for what | ✅ | "Show votes" under a poll opens the results dialog: each option with its voters (picture, name, time), the earlier-votes note and the missing-details note, as in the egui window |
| Locations (static) | ✅ | A card that opens OpenStreetMap in the browser |
| Send a location | ✅ | A map-pin button in the composer opens "Send location": paste a map link or coordinates, the spot read is shown with "Open in a map" before Send (short links are refused, as in egui). Fixed pins only, no live location |
| Contact cards | ✅ | |
| Save a shared contact | ✅ | In a person's info panel (`group_info.rs`, `person_head`): "Add to contacts" (or "Rename" once saved) opens First name and Surname fields (Enter saves), sent as `SaveContact` through contact sync, shown as the chat's name once WhatsApp accepts it (`chirpy_core::util::compose_name`, moved from egui; a number alone is no name). Always also adds the person to the phone's address book, egui's default, since the "save contacts to the phone" setting is not carried over. A shared contact card has Message and, while the person is not saved, Add contact, which opens New chat filled in with the card's number and name; a name typed there saves the contact through `NewContact` (WhatsApp checks the number first) and opens the chat |

## Notifications, tray and lock

| Feature | GPUI | Notes |
|---|---|---|
| Native notifications, number name in the title | ✅ | Muted chats and numbers with notifications off stay silent |
| Click a notification to open the message | ✅ | Waits for the unlock when locked |
| Hide the content of notifications | ✅ | Settings, Privacy |
| Switch to the number a message arrived on | ✅ | Behaviour setting |
| Tray or menu-bar icon with the unread count | ✅ | ff-tray (vendored fastframe-tray) |
| Dock and taskbar badge | ✅ | ff-dock (vendored fastframe-dock) |
| App lock: password, idle lock, lock now | ✅ | Same PBKDF2 verifier as egui |
| Keep running in the tray when the window closes | 🟡 | Closing keeps Chirpy running while a panel shows the tray item (always on macOS), and the tray's Show or a second launch brings the window back. GPUI cannot rebuild a window around the running accounts, so the window is minimized (hidden with the app on macOS) rather than destroyed, and a Wayland compositor may refuse to restore a minimized window. egui's "keep running" setting is not carried over: fewer settings, and with no tray item closing quits. Not tried on a desktop with a tray |
| Notification and chat sounds | 🟡 | Settings: Message sound and Mention sound (Pidgin, Pidgin alert, System default, None, or a file, with Play; kept in the window's preferences, default System default as before) and a chat's own "Notification sound" submenu in both chat menus (`sounds.rs`); `chirpy_core::notification_sound` (choose, play, Pidgin's sounds) moved from egui. Chirpy plays the choice itself when a notification shows; GPUI's system notification gives no say over the desktop's own sound, so None and a chat's "No sound" silence only Chirpy's sound, and a Pidgin or file sound plays beside the desktop's. Not carried over: the "Play sounds for group messages" setting (group messages always sound) |

## Groups

| Feature | GPUI | Notes |
|---|---|---|
| Group messages with sender names | ✅ | One colour for every sender; egui gives each a colour of their own |
| Group info: members | ✅ | The panel lists every member (the first 20, then View all) with a Group admin tag, in the order egui uses (`group_admin::participant_list`, shared). A member row (not our own) opens that person's own panel over the group's, with their picture, name, number and Back (`Shell::info_person`); a person with no chat of ours yet is shown by the name the group knows and has no Rename. The ⋯ menu on a row does not open it (seen in the demo). A person's panel lists their media, mute, the groups in common and Block |
| Create a group | ✅ | "New group" in the New chat form (`new_group.rs`): check boxes and removable chips over the chosen number's contacts and chats, then a name and an optional photo (`PickNewGroupPicture`); the steps and limits are the core's `new_group::Draft`, shared with egui. The group opens when WhatsApp accepts it, and people it refused are named in a toast |
| Rename, photo, description, permissions | ✅ | In the group's info panel (`group_info.rs`), offered by `Chat::can_edit_info` and `can_manage_group`: a pencil edits the name, Change photo / Remove photo (the worker opens the file dialog and crops), Add or Edit group description, and a Group permissions page of four switches that move once WhatsApp accepts. Nothing more is offered while a change is on its way (`GroupSaving`). |
| Add, remove, promote members; invite link | ✅ | In the info panel's member list (`group_info.rs`): Add members (the New group form's choosing step, `Draft::adding`) names who WhatsApp refused; each member's ⋯ menu offers Make group admin, Dismiss as admin and Remove from group (after a confirmation) as `group_admin::Roles` allows; Invite via link asks for the link only when clicked and shows it with Copy link and, for admins, Reset link (after a confirmation). The link is kept only while the panel shows its group and is never logged or stored |
| Join by invite; leave | ✅ | A group invite link clicked in a message, a link preview or a business button, or handed over by a second launch (`chirpy https://chat.whatsapp.com/<code>`, the same `invite <code>` verb egui uses; only a well-formed code is taken), opens the join dialog (`invite.rs`): the group's name, size and description, "Join as" a number when several are linked, and a Join group / Request to join / Open chat button, never joined by itself. Leave group (or channel) is in the chat's ⋯ menu, its row menu and the info panel, asks first, and can archive the chat too. A chat just left still draws its composer: the conversation view does not hide it for read-only chats yet |
| Channels: follow, create | ✅ | A channel link (`whatsapp.com/channel/<code>`) clicked in a message opens a dialog (`channels.rs`) with the channel's name, followers, verified badge and description, "Follow as" a number, and Follow (`newsletter().join`) or Open channel. New chat has New channel (`newsletter().create`), filed with us as its admin. No directory search: whatsapp-rust offers none. In a channel we own or administer (the server's role, `ChannelAdmins`) the composer posts text, with no + menu, microphone, stickers, GIFs, replies, edits or deletions, and the worker refuses anything else sent there (`Chat::can_send`, `handle_command`); a follower sees "Only the channel's admins can post here" |

## Calls and updates

| Feature | GPUI | Notes |
|---|---|---|
| Voice and video calls, one to one | ✅ | `calls.rs`: header buttons, ring prompt naming the number, call screen with mute, camera, device pickers and length, a bar back to the call |
| One call across every number | ✅ | `chirpy_core::call_screen`; a second number's offer is declined there and filed |
| Call history in the chat and the Calls view | ✅ | `Content::Call` rows with call back; Calls merges every number |
| Ring and ringback tones | ✅ | `chirpy_core::call_tones`, silent in the demo |
| Group calls | ✅ | Behind Settings > Calls, off by default. A call that is up shows a tile per person from the roster (`chirpy_core::call_screen::tile_grid`, shared with egui, up to 12 and a +N tile), those on the call first, then our own tile (our camera while it runs, else our photo, a muted sign when muted), then those only asked to it, dimmed. A member's own camera fills their tile from the per-sender frames (`Event::CallVideo { from }`, one picture kept per member); anyone else keeps their photo. A locked chat's call names nobody. Seen in the demo with a group video call (a member with a camera, one without, one not yet joined, our camera, the muted sign). Our camera is shown mirrored, as a mirror shows us (only the preview: the peer gets the picture as the camera takes it), and a ringing group call says who rang. Not carried over: the layout assumes fixed room for the top bar and controls (not measured). Real group calls were not tried (the demo only)|
| Call links in messages | ✅ | A `/voice/`, `/audio/` or `/video/` call link clicked in a message, preview or button (`safety::call_link`, through `invite::open_url`) asks "Join the call?" and joins with `JoinCallLink` from the number on screen (`CallScreen::place_link`, moved to the core). The call has no chat, shows as "Call link" with no picture, and its Calls row records the call and opens nothing. While group calls are off a click only toasts `CALL_LINKS_OFF`. Seen in the demo: toast, dialog, connecting, active, hang up, Calls row |
| Making a call link | ✅ | "New call link" on the Calls page: a voice or a video link from the number chosen (`Command::CreateCallLink`, `voip().create_call_link`). The link (`calls::CallLinkUrl`, hidden from `Debug`, never logged or stored) goes to the clipboard with "Call link copied" |
| Turning a voice call into video, its request | ✅ | A one-to-one voice call's camera button reads "Start video" and sends `SetCallCamera`, enabled once connected; the peer's `video_requested` shows "Wants to switch to video: turn on your camera to answer", and a video call with the peer's camera off says so. A group's voice call offers no camera, as the library refuses it. Seen in the demo (sending "add video" in a call makes the peer ask) |
| Status updates: view and post | 🟡 | An Updates entry in the sidebar and the rail opens the page (`statuses.rs`) for the number on screen (a pill per number when several): one row per poster with a ring while something is unseen (ours first, as "My status"), a viewer that fills the pane's height (the post as large as it fits, its caption and the Previous and Next arrows lying over it, a progress bar above), and a composer (text on one of six colours, or a picture picked with the desktop picker and a caption, `SendStatusText`, `SendStatusImage`, `PickStatusImage`). A post is marked seen (`MarkStatusViewed`, receipt per the number's setting) only while the page is open on it in a focused, unlocked window; a video is fetched on reaching it (`FetchStatusMedia`, once per post) and plays in the viewer on Play (the same player as a chat's videos, stopped when the post changes or the viewer closes); a failed picture or video offers Try again. The worker's refusals (audience, size) show as toasts and keep the draft. Grouping and the colours are `chirpy_core::status_feed`, shared with egui. Seen in the demo: list, picture, failed picture and retry, a video playing in the viewer, text and picture posting, marked seen (with the window's focus forced, since the demo's bare X server gives none). A video now starts by itself once per visit to its post (the player is started when the post is reached or its file arrives; a clip that ended waits for a click, `autoplays` is tested), and the Left and Right arrow keys step through a poster's run (stopping at either end, the clip untouched there); seen in the demo: Tomás's clip playing from the first frame on opening and a run of two stepping both ways. Not done: the egui page's own pane beside the chat list: the page stays a dialog, since the window's other pages (Calls, Communities) are dialogs too and a pane means a new main-area mode in the shell |

## The app

| Feature | GPUI | Notes |
|---|---|---|
| Light, dark, follow the system | ✅ | Every text colour meets WCAG AA on every surface in both (a test checks) |
| Custom themes and Omarchy | ✅ | Settings > Chats lists the catalog beside System, Dark and Light: the live Omarchy palette first (Linux), the shared presets and the person's own JSON files from the themes folder, with the egui window's status lines and Open themes folder. `ff-theme` (vendored, no egui: `vendor/README.md`) scans off the UI thread and watches the folder and Omarchy's current theme; a change reloads the catalog and the window recolours, and `chirpy reload-themes` from a second launch does the same without raising the window. The choice is in `window.json` under egui's field names, with the last-read colours cached so the first frame is right; System with Omarchy followed uses its palette, as in egui. Seen in the demo (a preset picked, kept after a restart); covered by tests for the file format, the Omarchy template and hook, the cache, the contrast of every shared preset's tokens and the instance verb. Not seen: a live Omarchy desktop (Linux only, none here). Not carried over: egui's chat colours (`chat`, `bubble_in`, `bubble_out`, `link`, `read`) are accepted in files but GPUI's bubbles use the accent and quiet fill; per-appearance light and dark pairs (egui has none either); the reveal animation on a change |
| Wallpapers | ✅ | Settings > Chats: the doodles switch and the colour swatches (separate light and dark choices, Theme follows the window); Settings > Number settings: Choose image and Remove image for that number. The image covers the conversation, the doodle tile is the one egui draws (`chirpy_core::wallpaper`, shared). Not carried over: the preview pane of egui's Wallpaper page, and the Messages bubble style that switches doodles off (GPUI has no bubble styles). |
| Translations | ✅ | Same catalogs; new strings in English first |
| Zoom | ✅ | Settings > General > Zoom (smaller, larger, reset, the level beside them) and Ctrl+Plus, Ctrl+Minus and Ctrl+0 anywhere (Cmd on macOS), from 60% to 200% in tenths, kept in `window.json` as `zoom`, the egui field, and applied at once. GPUI sizes everything in pixels, so the window's rem size alone moves almost nothing: `scale.rs` holds the zoom and the crate's own `px` multiplies by it (GPUI's `px` stays only for the window's size and place), the design's sizes (`theme::size`) became functions, the window's rem size follows for gpui-component's rem-sized parts, and the lists measure their rows again. A length read back from the screen (the crop area's pointer, the viewport a video or picture fits) is divided by the zoom first. Seen in the demo at 100%, 110% and 130% (chat list, a conversation, Settings), kept after a restart. Not carried over: egui's wheel zoom of a picture was never the interface zoom's; the window's smallest size does not grow with the zoom, so at 200% in a small window the panes squeeze as they did in egui. Not seen: macOS and Windows |
| Interface language | ✅ | Settings > General > Language: System (the default, follows the desktop) or any of the sixteen shipped catalogs, each named in its own language. The choice applies at once, without a restart, to the window, the tray menu, the macOS menu bar and every number's own words (`AccountManager::set_locale`, which also reaches numbers linked later), and is kept in `window.json` as `interface_language`, the egui field name and tags, so an old file's choice is read as it was. Seen in the demo (German picked, the page redrawn at once, kept after a restart). Not seen: the tray menu and the macOS menu bar changing, which need a panel and a Mac. Text already on screen that a number's worker said before the change (an old toast) stays as it was said |
| One instance; a second launch shows the first | ✅ | `instance.rs`: same fastframe-instance slot (now the vendored ff-instance) as egui's, so the two never run at once; demos are exempt. `reload-themes` reloads the catalog; `invite <code>` opens the group invite dialog |
| Open a chat from a `chirpy <number>` or `wa.me` link | ✅ | `chirpy_core::target`; opens on the number that has the chat, else the one on screen, else the first; `text=` fills an empty composer and is never sent; waits for the app lock |
| Opt-in update check | 🟡 | Settings, Updates; off by default and nothing is sent while off. Once a day it asks GitHub, then a banner offers Download, then Restart to update (`chirpy_core::updates`, moved from egui; the helper's receipt is acknowledged after the first frame). No "download automatically" setting (fewer settings). Releases verify only once Chirpy has its own signing key (DECISIONS.md), so no install has been tried end to end |
| Keyboard: palette, numbers, next unread, sidebar, info | ✅ | |
| Keyboard focus: Tab reaches every control, with a visible ring | ✅ | Enter or Space presses it |
| Reduced motion | ✅ | The desktop's setting, read at startup |
| First-run welcome; offline, phone away, unlinked and failed banners | ✅ | An unlinked number links again in place |
| Screen readers | 🟡 | Controls carry roles and icon-only ones their names (AccessKit, through GPUI); not yet tried with a screen reader |
| Open the log | ✅ | Settings, Troubleshooting. GPUI now writes `chirpy.log` as egui does (`ff-log`, the same protocol redaction, now `chirpy_core::diagnostics`) and opens it with `opener::open_or_reveal` |

## The process

What the binary does that is not a view: checked against the egui window's
`main.rs` and `app.rs` before that crate was deleted.

| Duty | GPUI | Notes |
|---|---|---|
| Update helper flags before anything else | ✅ | `chirpy_core::updates::intercept` is the first line of `main`: `--apply-update` runs the helper and exits, `--update-receipt` and `--update-error` come off the command line; `tests/update_flags.rs` (moved from the egui crate) runs the built binary and checks no folder, lock or log was made on the way. After an update the accounts start only once the receipt is acknowledged (`Shell::start_after`) |
| `--version`, `--help`, unknown options refused | ✅ | `chirpy --version` answers `chirpy <version>`, the exact line every release's update helper checks; an option Chirpy does not know exits with 2 and the usage text (`Cli::parse`, tested) |
| `--verbose` | ✅ | The WhatsApp library's debug lines, redacted as always; asked again of a restart into an update |
| Log file, panics, protocol redaction | ✅ | `ff-log`; the default filter now keeps the engine's INFO lines too (`chirpy=info` covers `chirpy_core`; it named only the window before), tested |
| One instance; `quit` and `reload-themes` verbs | ✅ | `chirpy quit` asks the running copy to quit and succeeds quietly when none runs; neither verb ever starts Chirpy or shows a window (`instance.rs`, tested) |
| Moving a single-number layout into its folder | ✅ | `AppDirs::adopt_single_account` runs after logging starts in a real run; a failure stops the start and says why |
| Name and icon in the system's volume mixer | ✅ | `chirpy_core::audio::name_app` before any device opens; a call's streams are the core's "Call" stream as before |
| Phone number formats prepared off the UI thread | ✅ | `util::prepare_phone_formats` |
| Start at login | ✅ | Settings, Behaviour: "Start at login", shown only where the installation can (`autostart.rs`, moved from egui; fastframe-autostart: XDG autostart or the Flatpak portal, the macOS login item with its bundled agent, the Windows Run key). The platform's record is the only state. Seen on Linux: the switch wrote the autostart entry with `--start-hidden`. macOS and Windows were not run |
| `--start-hidden` | ✅ | A start at login opens the window minimized (hidden with the app on macOS) and asks nothing of a copy already running; a link, a demo or a just-installed update shows the window. Unlike egui there is no wait for a tray: a minimized window is always reachable from the taskbar |
| Sleep and wake | ✅ | ff-power: after a wake every number gets `Command::Resumed` (`AccountManager::resumed`, tested) and reconnects; before a sleep or the end of the session the window's place is saved and the suspend acknowledged. Every other preference and the roster are written when they change, so there is no queue to flush. No sleep was triggered in the container |
| Window size and place remembered | ✅ | `window.json` keeps where the window was left and whether it was maximized; the next start opens there only if a good part of it is on a connected display (`SavedWindow::placed`, tested). Seen under Xvfb: size and place came back across restarts. Wayland gives no position, so only the size returns there |
| Pause other apps' media while recording or playing | ✅ | `chirpy_core::media_pause` (moved from egui; MPRIS on Linux, the system media transport controls on Windows, nothing on macOS) holds while a voice message records or plays, a call is live, or a video plays with sound; Settings, Behaviour has the switch where supported. No player ran in the container; the hold counting is tested |
| Presence: online only while a number is looked at | ✅ | The link's presence is the window's to announce (`Command::SetOnline`; the worker sends none by itself). `Shell::report_presence` marks the number on screen online while the window is in front, unlocked and a display is on, and away otherwise, so a phone keeps its push notifications for a number nobody is reading. The GPUI window sent nothing before this audit, which left every number away. The rule is tested; no live link was available to watch the phone |
| Startup failure shown | ✅ | Folders, the account move, the accounts or the window failing to open say why on stderr and, on Windows, in a message box (a release has no console), with the log's path. The egui window's OpenGL driver advice is gone with OpenGL. The Windows box was written, not compiled |
| macOS application menu | 🟡 | A Chirpy menu with Settings, Lock Chirpy, Services and Quit (`system::set_menus`). egui's Edit, View and Window menus are not carried; the shortcuts work without them. Written, never compiled or run on macOS |
| macOS Dock icon for an unbundled build | ✅ | `fastframe_dock::set_icon`; written, not compiled here |

## Remaining gaps at egui's removal

Every row still 🟡, and what else the egui window did that the GPUI window
does not, sorted by why it stays open. No row was moved to ✅ for this list.

**(a) A limit of the platform or of where this was built, documented.**

| Row | Why it stays 🟡 |
|---|---|
| Keep running in the tray when the window closes | GPUI cannot rebuild a window around running accounts, so closing minimizes (hides on macOS) instead of destroying the window; a Wayland compositor may refuse to restore it. Not tried on a desktop with a tray |
| Notification and chat sounds | GPUI's system notification gives no say over the desktop's own sound, so "None" silences only Chirpy's sound |
| GIFs; Stickers; Send stickers and GIFs | The motion in a chat was seen in the demo with the window focused (`xdotool windowfocus`, the headless X server having no window manager); the picker's tiles were not looked at moving. Frame order, delays and decoding are tested |
| Opt-in update check | No install can be tried end to end until Chirpy has its own signing key (DECISIONS.md, Phase 0) |
| Screen readers | Roles and names are set through AccessKit; no screen reader was available to try |
| macOS application menu | A small menu written without a Mac to compile or run it on |

**(b) Small gaps a person would notice daily.** These were fixed before the
deletion rather than listed: the window's size and place, start at login,
sleep and wake, presence, other apps' media, the engine's lines in the log,
`--version` (all under "The process"). None is left open in this class that
is small.

**(c) Accepted differences.** The GPUI window does it another way, or not at
all, and the deletion goes ahead knowing it.

| What | Difference |
|---|---|
| Copy with the phone's transcript format | Copy works from the selection bar; text cannot be swept across bubbles with the mouse |
| GIFs, stickers | A clicked GIF opens the system player; the sticker viewer stays still |
| Shared media of a chat | A photo opened from a bubble opens the plain viewer, without arrows to the rest of the chat's album |
| Status updates | The page is a dialog, not a pane beside the chat list |
| Notification sounds | No "Play sounds for group messages" switch: group messages always sound |
| Chat list | No Favorites or Channels chip in the list header: favourites are in the Starred folder, channels are in the list |
| Emoji | Flags draw only where the system font joins them; `:` completions are not toned |
| Settings egui had and GPUI does not | The interface font, Enter sends, typing indicators on or off, automatic downloads on or off, keep chats archived, history prefetch, per-chat voice speed, download updates automatically, keep running in the background, the custom title bar. The egui defaults are what GPUI does |
| Recovery and repair tools | No "Reconnect" button (the worker reconnects by itself), no "Start over" for an archive that cannot be opened (unlinking the number and linking again does the same), no manual poll refresh |
| Saving several attachments at once | One at a time, from each message's menu |

The interface language and zoom, the two a person was most likely to miss,
came back (see "The app"). docs/reports/phase-7.md, written before they did,
still lists them as next steps.

## Left out on purpose

| Feature | Why |
|---|---|
| The egui window's custom title bar setting | GPUI draws its own title bar on Linux and Windows and uses the native one on macOS; no setting needed |
| Anything automated: bots, scripting, scheduled or bulk sends | Never (AGENTS.md) |
| The demo tour, `--demo-page`, `--demo-shot` and `--demo-hover` | They drove egui's frame loop. The GPUI demo is `--demo` (and `--demo-long`, `--demo-numbers N`); screenshots are taken from the display (DEMO.md) |
| StallWatch (a log line for any frame over 250 ms) | It wrapped egui's update; `--frame-times` prints GPUI's frame gaps instead |
| The Windows Ctrl+Alt+Q fix | It restored text egui-winit dropped; GPUI reads text from the platform's own input |
