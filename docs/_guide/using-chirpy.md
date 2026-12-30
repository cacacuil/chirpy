---
title: Using Chirpy
description: Send messages, open chats from links, and use attachments, interactive messages, voice messages, calls, and keyboard shortcuts.
nav_order: 3
---

## The window

Chirpy's window has up to four columns. The **sidebar** is on the left, then
the **chat list**, the **open chat**, and the **info panel** when you ask for
it: click the chat's name at its top, or press `Ctrl+I`. The info panel has one
width and closes with its **×**, as every dialog does; dialogs open in the
middle of the window, and while one is open the wheel scrolls only the dialog.

The sidebar lists:

- **Inbox**, the chats of every linked number together, newest first, and
  **Mentions**, the chats where someone mentioned you.
- **Calls**, **Updates** and **Communities**, each a page of its own.
- **ACCOUNTS**: each linked number, with its picture, name, number, link
  state and unread count. The name is your label for the number, else your
  WhatsApp profile name. Choosing a
  number shows its folders: **Chats**, **Groups**, **Archived**, **Starred**
  (your favourite chats), and **Locked** while you have locked chats.
  Double-click a number to rename it there (Enter keeps the name, Escape
  leaves it, an empty name goes back to the WhatsApp name), or right-click it
  for **Rename**, **Number settings** and **Hide number**. `Ctrl+Shift+H`
  (Command+Shift+H on macOS) lists the hidden numbers here too, marked with a
  crossed eye, and takes them out again: one opens as any number does and
  stays hidden meanwhile (no notifications, not in the Inbox). Right-click
  one for **Show number**.
  **Link a number** adds another.
- **LABELS**, once you have made labels: choosing one lists the chats that wear
  it.
- **Settings** at the foot, with the count of linked numbers and whether they
  are in sync. Settings lists its pages on the left, under a search field and
  your number's profile: **General**, **Linked numbers**, **Privacy**,
  **Chats**, **Notifications**, **Calls**, **Storage**, **Business tools** and
  **Help and about**. Pages that set up one number at a time (profile, privacy,
  wallpaper image, business tools) show a pill per number when several are
  linked; **Number settings** in a number's menu opens its profile there.

The button at the left of the title bar, or `Ctrl+B` (Command+B on macOS),
narrows the sidebar to a rail of icons and widens it again. A window narrower
than about 1000 points shows the rail by itself, and the button waits until
the window is wide enough again; the chat list then gives up a little width,
and the info panel lies over the chat's right edge instead of squeezing it.
The window cannot be made smaller than 720 by 480 points at the zoom it opened
with; after changing the zoom, that least size follows at the next start. In the Inbox, tabs above the list show **All**, **Unread** and
**Mentions**, and with more than one number a filter picks **Every number** or
one of them; the filter stays on one line and scrolls sideways when the numbers
do not fit, its right edge fading while more lie past it. Chats are grouped under **Today**, **Yesterday** and **Earlier**.
When the list mixes numbers, a coloured dot on each chat's picture says which
number it is on, and the number's name shows on the row under the pointer and
on the open chat. A number that is offline shows one thin line above the list;
one that was unlinked or failed shows a box with what to do. A phone not heard
from for several days is said under its number in the sidebar, with a dot on
its picture, and above the list only while the sidebar is a rail.

The title bar names the open chat. The system's own window title never does,
so the taskbar and a screen share's window picker do not show who you are
talking to, and the lock screen names nothing. The search icon beside **+** at the top
of the list opens the palette, as `Ctrl+K` does.

A chat row shows the chat's picture, its name, the latest message or your
unsent draft, and its unread count. Icons mark a pinned or muted chat, and an
**@** marks one where you were mentioned. Right-click a row, or choose the three dots in an open chat's
header, for the chat's menu (see [Chats](#chats)). Click a row's picture, or
choose **View profile** in its right-click menu, to see the chat's profile in a
dialog without opening the chat; **Open chat**, under the name, opens it.

Banners above the chat list say when a number is offline (**Retry** reconnects
now instead of waiting), when it has been unlinked from the phone (**Link
again**), and when it could not start (**Try again**). While the phone sends a
newly linked number its history, a line says so with how far along it is, and
Chirpy says when the history is loaded.

## Writing

Type in the message box at the foot of the chat. Enter sends and Shift+Enter
adds a line. While a number is offline, Send keeps what you wrote in the
message box and says so. Chirpy reconnects by itself after a lost connection. Unsent text is
kept as a draft for each chat, and the chat list shows it.

The message box is one row. The **+** before it holds **Attach files**,
**Video message**, **Poll** and **Send location**. Inside the box, **Reply as** names the number
the message goes out from, and the **Emoji** button at its end opens the
picker (it also holds stickers and GIFs). The round button after the box sends;
while there is nothing to send, it is a microphone that records a voice note.

`:` followed by a name completes an emoji in the box. The emoji picker has a
search field and one list of every emoji, the ones you used last first and
then each category under its name; the row of category buttons jumps to one.
The **X** at its corner closes it, as the composer's button does. The hand
beside the search field chooses the skin tone people are drawn in; Chirpy
remembers it, and **Recent** keeps each emoji as you picked it. Flags draw only where your system font joins
them.

Mentions in a group are written with `@`. A list of the group's members opens
as you type; Up and Down choose, and Enter or a click picks. Choose **all** to
mention everyone where the group allows it. A draft you come back to keeps the
`@Name` text but not the pick, so it then sends as plain text.

When you write a new text message with a web link and pause for half a
second, Chirpy fetches that page, and its picture, directly (through your
proxy if one is set) and shows a preview card above the message box for the
first link. The card is sent with the message. Click the cross on the card to
send the link without a preview. Chirpy makes no preview while editing, with
files staged, or if your phone has link previews switched off. It never
contacts addresses on this computer or your local network itself.

A message that arrives with a link's preview shows it as a card under the
text: the page's picture across the card, its title, a line of its description
and its site. The picture is fetched from WhatsApp's servers, where the sender's
app put it, the first time the card is shown, and kept in the media cache;
Chirpy does not contact the linked site for it. Until it arrives, and for a
link whose sender attached only a small picture, the small one inside the
message sits beside the words. Click the card to open the link.

Right-click a message (or press Shift+F10 on it) to open its menu: **Reply**,
**Copy text**, **Star** or **Unstar**, **Pin message** or **Unpin message**,
**Forward…**, **Select**, **Edit** (your own messages), **Message info** (your
own messages), **Reload earlier messages** (asks your phone again for what came
before the message, to fill a gap), **Copy image** (downloaded photos),
**Save as…** and **Show in folder** (downloaded files), **Delete for everyone** (your own recent messages) and
**Delete for me**. Hover a
message to see two round buttons beside it: **React** opens a bar of quick
reactions (👍 ❤️ 😂 😮 😢 🙏) and a **+** that opens the emoji picker to react
with any emoji, and **Forward** forwards the message. Under a message,
a reaction chip shows each emoji and its count; click one to react with the same
emoji, or to take your own reaction back.

Choose **Edit** to change a message of yours. The composer says **Editing
message**; **Save** sends the change and Escape cancels. If WhatsApp refuses an
edit, the message keeps its earlier text. **Reply** quotes the message above the
box; Escape drops the quote.

**Message info** on your own message shows when it was delivered and read (or
played). In a group it follows each person's receipts while the panel is open.

**Forward…** opens a picker with a search field for your chats, and you can tick
up to five at once (one for a message already forwarded many times). The
message goes from the number that owns it.

Deleting a message asks which copy to remove. **Delete for everyone** revokes it
through WhatsApp. **Delete for me** removes your copy on this computer, your
phone and your other linked devices, and the local copy disappears only after
WhatsApp accepts the deletion. Neither can be undone. Deletions made on the
phone sync here too, and history replay cannot restore a deleted message.

A message you send takes the time WhatsApp's server acknowledged. Until the
server answers, it keeps this computer's time.

## Selecting messages

Choose **Select** in a message's menu. Every message then gets a check box. A
click ticks one and Shift-click ticks the run since the last one you ticked.
Escape or the close button ends the selection.

A bar replaces the message box and shows how many messages you chose, with:

- **Forward…**, which sends them together, in the chat's order, to the chats
  you pick;
- **Copy**, which puts them on the clipboard in WhatsApp's sharing format,
  with the time, date and sender in front of each message (below);
- **Save…**, shown when a selected message has a file that is already
  downloaded, which asks for one folder and saves those files into it;
- **Delete**, which offers **Delete for me** and, only when every selected
  message is yours and can still be revoked, **Delete for everyone**. Each
  asks first.

Deleted messages, notices, calls, polls and anything only your phone can show
cannot be selected, so they have no box.

## Copying

Drag over the words of a message or a caption to select them, then press
Ctrl+C (Command+C on macOS). Two clicks take a word and three the whole text;
**Copy text** in the message's menu copies the selected words too. A selection
does not reach across several messages. To copy a stretch of a chat, select the
messages as above and choose **Copy**. The clipboard then holds one line per
message, in chat order:

```
[18:21, 8/30/2026] Ada Lovelace: Hello from France!
[18:27, 8/30/2026] You: Sure, I will take a look
```

Attachments contribute a label such as `[photo]` and any caption; their files
are not copied. Your own lines carry your profile name, or "You" while you have
none. **Copy text** in a message's menu copies just that message, as plain text.

## Pinned and starred messages

**Star** in a message's menu marks it for you. A small star then shows beside
its time. **Starred messages** in a chat's info panel lists that chat's, and
the same command in the command palette lists every number's, newest star
first. Click one to open it in its chat, or the star at the end of its row to
take the star off. A locked chat's stay out of the list until its folder is
open.

**Pin message** pins a message for everyone in the chat. WhatsApp keeps the pin
for seven days, and a chat holds three pins at a time: Chirpy refuses a fourth
instead of replacing one. A bar under the chat's header shows the newest pin;
click it to go to that message, and the bar moves on to the next pin. A pinned
message carries a pin beside its time. The pin is written only once WhatsApp
accepts it.

## Stickers and GIFs

The **Emoji** button opens a panel with tabs for emoji, **Stickers** and
**GIFs**.

In a chat, stickers and GIFs play in their bubble and open nothing when
clicked; a click on one that has not downloaded yet only downloads it. Photos
and videos open in the viewer.

The sticker tab is one list too: **Recent**, **Favorites**, **Received**, and
each of your packs, one under the other, with the strip above jumping to one
and a **+** for adding more. Click a sticker to send it. The search
field finds stickers by emoji, by a word that names an emoji, or by pack name.
Sticker tiles move while you point at them.

Right-click a sticker to add it to or remove it from your **Favorites**, remove
it from **Recent**, or add it to or remove it from one of your own packs.
Favorites and Recent stay in sync with your phone.

Under **+**, paste a `signal.art` link from
[signalstickers.org](https://signalstickers.org) (or choose **Find packs**), or
open a `.wastickers` file, to **Import a pack**. Type a name under **Make your
own** and choose **Create pack** to start a pack of your own. A pack's header
sends it to the open chat and removes it after asking.

A pack someone sends you shows as a card with its name, its publisher and how
many stickers it holds. **View stickers** downloads the pack and shows them,
and **Add to my stickers** keeps it among your packs.

To turn a picture or a short video into a sticker, choose **Make a sticker
from a picture or video…** under **+** and pick a PNG, JPEG, WebP, GIF or MP4.
Drag the square to the part you want and size it with the slider; a picture
with a see-through background can keep it. Type the emojis that describe it,
so search finds it later, then choose **Send** to send it to the open chat or
**Add to favorites** to keep it. Chirpy makes a 512 by 512 pixel WebP of that
square on your computer. A video or a moving GIF becomes a moving sticker of
its first five seconds, without sound; the dialog shows the video's first
picture to place the square on.

GIF search uses GIPHY. Results load a page at a time, with **Load more**. GIF
search needs a GIPHY API key: a build may include one, or you can paste one
into the GIF tab (free at developers.giphy.com), and the tab says so while
there is none.

A sticker that carries a sound has a speaker in its corner; click it to play
the sound, and click again to stop it. A sticker or GIF in a chat is shown
still while the window is not in front.

## Attachments

Send files with **Attach files**, drop them on the chat, or paste a picture or
copied files with Ctrl+V (Command+V on macOS) when the message box has no text.
Staged files wait above the message box, pictures with a thumbnail, and the
send button sends them with whatever you typed as the caption. Remove a staged
file with its **Remove** button.

While a file goes out, a strip above the message box shows how much has gone
and roughly how long the rest takes. Its **X** stops the send; once the file
has gone to WhatsApp it is too late, and the strip stays until the message is
out.

Pictures go as photos, which WhatsApp shows inline but compresses. While files
are staged, a **Send as files, in their original quality** switch sends them
unchanged, as documents. Videos go as playable video messages only when they
are MP4; other formats go as documents.

On a staged picture, **Edit picture** opens the picture editor, which grows
with the window. Its tools are along the top, each named under its icon:

- **Crop and turn**: drag an edge or corner to resize the region you keep, drag
  inside it to move it, and use **Turn left**, **Turn right** and **Reset**. The
  arrow keys move the region, and Shift with an arrow resizes it.
- **Draw**: drag on the picture to draw, in the colour and thickness (thin,
  medium or thick) you pick.
- **Text**: type a line and press Enter or **Add**, in the colour you pick.
  **Background** writes it on a rounded box of that colour instead, in black or
  white, whichever reads better.
- **Emoji**: click an emoji to put it on the picture.
- **Stickers**: click one of your stickers (favourites, recent ones, your packs
  and stickers people sent you) to put it on the picture.

Text, emoji and stickers land in the middle of the kept region; with the Text,
Emoji or Stickers tool, drag one to move it. **Undo** takes back the last thing you drew or put on.
Turning the picture carries everything round with it, and text stays upright.
**Done** keeps the change. The file you picked is not changed, and editing the
picture again starts from the original with your crop and marks. A sticker goes
on as a still picture. Text and emoji
are drawn in your system's fonts, so they can look slightly different on
another computer's screen than in the editor.

With one photo staged alone, **View once** under it sends the photo to be
opened one time, on a phone. It is offered for a photo only, not for one sent
as a file, a video, or anything in a channel. A view-once message you receive
shows as a card with a round **1**, what it was (**View once photo**, **View once
video**, a voice message) and **Open it on your phone**. WhatsApp keeps these for
the phone alone, so no linked device opens one.

Incoming pictures, stickers, voice messages and GIFs up to 64 MiB download as
they come into view. Videos, documents and anything larger wait for a click.
Click one (**Click to download**) and it downloads whatever its size. A video
waiting for a click shows the preview WhatsApp sent with it and a download
button with its size; a click fetches and plays it. A failed
download says so and offers a retry. If an attachment has expired, Chirpy asks
your phone to upload it again.

Pictures and videos sent as a WhatsApp album appear together in a grid. A
document shows its name and size, and a click opens it with your system's
program.

**Save as…** in a downloaded attachment's menu keeps a copy wherever you
choose, and **Show in folder** opens its folder. **Save all…** at the top of a
chat's **Media, links and docs** copies every picture, video, audio file and
document of the chat that is on this computer into one folder you choose, the
older ones not yet listed included, and says how many were not downloaded yet.
Where Chirpy keeps downloads is set under **Settings > Storage**.

## Locations

**Send location** opens a dialog that takes a spot as text: a pair of
coordinates such as `-23.5505, -46.6333`, or a link to a spot on Google Maps,
Apple Maps, OpenStreetMap, or a `geo:` URI. The dialog shows the spot read from
your text, with **Open in a map**, before anything is sent, and refuses text it
cannot read ("That is not a location.").

Chirpy reads the text on this computer and fetches nothing: no map, no place
name, and no address. Short links such as `maps.app.goo.gl` only say where they
lead when opened online, so the dialog asks for the full link or the
coordinates. What goes out is a pin that stays where it was sent; Chirpy cannot
share a moving live location.

A location in a chat is a card with the place name and address when the sender's
phone sent them (otherwise its coordinates). It opens OpenStreetMap in your
browser. A live-location share shows the position this linked device received;
later positions go only to the phone, and Chirpy marks that.

## Interactive messages

Business templates and button messages show their image above the formatted
text, with the options in separate rows. You can select the message body, use
**Copy text** to include its option labels, and find these messages through
search.

- **Web links** open in your browser when clicked.
- **Reply buttons** send the selected response immediately, quoting the original
  message. Chirpy sends only the button's own choice, never a guessed text.
- **Simple lists** open a dialog with section headings and descriptions. Select
  an item to send it. Opening or closing the dialog sends nothing.
- **Copy-code buttons** copy the supplied code to your clipboard without sending
  a message.
- **Unavailable options** are shown disabled with "Some of this works only on
  your phone." Forms, payments, shopping flows, calls and carousel choices need
  WhatsApp Web or your phone.

Replies need a connection and a writable chat. Carousel messages keep each
card's image, text and actions together; web links and copy-code buttons work on
a card. A **This message is only on your phone.** note marks content Chirpy
cannot display, such as embedded videos, documents and templates that carry only
a reference to server-side text.

## Videos and photos

Click a video to download it to the local cache and play it in its message,
with a seek bar, the time, a sound switch, and a speed chip that cycles 1x,
1.5x and 2x. Click the video again to pause it. Round video messages play inside
their circle. One video plays at a time: a voice message or another video stops
it, and a video pauses once its message has been off screen for a moment. The
built-in player supports H.264 video in MP4 files; other formats open in your
system player. Videos over the [64 MiB limit](#attachments) download when you
click them.

Click a downloaded photo to open it in the viewer, which fills the window.
Its top names who sent it and when, with **Save as…**, **Star**, **Forward…**
and **Delete for me**. Right-click the photo for **Copy image**, which puts
the picture itself on the clipboard to paste into another app; a downloaded
photo's menu in the chat has it too. The arrow keys, or the arrows at its sides, step
through the chat's other photos and videos, which also line its foot as
thumbnails to click. **All media** shows the chat's media grid, the face
button reacts, **Reply** quotes the photo in the composer, and **Done** or
Escape closes the viewer. A video plays in place, where Space pauses, M mutes
and S cycles the speed. A photo opened from **Media** in the chat menu (below)
opens the same viewer, and Escape goes back to the grid.

GIFs download by themselves within the 64 MiB limit and loop without sound in
the message. A click on a GIF opens it in your system player. With the
desktop's reduced motion setting on, GIFs and stickers hold still, and a window
that is not in front shows only their first frame.

## Polls

Choose **Poll** beside the message box to open **New poll**: a **Question**, two
or more answers (**Add an answer** for more), and **Allow more than one
answer**. **Send poll** sends it. Click an answer in a poll to vote. **Show votes** under a poll opens **Poll results**, with
each option's voters and the time of their votes. A poll that arrived with
your history asks the phone for its earlier votes when you scroll to it; until
they are in, the line under the poll says so in place of a count, and the
dialog says earlier votes may be missing.

## Voice messages

Voice messages play in the chat with a seekable waveform and a speed chip for
1x, 1.5x and 2x; the pitch stays the same at every speed. A chat remembers the
speed you chose in it, and a chat where you never chose one plays at the speed
you used last. A sticker's sound always plays as recorded. Audio files show a
seek bar instead. Only one plays at a time: starting a voice message or a video
stops the one before. The first play sends a played receipt, so your phone marks
the voice message as heard.

When the message box is empty, the send button is a microphone. Click it
(**Record a voice note**) to start recording; live bars show the level. Send
the recording with the send button, or discard it with **Discard voice
message**. Chirpy raises the volume of quiet recordings. Starting a reply before
recording includes the quoted message. While someone else records one, the
chat header says so.

## Video messages

**+**, then **Video message**, opens your camera in a circle so you can frame
the picture first. Nothing is recorded until you press **Record**; the take
runs for up to one minute, with your microphone, and **Stop** ends it.
**Send** posts it as a round video message, **Record again** starts over, and
closing the dialog discards the take and lets the camera go. A reply started
before recording includes the quoted message. Chirpy uses your system's
default camera and microphone.

## Calls

The phone and camera buttons in a person's chat header start a voice or a video
call; while that chat has a call, a hang-up button takes their place. The call
screen opens as soon as you press the button and says **Connecting…**, then
**Calling…**, then **Ringing…** once the other phone rings, with a ringback
tone. Hanging up before then cancels the call.

An incoming call takes over the window with the caller's picture, the number it
reached, and **Answer** and **Decline**. It also raises a desktop notification
and plays a ringtone until it is answered, declined or given up. A locked
chat's call shows only "Locked chat".

During a call the screen shows the length of the call and controls for **Mute**,
**Camera** (**Turn camera on** and **Turn camera off**), the **Microphone** and
**Speaker** pickers under **Devices**, and **Hang up**. Mute tells the other
side, as on the phone. The arrow back (**Back to chats**) puts the call aside:
it keeps running in a bar with **Return to call** and you can read and write in
any chat. Only hanging up ends a call.

In a video call the other side's picture fills the window and yours sits in a
corner. In a voice call the camera button reads **Start video** and asks the
other side to switch to video; when they ask, the screen says "Wants to switch
to video: turn on your camera to answer". A computer without a camera, or with
one another program is using, still takes part in a video call: you see the
other side and your camera stays off.

**Share screen** in a video call sends your screen in place of your camera.
Chirpy asks first, since everyone in the call then sees your whole screen
with anything that appears on it; with more than one screen connected, the
question lists them and you choose which to share (the main one is chosen
to begin with). The call says "You are sharing your
screen" for as long as it does. **Stop sharing your screen** puts your camera
back as it was, and so does the camera button; hanging up ends the share too.
The screen is sent as the call's video, at up to 720p, so small text reads
best in a large window. A group call is told that your picture is a screen; a
call with one person shows it where your camera was. The first time, macOS
asks you to allow Chirpy under **Screen Recording** in System Settings. A
voice call has no Share screen button: start video first. On Linux the button
appears in an X11 session; under Wayland Chirpy cannot capture the screen
yet, so it is not offered there.

When the other side shares their screen, it arrives as their video and the
call says **Sharing their screen** beside their name. In a group call the
person's tile carries a screen sign and shows their screen whole instead of
filling the tile.

Your picture follows the connection. A call starts at a moderate quality and
rises to 720p at 25 frames a second while the other side reports a clean
connection, and Chirpy sends a smaller picture rather than one that freezes
when it does not. Chirpy cancels echo itself, so you can call with speakers and
a microphone, and it turns down steady background noise and raises a quiet
microphone, but it never changes your system's microphone volume. A call starts
with the system's default microphone and speaker and the first camera; the
pickers move the running call to another device without changing your system's
defaults.

One call at a time across all your numbers: an offer to another number while a
call is up is declined there. Every call takes its place among the chat's
messages: who called, voice or video, how long it lasted, or that it was missed.


**Calls** in the sidebar lists every call of every number in the chat list's
place, newest first, with **Call back** on each row and **No calls yet** when it
is empty. Escape, or any other page of the sidebar, returns to the chats.

If you click a call link in a message (`/voice/`, `/audio/` or `/video/` on
`call.whatsapp.com`), Chirpy asks **Join the call?**, then joins with your
microphone on (and your camera for a `/video/` link). Such a call has no chat
and appears in **Calls** as **Call link**.

**New call link** on the Calls page asks WhatsApp for a link of your own, for
a voice or a video call, from the number you choose when several are linked.
Chirpy copies it to the clipboard and keeps no copy: paste it to the people
you want in the call. Anyone who has the link can join, so share it as you
would a key.

### Group calls

Group calls are experimental and off by default. Turn them on under **Settings
> Calls > Group calls (experimental)**. With them on, a group's header has the same
call buttons as a person's, a call to one of your groups rings here, and the
call screen shows a tile for each person on the call, with your own tile among
them. Group video can freeze every few seconds, because group calls do not yet
rebuild lost video as one-to-one calls do. With them off, a group has no call
button, and an incoming group call rings on your phone only; Chirpy then shows a
notification saying who is calling and that you can answer on the phone. If
WhatsApp has not turned on group calls from a computer for your account,
starting one says so: ask someone in the group to call it, and answer here.

## Updates

**Updates** in the sidebar shows the number's status updates, the stories
WhatsApp keeps for 24 hours. With several numbers linked, a pill per number
picks whose updates to see. Each person who posted appears once, your own
**My status** first, with a ring while there is something you have not seen.
The list takes the chat list's place; click a row to open their posts on the
right, and step through them with **Previous** and **Next** or the Left and
Right arrow keys. Escape goes back to the list, and again to the chats. The posts of the last day arrive from
the phone when the number links and again when it reconnects, so the page fills
without anyone having to post while Chirpy runs.

Under the statuses, **Channels** lists the channels the number follows, newest
post first; a row opens the channel. **New channel** creates one.

A post you see on screen is marked seen, and the read receipt goes to the poster
when read receipts are on for the number, as for chat messages. A picture
downloads in the background; a video downloads when you reach its post and then
plays there, with the controls a video in a chat has. A picture or video that
cannot be downloaded offers **Try again**. Posts older than 24 hours disappear on
their own.

**New status** opens the composer. **Type a status** of up to 700 characters
and pick one of the background colours, or **Add a picture or video** (an MP4 of
up to a minute) with an optional **Caption**, then **Post**. It goes to the audience your phone's status privacy setting names,
never a wider one. A restricted audience that resolves to nobody refuses the
post, and Chirpy says so. Chirpy cannot reply to a status. The page opens over
the window rather than beside the chat list.

## Chats

A person without a saved contact or profile name shows as their phone number.

To start a chat with a contact, search for them in the palette (`Ctrl+K`) and
press Enter. To start one with a number that is not in your contacts, press the
**+** at the head of the chat list (**Chat with a number**, also a command in
the palette). Enter the number with its country code under **Phone number**,
choose which of your numbers to **Start from** if you have several, and choose
**Start chat**. The chat exists here until the first
message goes out. Type a **First name** or **Surname** as well to save the
person as a contact, also in your phone's address book: WhatsApp checks the
number first, and says so if it is not on WhatsApp. A contact someone shared
with you has **Message** and, until you have saved the person, **Add contact**,
which opens the same form filled in. A number written with a leading `+` or `00` is used as it is;
one without is read the way someone in your account's country would dial it.

To make a group, open the same form and choose **New group**. Search for
contacts, tick the people to add (they appear as chips above the list), choose
**Next**, give the group a name, optionally **Choose photo** (you can crop it),
and choose **Create group**. You are the group's admin and the new group opens
at once. When WhatsApp does not add someone because of their privacy settings,
Chirpy names them in a notice.

The palette (`Ctrl+K`, Command+K on macOS) searches your chats, contacts and
messages (from the archive on this computer), and lists commands such as
**New chat**, **Chat with a number**, **Link a number**, **Settings**, **Toggle
sidebar**, **Mark all as read** and **Switch to** a number. Tab changes what is
searched; Enter opens or runs the highlighted result. Names match as you type
parts of words, ignoring case and accents. A message result takes you to the
message in its chat.

`Alt+Down` and `Alt+Up` open the next and the previous unread chat down or up
the list. `Ctrl+1` to `Ctrl+9` show the chats of the first nine numbers; a
number's key shows beside it in the sidebar under the pointer.

**Search in this chat** (the magnifier in the chat header) opens a bar with that
chat's matches, newest first. A match takes you to its message, loading older
history toward it when needed. A calendar button beside the field narrows the
matches to one day, and Escape closes the calendar, then the day, then the bar.

Chirpy keeps your place when you scroll through older messages. It pages
through the archive first and asks your phone only once the archive has nothing
older. A line marks where the unread messages begin. Chirpy sends read receipts
only while the window is in front, and never while it is locked.

While you are away from the newest message, a round button with a down arrow
sits over the bottom right corner of the messages. Click it to return to the
newest message. A number on it counts the messages that arrived from others
while you were away.

A chat's menu has the same choices in the row's right-click menu and the header's
three dots: **Pin** or **Unpin**; **Mute for 8 hours**, **Mute always** or
**Unmute**; **Archive** or **Unarchive**; **Lock chat** or **Unlock chat**;
**Mark as read** or **Mark as unread**; **Add to favorites** or **Remove from
favorites**; the chat's **Labels** (a check shows those it wears); its
**Notification sound**; **Disappearing messages**; **Media**; **Export chat…**;
**Clear chat…**; **Delete chat…**; **Block contact** or **Unblock contact** for a
person; and **Leave group…** or **Leave channel…**. The header's three dots
begin with **Close chat**, which leaves the chat and shows the empty pane
again; Escape does the same, one step at a time: it first closes what is open
in the chat (ticked messages, the emoji panel, the search, a quote or an
edit, the info panel), then the chat. What you had typed stays as the chat's
draft, and Escape never closes a chat over a recording or files waiting to
be sent. Pinning, muting, archiving,
favourites and locking apply on your phone too. **Clear chat** and **Delete
chat** need a connection and ask first; the chat leaves this computer only once
your phone has agreed.

**Disappearing messages** offers **Off**, **24 hours**, **7 days** and **90
days**, with the current one checked, where the chat has a timer to set. In a
group, only the people who may edit its info can change it.

To block someone, choose **Block contact** and confirm. Blocking keeps the
conversation and its history; in its place of the message box the chat says
**You blocked this contact**, with **Unblock**. A channel, a group you left and a
group where only admins post say so there too. **Settings > Privacy > Blocked contacts**
shows the number's blocked people and unblocks them, including people with no
chat on this computer.

**Export chat…** saves the messages stored on this computer as a text file, or
as a ZIP with the downloaded attachments. See
[Chat exports](../_reference/settings-and-files.md#chat-exports).

Click the chat header, or press `Ctrl+I` (Command+I on macOS), to open the info
panel beside the chat. It shows the picture,
the name and number or the members, the disappearing-messages setting, and the
chat's actions. For a person it has **Add to contacts** (or **Rename** once
saved), which asks for a **First name** and **Surname** and saves them through
your phone's contact sync. Below it are **Media, links and docs**, a **Mute
notifications** switch, the groups you share with them on that number (click one
to open it), and **Block**. For a group, a pencil beside the name and beside the
description edit them where WhatsApp lets you, and **Change photo** and **Remove
photo** change the picture.

A group's info panel lists the first 20 members with a **Group admin** tag, and
**View all** for the rest. Click a member, or a sender's name on a message in
the group, to see their own panel, with **Back** to return. For a group you run it also lets you manage it:

- **Invite via link** shows the group's `https://chat.whatsapp.com/` link, with
  **Copy link** and, for admins, **Reset link**, which asks first and turns the
  old link off. Anyone with the link can join, so share it only with people you
  would add yourself. Chirpy keeps the link only while the panel shows its
  group, never on disk.
- **Add members** opens the same list as **New group**, without the people
  already in it. When someone's privacy settings do not let you add them,
  Chirpy names them; send them the invite link instead.
- **Group permissions** has four switches that move once WhatsApp accepts the
  change: what members may do (edit the group's settings, send messages, add
  other members) and whether admins approve new members.
- Each member's **…** menu has **Make group admin**, **Dismiss as admin** and
  **Remove from group**, which asks first.

Members who are not admins see **Add members** and **Invite via link** only when
the group lets every member do so. **Leave group** (in the panel and the chat
menu) asks first and can archive the chat too. A group you left stays in your
chats with its messages.

**Media** in a chat's menu opens three tabs, **Media**, **Docs** and **Links**,
with counts. **Media** is a grid of the chat's photos and videos, newest first,
with **Show older** past the newest 200; a tile opens large and you step through
with the arrow keys. A document row goes to its message, and a link row opens in
your browser. A locked chat's media is not listed.

## Links

A group invite link (`chat.whatsapp.com`) clicked in a message, a link preview or
a button opens a **Group invite** dialog with the group's name, size and
description, **Join as** a number when several are linked, and **Join group**,
**Request to join** or **Open chat**. Chirpy never joins a group by itself.

Chirpy can also open a chat from outside. The Linux packages register the
`whatsapp:` and `wa:` link schemes, and the Windows `.msi` installer registers
`whatsapp:` unless another program already opens it. A copy run from the `.zip`
registers nothing.

```sh
xdg-open 'whatsapp://send?phone=20123456789'
chirpy 'https://wa.me/20123456789?text=Invoice%20%23123%20is%20attached'
chirpy +20123456789
chirpy 'https://chat.whatsapp.com/AbCdEf1234567890XyZ'
```

A number on its own, a `wa.me` or `api.whatsapp.com` link, and the
`whatsapp://send?phone=` URI all name the same chat. It opens on the number that
has that chat, else the one on screen. A `text=` template lands in the message
box without being sent, and only into an empty box: it never replaces a draft
you wrote. A group invite link given to `chirpy` shows the same invite dialog.

When Chirpy is already running, the link brings its window forward on that chat
rather than starting a second copy. While the app lock is up, links wait for the
unlock. An unreadable argument opens nothing and says so.

A `https://wa.me/...` link opened in a browser still opens WhatsApp Web: the
desktop decides what a web link means. Use the `whatsapp:` form, or `chirpy`.

## Channels

A channel link (`whatsapp.com/channel/...`) clicked in a message opens a
**Channel** dialog with its name, follower count, a verified badge when it has
one, and its description. **Follow** (with **Follow as** a number when several
are linked) follows it and opens it; a channel you already follow opens with
**Open channel**. Chirpy has no channel directory to browse: WhatsApp's channel
search is not available to linked desktop clients, so a channel is found through
its link.

**New chat** › **New channel** creates a channel on the number you choose, with a
name and an optional description. Anyone with its link can follow it.

In a channel you own or administer, the message box posts text. Chirpy does not
post pictures, files, voice notes, stickers or polls to a channel, nor reply to,
edit or delete a post there; use the phone for those. In a channel you only
follow, the message box says that only its admins can post.

## Locked chats

**Lock chat** in a chat's menu moves it into a **Locked** folder: it leaves the
chat list, search and the unread count, and never raises a notification. The lock
syncs with your phone and other linked devices.

Choose **Locked** under a number in the sidebar and type your local code to open
the folder; the first time, Chirpy asks you to set a code of at least six
characters. The code is separate from your phone's and from the app lock, and
adds no encryption beyond the encrypted message archive. Leaving the folder, or
locking the window, hides the chats again.

## Labels

Labels sync with your phone both ways. On a WhatsApp Business number they are
its business labels; on a personal number WhatsApp shows them as lists. Nobody
you chat with sees them. Create them under **Settings > Business tools >
Labels**, per number: choose a name and one of ten colours and choose
**Create**. Chirpy keeps up to twenty per number. A pencil renames or recolours
a label, and the bin deletes it; its chats keep their messages.

A change made here shows at once and reaches the phone while the number is
connected. A label made while the number is offline reaches the phone, with its
chats, the next time it connects; labels made in Chirpy before it synced them go
to the phone the same way. WhatsApp numbers its label colours, and Chirpy draws
the phone's in its own ten, so a colour picked on the phone can look a little
different here. The phone's system lists (Unread, Favourites, Groups) are not
labels and do not show here.

A chat can wear several labels. The **Labels** part of a chat's menu lists them
with a check beside those the chat wears; click one to add or remove it. A label
also appears under **LABELS** in the sidebar, where choosing it lists only the
chats that wear it.

## Business profiles and catalog

When a person you chat with is a WhatsApp Business account, their info panel
shows **Business account** with what their profile says: the description,
category, address, opening hours, email and websites. The hours fold into one
line saying whether the business is open now and until when, by the business's
own time zone; click it for the whole week, today's in bold. A website opens in your browser. Chirpy asks WhatsApp for it the first
time you open the panel in a session; nothing is shown for anyone else.

If a number you linked is a WhatsApp Business account,
**Settings > Business tools > Business profile** shows its profile. **Edit**
changes the description, address, email and up to two websites, and **Save**
writes them to WhatsApp; the category and hours are changed in the WhatsApp
Business app.

While a linked number is a WhatsApp Business account, the sidebar has a
**Catalog** page under **Communities** (**View catalog** in Settings opens it
too). It lists the number's own products with their pictures, prices and
whether a product is hidden or out of stock; click one to see it whole beside
the list, with its description and its link. With several business numbers,
the chips at the top choose whose catalog shows, and **Refresh** reads it
again. Products are added and changed in the WhatsApp Business app, and a
number that has none yet shows an empty catalog. When the catalog cannot be
read, Chirpy says what to look at, shows the line the protocol library gave
for the step that failed (it names no account and no product, and is what a
bug report needs), and offers **Try again**. Chirpy cannot show other
businesses' catalogs yet: the protocol library reads those only with an
application key Chirpy does not have. Chirpy never sends greeting, away or other
automatic messages.

## Quick replies

Quick replies are texts you save under a short word, as in WhatsApp Business.
They sync with your phone both ways. Add, change and delete them under
**Settings > Business tools > Quick replies**: type a shortcut and the reply
and choose **Add**; a pencil changes one and the bin deletes it. A change needs
the number to be connected, and shows once WhatsApp accepts it.

In a chat, type `/` and the start of a shortcut. Chirpy lists the matching
replies of the number you are replying from; pick one with Enter or a click and
its text takes the place of the shortcut in the message box. Nothing is sent
until you send it.

## Communities

**Communities** in the sidebar lists the WhatsApp Communities of every connected
number, each with its **Announcements** group and its groups. **Open
Announcements** and the groups you are in open their chats; under **Groups you
can join**, **Join** joins a group and then opens it. The search field filters
communities and groups by name, and **Refresh** reads them from WhatsApp again.

**+** beside Refresh makes a community from the number you choose: a name and,
if you like, a description. WhatsApp starts it with its announcements and a
general chat. On the card of a community you run, **+** beside its name makes
a new group inside it, through the same steps as **New group**.

In a community's group, a line in the chat header names the community, and a
**Community** button beside the search switches between its groups or chooses
**View community**. The info panel shows a **Community** card. The community
itself is not a chat, so it appears only under **Communities**.

## Notifications and the tray

Chirpy shows a desktop notification for a message in a chat you are not looking
at. With several numbers linked, the title names the number. Clicking a
notification opens the chat at the message it announced; while the app lock is
up, it opens after you unlock. Muted chats do not notify, and a number with
**Notifications** off in Settings is silent while staying connected.

On macOS, a build of Chirpy without an Apple developer signature (every build
so far) shows its notifications through macOS's older notification service,
since the current one refuses unsigned apps. They look the same and clicking
one still opens its chat, but a call's notification has no **Answer** and
**Decline** buttons: clicking it brings up the call. They are allowed or
silenced under **System Settings > Notifications > Chirpy**.

To keep messages off the screen, turn off **Show who wrote and what in
notifications**: notifications then say only "New message". **Message sound** and
**Mention sound** under **Settings > Notifications** choose the sounds, and a
chat's own **Notification sound** is in its menu. A group's mention of you, or a
reply to you, uses the mention sound. Group messages always sound.

The tray icon (the menu-bar icon on macOS) shows how many chats are unread and
has **Show Chirpy**, **Lock Chirpy** and **Quit**. The app icon in the Dock,
launcher or taskbar shows the unread count too where the platform supports it.
Closing the window keeps Chirpy running while the desktop shows a tray icon (on
macOS, always): Chirpy then minimizes the window instead of closing it (hides it
with the app on macOS), and the tray's **Show Chirpy** or launching the app again
brings it back. A Wayland desktop may refuse to restore a minimized window; use
the tray there. Without a tray icon, closing the window quits. Where the platform
allows it, **Settings > General > Start at login** starts Chirpy with your
session, minimized.

`Ctrl+Q` (Command+Q on macOS), **Quit** in the tray menu, or `chirpy quit` in a
terminal quits the running copy; `chirpy quit` does nothing when none runs.
**Settings > General > Pause other media while recording or playing** pauses
music in other apps while you record or play sound, where the platform allows.

## Keyboard shortcuts

| Keys | What it does |
| --- | --- |
| `Ctrl+K` | Open the palette |
| `Ctrl+B` | Widen the sidebar or narrow it to the rail |
| `Ctrl+,` | Open Settings |
| `Ctrl+I` | Show or hide the chat's info panel |
| `Ctrl+L` | Lock Chirpy (when an app lock is set) |
| `Ctrl+Shift+H` | List the hidden numbers in the sidebar, or take them out again |
| `Ctrl+1` to `Ctrl+9` | Show the chats of the first nine numbers |
| `Alt+Down`, `Alt+Up` | Open the next or the previous unread chat |
| `Escape` | Close the open dialog or page, drop a quote or an edit, then close the open chat |
| `Ctrl+Q` | Quit |
| `Ctrl+Plus`, `Ctrl+Minus`, `Ctrl+0` | Zoom in, zoom out, reset the zoom |
| `Enter`, `Shift+Enter` | Send; add a line |
| `Ctrl+V` | Paste text, or stage a copied picture or files |
| `Shift+F10` | Open a message's menu from the keyboard |
| `Tab`, `Shift+Tab` | Move keyboard focus; Enter or Space presses a control |

On macOS, Command takes the place of Ctrl.

## Screen readers

Controls carry roles and icon-only controls carry names, through the system's
accessibility interface. Tab reaches every control, with a visible focus ring.
This has not yet been tried with a screen reader, so treat it as a start.
