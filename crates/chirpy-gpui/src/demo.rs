//! Made-up accounts for `--demo`: what the design's expanded sidebar shows,
//! with no network, keyring or archive. Every name and number is invented;
//! the numbers are in the 555-01xx range set aside for fiction.
//!
//! An account added in the demo walks the linking flow: a made-up QR, a
//! made-up pairing code once one is asked for, and a link
//! [`DEMO_LINK_DELAY`] after that, as if the code were typed on a phone.
//! Each chat has a short made-up history; a sent message is filed and
//! shown, and reading a chat clears its unread count.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::time::{Duration, Instant};

use chirpy_core::Waker;
use chirpy_core::accounts::{ClientFactory, Profile, Roster, Tint, WaClient};
use chirpy_core::archive::GALLERY_PAGE;
use chirpy_core::backend::{Command, Event, LinkStatus};
use chirpy_core::model::{
    AccountId, Chat, ChatActivity, ChatId, ChatKind, Contact, Content, Delivery, Label,
    LastMessage, LinkPreview, Message, Quoted, Reaction,
};
use chirpy_core::privacy::{PrivacyChoice, PrivacyKind};

/// How long after its pairing code a demo account links (at once in tests).
pub const DEMO_LINK_DELAY: Duration = if cfg!(test) {
    Duration::ZERO
} else {
    Duration::from_secs(6)
};

/// A client that answers with a fixed account; a new one links when asked.
/// How many hits a demo search returns, as the archive's search does.
const SEARCH_LIMIT: usize = 50;

pub struct DemoClient {
    account: AccountId,
    now: i64,
    waker: Waker,
    pending: RefCell<Vec<Event>>,
    script: Vec<Event>,
    links_at: Cell<Option<Instant>>,
    /// The chat that answers the last message sent, and when.
    reply_at: RefCell<Option<(Instant, ChatId)>>,
    /// The messages starred in this run: chat, message and when.
    stars: RefCell<Vec<(ChatId, String, i64)>>,
    /// When a number linked here began receiving its made-up history.
    sync_began: Cell<Option<Instant>>,
    /// The files on their way out, each sent once its time is up.
    uploads: RefCell<Vec<DemoUpload>>,
    /// How many uploads were started, for their ids.
    uploads_made: Cell<u64>,
    /// The next file or picture sent is an upload that finished, to send at once.
    uploaded: Cell<bool>,
    chats: RefCell<HashMap<ChatId, Chat>>,
    history: RefCell<HashMap<ChatId, Vec<Message>>>,
    sent: Cell<u32>,
    /// Where made-up downloads are written.
    media: std::path::PathBuf,
    /// The number's made-up call.
    calls: RefCell<crate::demo_calls::DemoCalls>,
    /// The number's made-up status updates.
    statuses: RefCell<crate::demo_statuses::DemoStatuses>,
    /// Each chat's pinned messages.
    pins: RefCell<HashMap<ChatId, Vec<chirpy_core::archive::Pinned>>>,
    /// Whether the window allows exports (it takes that back while locked).
    export_allowed: Cell<bool>,
    /// Our own id, name and About, which the profile editor changes.
    me: RefCell<Option<DemoMe>>,
    /// How many profile pictures were picked.
    pictures: Cell<u8>,
    /// The account privacy the phone holds.
    privacy: RefCell<Vec<(PrivacyKind, PrivacyChoice)>>,
    /// The number's labels, which the settings add, change and delete.
    labels: RefCell<Vec<Label>>,
    /// The number's quick replies, which the settings add, change and delete.
    quick_replies: RefCell<Vec<chirpy_core::model::QuickReply>>,
    /// The people the number blocked.
    blocked: RefCell<std::collections::BTreeSet<ChatId>>,
    /// The sticker library the picker lists, made on first use.
    stickers: RefCell<Option<DemoStickers>>,
}

/// The made-up sticker library: what the picker's shelves hold.
struct DemoStickers {
    all: Vec<std::path::PathBuf>,
    favorites: Vec<std::path::PathBuf>,
    packs: Vec<chirpy_core::model::StickerPack>,
    recent: Vec<std::path::PathBuf>,
    received: Vec<std::path::PathBuf>,
}

impl DemoStickers {
    fn new(dir: &std::path::Path) -> Option<Self> {
        let make = |n: u8| demo_art(dir, &format!("sticker-{n}.webp"), n, 128);
        let all: Vec<_> = (0..8).filter_map(make).collect();
        (all.len() == 8).then(|| Self {
            favorites: all[..2].to_vec(),
            packs: vec![chirpy_core::model::StickerPack {
                name: "Round faces".into(),
                dir: dir.join("pack"),
                stickers: all[2..].to_vec(),
                local: false,
            }],
            recent: all[2..5].to_vec(),
            received: all[5..6].to_vec(),
            all,
        })
    }

    fn event(&self) -> Event {
        let emojis = HashMap::from([
            (self.all[0].clone(), vec!["😀".to_owned()]),
            (self.all[1].clone(), vec!["😮".to_owned()]),
        ]);
        Event::Stickers {
            favorites: self.favorites.clone(),
            packs: self.packs.clone(),
            recent: self.recent.clone(),
            received: self.received.clone(),
            emojis,
        }
    }
}

/// The people a demo number has blocked: Priya, whose chat stays in the
/// list, and a number with no chat.
fn demo_blocked(account: &str) -> Vec<ChatId> {
    if account == "1" {
        vec![
            "15550100013@s.whatsapp.net".into(),
            "15550100099@s.whatsapp.net".into(),
        ]
    } else {
        Vec::new()
    }
}

/// The blocklist as the worker reports it once read.
fn blocklist_event(ids: impl IntoIterator<Item = ChatId>) -> Event {
    Event::Blocklist {
        state: chirpy_core::blocking::Blocklist {
            ids: Some(ids.into_iter().collect()),
            ..Default::default()
        },
        error: None,
    }
}

/// The account privacy of a demo number: Work sends no read receipts, so
/// its chats show delivered where the others show read.
fn demo_privacy(account: &str) -> Vec<(PrivacyKind, PrivacyChoice)> {
    use PrivacyChoice::*;
    use PrivacyKind::*;
    vec![
        (LastSeen, Except),
        (Online, SameAsLastSeen),
        (Profile, Contacts),
        (About, Everyone),
        (GroupAdd, Contacts),
        (ReadReceipts, if account == "2" { Nobody } else { Everyone }),
        (CallAdd, Everyone),
    ]
}

/// Who the demo number is.
struct DemoMe {
    id: String,
    name: Option<String>,
    about: Option<String>,
}

/// The group a made-up invite leads to.
const INVITE_GROUP: &str = "120363000000000099@g.us";
/// The made-up community: its announcements, a group we are in (Climbing
/// crew), one we can join, and a hidden one we cannot see.
const COMMUNITY: &str = "120363000000000900@g.us";
const COMMUNITY_NEWS: &str = "120363000000000901@g.us";
const COMMUNITY_BOOKS: &str = "120363000000000902@g.us";
const COMMUNITY_HIDDEN: &str = "120363000000000903@g.us";
const COMMUNITY_CLIMBING: &str = "120363000000000001@g.us";

/// Ids of the made-up shared-media items start with this.
const GALLERY_PREFIX: &str = "demo-media-";

/// How many items the long gallery holds: more than the worker's page.
const GALLERY_LONG: usize = 230;

/// An item's colour seed, which its id ends with.
fn gallery_seed(id: &str) -> u8 {
    id.rsplit('-')
        .next()
        .and_then(|n| n.parse::<usize>().ok())
        .map_or(0, |n| n as u8)
}

/// Every seventh item is a video.
fn gallery_video(id: &str) -> bool {
    id.rsplit('-')
        .next()
        .and_then(|n| n.parse::<usize>().ok())
        .is_some_and(|n| n % 7 == 6)
}

impl DemoClient {
    /// A chat's made-up photos and clips, oldest first: Mara's hold more
    /// than a page, so "Show older" has something to fetch, the others a few.
    fn gallery(&self, chat: &str) -> Vec<chirpy_core::model::MediaItem> {
        let name = self
            .chats
            .borrow()
            .get(chat)
            .map(|chat| chat.name.clone())
            .unwrap_or_default();
        let count = if name == "Mara Okafor" {
            GALLERY_LONG
        } else {
            6
        };
        let now = chirpy_core::util::now();
        (0..count)
            .map(|n| {
                let id = format!("{GALLERY_PREFIX}{chat}-{n}");
                chirpy_core::model::MediaItem {
                    video: gallery_video(&id),
                    thumbnail: Some(crate::showcase::gallery_thumbnail(n as u8)),
                    id,
                    card: None,
                    timestamp: now - (count - n) as i64 * 3600,
                    path: None,
                    sender: chat.to_owned(),
                    sender_name: None,
                }
            })
            .collect()
    }

    /// Changes the made-up sticker library and tells the picker, as the
    /// worker does after each change to it.
    fn sticker_edit(
        &self,
        pending: &mut Vec<Event>,
        change: impl FnOnce(&mut DemoStickers, &mut Vec<Event>),
    ) {
        let mut held = self.stickers.borrow_mut();
        if held.is_none() {
            *held = DemoStickers::new(&self.media.join("stickers"));
        }
        if let Some(library) = held.as_mut() {
            change(library, pending);
            pending.push(library.event());
        }
    }

    /// Files a message of ours in `chat`, as the archive would once sent.
    fn send_own(
        &self,
        chat: ChatId,
        content: Content,
        text: String,
        quoting: Option<chirpy_core::model::ReplyTarget>,
        forwarded: bool,
        pending: &mut Vec<Event>,
    ) {
        let number = self.sent.get() + 1;
        self.sent.set(number);
        let mut message = demo_message(
            &chat,
            &format!("demo-sent-{number}"),
            chirpy_core::util::now(),
            &text,
            None,
        );
        message.from_me = true;
        message.sender = String::new();
        message.status = Delivery::Sent;
        message.content = content;
        message.forwarded = forwarded;
        message.quoted = quoting.and_then(|target| {
            let history = self.history.borrow();
            let quoted = history.get(&chat)?.iter().find(|m| m.id == target.id)?;
            Some(quote_of(quoted))
        });
        let mut chats = self.chats.borrow_mut();
        // A message to a person this number has no chat with yet
        // starts one, as WhatsApp does.
        let filed = chats.entry(chat.clone()).or_insert_with(|| {
            Chat::new(
                chat.clone(),
                chirpy_core::util::phone(chat.split('@').next().unwrap_or_default()),
            )
        });
        filed.last_activity = message.timestamp;
        filed.last = Some(LastMessage {
            from_me: true,
            sender: String::new(),
            sender_name: None,
            summary: text.clone(),
            full: text,
            labelled: false,
            status: Delivery::Sent,
        });
        pending.push(Event::ChatUpdated(Box::new(filed.clone())));
        // The other side answers a moment later, so notifications
        // can be seen.
        *self.reply_at.borrow_mut() = Some((Instant::now() + DEMO_REPLY_DELAY, chat.clone()));
        let waker = self.waker.clone();
        std::thread::spawn(move || {
            std::thread::sleep(DEMO_REPLY_DELAY);
            waker.wake();
        });
        self.history
            .borrow_mut()
            .entry(chat.clone())
            .or_default()
            .push(message.clone());
        pending.push(Event::Messages {
            chat,
            messages: vec![message],
            older: false,
            complete: false,
        });
    }

    /// Keeps the calls among `events` in their chats' history, so a chat
    /// opened later shows them.
    fn file_calls(&self, events: &[Event]) {
        for event in events {
            if let Event::Messages { chat, messages, .. } = event {
                let mut history = self.history.borrow_mut();
                history
                    .entry(chat.clone())
                    .or_default()
                    .extend(messages.iter().cloned());
            }
        }
    }

    /// Changes one of the demo's chats and says so, as the archive would.
    fn change_chat(&self, chat: &str, pending: &mut Vec<Event>, change: impl FnOnce(&mut Chat)) {
        if let Some(found) = self.chats.borrow_mut().get_mut(chat) {
            change(found);
            pending.push(Event::ChatUpdated(Box::new(found.clone())));
        }
    }

    /// Changes a group as WhatsApp's answer would, with the saving marks
    /// the worker puts around it.
    fn edit_group(&self, chat: &str, pending: &mut Vec<Event>, change: impl FnOnce(&mut Chat)) {
        pending.push(Event::GroupSaving {
            chat: chat.to_owned(),
            saving: true,
        });
        self.change_chat(chat, pending, change);
        pending.push(Event::GroupSaving {
            chat: chat.to_owned(),
            saving: false,
        });
    }

    /// Changes one message of a chat's history and says so.
    fn change_message(
        &self,
        chat: &str,
        id: &str,
        pending: &mut Vec<Event>,
        change: impl FnOnce(&mut Message),
    ) {
        let mut history = self.history.borrow_mut();
        let found = history
            .get_mut(chat)
            .and_then(|messages| messages.iter_mut().find(|message| message.id == id));
        if let Some(message) = found {
            change(message);
            pending.push(Event::MessageUpdated(Box::new(message.clone())));
        }
    }
}

impl DemoClient {
    /// `chat`'s made-up answer, arriving live as a real one would.
    fn reply(&mut self, chat: ChatId) {
        let number = self.sent.get() + 1;
        self.sent.set(number);
        let mut message = demo_message(
            &chat,
            &format!("demo-reply-{number}"),
            chirpy_core::util::now(),
            DEMO_REPLY,
            None,
        );
        message.status = Delivery::None;
        let Some(filed) = self.chats.get_mut().get_mut(&chat) else {
            return;
        };
        filed.unread += 1;
        filed.last_activity = message.timestamp;
        filed.last = Some(LastMessage {
            from_me: false,
            sender: chat.clone(),
            sender_name: None,
            summary: DEMO_REPLY.into(),
            full: DEMO_REPLY.into(),
            labelled: false,
            status: Delivery::None,
        });
        let updated = filed.clone();
        self.history
            .get_mut()
            .entry(chat.clone())
            .or_default()
            .push(message.clone());
        let pending = self.pending.get_mut();
        pending.push(Event::ChatUpdated(Box::new(updated)));
        pending.push(Event::Messages {
            chat: chat.clone(),
            messages: vec![message.clone()],
            older: false,
            complete: false,
        });
        pending.push(Event::Incoming {
            chat,
            message: Box::new(message),
            notify: true,
        });
    }
}

/// A picked file as the message the worker would send: a picture as an
/// image unless it goes as a document, anything else as a document.
/// A photo sent to be seen once: a linked device keeps only that it was one.
fn seen_once() -> Content {
    Content::PhoneOnly {
        view_once: true,
        live_location: false,
        once: Some(chirpy_core::model::OnceMedia::Photo),
    }
}

fn sent_file(path: &std::path::Path, documents: bool, caption: Option<String>) -> Content {
    let extension = path
        .extension()
        .map(|extension| extension.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    let size = std::fs::metadata(path).map(|meta| meta.len()).unwrap_or(0);
    let picture = ["png", "jpg", "jpeg", "bmp", "gif", "webp"].contains(&extension.as_str());
    let mut media = crate::showcase::media("application/octet-stream", size, None, None);
    media.path = Some(path.to_path_buf());
    if picture && !documents {
        media.mime = format!("image/{extension}");
        // Sized as the worker sizes what it sends, so the bubble draws it
        // at its own shape.
        if let Ok((width, height)) = image::image_dimensions(path) {
            media.width = Some(width);
            media.height = Some(height);
        }
        return Content::Image {
            caption,
            media,
            motion: None,
        };
    }
    Content::Document {
        media,
        file_name: path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default(),
        caption,
        pages: None,
    }
}

/// A made-up picture for a sticker or a GIF still: a coloured plate with a
/// round face, different for every `seed`, written under `dir` once.
/// The channel the demo's channel link leads to.
fn demo_channel() -> chirpy_core::model::ChannelPreview {
    chirpy_core::model::ChannelPreview {
        id: "120363000000000077@newsletter".into(),
        name: "Harbour Town News".into(),
        description: Some("Ferry times, market days and the weather, every morning.".into()),
        followers: 12_480,
        verified: true,
    }
}

/// Two made-up quick replies every number starts with.
fn demo_quick_replies() -> Vec<chirpy_core::model::QuickReply> {
    [
        ("demo-1", "hours", "We are open 9 to 5, Monday to Friday."),
        ("demo-2", "thanks", "Thank you! Talk soon."),
    ]
    .into_iter()
    .map(|(id, shortcut, message)| chirpy_core::model::QuickReply {
        id: id.into(),
        shortcut: shortcut.into(),
        message: message.into(),
    })
    .collect()
}

pub(crate) fn demo_art(
    dir: &std::path::Path,
    name: &str,
    seed: u8,
    side: u32,
) -> Option<std::path::PathBuf> {
    let path = dir.join(name);
    if path.exists() {
        return Some(path);
    }
    std::fs::create_dir_all(dir).ok()?;
    let hue = f32::from(seed) * 47.0 % 360.0;
    let rgb = |hue: f32, light: f32| {
        let sector = (hue / 60.0) % 6.0;
        let x = 1.0 - (sector % 2.0 - 1.0).abs();
        let (r, g, b) = match sector as u32 {
            0 => (1.0, x, 0.0),
            1 => (x, 1.0, 0.0),
            2 => (0.0, 1.0, x),
            3 => (0.0, x, 1.0),
            4 => (x, 0.0, 1.0),
            _ => (1.0, 0.0, x),
        };
        let mix = |c: f32| ((c * 0.6 + 0.4 * light) * 255.0) as u8;
        image::Rgba([mix(r), mix(g), mix(b), 255])
    };
    let centre = side as f32 / 2.0;
    let picture = image::RgbaImage::from_fn(side, side, |x, y| {
        let (dx, dy) = (x as f32 - centre, y as f32 - centre);
        let distance = (dx * dx + dy * dy).sqrt();
        let eye =
            |ex: f32| ((dx - ex).powi(2) + (dy + centre * 0.2).powi(2)).sqrt() < centre * 0.08;
        let mouth = dy > centre * 0.2
            && dy < centre * 0.3
            && dx.abs() < centre * (0.15 + f32::from(seed % 3) * 0.1);
        if distance > centre * 0.9 {
            image::Rgba([0, 0, 0, 0])
        } else if eye(-centre * 0.3) || eye(centre * 0.3) || mouth {
            image::Rgba([40, 30, 30, 255])
        } else {
            rgb((hue + 120.0) % 360.0, 0.7)
        }
    });
    picture.save(&path).ok()?;
    Some(path)
}

/// How long a demo chat takes to answer.
const DEMO_REPLY_DELAY: Duration = Duration::from_secs(3);
/// How long a number linked in the demo receives its history.
const DEMO_SYNC: Duration = Duration::from_secs(6);
/// How long a made-up file takes to go out.
const DEMO_UPLOAD: Duration = Duration::from_secs(4);

impl DemoClient {
    /// Holds files or a pasted picture back while their strip fills.
    fn begin_upload(&self, command: Command) {
        // A pasted picture has no name, as in the worker.
        let (chat, name) = match &command {
            Command::SendFiles { chat, paths, .. } => (
                chat,
                paths
                    .first()
                    .and_then(|path| path.file_name())
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_default(),
            ),
            Command::SendImage { chat, .. } => (chat, String::new()),
            _ => return,
        };
        let id = self.uploads_made.get() + 1;
        self.uploads_made.set(id);
        let upload = DemoUpload {
            id,
            gate: Default::default(),
            began: Instant::now(),
            chat: chat.clone(),
            name,
            command,
        };
        self.pending.borrow_mut().push(upload.report(0, None));
        self.uploads.borrow_mut().push(upload);
        // The strip fills a few times a second.
        let waker = self.waker.clone();
        waker.wake();
        std::thread::spawn(move || {
            let began = Instant::now();
            while began.elapsed() < DEMO_UPLOAD + Duration::from_millis(400) {
                std::thread::sleep(Duration::from_millis(250));
                waker.wake();
            }
        });
    }

    /// Moves the made-up uploads on: a report each, and the files of one
    /// whose time is up, unless it was stopped.
    fn advance_uploads(&mut self) {
        for upload in std::mem::take(self.uploads.get_mut()) {
            let gone = upload.began.elapsed();
            if upload.gate.is_cancelled() {
                self.pending
                    .get_mut()
                    .push(Event::UploadEnded { id: upload.id });
            } else if gone >= DEMO_UPLOAD {
                let id = upload.id;
                if upload.gate.commit() {
                    self.uploaded.set(true);
                    self.send(upload.command);
                }
                self.pending.get_mut().push(Event::UploadEnded { id });
            } else {
                let percent = (gone.as_millis() * 100 / DEMO_UPLOAD.as_millis()) as u8;
                let left = (DEMO_UPLOAD - gone).as_secs() as u32 + 1;
                self.pending
                    .get_mut()
                    .push(upload.report(percent.max(1), Some(left)));
                self.uploads.get_mut().push(upload);
            }
        }
    }
}

impl DemoUpload {
    fn report(&self, percent: u8, seconds_left: Option<u32>) -> Event {
        Event::UploadProgress {
            id: self.id,
            gate: self.gate.clone(),
            chat: self.chat.clone(),
            name: self.name.clone(),
            percent,
            seconds_left,
        }
    }
}

/// A made-up upload: the files wait here while their strip fills.
struct DemoUpload {
    id: u64,
    gate: chirpy_core::model::UploadGate,
    began: Instant,
    chat: ChatId,
    name: String,
    /// What goes out when the time is up.
    command: Command,
}

/// The made-up business profiles: the Corner Shop number's own, and Noor
/// Haddad's print shop.
fn demo_business(chat: &str) -> Option<chirpy_core::model::BusinessProfile> {
    use chirpy_core::model::{BusinessDay, BusinessProfile, DayHours};
    let weekdays = |from: u32, until: u32| {
        (0..5).map(move |day| BusinessDay {
            day,
            hours: DayHours::Open { from, until },
        })
    };
    match chat {
        "15550100003@s.whatsapp.net" => Some(BusinessProfile {
            timezone: None,
            description: "Fresh fruit, bread and everyday groceries around the corner.".into(),
            categories: vec!["Grocery Store".into()],
            address: Some("12 Example Street, Springfield".into()),
            email: Some("hello@corner-shop.example".into()),
            websites: vec!["corner-shop.example".into()],
            hours: weekdays(8 * 60, 20 * 60)
                .chain([BusinessDay {
                    day: 5,
                    hours: DayHours::Open {
                        from: 9 * 60,
                        until: 14 * 60,
                    },
                }])
                .collect(),
        }),
        "15550100022@s.whatsapp.net" => Some(BusinessProfile {
            timezone: None,
            description: "Printing and binding, same day.".into(),
            categories: vec!["Printing Service".into()],
            address: Some("4 Sample Lane, Shelbyville".into()),
            email: None,
            websites: vec!["https://haddad-print.example".into()],
            hours: weekdays(9 * 60, 17 * 60)
                .chain([BusinessDay {
                    day: 5,
                    hours: DayHours::ByAppointment,
                }])
                .collect(),
        }),
        _ => None,
    }
}

/// The Corner Shop's made-up catalog, its pictures drawn into `dir`; the
/// first product links to the shop's site.
fn demo_catalog(dir: &std::path::Path) -> Vec<chirpy_core::model::Product> {
    let product = |id: &str, name: &str, price: i64, about: &str| chirpy_core::model::Product {
        id: id.into(),
        name: name.into(),
        description: Some(about.into()),
        price: Some(chirpy_core::model::price(price, Some("USD"))),
        image: crate::showcase::gallery_picture(
            &format!("catalog-{id}"),
            id.parse().unwrap_or(0),
            dir,
        )
        .ok(),
        url: (id == "1").then(|| "https://corner-shop.example/sourdough".into()),
        hidden: false,
        out_of_stock: false,
    };
    vec![
        product("1", "Sourdough loaf", 4_500, "Baked every morning."),
        product("2", "Blue enamel mug", 12_990, "Holds 350 ml."),
        chirpy_core::model::Product {
            out_of_stock: true,
            ..product("3", "Honey jar", 8_000, "Local wildflower honey.")
        },
        chirpy_core::model::Product {
            hidden: true,
            ..product("4", "Gift box", 25_000, "Ask us for a custom one.")
        },
    ]
}

/// What a demo chat answers.
const DEMO_REPLY: &str = "Got it, thanks!";

impl WaClient for DemoClient {
    fn send(&self, command: Command) {
        // A file takes a few seconds to go, under a strip that can stop it.
        let command = match command {
            Command::SendFiles { .. } | Command::SendImage { .. }
                if !self.uploaded.replace(false) =>
            {
                self.begin_upload(command);
                return;
            }
            command => command,
        };
        let mut pending = self.pending.borrow_mut();
        if let Some(events) = self.calls.borrow_mut().command(&command, &self.waker) {
            self.file_calls(&events);
            pending.extend(events);
            self.waker.wake();
            return;
        }
        let me = self
            .me
            .borrow()
            .as_ref()
            .map_or_else(|| "me@s.whatsapp.net".to_owned(), |me| me.id.clone());
        if let Some(events) =
            self.statuses
                .borrow_mut()
                .command(&command, &me, chirpy_core::util::now())
        {
            pending.extend(events);
            self.waker.wake();
            return;
        }
        match command {
            Command::PairWithPhone(phone) => {
                pending.push(Event::Link(LinkStatus::Unlinked {
                    qr: Some(demo_qr(&self.account)),
                    pair_code: Some("CHRP-D3M0".into()),
                    pairing_phone: Some(phone),
                }));
                self.links_at.set(Some(Instant::now() + DEMO_LINK_DELAY));
            }
            Command::Unlink => pending.push(Event::Link(LinkStatus::LoggedOut)),
            // No dialog in the demo: a made-up folder is "picked".
            Command::PickDownloadFolder => {
                pending.push(Event::DownloadFolderPicked(self.media.join("Downloads")));
            }
            // A made-up picture is "chosen"; removing one needs no answer.
            Command::PickWallpaperImage => {
                if let Some(path) = demo_art(&self.media.join("wallpaper"), "wallpaper.png", 3, 900)
                {
                    pending.push(Event::WallpaperImagePicked(Ok(path)));
                }
            }
            Command::RemoveWallpaperImage => {}
            Command::RemoveAccount => pending.push(Event::AccountRemoved),
            // As the worker does: the new profile comes back as our identity.
            Command::SetProfile { name, about } => {
                if let Some(me) = self.me.borrow_mut().as_mut() {
                    if let Some(name) = name {
                        me.name = Some(name);
                    }
                    if let Some(about) = about {
                        me.about = Some(about).filter(|about| !about.is_empty());
                    }
                    pending.push(Event::Me {
                        id: me.id.clone(),
                        lid: None,
                        name: me.name.clone(),
                        about: me.about.clone(),
                    });
                }
            }
            Command::FetchAccountPrivacy => pending.push(Event::AccountPrivacy {
                values: self.privacy.borrow().clone(),
                failed: false,
            }),
            // The phone accepts at once and keeps the value.
            Command::SetAccountPrivacy { kind, choice } => {
                for (each, value) in self.privacy.borrow_mut().iter_mut() {
                    if *each == kind {
                        *value = choice;
                    }
                }
                pending.push(Event::AccountPrivacySaved { kind });
            }
            // As the worker does once WhatsApp accepts the change.
            Command::SaveQuickReply {
                id,
                shortcut,
                message,
            } => {
                let mut replies = self.quick_replies.borrow_mut();
                let id = id.unwrap_or_else(|| format!("demo-{}", replies.len() + 1));
                replies.retain(|reply| reply.id != id);
                replies.push(chirpy_core::model::QuickReply {
                    id,
                    shortcut: chirpy_core::model::QuickReply::clean_shortcut(&shortcut),
                    message,
                });
                replies.sort_by_key(|reply| reply.shortcut.to_lowercase());
                pending.push(Event::QuickReplies(replies.clone()));
            }
            Command::DeleteQuickReply { id } => {
                let mut replies = self.quick_replies.borrow_mut();
                replies.retain(|reply| reply.id != id);
                pending.push(Event::QuickReplies(replies.clone()));
            }
            // As the worker does: the label list comes back whole, and a
            // deleted label leaves every chat that wore it.
            Command::CreateLabel { name, color_hex } => {
                let mut labels = self.labels.borrow_mut();
                let id = labels
                    .iter()
                    .filter_map(|label| label.id.parse::<u32>().ok())
                    .max()
                    .map_or(1, |last| last + 1);
                labels.push(Label {
                    id: id.to_string(),
                    name,
                    color_hex,
                    created_at: self.now,
                });
                pending.push(Event::Labels(labels.clone()));
            }
            Command::UpdateLabel {
                id,
                name,
                color_hex,
            } => {
                let mut labels = self.labels.borrow_mut();
                if let Some(label) = labels.iter_mut().find(|label| label.id == id) {
                    label.name = name;
                    label.color_hex = color_hex;
                }
                pending.push(Event::Labels(labels.clone()));
            }
            Command::DeleteLabel(id) => {
                let mut labels = self.labels.borrow_mut();
                labels.retain(|label| label.id != id);
                pending.push(Event::Labels(labels.clone()));
                for chat in self.chats.borrow_mut().values_mut() {
                    if chat.labels.contains(&id) {
                        chat.labels.retain(|each| *each != id);
                        pending.push(Event::ChatUpdated(Box::new(chat.clone())));
                    }
                }
            }
            // No dialog in the demo: the copy is reported, and nothing is
            // written outside its own folder.
            Command::SaveAttachmentAs { name, .. } => {
                pending.push(Event::Info(
                    chirpy_core::i18n::gettext(chirpy_core::i18n::Locale::English, "Saved {}")
                        .replacen("{}", &name, 1),
                ));
            }
            // No dialog either: the demo counts what Save all would copy.
            Command::SaveChatAttachments { chat } => {
                let gallery = self.gallery(&chat);
                let saved = gallery.iter().filter(|item| item.path.is_some()).count();
                let english = chirpy_core::i18n::Locale::English;
                let words = match (saved, gallery.len() - saved) {
                    (0, 0) => chirpy_core::i18n::gettext(english, "This chat has no attachments"),
                    (0, _) => chirpy_core::i18n::gettext(
                        english,
                        "None of this chat's attachments are downloaded yet",
                    ),
                    (_, 0) => chirpy_core::i18n::gettext(english, "Saved {saved} attachments"),
                    _ => chirpy_core::i18n::gettext(
                        english,
                        "Saved {saved} attachments; {missing} are not downloaded yet",
                    ),
                };
                pending.push(Event::Info(chirpy_core::i18n::fill(
                    &words,
                    &[
                        ("saved", &saved.to_string()),
                        ("missing", &(gallery.len() - saved).to_string()),
                    ],
                )));
            }
            // No folder is asked for in the demo: the files are "saved".
            Command::SaveAttachments { files } => {
                pending.push(Event::Info(chirpy_core::i18n::fill(
                    &chirpy_core::i18n::gettext(
                        chirpy_core::i18n::Locale::English,
                        "Saved {saved} attachments",
                    ),
                    &[("saved", &files.len().to_string())],
                )));
            }
            // The demo has no file manager to open.
            Command::ShowFileInFolder { .. } => {}
            Command::FetchBlocklist => {
                pending.push(blocklist_event(self.blocked.borrow().iter().cloned()));
            }
            Command::SetBlocked { chat, blocked } => {
                let mut list = self.blocked.borrow_mut();
                if blocked {
                    list.insert(chat);
                } else {
                    list.remove(&chat);
                }
                pending.push(blocklist_event(list.iter().cloned()));
            }
            // No dialog in the demo: a made-up picture is "picked".
            Command::PickProfilePicture => {
                if let Some(me) = self.me.borrow().as_ref() {
                    let picked = self.pictures.get().wrapping_add(1);
                    self.pictures.set(picked);
                    for (full, side) in [(false, 96), (true, 256)] {
                        let name = format!("avatar-me-{picked}-{side}.png");
                        let path = demo_art(&self.media.join("avatars"), &name, 100 + picked, side);
                        pending.push(Event::Avatar {
                            id: me.id.clone(),
                            full,
                            path,
                        });
                    }
                }
            }
            // A made-up picture for two people in three; the rest have none,
            // so the initials show.
            Command::FetchAvatar { id, full, .. } => {
                let seed = id.bytes().fold(0u8, |sum, byte| sum.wrapping_add(byte));
                let path = (seed % 3 != 0)
                    .then(|| {
                        let side = if full { 256 } else { 96 };
                        let name = format!("avatar-{seed}-{side}.png");
                        demo_art(&self.media.join("avatars"), &name, seed, side)
                    })
                    .flatten();
                pending.push(Event::Avatar { id, full, path });
            }
            // As the worker does: the change waits on WhatsApp's answer, which
            // the demo gives at once, and lands in the group.
            Command::SetGroupName { chat, name } => {
                self.edit_group(&chat, &mut pending, |group| group.name = name);
            }
            // As the worker does: the name is saved with the contact and
            // the chat takes it.
            Command::SaveContact {
                id,
                full_name,
                first_name,
                ..
            } => {
                pending.push(Event::Contacts(vec![chirpy_core::model::Contact {
                    id: id.clone(),
                    full_name: Some(full_name.clone()),
                    first_name,
                    push_name: None,
                    saved: true,
                }]));
                pending.push(Event::Info(
                    chirpy_core::i18n::gettext(
                        chirpy_core::i18n::Locale::English,
                        "Added {name} to contacts",
                    )
                    .replace("{name}", &full_name),
                ));
                self.change_chat(&id, &mut pending, |chat| chat.name = full_name);
            }
            // Every made-up number is on WhatsApp: the contact is saved as
            // the real worker saves it and its chat opens.
            Command::NewContact {
                request,
                phone,
                full_name,
                first_name,
                ..
            } => match chirpy_core::target::parse(&phone) {
                Some(target) => {
                    let id = target.chat.to_string();
                    if let Some(full_name) = full_name.clone() {
                        pending.push(Event::Contacts(vec![chirpy_core::model::Contact {
                            id: id.clone(),
                            full_name: Some(full_name),
                            first_name,
                            push_name: None,
                            saved: true,
                        }]));
                    }
                    pending.push(Event::ContactReady {
                        request,
                        id,
                        name: full_name,
                    });
                }
                None => pending.push(Event::ContactFailed {
                    request,
                    error: "Enter a valid international phone number".to_owned(),
                }),
            },
            // The picker answers at once with a file made up for the demo,
            // which plays nothing.
            Command::PickNotificationSound { mention } => {
                pending.push(Event::NotificationSoundPicked {
                    mention,
                    path: self.media.join("demo-chime.wav"),
                });
            }
            Command::PickChatSound(chat) => {
                pending.push(Event::ChatSoundPicked {
                    chat,
                    path: self.media.join("demo-chime.wav"),
                });
            }
            Command::SetChatSound { chat, sound } => {
                self.change_chat(&chat, &mut pending, |found| {
                    found.notification_sound = sound
                });
            }
            Command::SetChatVoiceSpeed { chat, speed } => {
                self.change_chat(&chat, &mut pending, |found| found.voice_speed = speed);
            }
            Command::SetGroupDescription { chat, description } => {
                self.edit_group(&chat, &mut pending, |group| {
                    group.group_description = Some(description);
                });
            }
            Command::PickGroupPicture(chat) => {
                self.edit_group(&chat, &mut pending, |_| {});
            }
            Command::SetGroupPicture { chat, .. } => {
                self.edit_group(&chat, &mut pending, |_| {});
            }
            Command::SetGroupPermission {
                chat,
                permission,
                members,
            } => {
                use chirpy_core::group_admin::Permission;
                self.edit_group(&chat, &mut pending, |group| {
                    let settings = group.group_settings.get_or_insert_with(Default::default);
                    match permission {
                        Permission::EditInfo => group.info_locked = Some(!members),
                        Permission::SendMessages => settings.announce = !members,
                        Permission::AddMembers => settings.members_add = members,
                        Permission::ApproveMembers => settings.approval = members,
                    }
                });
                pending.push(Event::GroupPermissionSaved {
                    chat,
                    permission,
                    result: Ok(()),
                });
            }
            // As the worker does: the people WhatsApp accepts join the group;
            // Priya's privacy settings refuse her.
            Command::AddGroupMembers { chat, members } => {
                use chirpy_core::group_admin::{Added, Refusal};
                let refused: Vec<(ChatId, Refusal)> = members
                    .iter()
                    .filter(|member| member.contains("5550100013"))
                    .map(|member| (member.clone(), Refusal::Privacy))
                    .collect();
                let added: Vec<ChatId> = members
                    .into_iter()
                    .filter(|member| !member.contains("5550100013"))
                    .collect();
                self.edit_group(&chat, &mut pending, |group| {
                    group.participants.extend(added.iter().cloned());
                });
                pending.push(Event::GroupMembersAdded {
                    chat: chat.clone(),
                    result: Ok(Added {
                        chat,
                        added,
                        refused,
                    }),
                });
            }
            Command::ChangeGroupMember {
                chat,
                member,
                change,
            } => {
                use chirpy_core::group_admin::MemberChange;
                self.edit_group(&chat, &mut pending, |group| {
                    let settings = group.group_settings.get_or_insert_with(Default::default);
                    match change {
                        MemberChange::Promote => settings.admins.push(member.clone()),
                        MemberChange::Demote => settings.admins.retain(|id| id != &member),
                        MemberChange::Remove => {
                            settings.admins.retain(|id| id != &member);
                            group.participants.retain(|id| id != &member);
                        }
                    }
                });
                pending.push(Event::GroupMemberChanged {
                    chat,
                    member,
                    change,
                    result: Ok(()),
                });
            }
            // As the worker does: the group behind a code, without joining.
            // A code starting with `Approval` asks admins to approve first,
            // one starting with `Gone` has expired.
            Command::PreviewInvite(code) => {
                let result = if code.starts_with("Gone") {
                    Err("This invite link is no longer valid.".to_owned())
                } else {
                    Ok(chirpy_core::model::InviteInfo {
                        id: INVITE_GROUP.into(),
                        subject: "Sunday cyclists".into(),
                        description: Some("Easy rides out of town, coffee after.".into()),
                        members: 14,
                        approval: code.starts_with("Approval"),
                    })
                };
                pending.push(Event::InvitePreview { code, result });
            }
            // A made-up channel; a code starting with "Gone" leads nowhere.
            Command::PreviewChannel(code) => {
                let result = if code.starts_with("Gone") {
                    Err("That channel link does not work.".to_owned())
                } else {
                    Ok(demo_channel())
                };
                pending.push(Event::ChannelPreview { code, result });
            }
            Command::FollowChannel(code) => {
                let channel = demo_channel();
                let mut chat = Chat::new(channel.id.clone(), channel.name);
                chat.kind = chirpy_core::model::ChatKind::Broadcast;
                chat.last_activity = chirpy_core::util::now();
                self.chats
                    .borrow_mut()
                    .insert(chat.id.clone(), chat.clone());
                pending.push(Event::ChatUpdated(Box::new(chat)));
                pending.push(Event::ChannelFollowed {
                    code,
                    result: Ok(channel.id),
                });
            }
            // The page lists a community from WhatsApp's answer, which the
            // sample has none of: the form closes and says it was made.
            Command::CreateCommunity { request, .. } => {
                pending.push(Event::CommunityCreated {
                    request,
                    result: Ok(format!("12036300000000{request:04}@g.us")),
                });
            }
            // Ours, so we may post in it.
            Command::CreateChannel { request, name, .. } => {
                let id = format!("12036300000000{:04}@newsletter", request);
                let mut chat = Chat::new(id.clone(), name);
                chat.kind = chirpy_core::model::ChatKind::Broadcast;
                chat.admin = true;
                chat.last_activity = chirpy_core::util::now();
                self.chats.borrow_mut().insert(id.clone(), chat.clone());
                pending.push(Event::ChatUpdated(Box::new(chat)));
                pending.push(Event::ChannelCreated {
                    request,
                    result: Ok(id),
                });
            }
            // The group is filed, unless admins must approve the request.
            Command::JoinInvite(code) => {
                let pending_approval = code.starts_with("Approval");
                if !pending_approval {
                    let mut group = Chat::new(INVITE_GROUP.into(), "Sunday cyclists".into());
                    group.last_activity = chirpy_core::util::now();
                    group.info_locked = Some(true);
                    group.participants = MEMBERS
                        .iter()
                        .map(|(id, _)| (*id).to_owned())
                        .chain([format!(
                            "1555010{:04}@s.whatsapp.net",
                            self.account.as_str().parse::<u32>().unwrap_or(0)
                        )])
                        .collect();
                    self.chats
                        .borrow_mut()
                        .insert(INVITE_GROUP.into(), group.clone());
                    pending.push(Event::ChatUpdated(Box::new(group)));
                }
                pending.push(Event::InviteJoined {
                    code,
                    result: Ok((INVITE_GROUP.into(), pending_approval)),
                });
            }
            // The community and its groups; we are in the announcements,
            // filed here the first time, and in the climbing group.
            Command::RefreshCommunities => {
                if !self.chats.borrow().contains_key(COMMUNITY_NEWS) {
                    let mut news =
                        Chat::new(COMMUNITY_NEWS.into(), "Riverside announcements".into());
                    news.last_activity = chirpy_core::util::now();
                    news.read_only = true;
                    self.chats
                        .borrow_mut()
                        .insert(COMMUNITY_NEWS.into(), news.clone());
                    pending.push(Event::ChatUpdated(Box::new(news)));
                }
                pending.push(Event::Communities(demo_communities()));
            }
            // The group is filed, and we are in it.
            Command::JoinCommunitySubgroup {
                community,
                subgroup,
            } => {
                let mut group = Chat::new(subgroup.clone(), "Book club".into());
                group.last_activity = chirpy_core::util::now();
                self.chats
                    .borrow_mut()
                    .insert(subgroup.clone(), group.clone());
                pending.push(Event::ChatUpdated(Box::new(group)));
                pending.push(Event::SubgroupJoined {
                    community,
                    subgroup,
                    error: None,
                });
            }
            // As the worker does: we are no longer in the group, which
            // is archived too when asked.
            Command::LeaveGroup { chat, archive } => {
                let me = format!(
                    "1555010{:04}@s.whatsapp.net",
                    self.account.as_str().parse::<u32>().unwrap_or(0)
                );
                self.change_chat(&chat, &mut pending, |group| {
                    group.left = true;
                    group.read_only = true;
                    group.archived |= archive;
                    group.participants.retain(|id| id != &me);
                });
            }
            // A made-up link; resetting it gives another.
            Command::GroupInviteLink { chat, reset } => {
                let code = if reset {
                    "DemoFreshLinkX9"
                } else {
                    "DemoGroupLinkAb12"
                };
                pending.push(Event::GroupInviteLink {
                    chat,
                    reset,
                    result: chirpy_core::group_admin::InviteLink::new(format!(
                        "https://chat.whatsapp.com/{code}"
                    ))
                    .ok_or(chirpy_core::group_admin::Failure::Failed),
                });
            }
            // As the worker does: a made-up picture, staged as a file.
            Command::PickNewGroupPicture => {
                pending.push(Event::NewGroupPicture(
                    demo_art(&self.media, "new-group.png", 5, 256)
                        .ok_or_else(|| "no demo picture".to_owned()),
                ));
            }
            // As the worker does: the group is filed, with us as its admin
            // and everyone who may be added in it. Rosa's privacy settings
            // refuse her, so the window names who could not be added.
            Command::CreateGroup {
                request,
                subject,
                members,
                ..
            } => {
                let number = self.sent.get() + 1;
                self.sent.set(number);
                let id: ChatId = format!("1203630000000010{number:02}@g.us");
                let me = format!(
                    "1555010{:04}@s.whatsapp.net",
                    self.account.as_str().parse::<u32>().unwrap_or(0)
                );
                let unadded: Vec<ChatId> = members
                    .iter()
                    .filter(|member| member.contains("5550100903"))
                    .cloned()
                    .collect();
                let mut group = Chat::new(id.clone(), subject);
                group.last_activity = chirpy_core::util::now();
                group.admin = true;
                group.info_locked = Some(false);
                group.participants = members
                    .into_iter()
                    .filter(|member| !unadded.contains(member))
                    .chain([me.clone()])
                    .collect();
                group.group_settings = Some(chirpy_core::model::GroupSettings {
                    admins: vec![me.clone()],
                    super_admins: vec![me],
                    ..Default::default()
                });
                self.chats.borrow_mut().insert(id.clone(), group.clone());
                pending.push(Event::ChatUpdated(Box::new(group)));
                pending.push(Event::GroupCreated {
                    request,
                    result: Ok(chirpy_core::new_group::Created { chat: id, unadded }),
                });
            }
            Command::LoadChat { chat, before } => {
                // Pages as the archive does: the newest PAGE before `before`.
                let history = self.history.borrow();
                let all = history.get(&chat).map_or(&[][..], Vec::as_slice);
                let older = before.is_some();
                let end = before.map_or(all.len(), |(timestamp, id)| {
                    all.iter()
                        .position(|message| (message.timestamp, &message.id) >= (timestamp, &id))
                        .unwrap_or(all.len())
                });
                let start = end.saturating_sub(PAGE);
                let messages = all[start..end].to_vec();
                drop(history);
                pending.push(Event::Messages {
                    chat,
                    messages,
                    older,
                    complete: start == 0,
                });
            }
            // As the worker does: everything from the message through the
            // page already loaded, in one older page.
            Command::LoadUntil { chat, id, before } => {
                let history = self.history.borrow();
                let all = history.get(&chat).map_or(&[][..], Vec::as_slice);
                let from = all.iter().position(|message| message.id == id);
                let end = all
                    .iter()
                    .position(|message| (message.timestamp, &message.id) >= (before.0, &before.1))
                    .unwrap_or(all.len());
                match from {
                    Some(from) if from < end => pending.push(Event::Messages {
                        chat: chat.clone(),
                        messages: all[from..end].to_vec(),
                        older: true,
                        complete: false,
                    }),
                    _ => pending.push(Event::HistoryUnavailable {
                        chat: chat.clone(),
                        error: "This message is not stored on this computer".into(),
                    }),
                }
            }
            // As the archive does: ignoring case and accents, newest first.
            Command::SearchChatMessages {
                chat,
                query,
                from,
                until,
            } => {
                let key = chirpy_core::util::search_key(query.trim());
                let mut messages: Vec<Message> = self
                    .history
                    .borrow()
                    .get(&chat)
                    .into_iter()
                    .flatten()
                    .filter(|message| {
                        chirpy_core::util::search_key(&message.summary()).contains(&key)
                            && from.is_none_or(|from| message.timestamp >= from)
                            && until.is_none_or(|until| message.timestamp <= until)
                    })
                    .cloned()
                    .collect();
                messages.sort_by_key(|message| std::cmp::Reverse(message.timestamp));
                let truncated = messages.len() > SEARCH_LIMIT;
                messages.truncate(SEARCH_LIMIT);
                pending.push(Event::ChatHits {
                    chat,
                    query,
                    from,
                    until,
                    messages,
                    truncated,
                });
            }
            Command::MarkRead { chat, .. } => self.change_chat(&chat, &mut pending, |chat| {
                chat.unread = 0;
                chat.marked_unread = false;
                chat.unread_mention = None;
            }),
            // The shared-media grid's made-up items: a picture arrives, a
            // video has no file in the demo.
            Command::Download {
                chat,
                message,
                card,
                ..
            } if message.starts_with(GALLERY_PREFIX) => {
                let seed = gallery_seed(&message);
                let result = if gallery_video(&message) {
                    crate::showcase::gallery_clip(&message, &self.media)
                } else {
                    crate::showcase::gallery_picture(&message, seed, &self.media)
                };
                pending.push(Event::Media {
                    card,
                    chat,
                    message,
                    result,
                });
            }
            // Every link in the sample has a larger picture.
            Command::DownloadLinkPicture { chat, message } => {
                let path =
                    crate::showcase::gallery_picture(&format!("link-{message}"), 3, &self.media)
                        .ok();
                pending.push(Event::LinkPicture {
                    chat,
                    message,
                    path,
                });
            }
            Command::DownloadMotion { chat, message } => {
                let result = crate::showcase::sticker_sound(&message, &self.media);
                pending.push(Event::Motion {
                    chat,
                    message,
                    result,
                });
            }
            // Made-up files, halfway first so the progress shows.
            Command::Download { chat, message, .. } => {
                let found = self
                    .history
                    .borrow()
                    .get(&chat)
                    .and_then(|messages| messages.iter().find(|m| m.id == message).cloned());
                if let Some(found) = found {
                    pending.push(Event::DownloadProgress {
                        chat: chat.clone(),
                        message: message.clone(),
                        percent: 50,
                    });
                    let result = crate::showcase::fetch(&found, &self.media);
                    if let Ok(path) = &result
                        && let Some(kept) = self
                            .history
                            .borrow_mut()
                            .get_mut(&chat)
                            .and_then(|messages| messages.iter_mut().find(|m| m.id == message))
                            .and_then(|kept| kept.content.media_mut())
                    {
                        kept.path = Some(path.clone());
                    }
                    pending.push(Event::Media {
                        card: None,
                        chat,
                        message,
                        result,
                    });
                }
            }
            // The demo's phone answers at once with every vote.
            Command::RefreshPoll { chat, message } => {
                let mut history = self.history.borrow_mut();
                if let Some(found) = history
                    .get_mut(&chat)
                    .and_then(|messages| messages.iter_mut().find(|m| m.id == message))
                    && let Content::Poll { state, .. } = &mut found.content
                {
                    state.history_complete = true;
                    state.refresh_needed = false;
                    pending.push(Event::MessageUpdated(Box::new(found.clone())));
                }
            }
            Command::VotePoll {
                chat,
                message,
                choices,
            } => {
                let mut history = self.history.borrow_mut();
                if let Some(found) = history
                    .get_mut(&chat)
                    .and_then(|messages| messages.iter_mut().find(|m| m.id == message))
                    && let Content::Poll { state, .. } = &mut found.content
                {
                    for &old in &state.selected {
                        if let Some(count) = state.counts.get_mut(old) {
                            *count = count.saturating_sub(1);
                        }
                    }
                    for &new in &choices {
                        if let Some(count) = state.counts.get_mut(new) {
                            *count += 1;
                        }
                    }
                    if state.selected.is_empty() && !choices.is_empty() {
                        state.voters += 1;
                    } else if !state.selected.is_empty() && choices.is_empty() {
                        state.voters = state.voters.saturating_sub(1);
                    }
                    state.votes.retain(|vote| !vote.from_me);
                    if !choices.is_empty() {
                        state.votes.push(chirpy_core::model::PollVoter {
                            id: "me".into(),
                            name: "You".into(),
                            from_me: true,
                            timestamp: chirpy_core::util::now(),
                            choices: choices.clone(),
                        });
                    }
                    state.selected = choices;
                    pending.push(Event::MessageUpdated(Box::new(found.clone())));
                }
            }
            Command::SetChatLabels { chat, labels } => {
                self.change_chat(&chat, &mut pending, |chat| chat.labels = labels)
            }
            // As the archive does: ignoring case and accents, newest first.
            Command::SearchMessages { query } => {
                let key = chirpy_core::util::search_key(query.trim());
                let mut messages: Vec<Message> = self
                    .history
                    .borrow()
                    .values()
                    .flatten()
                    .filter(|message| {
                        !key.is_empty()
                            && chirpy_core::util::search_key(&message.summary()).contains(&key)
                    })
                    .cloned()
                    .collect();
                messages.sort_by_key(|message| std::cmp::Reverse(message.timestamp));
                messages.truncate(SEARCH_LIMIT);
                pending.push(Event::SearchHits { query, messages });
            }
            // As the archive does: the chat exists, empty, before its
            // first message; the manager already told the store.
            Command::EnsureChat { chat, name } => {
                self.chats
                    .borrow_mut()
                    .entry(chat.clone())
                    .or_insert_with(|| Chat::new(chat, name));
            }
            // As the worker does: the phone agrees first (the demo's always
            // does), then the chat and its messages go.
            Command::DeleteChat(chat) => {
                self.chats.borrow_mut().remove(&chat);
                self.history.borrow_mut().remove(&chat);
                pending.push(Event::ChatRemoved { chat });
            }
            Command::ClearChat(chat) => {
                let through =
                    self.history
                        .borrow_mut()
                        .get_mut(&chat)
                        .map_or(self.now, |messages| {
                            let through = messages.last().map_or(self.now, |last| last.timestamp);
                            messages.clear();
                            through
                        });
                self.change_chat(&chat, &mut pending, |chat| {
                    chat.last = None;
                    chat.unread = 0;
                    chat.unread_mention = None;
                });
                pending.push(Event::ChatCleared { chat, through });
            }
            // As the worker does: the chat keeps its timer until WhatsApp
            // answers, then files the notice a timer change leaves.
            Command::SetDisappearingTimer { chat, seconds } => {
                pending.push(Event::TimerSaving {
                    chat: chat.clone(),
                    saving: true,
                });
                self.change_chat(&chat, &mut pending, |chat| {
                    chat.ephemeral_expiration = Some(seconds);
                });
                let number = self.sent.get() + 1;
                self.sent.set(number);
                let mut notice = demo_message(
                    &chat,
                    &format!("demo-timer-{number}"),
                    chirpy_core::util::now(),
                    "",
                    None,
                );
                notice.from_me = true;
                notice.sender = String::new();
                notice.content = Content::DisappearingTimer { seconds };
                self.history
                    .borrow_mut()
                    .entry(chat.clone())
                    .or_default()
                    .push(notice.clone());
                pending.push(Event::Messages {
                    chat: chat.clone(),
                    messages: vec![notice],
                    older: false,
                    complete: false,
                });
                pending.push(Event::TimerSaving {
                    chat,
                    saving: false,
                });
            }
            // A group message's receipts: the made-up members, each one
            // further along than the next, and one the message has not
            // reached. A message stops being followed with `None`.
            Command::WatchReceipts(Some((chat, message))) => {
                let sent = self
                    .history
                    .borrow()
                    .get(&chat)
                    .and_then(|messages| messages.iter().find(|one| one.id == message))
                    .map_or_else(chirpy_core::util::now, |one| one.timestamp);
                let member =
                    |index: usize, delivered, read, played| chirpy_core::model::Recipient {
                        id: MEMBERS[index].0.to_owned(),
                        expected: true,
                        delivered_at: delivered,
                        read_at: read,
                        played_at: played,
                    };
                let mut recipients = vec![
                    member(0, Some(sent + 15), Some(sent + 80), None),
                    member(1, Some(sent + 40), None, None),
                    member(2, None, None, None),
                ];
                recipients.push(chirpy_core::model::Recipient {
                    id: "15550100904@s.whatsapp.net".to_owned(),
                    expected: true,
                    delivered_at: Some(sent + 25),
                    read_at: Some(sent + 300),
                    played_at: None,
                });
                pending.push(Event::Receipts(chirpy_core::model::MessageReceipts {
                    chat,
                    message,
                    recipients,
                }));
            }
            Command::WatchReceipts(None) => {}
            // As the archive does: the newest page, oldest first, or the page
            // around one item.
            Command::LoadChatMedia { chat, around } => {
                let all = self.gallery(&chat);
                let items = match around
                    .as_deref()
                    .and_then(|id| all.iter().position(|item| item.id == id))
                {
                    Some(at) => {
                        let start = (at + 1).saturating_sub(GALLERY_PAGE);
                        all[start..(start + GALLERY_PAGE).min(all.len())].to_vec()
                    }
                    None => all[all.len().saturating_sub(GALLERY_PAGE)..].to_vec(),
                };
                pending.push(Event::ChatMedia {
                    chat,
                    around,
                    items,
                });
            }
            Command::ListChatShared { chat, request } => {
                let rows = self
                    .history
                    .borrow()
                    .get(&chat)
                    .cloned()
                    .unwrap_or_default();
                pending.push(Event::ChatShared {
                    request,
                    result: Ok(chirpy_core::model::ChatMedia::collect(
                        chat,
                        rows,
                        GALLERY_PAGE,
                    )),
                });
            }
            Command::LoadPins(chat) => {
                let items = self.pins.borrow().get(&chat).cloned().unwrap_or_default();
                pending.push(Event::Pins { chat, items });
            }
            // As the worker does: the pin is written once WhatsApp accepted
            // it, then the chat's pins are listed again, newest first.
            Command::SetMessagePinned {
                chat,
                message,
                pinned,
            } => {
                let found =
                    self.history.borrow().get(&chat).and_then(|messages| {
                        messages.iter().find(|one| one.id == message).cloned()
                    });
                let mut all = self.pins.borrow_mut();
                let list = all.entry(chat.clone()).or_default();
                list.retain(|pin| pin.id != message);
                if let (true, Some(found)) = (pinned, found) {
                    let now = chirpy_core::util::now();
                    list.insert(
                        0,
                        chirpy_core::archive::Pinned {
                            chat: chat.clone(),
                            id: message.clone(),
                            pinned_at: now,
                            expires_at: now + 7 * 86_400,
                            text: found.summary(),
                            from_me: found.from_me,
                            sent_at: found.timestamp,
                            pinner: chirpy_core::archive::Pinner::here(),
                        },
                    );
                }
                let items = list.clone();
                pending.push(Event::PinChanged {
                    chat: chat.clone(),
                    message,
                    pinned,
                });
                pending.push(Event::Pins { chat, items });
            }
            Command::SetChatExportAllowed(allowed) => self.export_allowed.set(allowed),
            Command::ExportChat {
                request,
                chat,
                include_media,
            } => {
                let history = self.history.borrow();
                let messages = history.get(&chat).map_or(&[][..], Vec::as_slice);
                let counts = chirpy_core::archive::chat_export::Counts {
                    messages: messages.len() as u64,
                    ..Default::default()
                };
                let text: String = messages
                    .iter()
                    .map(|message| {
                        format!(
                            "[{}] {}\n",
                            chirpy_core::util::clock(message.timestamp),
                            message.summary()
                        )
                    })
                    .collect();
                // The worker asks where to save; the demo writes beside its
                // made-up downloads.
                let path = self.media.join(if include_media {
                    "Chat export.zip"
                } else {
                    "Chat export.txt"
                });
                let result = if !self.export_allowed.get() {
                    Err("This chat is not available for export".to_owned())
                } else {
                    std::fs::create_dir_all(&self.media)
                        .and_then(|()| std::fs::write(&path, text))
                        .map(|()| Some((path, counts)))
                        .map_err(|error| error.to_string())
                };
                pending.push(Event::ChatExportProgress { request, counts });
                pending.push(Event::ChatExportFinished { request, result });
            }
            Command::MarkUnread(chat) => {
                self.change_chat(&chat, &mut pending, |chat| chat.marked_unread = true)
            }
            Command::SetPinned(chat, pinned) => {
                self.change_chat(&chat, &mut pending, |chat| chat.pinned = pinned)
            }
            Command::SetFavorite(chat, favorite) => {
                self.change_chat(&chat, &mut pending, |chat| chat.favorite = favorite)
            }
            Command::SetMuted(chat, until) => {
                self.change_chat(&chat, &mut pending, |chat| chat.muted_until = until)
            }
            Command::SetArchived(chat, archived) => {
                self.change_chat(&chat, &mut pending, |chat| chat.archived = archived)
            }
            Command::SetLocked(chat, locked) => {
                self.change_chat(&chat, &mut pending, |chat| chat.locked = locked)
            }
            Command::React {
                chat,
                message,
                emoji,
            } => self.change_message(&chat, &message, &mut pending, |message| {
                message.reactions.retain(|reaction| !reaction.from_me);
                if !emoji.is_empty() {
                    message.reactions.push(Reaction {
                        sender: String::new(),
                        from_me: true,
                        emoji,
                    });
                }
            }),
            Command::EditText { chat, id, text, .. } => {
                self.change_message(&chat, &id, &mut pending, |message| {
                    message.content = Content::Text {
                        text,
                        preview: None,
                    };
                    message.edited = true;
                })
            }
            Command::Revoke { chat, id } => {
                self.change_message(&chat, &id, &mut pending, |message| {
                    message.content = Content::Revoked;
                    message.reactions.clear();
                })
            }
            Command::DeleteLocal { chat, id } => {
                if let Some(messages) = self.history.borrow_mut().get_mut(&chat) {
                    messages.retain(|message| message.id != id);
                }
                pending.push(Event::MessageDeleted { chat, id });
            }
            Command::SetStar {
                chat,
                message,
                starred,
            } => {
                let mut stars = self.stars.borrow_mut();
                stars.retain(|(of, id, _)| !(of == &chat && id == &message));
                if starred {
                    stars.push((chat.clone(), message.clone(), chirpy_core::util::now()));
                }
                pending.push(Event::StarChanged {
                    chat,
                    message,
                    starred,
                    local: true,
                });
            }
            // Newest star first, each with its message as the chat holds it.
            Command::LoadStarred => {
                let history = self.history.borrow();
                let list = self
                    .stars
                    .borrow()
                    .iter()
                    .rev()
                    .filter_map(|(chat, id, starred_at)| {
                        let message = history.get(chat)?.iter().find(|m| &m.id == id)?;
                        Some(chirpy_core::archive::Starred {
                            message: message.clone(),
                            starred_at: *starred_at,
                        })
                    })
                    .collect();
                pending.push(Event::StarredList(list));
            }
            Command::SendText {
                chat,
                text,
                quoting,
                preview,
                ..
            } => {
                self.calls.borrow_mut().heard(&chat, &text, &self.waker);
                let content = Content::Text {
                    text: text.clone(),
                    preview: preview.map(|composed| composed.preview),
                };
                self.send_own(chat, content, text, quoting, false, &mut pending);
            }
            Command::SendVoice {
                chat,
                samples,
                quoting,
            } => {
                let seconds = (samples.len() / chirpy_core::voice::RATE as usize) as u32;
                let mut media = crate::showcase::media("audio/ogg; codecs=opus", 0, None, None);
                let number = self.sent.get() + 1;
                let path = self.media.join(format!("demo-voice-{number}.ogg"));
                let written = chirpy_core::voice::encode(&samples).and_then(|bytes| {
                    std::fs::create_dir_all(&self.media)
                        .and_then(|()| std::fs::write(&path, &bytes))
                        .map_err(|error| error.to_string())?;
                    Ok(bytes.len())
                });
                if let Ok(size) = written {
                    media.size = size as u64;
                    media.path = Some(path);
                }
                let content = Content::Audio {
                    media,
                    seconds: Some(seconds),
                    voice_note: true,
                    waveform: chirpy_core::voice::waveform(&samples),
                };
                let summary = content.summary();
                self.send_own(chat, content, summary, quoting, false, &mut pending);
            }
            // The worker uploads the clip; the demo keeps it, so it plays.
            Command::SendVideoNote {
                chat,
                clip,
                quoting,
            } => {
                let poster = chirpy_core::mp4_video::poster(&clip);
                let side = poster.as_ref().map(|poster| poster.width);
                let mut media = crate::showcase::media("video/mp4", clip.len() as u64, side, side);
                let number = self.sent.get() + 1;
                let path = self.media.join(format!("demo-video-message-{number}.mp4"));
                if std::fs::create_dir_all(&self.media)
                    .and_then(|()| std::fs::write(&path, &clip))
                    .is_ok()
                {
                    media.path = Some(path);
                }
                let content = Content::Video {
                    caption: None,
                    media,
                    seconds: poster.map(|poster| poster.seconds),
                    gif: false,
                    note: true,
                };
                let summary = content.summary();
                self.send_own(chat, content, summary, quoting, false, &mut pending);
            }
            // The worker sends the button's or the option's title as a reply.
            Command::ReplyInteractive {
                chat,
                message,
                button,
                choice,
            } => {
                let label = self.history.borrow().get(&chat).and_then(|messages| {
                    let found = messages.iter().find(|m| m.id == message)?;
                    let Content::Interactive {
                        card: Some(card), ..
                    } = &found.content
                    else {
                        return None;
                    };
                    let pressed = card.buttons.get(button)?;
                    match (&pressed.action, choice) {
                        (chirpy_core::model::InteractiveAction::Select(options), Some(choice)) => {
                            options.get(choice).map(|option| option.title.clone())
                        }
                        _ => Some(pressed.label.clone()),
                    }
                });
                if let Some(label) = label {
                    let content = Content::Text {
                        text: label.clone(),
                        preview: None,
                    };
                    self.send_own(chat, content, label, None, false, &mut pending);
                }
            }
            Command::CreatePoll { chat, draft } => {
                let count = draft.options.len();
                let content = Content::Poll {
                    question: draft.question.clone(),
                    options: draft.options,
                    state: chirpy_core::model::PollState {
                        selectable: if draft.multiple { count } else { 1 },
                        counts: vec![0; count],
                        can_vote: true,
                        history_complete: true,
                        ..Default::default()
                    },
                };
                let summary = content.summary();
                pending.push(Event::PollCreated {
                    chat: chat.clone(),
                    error: None,
                });
                self.send_own(chat, content, summary, None, false, &mut pending);
            }
            // The worker uploads each file; the demo files it as sent.
            Command::SendFiles {
                chat,
                paths,
                documents,
                view_once,
                caption,
                quoting,
                ..
            } => {
                let mut caption = caption;
                let mut quoting = quoting;
                for path in paths {
                    let content = if view_once {
                        seen_once()
                    } else {
                        sent_file(&path, documents, caption.take())
                    };
                    let summary = content.summary();
                    self.send_own(
                        chat.clone(),
                        content,
                        summary,
                        quoting.take(),
                        false,
                        &mut pending,
                    );
                }
            }
            Command::RecentStickers => {
                self.sticker_edit(&mut pending, |_, _| {});
            }
            Command::SaveSticker { path } => self.sticker_edit(&mut pending, |library, _| {
                if !library.favorites.contains(&path) {
                    library.favorites.push(path);
                }
            }),
            Command::ForgetSticker { path } => self.sticker_edit(&mut pending, |library, _| {
                library.favorites.retain(|held| *held != path);
            }),
            Command::RemoveRecentSticker { path } => {
                self.sticker_edit(&mut pending, |library, _| {
                    library.recent.retain(|held| *held != path);
                })
            }
            // Newest first, as the worker lists them.
            Command::CreateStickerPack { name } => {
                let dir = self.media.join("stickers");
                self.sticker_edit(&mut pending, |library, _| {
                    let made = library.packs.iter().filter(|pack| pack.local).count();
                    library.packs.insert(
                        0,
                        chirpy_core::model::StickerPack {
                            name,
                            dir: dir.join(format!("made-{made}")),
                            stickers: Vec::new(),
                            local: true,
                        },
                    );
                })
            }
            Command::SetStickerPack {
                pack,
                sticker,
                member,
            } => self.sticker_edit(&mut pending, |library, _| {
                if let Some(pack) = library.packs.iter_mut().find(|held| held.dir == pack) {
                    pack.stickers.retain(|held| *held != sticker);
                    if member {
                        pack.stickers.push(sticker);
                    }
                }
            }),
            Command::DeleteStickerPack { dir } => self.sticker_edit(&mut pending, |library, _| {
                library.packs.retain(|pack| pack.dir != dir);
            }),
            // A pack from a link or a file: the same three made-up stickers.
            Command::ImportStickerUrl { .. } | Command::PickStickerArchive => {
                let dir = self.media.join("stickers");
                self.sticker_edit(&mut pending, |library, pending| {
                    library.packs.push(chirpy_core::model::StickerPack {
                        name: "Imported pack".into(),
                        dir: dir.join("imported"),
                        stickers: library.all[..3].to_vec(),
                        local: false,
                    });
                    pending.push(Event::Info("Added sticker pack \"Imported pack\"".into()));
                })
            }
            // The demo's one pack stands in for whichever was shared.
            Command::ViewStickerPack { chat, message } => {
                let publisher = self
                    .history
                    .borrow()
                    .get(&chat)
                    .and_then(|messages| messages.iter().find(|m| m.id == message))
                    .and_then(|found| match &found.content {
                        Content::StickerPack { publisher, .. } => Some(publisher.clone()),
                        _ => None,
                    })
                    .unwrap_or_default();
                let mut held = self.stickers.borrow_mut();
                if held.is_none() {
                    *held = DemoStickers::new(&self.media.join("stickers"));
                }
                pending.push(Event::StickerPackPreview(
                    held.as_ref()
                        .and_then(|library| library.packs.first().cloned())
                        .map(|pack| (pack, publisher))
                        .ok_or_else(|| "This sticker pack is no longer available".to_owned()),
                ));
            }
            Command::AddStickerPack { dir, name } => {
                self.sticker_edit(&mut pending, |library, pending| {
                    let stickers = library
                        .packs
                        .iter()
                        .find(|pack| pack.dir == dir)
                        .map(|pack| pack.stickers.clone())
                        .unwrap_or_default();
                    let name = format!("{name} (added)");
                    pending.push(Event::Info(format!("Added sticker pack \"{name}\"")));
                    library.packs.push(chirpy_core::model::StickerPack {
                        dir: dir.with_file_name(&name),
                        name,
                        stickers,
                        local: false,
                    });
                })
            }
            // A made-up picture, wider than tall so the square has room to move.
            Command::PickStickerPicture => {
                let path = self.media.join("sticker-source.png");
                let picture = image::RgbaImage::from_fn(720, 480, |x, y| {
                    let ring = ((x as i32 - 360).pow(2) + (y as i32 - 240).pow(2)) < 150 * 150;
                    if ring {
                        image::Rgba([250, 190, 40, 255])
                    } else {
                        image::Rgba([40 + (x / 6) as u8, 120, 200 - (y / 4) as u8, 255])
                    }
                });
                if std::fs::create_dir_all(&self.media).is_ok() && picture.save(&path).is_ok() {
                    pending.push(Event::StickerPicture {
                        path,
                        preview: None,
                        width: 720,
                        height: 480,
                        transparent: false,
                    });
                }
            }
            // The picture itself stands in for the sticker the worker makes.
            Command::MakeSticker {
                source,
                chat,
                quoting,
                ..
            } => match chat {
                Some(chat) => {
                    let mut media = crate::showcase::media("image/webp", 0, Some(128), Some(128));
                    media.path = Some(source);
                    let content = Content::Sticker {
                        media,
                        animated: false,
                        audio: None,
                    };
                    let summary = content.summary();
                    self.send_own(chat, content, summary, quoting, false, &mut pending);
                }
                None => pending.push(Event::Info("Added to favorites".into())),
            },
            Command::SendStickerPack { chat, dir } => {
                let found =
                    self.stickers.borrow().as_ref().and_then(|library| {
                        library.packs.iter().find(|pack| pack.dir == dir).cloned()
                    });
                if let Some(pack) = found {
                    let content = Content::StickerPack {
                        count: pack.stickers.len() as u32,
                        name: pack.name,
                        publisher: "Alex Rivera".into(),
                        caption: None,
                    };
                    let summary = content.summary();
                    self.send_own(chat, content, summary, None, false, &mut pending);
                }
            }
            Command::SendSticker {
                chat,
                path,
                quoting,
            } => {
                let size = std::fs::metadata(&path).map(|meta| meta.len()).unwrap_or(0);
                let mut media = crate::showcase::media("image/webp", size, Some(128), Some(128));
                media.path = Some(path);
                let content = Content::Sticker {
                    media,
                    animated: false,
                    audio: None,
                };
                let summary = content.summary();
                self.send_own(chat, content, summary, quoting, false, &mut pending);
            }
            Command::SendLocation {
                chat,
                latitude,
                longitude,
                quoting,
            } => {
                let content = Content::Location {
                    latitude,
                    longitude,
                    name: None,
                    address: None,
                };
                let summary = content.summary();
                self.send_own(chat, content, summary, quoting, false, &mut pending);
            }
            // Two pages of made-up GIFs, stills only.
            Command::SearchGifs {
                query,
                offset,
                request,
                ..
            } => {
                let dir = self.media.join("gifs");
                let gifs: Vec<_> = (offset..offset + 6)
                    .filter_map(|n| {
                        let still = demo_art(&dir, &format!("gif-{n}.png"), n as u8 + 20, 160)?;
                        Some(chirpy_core::model::Gif {
                            id: format!("demo-gif-{n}"),
                            still: Some(still),
                            animated: None,
                            animated_source: None,
                            mp4: "https://example.com/demo.mp4".into(),
                            width: 160,
                            height: 160,
                        })
                    })
                    .collect();
                pending.push(Event::Gifs {
                    query,
                    offset,
                    request,
                    results: Ok(chirpy_core::model::GifPage {
                        gifs,
                        next_offset: (offset < 6).then_some(offset + 6),
                    }),
                });
            }
            Command::SendGif { chat, gif, quoting } => {
                if let Some(still) = gif.still {
                    let content = sent_file(&still, false, None);
                    let summary = content.summary();
                    self.send_own(chat, content, summary, quoting, false, &mut pending);
                }
            }
            // Every page in the demo is the same made-up one.
            Command::FetchLinkPreview { url } => pending.push(Event::LinkPreview {
                preview: Some(chirpy_core::model::ComposedPreview {
                    preview: LinkPreview {
                        url: url.clone(),
                        title: Some("Weekend album".into()),
                        description: Some("42 photos from the coast, shared for the crew".into()),
                    },
                    thumbnail: Some(crate::showcase::gallery_thumbnail(3)),
                }),
                url,
            }),
            // A pasted picture is saved where the worker would put it.
            Command::SendImage {
                chat,
                width,
                height,
                rgba,
                view_once,
                caption,
                quoting,
                ..
            } => {
                let number = self.sent.get() + 1;
                let path = self.media.join(format!("pasted-{number}.png"));
                let saved = view_once
                    || (std::fs::create_dir_all(&self.media).is_ok()
                        && image::RgbaImage::from_raw(width, height, rgba)
                            .is_some_and(|picture| picture.save(&path).is_ok()));
                if saved {
                    let content = if view_once {
                        seen_once()
                    } else {
                        sent_file(&path, false, caption)
                    };
                    let summary = content.summary();
                    self.send_own(chat, content, summary, quoting, false, &mut pending);
                }
            }
            // Written by the worker's own code, so the crop is real.
            Command::ApplyPictureEdit {
                target,
                source,
                width,
                height,
                crop,
                turns,
                marks,
            } => pending.push(Event::PictureEdited {
                target,
                result: chirpy_core::backend::picture_edit::write(
                    &source,
                    width,
                    height,
                    crop,
                    turns,
                    &marks,
                    &self.media.join("edited"),
                ),
            }),
            Command::ForwardLimit {
                from_chat,
                messages,
            } => pending.push(Event::ForwardLimit {
                from_chat,
                messages,
                limit: chirpy_core::model::FORWARD_LIMIT,
            }),
            Command::Forward {
                from_chat,
                messages,
                to_chats,
            } => {
                let found: Vec<Message> = self
                    .history
                    .borrow()
                    .get(&from_chat)
                    .map(|history| {
                        history
                            .iter()
                            .filter(|message| messages.contains(&message.id))
                            .cloned()
                            .collect()
                    })
                    .unwrap_or_default();
                for chat in to_chats {
                    for message in &found {
                        let summary = message.content.summary();
                        self.send_own(
                            chat.clone(),
                            message.content.clone(),
                            summary,
                            None,
                            true,
                            &mut pending,
                        );
                    }
                }
            }
            Command::LoadStorageStats { token } => pending.push(Event::StorageStats {
                stats: Some(crate::storage::measure(&self.media)),
                token,
                cleared: false,
            }),
            Command::FetchBusinessProfile(chat) => pending.push(Event::BusinessProfile {
                result: Ok(demo_business(&chat)),
                chat,
            }),
            Command::SaveBusinessProfile(_) => pending.push(Event::BusinessProfileSaved(Ok(()))),
            Command::FetchCatalog => pending.push(Event::Catalog(Ok(demo_catalog(&self.media)))),
            Command::PrepareClipboardImage(path) => pending.push(Event::ClipboardImage(
                chirpy_core::model::DecodedImage::read(&path),
            )),
            // As the worker does: only the cache, never the chats.
            Command::ClearMediaCache { token } => {
                let _ = std::fs::remove_dir_all(&self.media);
                pending.push(Event::StorageStats {
                    stats: Some(crate::storage::measure(&self.media)),
                    token,
                    cleared: true,
                });
            }
            _ => return,
        }
        // As the real backend does: every event wakes the window.
        self.waker.wake();
    }

    fn poll(&mut self) -> Vec<Event> {
        self.advance_uploads();
        let reply = self
            .reply_at
            .get_mut()
            .take_if(|(at, _)| Instant::now() >= *at)
            .map(|(_, chat)| chat);
        if let Some(chat) = reply {
            self.reply(chat);
        }
        let calls = self.calls.get_mut().due(&self.waker);
        self.file_calls(&calls);
        self.pending.get_mut().extend(calls);
        // The link comes on a poll of its own, after the code was shown.
        let due = self.links_at.get().is_some_and(|at| Instant::now() >= at);
        if due && self.pending.get_mut().is_empty() {
            self.links_at.set(None);
            let number = format!(
                "1555010{:04}",
                self.account.as_str().parse::<u32>().unwrap_or(0)
            );
            let pending = self.pending.get_mut();
            pending.push(Event::Link(LinkStatus::Connected));
            *self.me.get_mut() = Some(DemoMe {
                id: format!("{number}@s.whatsapp.net"),
                name: None,
                about: None,
            });
            pending.push(Event::Me {
                id: format!("{number}@s.whatsapp.net"),
                lid: None,
                name: None,
                about: None,
            });
            pending.push(Event::PhoneSeen { at: self.now });
            // The phone then sends its history for a few seconds.
            pending.push(Event::Syncing(true));
            self.sync_began.set(Some(Instant::now()));
            let waker = self.waker.clone();
            std::thread::spawn(move || {
                let began = Instant::now();
                while began.elapsed() < DEMO_SYNC + Duration::from_millis(600) {
                    std::thread::sleep(Duration::from_millis(500));
                    waker.wake();
                }
            });
        } else if let Some(began) = self.sync_began.get() {
            let gone = began.elapsed();
            let pending = self.pending.get_mut();
            if gone >= DEMO_SYNC {
                self.sync_began.set(None);
                pending.push(Event::Syncing(false));
            } else {
                let percent = (gone.as_millis() * 100 / DEMO_SYNC.as_millis()) as u32;
                pending.push(Event::SyncProgress(percent));
            }
        }
        std::mem::take(self.pending.get_mut())
    }

    fn start(&mut self) {
        self.pending.get_mut().append(&mut self.script);
    }

    fn stop(&mut self) {}
}

/// Makes [`DemoClient`]s for the demo roster.
pub struct DemoFactory {
    /// Unix seconds the demo's times are counted back from.
    pub now: i64,
    /// Gives one chat [`LONG_HISTORY`] messages, to measure scrolling.
    pub long: bool,
    /// Wakes the window when a client has events.
    pub waker: Waker,
    /// Where made-up downloads are written.
    pub media: std::path::PathBuf,
}

impl ClientFactory for DemoFactory {
    type Client = DemoClient;

    fn spawn(&mut self, account: &AccountId) -> std::io::Result<DemoClient> {
        let script = script(account.as_str(), self.now);
        let labels = script
            .iter()
            .find_map(|event| match event {
                Event::Labels(labels) => Some(labels.clone()),
                _ => None,
            })
            .unwrap_or_default();
        let me = script.iter().find_map(|event| match event {
            Event::Me {
                id, name, about, ..
            } => Some(DemoMe {
                id: id.clone(),
                name: name.clone(),
                about: about.clone(),
            }),
            _ => None,
        });
        let chats: HashMap<ChatId, Chat> = script
            .iter()
            .filter_map(|event| match event {
                Event::Chats(chats) => Some(chats),
                _ => None,
            })
            .flatten()
            .map(|chat| (chat.id.clone(), chat.clone()))
            .collect();
        let history = chats
            .values()
            .map(|chat| {
                let mut messages = if self.long && chat.name == LONG_CHAT {
                    long_history(chat, LONG_HISTORY)
                } else {
                    history(chat)
                };
                if chat.name == crate::showcase::CHAT_NAME {
                    let first = messages
                        .first()
                        .map_or(self.now, |message| message.timestamp);
                    let mut shown = crate::showcase::messages(chat, first);
                    shown.append(&mut messages);
                    messages = shown;
                }
                (chat.id.clone(), messages)
            })
            .collect();
        Ok(DemoClient {
            chats: RefCell::new(chats),
            history: RefCell::new(history),
            sent: Cell::new(0),
            account: account.clone(),
            now: self.now,
            waker: self.waker.clone(),
            pending: RefCell::new(Vec::new()),
            script,
            links_at: Cell::new(None),
            reply_at: RefCell::new(None),
            stars: RefCell::default(),
            sync_began: Cell::new(None),
            uploads: RefCell::default(),
            uploads_made: Cell::new(0),
            uploaded: Cell::new(false),
            media: self.media.join(account.as_str()),
            calls: RefCell::default(),
            statuses: RefCell::new(crate::demo_statuses::DemoStatuses::new(
                account.as_str(),
                self.now,
                self.media.join(account.as_str()).join("statuses"),
            )),
            pins: RefCell::default(),
            export_allowed: Cell::new(false),
            me: RefCell::new(me),
            pictures: Cell::new(0),
            privacy: RefCell::new(demo_privacy(account.as_str())),
            labels: RefCell::new(labels),
            quick_replies: RefCell::new(demo_quick_replies()),
            blocked: RefCell::new(demo_blocked(account.as_str()).into_iter().collect()),
            stickers: RefCell::new(None),
        })
    }

    fn forget(&mut self, _account: &AccountId) {}
}

/// The demo's three accounts, or its first `numbers` of them (none
/// shows the first-run welcome).
pub fn roster(numbers: usize) -> Roster {
    let profile = |id: &str, label: &str, tint| Profile::new(AccountId(id.into()), label, tint);
    let mut accounts = vec![
        profile("1", "Personal", Tint::Zinc),
        profile("2", "Work", Tint::Blue),
        profile("3", "Shop", Tint::Amber),
    ];
    accounts.truncate(numbers);
    Roster {
        next_id: 4,
        accounts,
    }
}

const MINUTE: i64 = 60;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;

struct Row {
    id: &'static str,
    name: &'static str,
    ago: i64,
    text: &'static str,
    unread: u32,
}

fn chat(now: i64, row: &Row) -> Chat {
    let mut chat = Chat::new(row.id.into(), row.name.into());
    chat.last_activity = now - row.ago;
    chat.unread = row.unread;
    chat.last = Some(LastMessage {
        from_me: row.unread == 0,
        sender: String::new(),
        sender_name: None,
        summary: row.text.into(),
        full: row.text.into(),
        labelled: false,
        status: if row.unread == 0 {
            Delivery::Read
        } else {
            Delivery::None
        },
    });
    chat
}

fn label(id: &str, name: &str, color: &str) -> Label {
    Label {
        id: id.into(),
        name: name.into(),
        color_hex: color.into(),
        created_at: 0,
    }
}

/// Lines the made-up histories are written from.
const LINES: [&str; 8] = [
    "Morning! Are we still on for later?",
    "Yes, running ten minutes behind",
    "No rush, take your time. Join the call when ready: https://call.whatsapp.com/voice/DemoCallLink2024",
    "Did you see the *photos*? They're on example.com/album",
    "Not yet, sending them _tonight_, the ~old~ new `v2` set",
    "Perfect, thanks! The other crew: https://chat.whatsapp.com/DemoCrewInvite2024 and their news: https://whatsapp.com/channel/0029VaDemoChannel2024",
    "Can you bring the charger?",
    "Sure thing",
];

/// Made-up people who speak in groups.
pub(crate) const MEMBERS: [(&str, &str); 3] = [
    ("15550100901@s.whatsapp.net", "Jonas"),
    ("15550100902@s.whatsapp.net", "Kai"),
    ("15550100903@s.whatsapp.net", "Rosa"),
];

pub(crate) fn demo_message(
    chat: &str,
    id: &str,
    timestamp: i64,
    text: &str,
    from: Option<(&str, &str)>,
) -> Message {
    Message {
        id: id.into(),
        chat: chat.into(),
        sender: from.map_or_else(|| chat.to_string(), |(id, _)| id.to_string()),
        sender_name: from.map(|(_, name)| name.to_string()),
        from_me: false,
        timestamp,
        history_order: None,
        content: Content::Text {
            text: text.into(),
            preview: None,
        },
        status: Delivery::None,
        delivered_at: None,
        read_at: None,
        quoted: None,
        reactions: Vec::new(),
        edited: false,
        mentions: Vec::new(),
        forwarded: false,
        thumbnail: None,
    }
}

/// A chat's made-up history: a few lines over the last day and a half,
/// ending with the message its list row shows, its unread ones incoming.
fn history(chat: &Chat) -> Vec<Message> {
    let Some(last) = &chat.last else {
        return Vec::new();
    };
    let group = chat.kind == ChatKind::Group;
    let unread = chat.unread as usize;
    let count = LINES.len().min(6);
    let mut messages = Vec::new();
    for index in 0..=count {
        let is_last = index == count;
        let timestamp = chat.last_activity - (count - index) as i64 * 5 * 3600;
        let text = if is_last {
            last.full
                .trim_start_matches(|c| c != ':')
                .trim_start_matches(": ")
        } else {
            LINES[index]
        };
        let text = if is_last && !group {
            last.full.as_str()
        } else {
            text
        };
        let incoming = if is_last {
            !last.from_me
        } else {
            count - index < unread || index % 2 == 0
        };
        // The row's own last line names who said it ("Jonas: …").
        let speaker = last.full.split(':').next().unwrap_or_default();
        let member = if is_last {
            MEMBERS
                .into_iter()
                .find(|(_, name)| *name == speaker)
                .unwrap_or(MEMBERS[0])
        } else {
            MEMBERS[index % MEMBERS.len()]
        };
        let from = (group && incoming).then_some(member);
        let mut message = demo_message(
            &chat.id,
            &format!("demo-{}-{index}", chat.id),
            timestamp,
            text,
            from,
        );
        message.from_me = !incoming;
        if message.from_me {
            message.status = Delivery::Read;
            message.delivered_at = Some(timestamp + 20);
            message.read_at = Some(timestamp + 95);
            message.sender = String::new();
        }
        messages.push(message);
    }
    // The fifth answers the fourth, which drew two reactions, one ours.
    if messages.len() > 4 {
        messages[4].quoted = Some(quote_of(&messages[3]));
        if let Content::Text { preview, .. } = &mut messages[3].content {
            *preview = Some(LinkPreview {
                url: "https://example.com/album".into(),
                title: Some("Weekend album".into()),
                description: Some("42 photos from the coast".into()),
            });
        }
        // The picture WhatsApp sends inside a message with a link.
        messages[3].thumbnail = Some(crate::showcase::gallery_thumbnail(3));
        messages[3].reactions = vec![
            Reaction {
                sender: chat.id.clone(),
                from_me: false,
                emoji: "👍".into(),
            },
            Reaction {
                sender: String::new(),
                from_me: true,
                emoji: "❤️".into(),
            },
        ];
    }
    messages
}

/// How many messages a page of the made-up archive holds.
const PAGE: usize = 200;
/// The chat `--demo-long` fills, and with how many messages.
const LONG_CHAT: &str = "Noor Haddad";
pub const LONG_HISTORY: usize = 10_000;

/// `count` made-up messages, a few minutes apart and ending at the chat's
/// last activity, mixing short and long lines, markup and both sides.
fn long_history(chat: &Chat, count: usize) -> Vec<Message> {
    (0..count)
        .map(|index| {
            let back = (count - 1 - index) as i64;
            let text = match index % 5 {
                0 => format!("Order #{index} is *ready*"),
                1 => LINES[index % LINES.len()].to_string(),
                2 => format!(
                    "{} {}",
                    LINES[index % LINES.len()],
                    LINES[(index + 3) % LINES.len()]
                ),
                3 => format!("_Note {index}_: the ~old~ new `ref-{index}` see example.com/{index}"),
                _ => "Thanks".to_string(),
            };
            let mut message = demo_message(
                &chat.id,
                &format!("long-{index}"),
                chat.last_activity - back * 7 * 60,
                &text,
                None,
            );
            message.from_me = index % 3 == 0;
            if message.from_me {
                message.sender = String::new();
                message.status = Delivery::Read;
            }
            message
        })
        .collect()
}

/// How a reply quotes `message`.
fn quote_of(message: &Message) -> Quoted {
    Quoted {
        chat: None,
        id: message.id.clone(),
        sender: message.sender.clone(),
        sender_name: message.sender_name.clone(),
        summary: message.summary(),
        labelled: Some(false),
        mentions: Vec::new(),
    }
}

/// A made-up pairing payload, shaped like WhatsApp's.
fn demo_qr(account: &AccountId) -> String {
    format!(
        "2@chirpy-demo-{},bm90LWEta2V5,bm90LWFuLWlkZW50aXR5,bm90LWFkdg==",
        account.as_str()
    )
}

/// The made-up community, as the worker lists it once it is known.
fn demo_communities() -> Vec<chirpy_core::model::CommunityInfo> {
    let group = |id: &str, name: &str, count, news, hidden| chirpy_core::model::CommunitySubgroup {
        id: id.into(),
        name: name.into(),
        participant_count: Some(count),
        is_default_sub_group: news,
        is_general_chat: false,
        is_hidden_group: hidden,
    };
    vec![chirpy_core::model::CommunityInfo {
        id: COMMUNITY.into(),
        name: "Riverside neighbours".into(),
        description: Some("Everything for the streets by the river.".into()),
        participant_count: Some(212),
        subgroups: vec![
            group(COMMUNITY_NEWS, "Announcements", 212, true, false),
            group(COMMUNITY_CLIMBING, "Climbing crew", 9, false, false),
            group(COMMUNITY_BOOKS, "Book club", 31, false, false),
            group(COMMUNITY_HIDDEN, "Committee", 5, false, true),
        ],
    }]
}

fn script(account: &str, now: i64) -> Vec<Event> {
    if !matches!(account, "1" | "2" | "3") {
        return vec![Event::Link(LinkStatus::Unlinked {
            qr: Some(demo_qr(&AccountId(account.into()))),
            pair_code: None,
            pairing_phone: None,
        })];
    }
    let (number, name, rows, labels, phone_ago, link): (_, _, Vec<Row>, Vec<Label>, i64, _) =
        match account {
            "1" => (
                "15550100001",
                "Alex Rivera",
                vec![
                    Row {
                        id: "15550100011@s.whatsapp.net",
                        name: "Mara Okafor",
                        ago: 2 * MINUTE,
                        text: "See you at seven?",
                        unread: 2,
                    },
                    Row {
                        id: "120363000000000001@g.us",
                        name: "Climbing crew",
                        ago: 40 * MINUTE,
                        text: "Jonas: the wall opens at 6",
                        unread: 5,
                    },
                    Row {
                        id: "15550100012@s.whatsapp.net",
                        name: "Dad",
                        ago: 3 * HOUR,
                        text: "Call me when you land",
                        unread: 0,
                    },
                    Row {
                        id: "15550100013@s.whatsapp.net",
                        name: "Priya Nair",
                        ago: DAY + 2 * HOUR,
                        text: "Thanks for the book!",
                        unread: 0,
                    },
                ],
                vec![label("1", "Family", "#22c55e")],
                2 * MINUTE,
                LinkStatus::Connected,
            ),
            "2" => (
                "15550100002",
                "Alex Rivera (Work)",
                vec![
                    Row {
                        id: "120363000000000002@g.us",
                        name: "Design team",
                        ago: 5 * MINUTE,
                        text: "Kai: @Alex can you review the sidebar?",
                        unread: 3,
                    },
                    Row {
                        id: "15550100021@s.whatsapp.net",
                        name: "Sam Lee",
                        ago: 55 * MINUTE,
                        text: "Pushed the fix",
                        unread: 0,
                    },
                    Row {
                        id: "15550100022@s.whatsapp.net",
                        name: "Noor Haddad",
                        ago: 2 * DAY,
                        text: "Invoice attached",
                        unread: 1,
                    },
                ],
                vec![
                    label("1", "Clients", "#3b82f6"),
                    label("2", "Urgent", "#ef4444"),
                ],
                9 * DAY,
                LinkStatus::Disconnected {
                    reason: "network".into(),
                },
            ),
            _ => (
                "15550100003",
                "Corner Shop",
                vec![
                    Row {
                        id: "15550100031@s.whatsapp.net",
                        name: "Lena Fischer",
                        ago: 20 * MINUTE,
                        text: "Is the blue one in stock?",
                        unread: 1,
                    },
                    Row {
                        id: "15550100032@s.whatsapp.net",
                        name: "Tomás Ruiz",
                        ago: 6 * HOUR,
                        text: "Order received, thank you",
                        unread: 0,
                    },
                ],
                vec![label("1", "Orders", "#f59e0b")],
                30 * MINUTE,
                LinkStatus::Connected,
            ),
        };
    let mut chats: Vec<Chat> = rows.iter().map(|row| chat(now, row)).collect();
    // The made-up people in every group, and us.
    for group in chats.iter_mut().filter(|chat| chat.kind == ChatKind::Group) {
        group.participants = MEMBERS
            .iter()
            .map(|(id, _)| (*id).to_owned())
            .chain([format!("{number}@s.whatsapp.net")])
            .collect();
    }
    // Who runs each group: in Personal we do, in Work Kai does and the
    // group's info is locked to admins, so both views can be seen.
    let me = format!("{number}@s.whatsapp.net");
    for group in chats.iter_mut().filter(|chat| chat.kind == ChatKind::Group) {
        let ours = account == "1";
        group.admin = ours;
        group.info_locked = Some(!ours);
        group.group_description = Some("Weekly plans, photos and who is bringing what.".into());
        let mut admins = vec![MEMBERS[0].0.to_owned()];
        if ours {
            admins.push(me.clone());
        }
        group.group_settings = Some(chirpy_core::model::GroupSettings {
            members_add: !ours,
            members_share_link: false,
            admins,
            super_admins: vec![MEMBERS[0].0.to_owned()],
            ..Default::default()
        });
    }
    let members: Vec<Contact> = MEMBERS
        .iter()
        .map(|(id, name)| Contact {
            id: (*id).to_owned(),
            full_name: Some((*name).to_owned()),
            first_name: None,
            push_name: None,
            saved: true,
        })
        .collect();
    match account {
        "1" => chats[2].pinned = true,
        "2" => {
            chats[0].unread_mention = Some("demo-mention".into());
            chats[0].labels = vec!["2".into()];
            chats[2].labels = vec!["1".into()];
        }
        _ => chats[0].labels = vec!["1".into()],
    }
    if account == "1" {
        chats[1].labels = vec!["1".into()];
        chats[3].archived = true;
    }
    // The climbing group belongs to the community, whose parent shell the
    // phone also lists as a chat: lists must leave it out.
    if account == "1" {
        chats[1].parent_group_jid = Some(COMMUNITY.into());
        let mut shell = Chat::new(COMMUNITY.into(), "Riverside neighbours".into());
        shell.kind = ChatKind::Group;
        shell.is_parent_group = true;
        // Ours to run, so its card offers a new group inside it.
        shell.admin = true;
        shell.last_activity = now - 5 * MINUTE;
        chats.push(shell);
    }
    // The first chat's person is online; in Personal they are typing too.
    let first = chats[0].id.clone();
    let mut activity = vec![Event::Presence {
        id: first.clone(),
        online: true,
        last_seen: None,
    }];
    if account == "1" {
        activity.push(Event::Typing {
            chat: first.clone(),
            sender: first,
            activity: Some(ChatActivity::Typing),
        });
    }
    let mut events = vec![
        Event::Link(link),
        Event::Me {
            id: format!("{number}@s.whatsapp.net"),
            lid: None,
            name: Some(name.into()),
            about: None,
        },
        Event::AccountPrivacy {
            values: demo_privacy(account),
            failed: false,
        },
        blocklist_event(demo_blocked(account)),
        Event::Labels(labels),
        Event::QuickReplies(demo_quick_replies()),
        Event::Contacts(members),
        Event::Chats(chats),
        Event::PhoneSeen {
            at: now - phone_ago,
        },
    ];
    events.extend(activity);
    if account == "1" {
        events.push(Event::Communities(demo_communities()));
    }
    events
}

#[cfg(test)]
mod tests {
    use super::*;
    use chirpy_core::AccountManager;
    use chirpy_core::store::{PhoneAway, Selection};

    #[test]
    fn a_new_demo_account_links_after_its_pairing_code() {
        let mut manager = AccountManager::new(
            DemoFactory {
                media: std::env::temp_dir().join("chirpy-demo-test"),
                now: 1,
                long: false,
                waker: Waker::default(),
            },
            roster(3),
            None,
        )
        .unwrap();
        manager.start();
        let added = manager.add("").unwrap();
        manager.poll();
        let link = |manager: &AccountManager<DemoFactory>| {
            manager.store().account(&added).unwrap().link.clone()
        };
        assert!(matches!(
            link(&manager),
            LinkStatus::Unlinked {
                qr: Some(_),
                pair_code: None,
                ..
            }
        ));
        manager.send(&added, Command::PairWithPhone("15550100099".into()));
        manager.poll();
        assert!(matches!(
            link(&manager),
            LinkStatus::Unlinked {
                pair_code: Some(_),
                ..
            }
        ));
        manager.poll();
        assert_eq!(link(&manager), LinkStatus::Connected);
        manager.remove(&added);
        manager.poll();
        assert!(manager.roster().profile(&added).is_none());
    }

    #[test]
    fn the_demo_picks_a_made_up_download_folder() {
        let media = std::env::temp_dir().join("chirpy-demo-test");
        let mut manager = AccountManager::new(
            DemoFactory {
                media: media.clone(),
                now: 1_800_000_000,
                long: false,
                waker: Waker::default(),
            },
            roster(1),
            None,
        )
        .unwrap();
        manager.start();
        manager.poll();
        let account = manager.roster().order()[0].clone();
        manager.send(&account, Command::PickDownloadFolder);
        let picked = manager.poll();
        assert!(picked.iter().any(|(_, event)| matches!(
            event,
            Event::DownloadFolderPicked(path) if *path == media.join(account.as_str()).join("Downloads")
        )));
    }

    /// One started demo number, its first events taken.
    fn started(tag: &str) -> (AccountManager<DemoFactory>, AccountId) {
        let mut manager = AccountManager::new(
            DemoFactory {
                media: std::env::temp_dir().join(format!("chirpy-demo-test-{tag}")),
                now: 1_800_000_000,
                long: false,
                waker: Waker::default(),
            },
            roster(1),
            None,
        )
        .unwrap();
        manager.start();
        manager.poll();
        let account = manager.roster().order()[0].clone();
        (manager, account)
    }

    #[test]
    fn the_demo_changes_our_profile_and_picks_a_picture() {
        let (mut manager, account) = started("profile");
        manager.send(
            &account,
            Command::SetProfile {
                name: Some("Alex R.".into()),
                about: Some("At the wall".into()),
            },
        );
        let events = manager.poll();
        let me = events
            .iter()
            .find_map(|(_, event)| match event {
                Event::Me {
                    id, name, about, ..
                } => Some((id.clone(), name.clone(), about.clone())),
                _ => None,
            })
            .expect("our identity comes back");
        assert_eq!(me.1.as_deref(), Some("Alex R."));
        assert_eq!(me.2.as_deref(), Some("At the wall"));
        manager.send(&account, Command::PickProfilePicture);
        let pictures = manager
            .poll()
            .into_iter()
            .filter(|(_, event)| {
                matches!(event, Event::Avatar { id, path: Some(path), .. } if *id == me.0 && path.exists())
            })
            .count();
        assert_eq!(pictures, 2, "a small and a full-size picture");
    }

    #[test]
    fn the_demo_keeps_a_changed_account_privacy_value() {
        let (mut manager, account) = started("privacy");
        manager.send(
            &account,
            Command::SetAccountPrivacy {
                kind: PrivacyKind::Profile,
                choice: PrivacyChoice::Nobody,
            },
        );
        assert!(manager.poll().iter().any(|(_, event)| matches!(
            event,
            Event::AccountPrivacySaved {
                kind: PrivacyKind::Profile
            }
        )));
        manager.send(&account, Command::FetchAccountPrivacy);
        let fetched = manager
            .poll()
            .into_iter()
            .find_map(|(_, event)| match event {
                Event::AccountPrivacy { values, failed } => Some((values, failed)),
                _ => None,
            });
        let (values, failed) = fetched.expect("the phone's values");
        assert!(!failed);
        assert!(values.contains(&(PrivacyKind::Profile, PrivacyChoice::Nobody)));
    }

    #[test]
    fn the_demo_makes_renames_and_deletes_a_label() {
        let (mut manager, account) = started("labels");
        let labels = |events: Vec<(AccountId, Event)>| {
            events.into_iter().find_map(|(_, event)| match event {
                Event::Labels(labels) => Some(labels),
                _ => None,
            })
        };
        manager.send(
            &account,
            Command::CreateLabel {
                name: "Friends".into(),
                color_hex: "#22c55e".into(),
            },
        );
        let made = labels(manager.poll()).expect("the list comes back");
        let friends = made.iter().find(|label| label.name == "Friends").unwrap();
        manager.send(
            &account,
            Command::UpdateLabel {
                id: friends.id.clone(),
                name: "Pals".into(),
                color_hex: "#ef4444".into(),
            },
        );
        let renamed = labels(manager.poll()).unwrap();
        assert!(renamed.iter().any(|label| label.name == "Pals"));
        manager.send(&account, Command::DeleteLabel(friends.id.clone()));
        let kept = labels(manager.poll()).unwrap();
        assert_eq!(kept.len(), made.len() - 1);
    }

    /// A video message recorded on the demo's drawn camera is kept as a
    /// round video with its file, so it plays in the chat.
    #[test]
    fn the_demo_keeps_a_sent_video_message_round() {
        use std::time::{Duration, Instant};
        let within = |what: &dyn Fn() -> bool| {
            let began = Instant::now();
            while !what() && began.elapsed() < Duration::from_secs(10) {
                std::thread::sleep(Duration::from_millis(10));
            }
            what()
        };
        let mut camcorder = chirpy_core::video_note::Camcorder::simulated(Waker::default());
        assert!(within(&|| camcorder.preview().is_some()));
        camcorder.roll();
        assert!(within(&|| camcorder.elapsed() >= Duration::from_millis(400)));
        let clip = camcorder.cut().clip().expect("the take is written");

        let (mut manager, account) = started("video-message");
        manager.send(
            &account,
            Command::SendVideoNote {
                chat: "15550100012@s.whatsapp.net".into(),
                clip: clip.mp4,
                quoting: None,
            },
        );
        let sent = manager
            .poll()
            .into_iter()
            .find_map(|(_, event)| match event {
                Event::Messages { mut messages, .. } => messages.pop(),
                _ => None,
            })
            .expect("the message is filed");
        let Content::Video {
            note: true,
            media,
            seconds: Some(_),
            ..
        } = sent.content
        else {
            panic!("a round video, not {:?}", sent.content);
        };
        assert_eq!((media.width, media.height), (Some(480), Some(480)));
        assert!(media.path.is_some_and(|path| path.is_file()));
    }

    #[test]
    fn the_demo_reports_a_saved_attachment() {
        let (mut manager, account) = started("save-as");
        manager.send(
            &account,
            Command::SaveAttachmentAs {
                source: "/cache/abc.pdf".into(),
                name: "Notes.pdf".into(),
            },
        );
        assert!(
            manager
                .poll()
                .iter()
                .any(|(_, event)| matches!(event, Event::Info(text) if text.contains("Notes.pdf")))
        );
    }

    #[test]
    fn the_demo_blocks_and_unblocks_a_person() {
        let (mut manager, account) = started("blocked");
        let person = "15550100011@s.whatsapp.net".to_owned();
        let listed = |events: Vec<(AccountId, Event)>| {
            events.into_iter().find_map(|(_, event)| match event {
                Event::Blocklist { state, .. } => Some(state.ids.unwrap_or_default()),
                _ => None,
            })
        };
        manager.send(
            &account,
            Command::SetBlocked {
                chat: person.clone(),
                blocked: true,
            },
        );
        assert!(listed(manager.poll()).unwrap().contains(&person));
        manager.send(
            &account,
            Command::SetBlocked {
                chat: person.clone(),
                blocked: false,
            },
        );
        assert!(!listed(manager.poll()).unwrap().contains(&person));
    }

    #[test]
    fn the_demo_clears_deletes_and_exports_a_chat_as_the_worker_does() {
        let media = std::env::temp_dir().join("chirpy-demo-test-admin");
        let mut manager = AccountManager::new(
            DemoFactory {
                media: media.clone(),
                now: 1_800_000_000,
                long: false,
                waker: Waker::default(),
            },
            roster(1),
            None,
        )
        .unwrap();
        manager.start();
        manager.poll();
        let account = manager.roster().order()[0].clone();
        // A chat with history (the community's parent shell has none).
        let chat: ChatId = "15550100011@s.whatsapp.net".into();
        // An export is refused until the window allows it.
        manager.send(
            &account,
            Command::ExportChat {
                request: 1,
                chat: chat.clone(),
                include_media: false,
            },
        );
        assert!(manager.poll().iter().any(|(_, event)| matches!(
            event,
            Event::ChatExportFinished {
                request: 1,
                result: Err(_)
            }
        )));
        manager.send(&account, Command::SetChatExportAllowed(true));
        manager.send(
            &account,
            Command::ExportChat {
                request: 2,
                chat: chat.clone(),
                include_media: false,
            },
        );
        assert!(manager.poll().iter().any(|(_, event)| matches!(
            event,
            Event::ChatExportFinished { request: 2, result: Ok(Some((path, counts))) }
                if path.is_file() && counts.messages > 0
        )));
        manager.send(
            &account,
            Command::SetDisappearingTimer {
                chat: chat.clone(),
                seconds: 604_800,
            },
        );
        manager.poll();
        let key = chirpy_core::store::ChatKey::new(account.clone(), chat.clone());
        assert_eq!(
            manager.store().chat(&key).unwrap().disappearing_timer(),
            Some(604_800)
        );
        manager.send(
            &account,
            Command::LoadChat {
                chat: chat.clone(),
                before: None,
            },
        );
        let id = manager
            .poll()
            .into_iter()
            .find_map(|(_, event)| match event {
                Event::Messages { messages, .. } => messages.first().map(|one| one.id.clone()),
                _ => None,
            })
            .expect("the chat has messages");
        manager.send(
            &account,
            Command::SetMessagePinned {
                chat: chat.clone(),
                message: id.clone(),
                pinned: true,
            },
        );
        assert!(manager.poll().iter().any(|(_, event)| matches!(
            event,
            Event::Pins { items, .. } if items.len() == 1 && items[0].id == id
        )));
        manager.send(&account, Command::ClearChat(chat.clone()));
        assert!(
            manager
                .poll()
                .iter()
                .any(|(_, event)| matches!(event, Event::ChatCleared { .. }))
        );
        manager.send(&account, Command::DeleteChat(chat.clone()));
        manager.poll();
        assert!(manager.store().chat(&key).is_none());
        let _ = std::fs::remove_dir_all(media);
    }

    #[test]
    fn the_demo_pages_a_chats_shared_media() {
        let mut manager = AccountManager::new(
            DemoFactory {
                media: std::env::temp_dir().join("chirpy-demo-test"),
                now: 1_800_000_000,
                long: false,
                waker: Waker::default(),
            },
            roster(1),
            None,
        )
        .unwrap();
        manager.start();
        manager.poll();
        let account = manager.roster().order()[0].clone();
        let chat = manager
            .store()
            .account(&account)
            .unwrap()
            .chats
            .values()
            .find(|chat| chat.name == "Mara Okafor")
            .unwrap()
            .id
            .clone();
        let page = |manager: &mut AccountManager<_>, around: Option<String>| {
            manager.send(
                &account,
                Command::LoadChatMedia {
                    chat: chat.clone(),
                    around,
                },
            );
            manager
                .poll()
                .into_iter()
                .find_map(|(_, event)| match event {
                    Event::ChatMedia { items, .. } => Some(items),
                    _ => None,
                })
                .expect("a page")
        };
        let newest = page(&mut manager, None);
        assert_eq!(newest.len(), GALLERY_PAGE);
        assert!(
            newest
                .windows(2)
                .all(|pair| pair[0].timestamp < pair[1].timestamp)
        );
        let older = page(&mut manager, Some(newest[0].id.clone()));
        assert!(
            older[0].timestamp < newest[0].timestamp,
            "reaches older items"
        );
        assert!(older.iter().any(|item| item.id == newest[0].id));
    }

    #[test]
    fn the_demo_creates_a_group_and_names_who_it_could_not_add() {
        let mut manager = AccountManager::new(
            DemoFactory {
                media: std::env::temp_dir().join("chirpy-demo-test-group"),
                now: 1_800_000_000,
                long: false,
                waker: Waker::default(),
            },
            roster(1),
            None,
        )
        .unwrap();
        manager.start();
        manager.poll();
        let account = manager.roster().order()[0].clone();
        manager.send(
            &account,
            Command::CreateGroup {
                request: 7,
                subject: "Hike".into(),
                members: vec![
                    "15550100901@s.whatsapp.net".into(),
                    "15550100903@s.whatsapp.net".into(),
                ],
                picture: None,
                community: None,
            },
        );
        let events = manager.poll();
        let created = events
            .iter()
            .find_map(|(_, event)| match event {
                Event::GroupCreated {
                    request: 7,
                    result: Ok(created),
                } => Some(created.clone()),
                _ => None,
            })
            .expect("the group is created");
        assert_eq!(created.unadded, ["15550100903@s.whatsapp.net"]);
        let group = manager
            .store()
            .chat(&chirpy_core::store::ChatKey::new(
                account,
                created.chat.clone(),
            ))
            .expect("the group is filed");
        assert_eq!(group.name, "Hike");
        assert!(group.can_manage_group());
        assert!(!group.participants.contains(&created.unadded[0]));
    }

    #[test]
    fn the_demo_changes_a_groups_name_description_and_permissions() {
        let mut manager = AccountManager::new(
            DemoFactory {
                media: std::env::temp_dir().join("chirpy-demo-test-group-info"),
                now: 1_800_000_000,
                long: false,
                waker: Waker::default(),
            },
            roster(1),
            None,
        )
        .unwrap();
        manager.start();
        manager.poll();
        let account = manager.roster().order()[0].clone();
        let key = chirpy_core::store::ChatKey::new(account.clone(), "120363000000000001@g.us");
        let group = |manager: &AccountManager<DemoFactory>| {
            manager.store().chat(&key).expect("the group").clone()
        };
        assert!(group(&manager).can_edit_info());
        assert!(group(&manager).can_manage_group());
        manager.send(
            &account,
            Command::SetGroupName {
                chat: key.chat.clone(),
                name: "Club".into(),
            },
        );
        manager.send(
            &account,
            Command::SetGroupDescription {
                chat: key.chat.clone(),
                description: "Tuesdays".into(),
            },
        );
        manager.send(
            &account,
            Command::SetGroupPermission {
                chat: key.chat.clone(),
                permission: chirpy_core::group_admin::Permission::AddMembers,
                members: true,
            },
        );
        manager.poll();
        let group = group(&manager);
        assert_eq!(group.name, "Club");
        assert_eq!(group.group_description.as_deref(), Some("Tuesdays"));
        assert!(
            group
                .group_settings
                .is_some_and(|settings| settings.members_add)
        );
    }

    #[test]
    fn the_demo_keeps_a_chats_own_sound() {
        use chirpy_core::model::NotificationSound;
        let (mut manager, account) = started("chat-sound");
        let key = chirpy_core::store::ChatKey::new(account.clone(), "15550100012@s.whatsapp.net");
        manager.send(&account, Command::PickChatSound(key.chat.clone()));
        let picked = manager
            .poll()
            .iter()
            .find_map(|(_, event)| match event {
                Event::ChatSoundPicked { path, .. } => Some(path.clone()),
                _ => None,
            })
            .expect("a file is picked");
        manager.send(
            &account,
            Command::SetChatSound {
                chat: key.chat.clone(),
                sound: Some(NotificationSound::Custom(picked.clone())),
            },
        );
        manager.poll();
        assert_eq!(
            manager.store().chat(&key).expect("chat").notification_sound,
            Some(NotificationSound::Custom(picked))
        );
    }

    #[test]
    fn the_demo_saves_a_name_with_the_contact() {
        let mut manager = AccountManager::new(
            DemoFactory {
                media: std::env::temp_dir().join("chirpy-demo-test-contact-name"),
                now: 1_800_000_000,
                long: false,
                waker: Waker::default(),
            },
            roster(1),
            None,
        )
        .unwrap();
        manager.start();
        manager.poll();
        let account = manager.roster().order()[0].clone();
        let id = "15550100012@s.whatsapp.net";
        manager.send(
            &account,
            Command::SaveContact {
                id: id.into(),
                full_name: "Dad Costa".into(),
                first_name: Some("Dad".into()),
                to_phone: true,
            },
        );
        manager.poll();
        let key = chirpy_core::store::ChatKey::new(account.clone(), id);
        assert_eq!(manager.store().chat(&key).expect("chat").name, "Dad Costa");
        let state = manager.store().account(&account).expect("account");
        let contact = state.contacts.get(id).expect("contact");
        assert_eq!(contact.first_name(), Some("Dad"));
        assert!(contact.saved);
    }

    #[test]
    fn the_demo_adds_promotes_and_removes_group_members() {
        use chirpy_core::group_admin::MemberChange;
        let mut manager = AccountManager::new(
            DemoFactory {
                media: std::env::temp_dir().join("chirpy-demo-test-members"),
                now: 1_800_000_000,
                long: false,
                waker: Waker::default(),
            },
            roster(1),
            None,
        )
        .unwrap();
        manager.start();
        manager.poll();
        let account = manager.roster().order()[0].clone();
        let key = chirpy_core::store::ChatKey::new(account.clone(), "120363000000000001@g.us");
        let kai = "15550100902@s.whatsapp.net".to_owned();
        manager.send(
            &account,
            Command::AddGroupMembers {
                chat: key.chat.clone(),
                members: vec![
                    "15550100011@s.whatsapp.net".into(),
                    "15550100013@s.whatsapp.net".into(),
                ],
            },
        );
        manager.send(
            &account,
            Command::ChangeGroupMember {
                chat: key.chat.clone(),
                member: kai.clone(),
                change: MemberChange::Promote,
            },
        );
        let events = manager.poll();
        let added = events
            .iter()
            .find_map(|(_, event)| match event {
                Event::GroupMembersAdded {
                    result: Ok(added), ..
                } => Some(added.clone()),
                _ => None,
            })
            .expect("members answered");
        assert_eq!(added.added, ["15550100011@s.whatsapp.net"]);
        assert_eq!(added.refused.len(), 1);
        let group = manager.store().chat(&key).unwrap().clone();
        assert!(group.participants.contains(&added.added[0]));
        assert!(group.is_group_admin(&kai));
        manager.send(
            &account,
            Command::ChangeGroupMember {
                chat: key.chat.clone(),
                member: kai.clone(),
                change: MemberChange::Remove,
            },
        );
        manager.poll();
        assert!(
            !manager
                .store()
                .chat(&key)
                .unwrap()
                .participants
                .contains(&kai)
        );
        manager.send(
            &account,
            Command::GroupInviteLink {
                chat: key.chat.clone(),
                reset: false,
            },
        );
        assert!(
            manager
                .poll()
                .iter()
                .any(|(_, event)| matches!(event, Event::GroupInviteLink { result: Ok(_), .. }))
        );
    }

    #[test]
    fn the_demo_previews_joins_and_leaves_a_group() {
        let mut manager = AccountManager::new(
            DemoFactory {
                media: std::env::temp_dir().join("chirpy-demo-test-invite"),
                now: 1_800_000_000,
                long: false,
                waker: Waker::default(),
            },
            roster(1),
            None,
        )
        .unwrap();
        manager.start();
        manager.poll();
        let account = manager.roster().order()[0].clone();
        manager.send(
            &account,
            Command::PreviewInvite("AbCdEf1234567890XyZ".into()),
        );
        manager.send(
            &account,
            Command::PreviewInvite("GoneAbCdEf1234567890".into()),
        );
        let events = manager.poll();
        let previews: Vec<_> = events
            .iter()
            .filter_map(|(_, event)| match event {
                Event::InvitePreview { result, .. } => Some(result.clone()),
                _ => None,
            })
            .collect();
        assert!(previews[0].as_ref().is_ok_and(|info| !info.approval));
        assert!(previews[1].is_err());
        manager.send(&account, Command::JoinInvite("AbCdEf1234567890XyZ".into()));
        let events = manager.poll();
        let joined = events
            .iter()
            .find_map(|(_, event)| match event {
                Event::InviteJoined {
                    result: Ok(joined), ..
                } => Some(joined.clone()),
                _ => None,
            })
            .expect("joined");
        assert!(!joined.1, "no approval asked");
        let key = chirpy_core::store::ChatKey::new(account.clone(), joined.0);
        assert!(manager.store().chat(&key).is_some());
        manager.send(
            &account,
            Command::LeaveGroup {
                chat: key.chat.clone(),
                archive: true,
            },
        );
        manager.poll();
        let group = manager.store().chat(&key).unwrap();
        assert!(group.left && group.archived);
    }

    #[test]
    fn the_demo_lists_a_chats_documents_and_links() {
        let mut manager = AccountManager::new(
            DemoFactory {
                media: std::env::temp_dir().join("chirpy-demo-test-shared"),
                now: 1_800_000_000,
                long: false,
                waker: Waker::default(),
            },
            roster(1),
            None,
        )
        .unwrap();
        manager.start();
        manager.poll();
        let account = manager.roster().order()[0].clone();
        let mut listed = |chat: &str| {
            manager.send(
                &account,
                Command::ListChatShared {
                    chat: chat.into(),
                    request: 7,
                },
            );
            manager
                .poll()
                .into_iter()
                .find_map(|(_, event)| match event {
                    Event::ChatShared { request: 7, result } => result.ok(),
                    _ => None,
                })
                .expect("the answer to the request")
        };
        let showcase = listed("15550100013@s.whatsapp.net");
        assert!(
            !showcase.docs.is_empty(),
            "the showcase chat has a document"
        );
        assert!(!showcase.links.is_empty(), "and links written in it");
        assert!(
            showcase
                .links
                .iter()
                .all(|link| link.url.starts_with("http"))
        );
    }

    #[test]
    fn a_made_pack_and_a_favourite_come_back_in_the_sticker_library() {
        let mut manager = AccountManager::new(
            DemoFactory {
                media: std::env::temp_dir().join("chirpy-demo-test-stickers"),
                now: 1_800_000_000,
                long: false,
                waker: Waker::default(),
            },
            roster(1),
            None,
        )
        .unwrap();
        manager.start();
        manager.poll();
        let account = manager.roster().order()[0].clone();
        let mut library = |command: Command| {
            manager.send(&account, command);
            manager
                .poll()
                .into_iter()
                .rev()
                .find_map(|(_, event)| match event {
                    Event::Stickers {
                        packs,
                        favorites,
                        recent,
                        ..
                    } => Some((packs, favorites, recent)),
                    _ => None,
                })
                .expect("the library")
        };
        let (_, _, recent) = library(Command::RecentStickers);
        let first = recent.first().cloned().expect("a recent sticker");
        let (packs, favorites, _) = library(Command::SaveSticker {
            path: first.clone(),
        });
        assert!(favorites.contains(&first));
        assert!(packs.iter().all(|pack| pack.name != "Mine"));
        let (packs, _, _) = library(Command::CreateStickerPack {
            name: "Mine".into(),
        });
        let made = packs.first().expect("the new pack");
        assert!(made.local && made.name == "Mine");
        let (packs, favorites, _) = library(Command::ForgetSticker {
            path: first.clone(),
        });
        assert!(!favorites.contains(&first));
        assert!(packs.iter().any(|pack| pack.name == "Mine"));
    }

    #[test]
    fn a_range_finds_only_its_messages_even_without_text() {
        let mut manager = AccountManager::new(
            DemoFactory {
                media: std::env::temp_dir().join("chirpy-demo-test-day"),
                now: 1_800_000_000,
                long: false,
                waker: Waker::default(),
            },
            roster(1),
            None,
        )
        .unwrap();
        manager.start();
        manager.poll();
        let account = manager.roster().order()[0].clone();
        let chat: ChatId = "15550100011@s.whatsapp.net".into();
        let mut ask = |from: Option<i64>, until: Option<i64>| {
            manager.send(
                &account,
                Command::SearchChatMessages {
                    chat: chat.clone(),
                    query: String::new(),
                    from,
                    until,
                },
            );
            manager
                .poll()
                .into_iter()
                .find_map(|(_, event)| match event {
                    Event::ChatHits { messages, .. } => Some(messages),
                    _ => None,
                })
                .expect("an answer")
        };
        let all = ask(Some(0), Some(i64::MAX));
        assert!(all.len() > 1);
        let newest = all[0].timestamp;
        let (from, until) = (newest, newest);
        let that_day = ask(Some(from), Some(until));
        assert!(!that_day.is_empty());
        assert!(that_day.len() <= all.len());
        assert!(
            that_day
                .iter()
                .all(|message| message.timestamp >= from && message.timestamp <= until)
        );
    }

    #[test]
    fn the_demo_keeps_the_community_shell_out_of_every_list() {
        let mut manager = AccountManager::new(
            DemoFactory {
                media: std::env::temp_dir().join("chirpy-demo-test-shell"),
                now: 1_800_000_000,
                long: false,
                waker: Waker::default(),
            },
            roster(1),
            None,
        )
        .unwrap();
        manager.start();
        manager.poll();
        let account = manager.roster().order()[0].clone();
        let shell = chirpy_core::store::ChatKey::new(account.clone(), COMMUNITY);
        assert!(manager.store().chat(&shell).is_some());
        let store = manager.store();
        for selection in [
            Selection::Inbox,
            Selection::Account {
                id: account.clone(),
                folder: chirpy_core::store::Folder::Groups,
            },
        ] {
            assert!(!store.chats(&selection).contains(&shell));
        }
        let climbing = chirpy_core::store::ChatKey::new(account, COMMUNITY_CLIMBING);
        let chat = store.chat(&climbing).unwrap();
        assert_eq!(chat.parent_group_jid.as_deref(), Some(COMMUNITY));
    }

    #[test]
    fn the_demo_lists_a_community_and_joins_its_group() {
        let mut manager = AccountManager::new(
            DemoFactory {
                media: std::env::temp_dir().join("chirpy-demo-test-community"),
                now: 1_800_000_000,
                long: false,
                waker: Waker::default(),
            },
            roster(1),
            None,
        )
        .unwrap();
        manager.start();
        manager.poll();
        let account = manager.roster().order()[0].clone();
        manager.send(&account, Command::RefreshCommunities);
        let events = manager.poll();
        let list = events
            .iter()
            .find_map(|(_, event)| match event {
                Event::Communities(list) => Some(list.clone()),
                _ => None,
            })
            .expect("communities");
        let community = &list[0];
        let book_club = chirpy_core::store::ChatKey::new(account.clone(), COMMUNITY_BOOKS);
        assert!(community.announcements().is_some());
        assert!(manager.store().chat(&book_club).is_none());
        assert!(
            manager
                .store()
                .chat(&chirpy_core::store::ChatKey::new(
                    account.clone(),
                    COMMUNITY_NEWS
                ))
                .is_some()
        );
        manager.send(
            &account,
            Command::JoinCommunitySubgroup {
                community: community.id.clone(),
                subgroup: COMMUNITY_BOOKS.into(),
            },
        );
        let events = manager.poll();
        assert!(
            events
                .iter()
                .any(|(_, event)| matches!(event, Event::SubgroupJoined { error: None, .. }))
        );
        assert!(manager.store().chat(&book_club).is_some());
    }

    #[test]
    fn the_demo_reports_who_read_a_group_message() {
        let mut manager = AccountManager::new(
            DemoFactory {
                media: std::env::temp_dir().join("chirpy-demo-test"),
                now: 1_800_000_000,
                long: false,
                waker: Waker::default(),
            },
            roster(1),
            None,
        )
        .unwrap();
        manager.start();
        manager.poll();
        let account = manager.roster().order()[0].clone();
        manager.send(
            &account,
            Command::WatchReceipts(Some(("g".into(), "m".into()))),
        );
        let receipts = manager
            .poll()
            .into_iter()
            .find_map(|(_, event)| match event {
                Event::Receipts(receipts) => Some(receipts),
                _ => None,
            })
            .expect("receipts");
        assert_eq!(receipts.read().len(), 2);
        assert_eq!(receipts.delivered().len(), 1);
        assert_eq!(receipts.remaining(), 1);
        manager.send(&account, Command::WatchReceipts(None));
    }

    #[test]
    fn the_demo_searches_one_chat_and_loads_back_to_a_message() {
        let mut manager = AccountManager::new(
            DemoFactory {
                media: std::env::temp_dir().join("chirpy-demo-test"),
                now: 1_800_000_000,
                long: false,
                waker: Waker::default(),
            },
            roster(1),
            None,
        )
        .unwrap();
        manager.start();
        manager.poll();
        let account = manager.roster().order()[0].clone();
        let store = manager.store();
        let chat = store
            .account(&account)
            .unwrap()
            .chats
            .values()
            .find(|chat| chat.name == "Mara Okafor")
            .unwrap()
            .id
            .clone();
        manager.send(
            &account,
            Command::SearchChatMessages {
                chat: chat.clone(),
                query: " SEE you ".into(),
                from: None,
                until: None,
            },
        );
        let hits = manager.poll();
        let Some(Event::ChatHits { messages, .. }) = hits
            .iter()
            .map(|(_, event)| event)
            .find(|event| matches!(event, Event::ChatHits { .. }))
        else {
            panic!("no answer");
        };
        assert!(!messages.is_empty());
        assert!(
            messages
                .windows(2)
                .all(|pair| pair[0].timestamp >= pair[1].timestamp)
        );
        // History back to the oldest message comes as one older page.
        manager.send(
            &account,
            Command::LoadChat {
                chat: chat.clone(),
                before: None,
            },
        );
        let loaded = manager.poll();
        let first = loaded
            .iter()
            .find_map(|(_, event)| match event {
                Event::Messages { messages, .. } => messages.last().cloned(),
                _ => None,
            })
            .unwrap();
        manager.send(
            &account,
            Command::LoadUntil {
                chat,
                id: "no-such-message".into(),
                before: (first.timestamp, first.id),
            },
        );
        assert!(
            manager
                .poll()
                .iter()
                .any(|(_, event)| matches!(event, Event::HistoryUnavailable { .. }))
        );
    }

    #[test]
    fn a_long_demo_chat_pages_back_to_its_start() {
        let mut manager = AccountManager::new(
            DemoFactory {
                media: std::env::temp_dir().join("chirpy-demo-test"),
                now: 1_800_000_000,
                long: true,
                waker: Waker::default(),
            },
            roster(3),
            None,
        )
        .unwrap();
        manager.start();
        manager.poll();
        let key = manager
            .store()
            .chats(&Selection::Inbox)
            .into_iter()
            .find(|key| manager.store().chat(key).unwrap().name == LONG_CHAT)
            .unwrap();
        let mut loaded: Vec<Message> = Vec::new();
        let mut pages = 0;
        loop {
            let before = loaded
                .first()
                .map(|first| (first.timestamp, first.id.clone()));
            manager.send_in_chat(
                &key,
                Command::LoadChat {
                    chat: key.chat.clone(),
                    before: before.clone(),
                },
            );
            let complete = manager
                .poll()
                .into_iter()
                .find_map(|(_, event)| match event {
                    Event::Messages {
                        messages, complete, ..
                    } => {
                        chirpy_core::messages::merge(&mut loaded, messages, before.is_some());
                        Some(complete)
                    }
                    _ => None,
                })
                .unwrap();
            pages += 1;
            if complete {
                break;
            }
        }
        assert_eq!(loaded.len(), LONG_HISTORY);
        assert_eq!(pages, LONG_HISTORY.div_ceil(PAGE));
        assert!(
            loaded
                .windows(2)
                .all(|pair| pair[0].timestamp < pair[1].timestamp)
        );
    }

    #[test]
    fn a_sent_picture_is_an_image_unless_it_goes_as_a_file() {
        let path = std::path::Path::new("holiday.PNG");
        let image = sent_file(path, false, Some("Beach".into()));
        assert!(matches!(
            &image,
            Content::Image { caption: Some(caption), media, .. }
                if caption == "Beach" && media.path.as_deref() == Some(path)
        ));
        let document = sent_file(path, true, None);
        assert!(matches!(
            &document,
            Content::Document { file_name, .. } if file_name == "holiday.PNG"
        ));
        let notes = sent_file(std::path::Path::new("notes.txt"), false, None);
        assert!(matches!(notes, Content::Document { .. }));
    }

    #[test]
    fn the_demo_adds_a_chat_to_the_favorites_and_takes_it_out() {
        let mut manager = AccountManager::new(
            DemoFactory {
                media: std::env::temp_dir().join("chirpy-demo-test-favorite"),
                now: 1_800_000_000,
                long: false,
                waker: Waker::default(),
            },
            roster(1),
            None,
        )
        .unwrap();
        manager.start();
        manager.poll();
        let key = manager.store().chats(&Selection::Inbox)[0].clone();
        assert!(!manager.store().chat(&key).unwrap().favorite);
        manager.send_in_chat(&key, Command::SetFavorite(key.chat.clone(), true));
        manager.poll();
        assert!(manager.store().chat(&key).unwrap().favorite);
        manager.send_in_chat(&key, Command::SetFavorite(key.chat.clone(), false));
        manager.poll();
        assert!(!manager.store().chat(&key).unwrap().favorite);
    }

    #[test]
    fn the_demo_fills_three_accounts_with_unread_chats_and_a_mention() {
        let now = 1_800_000_000;
        let mut manager = AccountManager::new(
            DemoFactory {
                media: std::env::temp_dir().join("chirpy-demo-test"),
                now,
                long: false,
                waker: Waker::default(),
            },
            roster(3),
            None,
        )
        .unwrap();
        manager.start();
        manager.poll();
        let store = manager.store();
        assert_eq!(store.accounts().count(), 3);
        assert_eq!(store.chats(&Selection::Inbox).len(), 8);
        assert_eq!(store.unread_everywhere(), 5);
        assert_eq!(store.mentions_everywhere(), 1);
        assert_eq!(
            store.phone_away(&AccountId("2".into()), now),
            PhoneAway::Days(9)
        );
    }
}
