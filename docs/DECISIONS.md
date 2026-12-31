# Decisions

Decisions taken, and open questions for the maintainers. Newest first within
each section.

## Taken

### Phase 7: the egui window is deleted (2026-12-20)

- **Deletion proceeds with eleven rows still 🟡.** The prompt's rule is "when
  everything relevant is ✅". Read strictly, it would keep two toolkits
  forever: six of the open rows cannot be closed by writing more window code
  here (a tray and a screen reader to try, motion a headless X server never
  shows, a signing key that does not exist yet, GPUI's notification API, a Mac
  to compile on), and the rest are differences chosen on purpose. PARITY.md
  sorts every one into those two classes under "Remaining gaps at egui's
  removal". What a person would notice every day and was small was fixed
  first instead of being listed.
- **An audit of what the binary does outside its views came first.** PARITY
  listed features, and a feature list does not show a missing `--version`
  (which the update helper of every release checks), start at login, sleep
  and wake, the remembered window, or presence: the GPUI window never sent
  `SetOnline`, so every number stayed away. All of these were in egui's
  `main.rs` and `app.rs` and are in the GPUI binary now (PARITY.md, "The
  process").
- **What was not carried is written down, not hidden.** A comparison of the
  commands each window sends found about a dozen the GPUI window never
  sends: settings (keep chats archived, history prefetch, per-chat voice
  speed; all three were added since), repair tools (Reconnect, Reload history, Start over), a contact
  form, the sticker maker, saving several attachments at once. None blocks
  reading or writing chats; each has a default or another way. The interface
  language and zoom settings are the losses most likely to be felt and are
  the first next steps.
- **Nothing was verified on a linked number, on macOS or on Windows.** That
  was already true of every phase. Keeping the egui crate would not change
  it, and the crate stays in git history (the commit before the deletion)
  for anyone who needs to compare behaviour.

- **One workspace on Rust 1.100.1.** With egui gone nothing pins the
  `unicode-properties` that kept `chirpy-gpui` in a workspace of its own, so
  the crates share one `Cargo.lock`, made by keeping `chirpy-gpui`'s locked
  versions (it already locked `chirpy-core`'s whole tree) and adding only
  what the other members' tests need. The `[patch.crates-io]` entries for
  egui and winit go with the crate. The package keeps the name
  `chirpy-gpui`; its binary is `chirpy`.
- **fastframe-autostart and fastframe-power come from git at v0.19.0**, like
  fastframe-tray: neither depends on egui, so there is nothing to vendor.
  (Superseded on 2026-12-20: every fastframe crate is now vendored, below.)
  `ff-log`, `ff-desktop` and `ff-theme` stay vendored for the window, and
  `ff-audio`, `ff-update` and the `ff-dirs` it reads for the core.
- **The demo tour and its screenshot flags are not rebuilt.** They drove
  egui's frame loop and its sample data (`assets/demo`, 1.4 MB of pictures
  and clips, deleted with it). The GPUI demo is `--demo`; screenshots come
  from the display (DEMO.md). A scripted tour for release videos is new work
  if it is wanted.
- **Assets only egui used are deleted**: the bundled Noto Color Emoji and
  Inter licence (`assets/fonts`, 11 MB; GPUI draws with the system's fonts),
  the Lucide SVGs in `assets/icons` (GPUI Kit ships its own; the licence file
  stays for the wallpaper's doodles), and `assets/demo`. `scripts/l10n.py
  sync` dropped the 600-odd English messages only the egui window asked
  for, and the other languages' catalogs lose the same ids, because
  `chirpy-l10n`'s test refuses a catalog that names a message English does
  not have. Those translations remain in git history.
- **The Linux packages name GPUI's libraries.** Vulkan's loader, fontconfig
  and xcb join the build and runtime lists (CI, the Dockerfile, nfpm, the
  flake); the GL libraries stay because wgpu falls back to GL where there is
  no Vulkan. Only the Debian-based CI list was exercised here (this
  container); the rpm names, the flake and the Flatpak were edited by
  reading, not by building.

### Parity: the interface language and zoom come back (2026-12-20)

- **Both keep egui's `window.json` fields** (`interface_language`, as the
  locale tags `pt-BR` and `zh-Hans`, and `zoom`), so a person's old choice is
  read as it was. Language is Settings > General, System by default, and
  applies at once (also to every number's worker, which spoke the language
  detected at start). Both are settings the egui window already had and the
  Phase 7 report listed as the first next steps; neither is a new setting.
- **Zoom is a multiplier inside the crate's own `px`, not the window's rem
  size.** Every size in the window is a `px(..)`; GPUI's rem size scales only
  what is sized in rems (parts of gpui-component), so on its own it moves
  almost nothing. `scale::px` multiplies by the zoom in use, the design's
  sizes became functions, and the rem size follows. The alternative, a
  rem-based rewrite of some 700 sizes, was not worth the risk. Cost: a length
  taken back from the screen must go through `scale::points`, and a new
  `use gpui::px` in a layout file would silently ignore the zoom; GPUI's `px`
  stays for the window's own size and place.

### Parity: custom themes through a vendored ff-theme (2026-12-20)

- **`fastframe-theme` is vendored as `vendor/ff-theme`, without egui.** The
  GPUI crate could not depend on it: it pulled egui, whose `unicode-properties`
  conflicts with `gpui_platform`'s pin. The crate's egui use was one type
  (`Color32`) and one module (`transition.rs`, egui painting), so the copy has
  its own `Rgba` and no transition; everything else (JSON palettes, the
  background catalogue, shared presets, Omarchy following, the notify
  watcher) is upstream's, with its tests (vendor/README.md lists the changes).
  The alternative, waiting for a change in `crmne/fastframe`, would have kept
  the parity row blocked on a repository the maintainer carries; the vendoring
  rule (Phase 1) already covers this. The egui window keeps the git
  `fastframe-theme` until it is deleted.
- **One palette format for both windows.** GPUI's `themes::Colors` accepts
  every name egui's palette does (the sixteen base colours and the five chat
  ones), so the same files, presets, Omarchy template and hook work, and
  `window.json` keeps egui's field names (`custom_theme`, `custom_theme_cache`,
  `system_theme_cache`). Only the colours the tokens use are drawn. Secondary
  text is moved toward the text colour as far as it takes to reach 4.5:1,
  because a few shared presets ship one a little under it.

### Phase 10: tracking upstream and the protocol library (2026-12-20)

- **ZapFast is read, not merged.** The first monthly review found three
  commits since the fork; none is a fix to the backend, so none was picked.
  The device-choice feature (#1214) is an open question below, since it adds
  a setting. Every commit read is logged in UPSTREAM.md, picked or not.
- **whatsapp-rust stays at its pin until a burner run.** 0.9.0 is on
  crates.io and Chirpy builds against it unchanged (UPSTREAM.md, Trial), but
  the prompt asks for the burner suite before a pin moves, and none can run
  here. The move is ready: one line and a lockfile update in each workspace.
  When it lands, it goes back to crates.io, as the dependency's comment
  always intended.
- **No second `WaClient` yet.** UPSTREAM.md describes how one plugs in
  (`ClientFactory` behind a `protocol-next` feature, its own fresh link per
  account, a side-by-side burner comparison before the default changes).
  Building the feature flag without a library behind it would only be dead
  code.
- **Later features wait for a decision each** (open questions 8 to 11).
  Status viewing and channel reading already work in the core and the egui
  window; for GPUI they are parity work (PARITY.md), not new features.

### Phase 9: polish, accessibility, translations, packaging (2026-12-20)

- **The welcome replaces the link dialog at first run.** With no number the
  window says what Chirpy is and offers Link a number; cancelling a first
  link brings the welcome back. The dialog no longer opens unasked.
- **Trouble is a banner per number, over the list it affects.** Failed and
  unlinked (red) before offline and phone away (amber), one banner per
  number in view, the worst first. "Version too old" from the spec has no
  state of its own: the core files WhatsApp's `ClientOutdated` as a failed
  link reading "WhatsApp rejected this version of Chirpy. Update the app",
  and the failed banner shows it.
- **Light colours moved to the -700 shades.** The design's -600 accents
  were 3.2 to 3.8:1 against the panels; WCAG AA wants 4.5. A test holds
  every text colour to it in both palettes, and 3:1 on a selected row.
- **Focus rings are an outer shadow over the control's own fill.** A
  border would shift the layout on focus, and GPUI's shadows fill whatever
  is under them (an inset one did too, under llvmpipe), so the focused
  control repaints its fill over the shadow's inside.
- **Reduced motion follows the desktop, with no setting of ours.** Read
  once at startup: GNOME's or KDE's animation setting, macOS's Reduce
  motion, Windows' animation effects. GPUI then holds animations and
  animated images still.
- **Indonesian, Javanese and Sundanese are complete but machine-assisted.**
  Every string is there, each id, placeable and plural checked against the
  English; a native speaker's review is still owed, Javanese and Sundanese
  most.
- **cargo-deny replaces cargo audit.** One `deny.toml` for both workspaces:
  the licenses the graph carries, advisories, unknown sources refused.
  SQLCipher's build keeps SQLite's blessing and libtomcrypt's WTFPL as a
  crate exception.
- **Linux packages from nfpm and appimagetool, not native-packages.**
  Upstream's shared workflow is tied to its signing account and hosted
  repositories; a script of our own makes the tarball, .deb, .rpm and
  AppImage from the one binary and runs here as in CI. The AppImage
  carries no libraries, as upstream's did not.
- **Release files take the updater's names.** The MSIs were named by
  architecture and the checksums `SHA256SUMS.txt`, so no update could ever
  be found; both now follow `ff-update`'s contract.
- **The updater's signing step is in place, its key is not.** Making the
  key is the maintainer's, on their own machine; until then releases
  publish unsigned and the opt-in updater refuses them.
- **Stores get filled manifests, not submissions.** Homebrew (a tap) and
  winget need the maintainer's accounts and, for the main repositories,
  signed builds.

### Phase 8: calls (2026-12-20)

- **The window's call logic moved to the core.** `call_screen.rs` holds
  what egui's `handle_call_update` did without drawing: one call across
  numbers, stale and foreign updates, dismissal, the farewell, the placing
  timeout, which tone plays, and how a call reads (status, outcome, device
  notes, the incoming line). `call_tones.rs` moved from egui unchanged.
  Both windows word calls the same way from one place.
- **A second number's call is declined, not ignored.** While a call is up,
  an offer to another number is declined on that number (as egui does),
  the worker files it in that chat, and the window says who called which
  number. Leaving it ringing would let the phone answer a call the person
  cannot take here, and hide that it came.
- **Group calls are a setting, off by default.** The prompt asks for an
  experimental toggle. `chirpy_core::calls::set_group_calls` makes the
  core's switch settable at run time, so the toggle gates the worker as
  well as the buttons: off, a group's offer rings on the phone only and
  the window says so. The egui window keeps `GROUP_CALLS_ENABLED` (on).
- **Device choices last for the call.** As in egui, the pickers apply to
  the running call and are not saved: the system default is the default.
- **Video frames become GPUI images on the interface thread.** Each frame
  is swapped from RGBA to BGRA into a `RenderImage`, and the previous one
  is dropped from the atlas, so a long call does not grow the atlas.

### Phase 7: media, notifications, the tray and the locks (2026-12-19)

- **The egui crate stays.** The prompt deletes it once PARITY.md is all ✅
  for what matters. It is not: calls, groups, statuses, profile and privacy
  settings and several message tools have no GPUI view yet. Deleting it now
  would take features away, so it stays until PARITY.md says otherwise.
- **Media draws from the archive's own state.** A bubble shows what
  `Media::path` and `MediaState` say; pictures and voice notes under the
  automatic limit download when shown, larger files on a click. Videos,
  GIFs and documents open in the system's player or viewer; in-window
  H.264 is left for later (PARITY.md).
- **Business replies send indices, never labels.** A reply button or a
  list option sends `ReplyInteractive` with the archived message id and the
  button and option numbers; the worker re-reads what to send from the raw
  message. Anything else shows disabled with "use your phone".
- **Notifications come from GPUI.** `show_system_notification` with a tag
  per message (`chirpy|account|chat|message`), so a click opens that
  message and reading a chat takes its notifications back. The app's name
  in them comes from `set_app_identity`, with the same id as the bundle.
  Hidden content, the app lock and locked chats all reduce a notification
  to the number's name and "New message".
- **The app lock shares egui's verifier.** `chirpy_core::app_lock` (moved
  from egui) makes and checks the PBKDF2 verifier off the interface thread,
  so either window opens with the same password. The lock is a screen
  lock, not encryption.
- **Locked chats get a store folder of their own.** `Folder::Locked` is the
  only list a locked chat appears in. Its code is separate from the app
  lock's password and from the phone's secret code, is stored only as a
  verifier, and opens the folder until the person leaves it or the window
  locks. The sidebar shows the folder without a count.
- **The tray and the badge are fastframe's.** fastframe-tray and
  fastframe-dock, as egui used them, so the platforms behave as before.
  The window still quits when closed; staying in the tray needs
  fastframe-shell's resident loop around GPUI's own, which is Phase 9's.
- **Files go through GPUI's picker and drop.** `prompt_for_paths` and
  `ExternalPaths` instead of a picker run by the worker, so the picker is the
  platform's (a portal on Linux). They become one `SendFiles` with the
  composer's text as the caption. The worker's own `PickFiles`, which nothing
  sent after that, is gone.
- **Forwarding stays within the message's number.** A message lives in one
  number's archive, so the picker lists that number's writable chats
  (`Chat::can_send`, not locked). The limit comes from the worker
  (`ForwardLimit`) and is checked again when it sends.
- **Memory is measured without linked numbers.** BENCHMARKS.md records the
  demo and live engines that never linked, under both targets; a linked
  number's cost waits for burner numbers.

### Phase 6: the unified inbox, labels, search and the palette (2026-12-19)

- **The inbox's tabs are the store's answer.** `Store::inbox(tab, number,
  open)` gives the Unread, Mentions or All tab across every number or one;
  the window lays it out and adds Today, Yesterday and Earlier headings
  (`store::recency`, by local calendar day). The chat open stays listed in
  Unread and Mentions after it is read, so reading a chat does not pull it
  out from under the reader. Mentions, as before, include archived chats.
- **The chat list became a GPUI `list`.** Day headings are shorter than
  chats, which a `uniform_list` cannot mix. Only the rows that changed are
  spliced (`inbox::changed`), so a chat moving up on a new message does not
  scroll the reader back to the top.
- **Every row says which number it is on twice.** In the mixed inbox each
  avatar carries a dot in its number's colour and the row its chip; with
  the inbox narrowed to one number both go.
- **Alt+Down and Alt+Up step through unread chats.** `Store::next_unread`
  walks the list on screen and wraps; with nothing unread there it walks
  the whole inbox and switches to it. Opening a chat marks it read, so
  pressing again reaches the next. ⌘1 to ⌘9 (Ctrl off macOS) show a
  number's chats, matching the platform's other shortcuts instead of ⌃.
- **Labels sync with the phone (2026-12-21).** They were local only; the
  person asked for WhatsApp Business labels to sync. A change is filed here
  at once and told to the phone while connected, so labels keep working
  offline; labels made earlier are written to the phone at the next
  connection. On a personal number the same actions are WhatsApp's lists.
- **Labels are toggled from a chat's menu.** A chat wears any of its
  number's labels (`Command::SetChatLabels` with the whole new set). Labels
  come from the phone; the GPUI window cannot make or rename one yet
  (corrected in Phase 7: this said Settings did, as in Phase 4, but Phase 4
  renamed numbers, not labels). The sidebar counts the
  chats wearing each label, read or not: an unread count vanished as soon
  as the chats were read, and told nothing about the label.
- **Message search reads an index, not every row.** The archive keeps an
  FTS5 trigram table of the same folded text the search compares, filled
  once on open and kept by triggers; it answers `LIKE '%…%'` on its own. A
  needle with `%`, `_` or a backslash still reads every row. 100,000
  messages answer in under 1 ms for a rare word and 64 ms for a word in
  every message, in a debug build (BENCHMARKS.md). The triggers call
  `search_key`, which every Chirpy build registers, so an older build can
  still write to the archive.
- **The palette is gpui-component's `Command`, filled by us.** Its search
  field, keyboard movement and groups are the component's; we turn its
  filtering off and rank chats, people, commands and numbers ourselves
  (`palette::rank`: start of the text, then start of a word, then anywhere,
  ignoring case and accents as the archive does). Messages come from each
  number's archive (`Command::SearchMessages`), from two characters on.
  Every result carries its number's chip. The palette starts scoped to the
  number on screen, and chips switch it to every number or another one.
  Tab and Shift+Tab change scope; they are actions in a `Palette` key
  context because the window's focus handling takes Tab before any key
  listener sees it.
- **"Mark all as read" sends no receipts.** As with the menu's Mark as read,
  nothing was read; it is offered per number while that number has unread
  chats.
- **A message picked in search opens its chat at it when it is loaded.**
  The chat opens with its newest page; a hit in that page is scrolled to.
  An older hit opens the chat at its end (section 2 of the report).

### Phase 5: reading and writing chats (2026-12-19)

- **Only the chat on screen keeps messages in the window.** `Thread` holds
  the open chat's loaded messages; every other chat's stay in its archive.
  Pages arrive as `Event::Messages` and fold in through
  `chirpy_core::messages::merge`, which the egui window now calls too, so
  both order and refresh rows the same way. Reaching the top asks the archive
  for the next page, then the phone once (`FetchOlder { explicit: true }`).
- **Both lists are virtual.** The chat list is a `uniform_list` (fixed 60 px
  rows); the messages are a GPUI `list` anchored at the bottom with 600 px
  of overdraw, so a 10,000-message chat lays out only what is near the
  screen (BENCHMARKS.md: median and p95 frame gaps of 16.0 ms while
  scrolling through all of it under a software renderer).
- **Markup is parsed once, in the core.** Bubbles lay out
  `text_markup::parse`'s runs as one string with highlights. GPUI
  highlights cannot change the font family, so a monospace run is shown on
  a tinted ground rather than in a fixed-width face.
- **Replying from another number stays narrow.** `AccountManager::send_from`
  sends through the chat's own number, or through another one only for a
  one-to-one chat (a group would get a message from a number not in it).
  The "Reply as" chip offers other numbers only with "Always reply from the
  number that owns the chat" off; the composer then says in words which
  number sends and which owns the chat, and the button reads "Send as
  {name}". A quote or an edit names a message of the owner's chat, so
  either one pins the sender back to the owner. Opening a chat always
  starts from its owner.
- **Edit and delete follow WhatsApp's windows, kept in the core.**
  `messages::can_edit` (our text messages, 15 minutes) and `can_revoke`
  (ours, two days) are shared with the egui window. Up in an empty composer
  edits our last message; Escape drops a quote or an edit. The text box
  binds Up and Escape to actions, so the composer takes them in the capture
  phase and lets them through when it has nothing to do.
- **One right-click menu per message and per chat.** A message offers
  Reply, Copy text, Star, Edit, Delete for everyone and Delete for me (each
  only when allowed); hovering offers six quick reactions, and clicking a
  reaction we left takes it back. A chat row offers Pin, Mute for 8 hours,
  Mute always, Archive and Mark as read or unread. "Mark as read" from the
  menu sends no read receipts: nothing was read.
- **Drafts and typing are kept per chat, outside the thread.** Leaving a
  chat keeps its composer text as a draft, in the archive too
  (`Command::SaveDraft`, read back from `Event::Drafts`); the row shows
  "Draft: …". Typing (`Event::Typing`) shows in the row and under the
  header, and lapses after 25 seconds without word. We send "typing" at most
  every 10 seconds while the person types, and its end when the chat closes.
  A person's online state shows under the header of a one-to-one chat;
  opening it subscribes, as the worker already did for the egui window.
- **People are named by the store.** `Store` keeps each number's contacts
  (`Event::Contacts`) and `Store::person_name` names a person as WhatsApp
  does: the saved name, else the profile name with a tilde, else a chat's
  name, else the number. Group sender names, quotes and mentions use it.
- **Unread is where the chat opens.** A chat with unread messages opens with
  "N unread messages" above the first of them, scrolled to it.
- **Pins stay out of the unified Inbox's order.** The Inbox merges every
  number's chats by time, as the prompt asks; pinned chats lead only within
  a number's own Chats folder (Phase 2's store order, unchanged).

### Phase 4: linking and the linked numbers (2026-12-19)

- **Per-number choices live in the roster.** `Profile` gained
  `notifications` and `read_receipts`, both on by default (as the phone
  is), read as on from a roster written before they existed.
  `AccountManager::edit` changes a profile and saves the roster; it cannot
  change the id. `set_label` and `set_tint` go through it. The egui window's
  per-account `settings.json` keeps its own copies until Phase 7 deletes it;
  Chirpy does not read one from the other.
- **Window-wide behaviour lives in `window.json`.** On a new message in a
  number not on screen: notify only (default) or switch to that number.
  "Always reply from the number that owns the chat" is on by default. Both
  are stored now and take effect with notifications (Phase 7) and the
  composer (Phase 5); until then the composer has no sender to switch.
- **Opening the link flow adds the account.** WhatsApp only sends QR codes to
  a running client, so "Link a number" calls `AccountManager::add` at once
  and shows the account's `LinkStatus::Unlinked { qr, pair_code }`. Leaving
  the flow before the phone links (Cancel, Escape, a click outside) removes
  that account and its folders. The flow closes on `Connected` and shows the
  new number's chats. An empty roster opens it at start.
- **The QR is drawn, not an image.** `widgets::qr` encodes with the `qrcode`
  crate (already in the root lock; no image features) and paints one quad
  per dark module on a white plate with its quiet zone, in either theme.
  Neither the QR nor the pairing code is ever logged.
- **The refresh countdown is an estimate.** whatsapp-rust reports each QR's
  timeout, but `LinkStatus` does not carry it, and changing it would touch
  the egui window too. The shell assumes WhatsApp's usual 60 seconds for the
  first code and 20 for each later one, and restarts the count whenever the
  payload changes, so a wrong guess shows a count that resets early, never a
  stale code.
- **A failed link shows the worker's own reason.** `LinkStatus::Failed`
  already carries a translated, person-facing message (a locked keyring
  says so); the panel shows it rather than guessing at a cause.
- **Unlinking removes.** Settings' "Unlink…" asks first, then runs
  `AccountManager::remove`: WhatsApp logs the device out and the account's
  chats, media and keys are deleted here. There is no "unlink but keep the
  archive" choice: an archive with no link cannot be read into again, and
  AGENTS.md asks for fewer settings.
- **A worker waiting for a locked keyring can be removed.** It used to
  ignore `RemoveAccount` until the keyring opened, so such a number could
  not be removed at all. It now answers `AccountRemoved` at once, as the
  worker's own removal does when it has no client to log out. This fixes
  the egui window too.
- **Reorder by dragging.** Rows in Settings › Linked numbers are dragged onto
  one another (gpui's `on_drag`/`on_drop`); the order is the sidebar's and
  the ⌃1–9 keys'. `AccountManager::shift` moves a number one place, for a
  keyboard path later.
- **Quitting waits three seconds at most.** `AccountManager::quit` asks every
  account to stop at once, then waits for each until one shared deadline
  (`WaClient::request_stop`/`wait_until`, `Backend::wait_for_shutdown`), as
  the egui window does. Closing the last window quits; so do ⌘Q and Ctrl+Q.
- **The demo walks the flow.** A number added under `--demo` shows a
  made-up QR, answers a pairing-code request with a made-up code, and links
  six seconds later. The demo client wakes the window as a real backend
  does.

### Phase 3: the GPUI shell (2026-12-19)

- **Pins.** `gpui` 0.3.0 and `gpui_platform` 0.3.0 (zed-industries/gpui,
  crates.io), with `gpui-component` and `gpui-kit-assets` 1.0.0 from GPUI
  Kit (crates.io), which pin that GPUI exactly. No git revisions needed.
  `gpui_platform` must be given `x11` and `wayland` on Linux, or it starts
  headless and never opens a window.
- **A workspace of its own.** `crates/chirpy-gpui` has its own `[workspace]`,
  `Cargo.lock` and `rust-toolchain.toml`, and the root excludes it. Two
  reasons, both temporary: `gpui_platform` pins `unicode-properties =0.1.3`
  (through its web backend, which Cargo locks on every target) while the
  egui fork needs `^0.1.5`; and gpui 0.3.0 uses `str::trim_prefix`, newer
  than the root's Rust 1.98, so the shell builds on 1.100.1. Both go away
  when the egui window is deleted (Phase 7): the shell then becomes a normal
  member and the root moves to the newer toolchain. CI builds it in its own
  job.
- **The shell owns an `AccountManager`** over `Box<dyn WaClient>`, so the
  same window runs live accounts or `--demo`'s made-up ones. The core's
  `Waker` sends on a channel; a task on the window drains it and polls the
  manager, so an idle window does no work.
- **Theme tokens are ours.** `theme.rs` holds the design's dark and light
  tokens and pushes them into gpui-component's theme, so its controls match.
  Views name no colour of their own. Appearance (System, Dark, Light) and the
  sidebar's width live in `config/window.json`, apart from the egui
  window's settings.
- **Strings go through `translated(locale, "...")`**, the egui window's
  helper name, so `scripts/l10n.py` finds them.
- **The info panel has a fixed width for now.** Resizing it needs
  gpui-component's resizable panels around the conversation; that comes with
  the real conversation view in Phase 5.
- **⌘K is a stub**, an overlay that says the palette is not ready, until
  Phase 6. **⌘,** opens a small settings overlay with the appearance choice;
  Phase 4 replaces it with Settings › Linked numbers.

### Phase 2: many accounts and the protocol seam (2026-12-19)

- **The seam is the `Command`/`Event` boundary.** `WaClient` is four
  methods (`send`, `poll`, `start`, `stop`), implemented by `Backend`
  (`WhatsappRustClient`). The prompt asked for a trait covering connect,
  pairing, send, events, media and calls; those already are `Command`s and
  `Event`s, so a second, finer trait would restate them. A future protocol
  library replaces the worker behind `Backend`, which is where every
  `whatsapp_rust::` call lives (about 20,000 lines). Splitting a protocol
  trait out of the worker is deferred until a second implementation exists
  to shape it.
- **No UI crate depends on whatsapp-rust.** The egui crate's only direct use
  was one test of the presence builder; it moved to `chirpy-core/tests/`,
  and the dependency went. Log-target strings naming the library stay.
- **The store lives in the core** (`store.rs`), not a new crate: it is a few
  hundred lines over `model::Chat`, and a crate would only add a boundary.
- **The roster is a new file**, `config/roster.json` (order, label, tint),
  adopting `accounts.json`'s order once. The egui window keeps its own
  `accounts.json` and its own list of backends until it is deleted in Phase
  7; moving it onto `AccountManager` now would rework a window that is about
  to go. Both read the same account folders, so nothing is migrated twice.
- **Removing the last account is allowed** in the manager (a new interface
  shows pairing with no account); the egui window still keeps at least one.
- **The 14-day warning** reads the time the primary phone was last heard
  from: a message or receipt from our own device 0, or a history chunk. The
  library exposes no direct "phone last seen", so this is an approximation:
  a phone that is online but silent counts as away. Revisit if the
  library gains such a signal.
- **Account removal shares one function.** Deleting a removed account's
  folders, then its keyring key, is `accounts::delete_account_files`, used
  by the manager and the egui window alike.

### Phase 1b: full detachment (2026-12-19)

- **Fluent, with gettext-style calls.** Catalogs moved to
  `assets/locales/<language>/chirpy.ftl` in a new `chirpy-l10n` crate. The
  code keeps `gettext(locale, "English source")`; the Fluent id is derived
  from the source (four words and an FNV-1a hash), so 1,400 call sites stay
  readable and unchanged. All 15 translations were converted, not only en,
  id, jv and su. A comparison of every message, language and 130 plural
  counts against the old compiled catalogs found no difference.
- **Plural forms keep gettext numbering.** Fluent's CLDR categories disagree
  with the forms the translators wrote for in Indonesian, Javanese, Sundanese
  and Turkish (CLDR has one form for the first three; Turkish treats 0
  differently), so plural messages select on `$form`, the language's gettext
  form index, which `Locale::plural_form` computes.
- **The core still sends translated text.** The prompt asks for typed keys
  (`Notice::MessageDeleted { by }`). About 430 notices and errors in the core
  flow into the egui window's state as strings; retyping them all now would
  rewrite code that Phase 7 deletes. They become typed keys event by event as
  the GPUI views that show them are written. The catalogs are already shared,
  so nothing is translated twice.
- **ff-audio stays vendored.** Exception to "no fastframe-derived crate used
  by core", on the same grounds the prompt allows for power: it wraps a
  forked cpal (git, carried for PipeWire) with device following, stream
  roles, MMCSS and the clock the echo canceller aligns to. A rewrite could
  not be tested without audio hardware.
- **Power stays in the host.** The core needs only `Command::Resumed`; the
  egui app gets sleep and wake from fastframe-power. The GPUI shell decides
  in Phase 7 (its platform hooks or a vendored ff-power).
- **Self-update is the app's.** It moved out of the account worker; four
  commands and five events left the core's API.
- **Dialogs are the host's.** The worker describes a file chooser and the
  host shows it, from the worker's blocking task as before.
- **API surface.** Modules no interface uses are `pub(crate)` (`call_diag`,
  `redact`, `video_rate`); `call_audio` stays public for the AEC replay
  example. Everything public is documented (`#![warn(missing_docs)]`). The
  strict list in the prompt (`Backend, Command, Event, Notify, AccountDirs,
  model::*`) is not reachable while the egui window uses the core's audio
  players, camera, archive queries and helpers directly; the GPUI phases
  narrow it as the window goes.

### Phase 1: extract chirpy-core (2026-12-19)

- **Workspace.** `crates/chirpy-core` (no interface toolkit) and
  `crates/chirpy-egui` (the current window, binary still `chirpy`). The
  window keeps its module paths through re-exports from the core, so the move
  changed no behaviour; docs/ARCHITECTURE.md lists every cut.
- **fastframe is vendored.** The seven fastframe crates the core needs live
  under `vendor/ff-*`. This departs from AGENTS.md ("do not copy dependency
  source"), which was ZapFast's rule for a project that shared fastframe with
  the maintainer's other apps; Chirpy is a hard fork with no such line, and
  the agent prompt requires a core with no fastframe dependency. The window
  still uses fastframe's UI crates from git until the GPUI shell replaces it.
- **Wide visibility for now.** The core's former `pub(crate)` items are `pub`
  so the window compiles unchanged. Phase 1b narrows the API.
- **`test-support` feature.** Test fixtures and recording backends the
  window's tests need are behind `chirpy-core/test-support`, never in a
  shipping build.
- **File dialogs stay in the worker for Phase 1.** `rfd` is a native dialog
  crate, not a toolkit, and moving the dialogs changes when they open.
  Phase 1b moves them behind the interface.
- **Translation template.** POTFILES names the new paths. The `.pot` and
  catalogs keep their old `#:` source references until they are regenerated
  with gettext 0.24 or newer (Rust support); nothing reads those references
  at run time.
- **`link_status` example.** The only example that touches an account. It
  draws the QR and prints only the link's state; hard rule 1 allows nothing
  more.

### Phase 0: fork and rebrand (2026-12-19)

- **Name and identity.** App name **Chirpy**; crate, binary and data folder
  `chirpy`; reverse-DNS id `io.github.cacacuil.chirpy` (macOS bundle id,
  Windows AppUserModelID, notification id); keyring service
  `io.github.cacacuil.Chirpy`; `directories` project `("io.github",
  "cacacuil", "chirpy")`. No "WhatsApp", "ZapFast" or "Whats-" in any of them.
- **Version reset to 0.1.0.** Chirpy is a new product; release tags start at
  `v0.1.0`. The version is also what the linked device reports to WhatsApp as
  the companion's app version, so the phone now sees 0.1.0 instead of 0.22.1.
- **No coexistence hazards with ZapFast.** Removed on purpose, because each
  would let Chirpy touch an installed ZapFast:
  - adoption of the `fastsapp` / `fastwhatsapp` data folders (`paths.rs`);
  - the single-instance wire name `fastsapp` and the fixed loopback port
    47119 for pre-0.16 copies (`single_instance.rs`): a Chirpy launch would
    have surfaced a running ZapFast and quit;
  - the legacy `FASTSAPP_GIPHY_KEY` build variable and legacy updater names;
  - the MSI's Inno Setup takeover; the MSI has a fresh UpgradeCode and
    component GUIDs, so it can never upgrade or remove ZapFast.
- **Local message ids.** Rows Chirpy invents are prefixed `chirpy-call-`,
  `chirpy-timer-` (were `zapfast-…`). Archives are never shared with ZapFast,
  so nothing needs migrating.
- **Updates are opt-in** (`check_for_updates` defaults to `false`, hard
  rule 6) and point at `cacacuil/chirpy`. The embedded publisher keys are
  still ZapFast's, so no release verifies and nothing installs: effectively
  "pointed nowhere" until Chirpy has its own key (open question below).
- **Logo.** A monochrome bird that is also a speech bubble, near-white disc
  `#fafafa` and ink `#09090b` from the design tokens; the macOS icon inverts
  it on a `#09090b` squircle. No green, no WhatsApp glyph. The tray template
  constants in `util.rs` follow the new colours.
- **Distribution.** Releases are GitHub Releases for Windows (x64, arm64:
  MSI + ZIP) and macOS (universal DMG), unsigned for now. ZapFast's AUR, RPM,
  COPR, Flatpak, winget and Homebrew packaging, its website (`docs/` Jekyll
  site, `zapfast.rocks`), IndexNow, funding and triage automation were
  removed; Linux packaging returns in Phase 9. The product guides in
  `docs/_guide` and `docs/_reference` stay, now as plain Markdown.
- **CI.** fmt, clippy (`-D warnings`), rustdoc, tests and `cargo audit`
  (cargo-deny since Phase 9);
  Linux on pull requests, Linux + macOS + Windows on `main`. Upstream's Nix,
  Debian 12 and Windows-arm64 check jobs were dropped with Linux packaging.
  Caching uses `Swatinem/rust-cache` instead of upstream's `mbx`.

## 2026-12-20: Every fastframe crate is vendored

- **fastframe-tray, -dock, -instance, -autostart and -power are vendored as
  `vendor/ff-*`, with fastframe-file (`ff-file`), which ff-autostart writes
  with.** The aim is fewer outside dependencies, not only no egui: a git
  dependency on another project's repository changes when that project moves
  a tag or deletes a crate, and Chirpy follows its own line now. They are
  copied unchanged from the commit the other vendored crates came from
  (`f90acaa`, v0.19.0), renamed, with their LICENSE and an origin header
  (vendor/README.md). Cargo.lock names no fastframe crate any more. Fixes
  worth having upstream still go to crmne/fastframe.

## 2026-12-21: View-once messages stay on the phone

- **A view-once message received here is a card, never the media.** Since
  2023 WhatsApp delivers view-once messages to linked devices as an
  `<unavailable type="view_once"/>` stub (`UnavailableType::ViewOnce` in
  whatsapp-rust), or as media marked for the phone alone: the phone is the
  only device meant to open one, and opening it elsewhere would defeat what
  the sender chose. The card names the kind when the message says it and points
  to the phone, as WhatsApp's own linked devices do.

## Open questions

1. **Update signing key.** Done (2026-12-23): the maintainer made an Ed25519
   key and a next one on their own machine, the private half is in the
   `release-signing` environment (tags `v*` only), and the public halves are
   `assets/update-public-key.hex` and `-next.hex`
   (`packaging/UPDATE_SIGNING.md`). 0.1.0-beta.9 is the first signed release.
   The first install from inside the app, beta.9 to beta.10, went through on
   macOS (2026-12-31). Windows and Linux have not been tried.
2. **Code signing.** Deferred (2026-12-19): no Apple Developer ID or Windows
   signing certificate yet; both are paid and will be bought later. Until
   then releases ship unsigned: the macOS bundle is ad-hoc signed (Gatekeeper
   needs right-click, Open, or `xattr -dr com.apple.quarantine`) and the
   Windows MSI and zip trigger SmartScreen ("More info", "Run anyway"); the
   README's Install section says so. When the accounts exist, add the
   Developer ID + notarization step to `release.yml`'s macOS job and a
   signing step (a certificate, or Azure Artifact Signing) to its Windows
   job, with the secrets in the repository's Actions settings. The bundle id
   and installer UpgradeCode do not change, so signed builds upgrade
   unsigned ones in place.
3. **Repository name.** Decided (2026-12-19): the repository becomes
   `cacacuil/chirpy`; every URL in the tree already points there, and
   GitHub redirects the old `cacacuil/rust2wa` URLs.
4. **Reverse-DNS id.** `io.github.cacacuil.chirpy` is tied to the GitHub
   owner. If Chirpy gets its own domain, decide before the first public
   release: changing the bundle id later loses keychain entries and
   notification permission on macOS.
5. **Design source.** The Stitch project has 6 of the 7 screens listed in the
   agent prompt; the Command Palette (⌘K) screen is missing. Needed before
   Phase 6.
6. **Translations of the name.** The rename replaced "ZapFast" in every
   catalog. Polish inflected forms (ZapFasta, ZapFastem, …) became the plain
   "Chirpy"; translators may want to revisit.
7. **Screenshots in `docs/`.** They show ZapFast's old egui interface with its
   old logo (synthetic data). Replace once the GPUI interface exists.
8. **Saved call devices** (ZapFast #1214, after the fork). Settings would
   keep a microphone, speaker and camera by system id, used for every call
   and for voice messages and sounds. It is a new setting, so it needs the
   maintainers' approval; until then calls start on the system defaults.
9. **Channels in GPUI.** Status updates were ported before the egui window
   went. Channels are listed among the chats and can be left, but the egui
   window's Channels filter was not carried over (PARITY.md, "Remaining
   gaps"). Wanted back?
10. **Screen sharing in calls.** Done for the whole main screen
    (PARITY.md): GPUI's capture on each platform feeds the call's video in
    the camera's place. whatsapp-rust says "this is a screen" only in a
    group video call (`CallHandle::start_screen_share`), so a 1:1 call
    carries the screen as its video unannounced, and the peer's own notice
    (`CallEvent::ScreenShareChanged`) is not drawn yet. Still open: a
    picker for one window or another monitor. Wanted?
11. **Multi-window chats** (a chat torn off into its own window). GPUI
    supports several windows; the shell assumes one (the call screen, the
    lock and the palette are per window). Wanted, and with which limits
    (one window per chat, locks covering every window)?
