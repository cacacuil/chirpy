//! The window: title bar, sidebar, chat list, conversation and info panel.
//!
//! Everything a view shows is read from the [`Store`] each frame (unread
//! counts, badges, link status), never kept a second time here. The shell
//! keeps only what is its own: what is selected, what is open, and the
//! remembered preferences.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, AppContext as _, ClickEvent, Context, Entity, FocusHandle, Focusable,
    FontWeight, Hsla, InteractiveElement, IntoElement, KeyBinding, KeyDownEvent, ListAlignment,
    ListState, MouseButton, ParentElement, Render, SharedString, StatefulInteractiveElement,
    Styled, Subscription, Window, actions, div, list,
};
use gpui_component::input::Input;
use gpui_component::menu::{ContextMenuExt, PopupMenu, PopupMenuItem};
use gpui_component::{TitleBar, h_flex, v_flex};
use gpui_kit_assets::IconName;

use chirpy_core::accounts::{AccountManager, BackendFactory, ClientFactory, Profile, WaClient};
use chirpy_core::backend::{Command, LinkStatus};
use chirpy_core::i18n::{self, Locale};
use chirpy_core::model::{AccountId, Chat, ChatId, ChatKind};
use chirpy_core::store::{ChatKey, Folder, LabelKey, PhoneAway, Selection, Store, is_unread};

use crate::conversation::{Thread, Typist};
use crate::demo::{DemoClient, DemoFactory};
use crate::inbox::Entry;
use crate::link::Linking;
use crate::palette::Palette;
use crate::prefs::Prefs;
use crate::scale::px;
use crate::settings::LabelField;
use crate::theme::{self, Tokens, size};
use crate::widgets::{
    Reachable as _, account_avatar, account_chip, avatar_with, badge, count_text, dot, hex,
    icon_of, one_line, row_frame, section, shortcut, translated,
};

/// A change a chat row's menu makes.
#[derive(Clone, Debug)]
pub(crate) enum ChatChange {
    Pin(bool),
    Mute(Option<i64>),
    Archive(bool),
    Read,
    Unread,
    /// The labels the chat wears from now on.
    Labels(Vec<String>),
    Lock(bool),
}

impl ChatChange {
    pub(crate) fn command(self, chat: ChatId) -> Command {
        match self {
            Self::Pin(pinned) => Command::SetPinned(chat, pinned),
            Self::Mute(until) => Command::SetMuted(chat, until),
            Self::Archive(archived) => Command::SetArchived(chat, archived),
            // Read from the menu sends no receipts: nothing was read.
            Self::Read => Command::MarkRead {
                chat,
                receipts: false,
            },
            Self::Unread => Command::MarkUnread(chat),
            Self::Labels(labels) => Command::SetChatLabels { chat, labels },
            Self::Lock(locked) => Command::SetLocked(chat, locked),
        }
    }
}

/// How long quitting waits for the accounts to stop before leaving the
/// rest to end with the process.
const QUIT_WAIT: Duration = Duration::from_secs(3);

actions!(
    chirpy,
    [
        /// Widens the rail into the sidebar, or narrows it back.
        ToggleSidebar,
        /// Opens the command palette.
        OpenPalette,
        /// Opens settings.
        OpenSettings,
        /// Opens About Chirpy.
        OpenAbout,
        /// Closes whatever overlay is open.
        Dismiss,
        /// Shows or hides the chat's info panel.
        ToggleInfo,
        /// Quits Chirpy, stopping every account.
        Quit,
        /// Opens the next unread chat down the list.
        NextUnread,
        /// Opens the next unread chat up the list.
        PreviousUnread,
        /// Locks the window behind the app lock's password.
        LockApp,
        /// Lists the hidden numbers in the sidebar, or takes them out again.
        ToggleHiddenNumbers,
        /// Moves keyboard focus to the next control.
        FocusNext,
        /// Moves keyboard focus to the previous control.
        FocusPrevious,
        /// Makes the interface a step larger.
        ZoomIn,
        /// Makes the interface a step smaller.
        ZoomOut,
        /// Puts the interface back to its design size.
        ResetZoom,
    ]
);

/// Shows one account's chats: the first nine accounts have ⌘1 to ⌘9
/// (Ctrl+1 to Ctrl+9 off macOS).
#[derive(Clone, Debug, PartialEq, gpui::Action)]
#[action(namespace = chirpy, no_json)]
pub struct SwitchAccount(pub usize);

/// A key with the platform's command modifier: ⌘ on macOS, Ctrl elsewhere.
macro_rules! primary {
    ($key:literal) => {
        if cfg!(target_os = "macos") {
            concat!("cmd-", $key)
        } else {
            concat!("ctrl-", $key)
        }
    };
}

/// The key bindings.
pub fn bind_keys(cx: &mut App) {
    let mut bindings = vec![
        KeyBinding::new(primary!("b"), ToggleSidebar, None),
        KeyBinding::new(primary!("k"), OpenPalette, None),
        KeyBinding::new(primary!(","), OpenSettings, None),
        KeyBinding::new(primary!("i"), ToggleInfo, None),
        KeyBinding::new(primary!("q"), Quit, None),
        KeyBinding::new("escape", Dismiss, None),
        // Outside a field too, for words swept in a message.
        KeyBinding::new(primary!("c"), gpui_component::input::Copy, None),
        KeyBinding::new("alt-down", NextUnread, None),
        KeyBinding::new("alt-up", PreviousUnread, None),
        KeyBinding::new(primary!("l"), LockApp, None),
        KeyBinding::new(primary!("shift-h"), ToggleHiddenNumbers, None),
        // Without a context, so a text field or the palette that binds Tab
        // itself keeps it.
        KeyBinding::new("tab", FocusNext, None),
        KeyBinding::new("shift-tab", FocusPrevious, None),
        // The zoom, anywhere. A US layout reports + as shift and =, others
        // as + itself, so all three spellings are bound.
        KeyBinding::new(primary!("="), ZoomIn, None),
        KeyBinding::new(primary!("+"), ZoomIn, None),
        KeyBinding::new(primary!("shift-="), ZoomIn, None),
        KeyBinding::new(primary!("-"), ZoomOut, None),
        KeyBinding::new(primary!("0"), ResetZoom, None),
    ];
    const KEYS: [&str; 9] = [
        primary!("1"),
        primary!("2"),
        primary!("3"),
        primary!("4"),
        primary!("5"),
        primary!("6"),
        primary!("7"),
        primary!("8"),
        primary!("9"),
    ];
    for (index, keys) in KEYS.into_iter().enumerate() {
        bindings.push(KeyBinding::new(keys, SwitchAccount(index + 1), None));
    }
    cx.bind_keys(bindings);
    cx.on_action(|_: &Quit, cx| cx.quit());
}

/// Where the shell's accounts come from.
pub enum Clients {
    /// Real accounts, linked through whatsapp-rust.
    Live(BackendFactory),
    /// Made-up accounts (`--demo`).
    Demo(DemoFactory),
}

impl ClientFactory for Clients {
    type Client = Box<dyn WaClient>;

    fn spawn(&mut self, account: &AccountId) -> std::io::Result<Self::Client> {
        Ok(match self {
            Self::Live(factory) => Box::new(factory.spawn(account)?),
            Self::Demo(factory) => Box::<DemoClient>::new(factory.spawn(account)?),
        })
    }

    fn forget(&mut self, account: &AccountId) {
        match self {
            Self::Live(factory) => factory.forget(account),
            Self::Demo(factory) => factory.forget(account),
        }
    }
}

/// Which overlay is open, if any.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Overlay {
    /// The command palette.
    Palette,
    /// About Chirpy: its version, makers, licence and links.
    About,
    /// Settings.
    Settings,
    /// Linking a number.
    Link,
    /// Asking before a number is unlinked.
    Unlink(AccountId),
    /// Writing a poll.
    Poll,
    /// Writing a location.
    Location,
    /// Recording a round video message.
    VideoNote,
    /// Cropping a staged picture.
    Crop,
    /// Asking before the selected messages are deleted.
    ConfirmSelection {
        /// For everyone, or only here.
        for_everyone: bool,
    },
    /// Picking the chats a message is forwarded to.
    Forward,
    /// Starting a chat with a number.
    NewChat,
    /// Choosing and naming a new group, or adding people to one.
    NewGroup,
    /// A group invite, with its Join button.
    JoinGroup,
    /// Asking before a group or channel is left.
    ConfirmLeave(ChatKey),
    /// A group's permissions.
    GroupPermissions(ChatKey),
    /// Asking before a call link's call is joined.
    ConfirmCallLink {
        token: String,
        video: bool,
    },
    /// Asking before the group's invite link is replaced.
    ConfirmResetLink(ChatKey),
    /// Asking before a member is removed from a group.
    ConfirmRemoveMember(ChatKey, ChatId),
    /// Asking before a chat is cleared or deleted.
    ConfirmChat(ChatKey, crate::chat_admin::Danger),
    /// Asking before a number's unreadable archive is set aside.
    StartOver(AccountId),
    /// Exporting a chat to a file.
    Export(ChatKey),
    /// Who has received, read or played one of our messages.
    MessageInfo(ChatKey, String),
    /// A chat's photos and videos in a grid.
    SharedMedia(ChatKey),
    /// The code that opens locked chats.
    ChatCode,
    /// Every number's calls.
    Calls,
    Communities,
    /// A business number's own catalog.
    Catalog,
    /// The Updates page: statuses, a poster's run, the composer.
    Updates,
    /// Asking before a person is blocked or unblocked, from a chat's menu
    /// or from the list in Settings (`from_list`, which Settings returns to).
    ConfirmBlock {
        key: ChatKey,
        blocked: bool,
        from_list: bool,
    },
    /// Who voted for what in a poll of the open chat.
    PollResults(ChatKey, String),
    /// The starred messages of one chat, or of every number.
    Starred(Option<ChatKey>),
    /// Turning a picture into a sticker.
    StickerMaker,
    /// A sticker pack shared in a chat, with its stickers.
    StickerPack,
    /// A channel a clicked link leads to, with its Follow button.
    ChannelLink,
    /// Naming a channel of our own.
    NewChannel,
    /// A chat's profile, opened from the chat list without opening the chat.
    Profile(ChatKey),
    /// Picking one of a business list's options.
    Choose {
        /// The list's message.
        message: String,
        /// Which of its buttons opened the list.
        button: usize,
    },
}

/// The window's root view.
pub struct Shell {
    pub(crate) manager: AccountManager<Clients>,
    pub(crate) prefs: Prefs,
    prefs_file: PathBuf,
    /// The custom palettes, scanned off the interface thread.
    pub(crate) themes: crate::themes::Catalog,
    pub(crate) locale: Locale,
    pub(crate) selection: Selection,
    /// Whether the inbox shows only unread chats.
    pub(crate) inbox_unread: bool,
    /// The one number the inbox shows, or every number.
    pub(crate) inbox_number: Option<AccountId>,
    /// The chat row under the pointer, which names its number.
    pub(crate) hovered_chat: Option<ChatKey>,
    /// Where the inbox's row of numbers is scrolled, to fade its edge only
    /// while more numbers lie past it.
    pub(crate) number_scroll: gpui::ScrollHandle,
    /// The chat list's rows and their scroll.
    pub(crate) rows: ListState,
    pub(crate) entries: Vec<Entry>,
    /// Scroll the list to the open chat at the next frame.
    pub(crate) reveal_open: bool,
    /// The message a search picked, to scroll to once it is loaded.
    pub(crate) pending_reveal: Option<String>,
    pub(crate) palette: Option<Palette>,
    /// Plays voice notes, one at a time.
    pub(crate) player: chirpy_core::audio::Player,
    /// The speed last chosen on a voice note, which a chat without a speed
    /// of its own plays at.
    pub(crate) voice_speed: f32,
    /// The video playing in its bubble.
    pub(crate) video: crate::video::Video,
    /// Whether a playing voice note's progress is being redrawn.
    pub(crate) ticking: bool,
    /// Short notices waiting for the next frame to show them.
    pub(crate) toasts: Vec<SharedString>,
    /// What Settings knows of every number's media cache.
    pub(crate) storage: crate::storage::Storage,
    /// The message being forwarded, while its picker is open.
    pub(crate) forwarding: Option<crate::forward::Forwarding>,
    /// The Export chat dialog and the export it runs.
    pub(crate) export: Option<crate::chat_admin::Export>,
    /// Chats whose disappearing timer waits on WhatsApp's answer.
    pub(crate) timer_saving: std::collections::HashSet<ChatKey>,
    /// Numbers the exports, so a late answer is told apart.
    pub(crate) export_sequence: u64,
    /// The receipts of the group message "Message info" shows.
    pub(crate) shared: Option<crate::shared_media::SharedMedia>,
    pub(crate) message_receipts: Option<chirpy_core::model::MessageReceipts>,
    /// The New chat form, while it is open.
    pub(crate) new_chat: Option<crate::newchat::NewChat>,
    /// The New group (or Add members) form, while it is open.
    pub(crate) group_form: Option<crate::new_group::GroupForm>,
    /// Numbers the groups asked for, so a late answer is told apart.
    pub(crate) group_sequence: u64,
    /// Orders the contacts New chat saves.
    pub(crate) contact_sequence: u64,
    /// A group just made, to open once the window is at hand.
    pub(crate) group_open: Option<ChatKey>,
    /// The group's name or description being edited in the info panel.
    pub(crate) info_edit: Option<crate::group_info::InfoEdit>,
    /// Groups with a change waiting on WhatsApp's answer.
    pub(crate) group_saving: std::collections::HashSet<ChatKey>,
    /// The invite link of the group the info panel shows, while it shows it.
    pub(crate) invite_link: Option<(ChatKey, chirpy_core::group_admin::LinkState)>,
    /// The info panel lists every member, not only the first few.
    pub(crate) members_all: bool,
    /// The group invite on screen, and the number looking it up.
    pub(crate) joining: Option<crate::invite::Joining>,
    /// The Locked folders, and whether their code was given.
    pub(crate) locked: crate::locked::LockedChats,
    /// The one call across every number, and the call history.
    pub(crate) calls: crate::calls::Calls,
    pub(crate) communities: crate::communities::Communities,
    /// The Updates page.
    pub(crate) statuses: crate::statuses::Statuses,
    /// Every number's profile pictures.
    pub(crate) avatars: crate::avatars::Avatars,
    /// The chat wallpaper's doodle tile, tinted for the background on screen.
    pub(crate) wallpaper: crate::wallpaper::Wallpaper,
    /// Every number's account privacy.
    pub(crate) privacy: crate::account_privacy::Privacies,
    /// Every number's blocklist.
    pub(crate) blocked: crate::blocked::Blocklists,
    /// The window has focus: only then is the open chat marked read.
    pub(crate) focused: bool,
    /// The lock screen, while the app lock is on.
    pub(crate) lock: Option<crate::lock::Lock>,
    /// The Settings form that sets or removes the lock's password.
    pub(crate) lock_form: Option<crate::lock::LockForm>,
    /// When the person last pressed a key or clicked.
    pub(crate) last_input: Instant,
    /// The notifications on screen, by chat.
    pub(crate) shown: crate::notify::Shown,
    /// The tray item and the unread badge.
    pub(crate) outside: crate::tray::Presence,
    /// What later launches asked: to show the window, or open a chat.
    pub(crate) requests: Option<crate::instance::Queue>,
    /// The opt-in update check and what it found.
    pub(crate) updates: crate::updates::Updates,
    /// This run's log file, which Settings opens.
    pub(crate) log_file: PathBuf,
    /// A voice note being recorded.
    pub(crate) recording: Option<crate::compose::Recording>,
    /// The poll being written.
    pub(crate) poll_form: Option<crate::compose::PollForm>,
    /// The picture being cropped.
    pub(crate) picture_editor: Option<crate::crop::PictureEditor>,
    /// Crops the worker is writing, by the id they were asked under.
    pub(crate) cropping: HashMap<u64, crate::crop::Cropping>,
    /// The last id given to a crop.
    pub(crate) next_attachment: u64,
    /// The location being written.
    pub(crate) location_form: Option<crate::location::LocationForm>,
    /// The video message being recorded, with its camera.
    pub(crate) video_note: Option<crate::video_note::VideoNote>,
    /// The chat that asked for a picture to make a sticker from.
    pub(crate) sticker_asked: Option<ChatKey>,
    /// The picture read for it, until the window opens the dialog.
    pub(crate) sticker_picked: Option<crate::sticker_maker::Picked>,
    pub(crate) sticker_maker: Option<crate::sticker_maker::StickerMaker>,
    /// What each number's worker was last told of fetching older history:
    /// whether it may, and its chat on screen. A number never told has the
    /// worker's own start, off and no chat.
    pub(crate) prefetch_told: HashMap<AccountId, (bool, Option<ChatId>)>,
    /// Each number's starred messages, while their dialog is open.
    pub(crate) starred: HashMap<AccountId, Vec<chirpy_core::archive::Starred>>,
    /// The shared sticker pack the dialog shows.
    pub(crate) pack_preview: Option<crate::sticker_pack::Preview>,
    pub(crate) quick_reply_form: Option<crate::quick_reply_settings::QuickReplyForm>,
    /// Business profiles and our own catalog.
    pub(crate) business: crate::business::Business,
    pub(crate) channel_link: Option<crate::channels::ChannelLink>,
    pub(crate) new_channel: Option<crate::channels::NewChannel>,
    /// The last New channel request, so answers match the form.
    pub(crate) channel_requests: u64,
    /// Runs on made-up numbers: the microphone is simulated.
    pub(crate) demo: bool,
    /// Wakes the window from other threads.
    pub(crate) waker: chirpy_core::Waker,
    pub(crate) thread: Option<Thread>,
    /// Animated stickers and GIFs decoded for the chat on screen.
    pub(crate) animations: std::cell::RefCell<crate::animation::Animations>,
    /// Unsent text of the chats not on screen.
    pub(crate) drafts: HashMap<ChatKey, String>,
    /// The numbers whose phone has link previews off.
    pub(crate) previews_off: std::collections::HashSet<AccountId>,
    /// Who is typing or recording in which chat, and since when.
    pub(crate) typing: HashMap<ChatKey, Vec<Typist>>,
    /// Whether each person is online and when they were last seen, as
    /// each number hears it.
    pub(crate) presence: HashMap<ChatKey, (bool, Option<i64>)>,
    pub(crate) info_open: bool,
    /// How the columns share the window's width, as of this frame.
    pub(crate) fit: size::Fit,
    /// A group member whose own panel covers the group's in the info panel.
    pub(crate) info_person: Option<ChatKey>,
    /// Frame times, with `--frame-times`.
    pub(crate) frames: Option<crate::probe::Frames>,
    pub(crate) overlay: Option<Overlay>,
    pub(crate) linking: Option<Linking>,
    pub(crate) label_fields: Vec<LabelField>,
    /// The number being renamed in the sidebar.
    pub(crate) renaming: Option<crate::account_menu::Renaming>,
    /// Whether the sidebar lists the hidden numbers too, by the shortcut.
    /// Not kept: every start has them out of sight again.
    pub(crate) hidden_shown: bool,
    /// Every picture drawn from a file, bounded (`images.rs`).
    images: Entity<crate::images::Images>,
    /// The few drawn across the window, decoded larger.
    full_images: Entity<crate::images::Images>,
    /// When the newest frame began, which tells the caches what is on screen.
    frame: crate::images::FrameStart,
    /// The number the per-number settings show, once one was picked.
    pub(crate) settings_number: Option<AccountId>,
    /// The settings page on screen.
    pub(crate) settings_page: crate::settings::Page,
    /// The search field above the settings pages.
    pub(crate) settings_search: Option<crate::settings::SearchField>,
    /// The name and About text being edited in settings.
    pub(crate) profile_edit: Option<crate::number_settings::ProfileEdit>,
    /// The "New label" row in settings, and the label being renamed.
    pub(crate) new_label: Option<crate::label_settings::NewLabel>,
    pub(crate) label_edit: Option<crate::label_settings::LabelEdit>,
    /// Settings' proxy field, made when Settings first opens.
    pub(crate) proxy_field: Option<crate::settings::ProxyField>,
    pub(crate) focus: FocusHandle,
    /// Sleep and wake, the login item, other apps' media and the window's
    /// place (`system.rs`).
    pub(crate) system: crate::system::System,
    /// The words swept with the mouse in one message's text (`markup.rs`).
    pub(crate) swept: Option<crate::markup::Swept>,
    /// The files going out, each with the number sending it (`uploads.rs`).
    pub(crate) uploads: Vec<(AccountId, chirpy_core::model::Upload)>,
    /// The numbers receiving their history from the phone, and how far
    /// along each is, if the phone said (`states.rs`).
    pub(crate) syncing: HashMap<AccountId, Option<u32>>,
    /// How many chats each number may pin, where WhatsApp said so.
    pub(crate) pin_limits: HashMap<AccountId, usize>,
    /// The business buttons and list choices whose reply is still going out.
    pub(crate) interactive_sending: HashSet<(ChatKey, String)>,
    /// `--verbose` was asked for, and is asked again of a restart into an
    /// update.
    pub(crate) verbose: bool,
    _quit: Subscription,
}

impl Shell {
    /// A shell over `manager`, remembering its preferences in `prefs_file`.
    pub fn new(
        mut manager: AccountManager<Clients>,
        prefs_file: PathBuf,
        waker: chirpy_core::Waker,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut prefs = Prefs::load(&prefs_file);
        prefs.zoom = crate::scale::clamp(prefs.zoom);
        // Before anything is sized, the theme's font included.
        crate::scale::set(prefs.zoom);
        window.set_rem_size(crate::scale::rem());
        let locale = i18n::resolve(prefs.interface_language);
        manager.set_locale(locale);
        let lockable = prefs.app_lock.is_some();
        chirpy_core::calls::set_group_calls(prefs.group_calls);
        // Process-wide: the updater reads the proxy here, every backend gets
        // both choices (and any number added later).
        chirpy_core::proxy::configure(&prefs.proxy);
        manager.set_proxy(&prefs.proxy);
        manager.set_download_folder(prefs.download_folder.clone());
        manager.set_keep_chats_archived(prefs.keep_chats_archived);
        theme::apply(
            prefs.appearance,
            prefs.cached_palette().as_ref(),
            window,
            cx,
        );
        cx.observe_window_appearance(window, |this, window, cx| {
            this.apply_theme(window, cx);
            cx.notify();
        })
        .detach();
        // Coming back to the window reads the chat on screen, and takes
        // back its notifications.
        cx.observe_window_activation(window, |this, window, cx| {
            this.focused = window.is_window_active();
            if this.focused
                && this.lock.is_none()
                && let Some(key) = this.open_key().cloned()
            {
                this.mark_read(&key);
                this.shown.clear(&key, cx);
            }
            // A status on screen is seen once the window is looked at.
            this.mark_status_seen(cx);
        })
        .detach();
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let quit = cx.on_app_quit(|shell, _| {
            if let Some(summary) = shell.frames.as_ref().and_then(|frames| frames.summary()) {
                log::info!("frame gaps while busy: {summary:?}");
                println!(
                    "frames {} median {:.1} ms p95 {:.1} ms max {:.1} ms",
                    summary.gaps,
                    summary.median.as_secs_f64() * 1e3,
                    summary.p95.as_secs_f64() * 1e3,
                    summary.max.as_secs_f64() * 1e3,
                );
            }
            shell.save_window();
            shell.release_media();
            let busy = shell.manager.quit(Instant::now() + QUIT_WAIT);
            log::info!("accounts stopped, {busy} still busy");
            if busy > 0 {
                log::warn!("{busy} account(s) were still busy when Chirpy quit");
            }
            async {}
        });
        let frame = crate::images::FrameStart::new(std::time::Instant::now().into());
        Self {
            manager,
            prefs,
            prefs_file,
            themes: crate::themes::Catalog::default(),
            locale,
            selection: Selection::Inbox,
            inbox_unread: false,
            inbox_number: None,
            hovered_chat: None,
            number_scroll: gpui::ScrollHandle::new(),
            rows: ListState::new(0, ListAlignment::Top, px(200.)),
            entries: Vec::new(),
            reveal_open: false,
            pending_reveal: None,
            palette: None,
            outside: crate::tray::Presence::new(locale, lockable, {
                let waker = waker.clone();
                move || waker.wake()
            }),
            requests: None,
            updates: crate::updates::Updates::new(waker.clone()),
            log_file: PathBuf::new(),
            recording: None,
            poll_form: None,
            location_form: None,
            video_note: None,
            sticker_asked: None,
            sticker_picked: None,
            sticker_maker: None,
            pack_preview: None,
            prefetch_told: HashMap::new(),
            starred: HashMap::new(),
            quick_reply_form: None,
            business: Default::default(),
            channel_link: None,
            new_channel: None,
            channel_requests: 0,
            picture_editor: None,
            cropping: HashMap::new(),
            next_attachment: 0,
            demo: false,
            player: chirpy_core::audio::Player::new(waker.clone()),
            voice_speed: chirpy_core::audio::SPEEDS[0],
            video: crate::video::Video::new(waker.clone()),
            waker,
            ticking: false,
            toasts: Vec::new(),
            storage: Default::default(),
            forwarding: None,
            new_chat: None,
            group_form: None,
            group_sequence: 0,
            contact_sequence: 0,
            group_open: None,
            info_edit: None,
            group_saving: Default::default(),
            invite_link: None,
            members_all: false,
            joining: None,
            export: None,
            timer_saving: Default::default(),
            export_sequence: 0,
            shared: None,
            message_receipts: None,
            locked: Default::default(),
            calls: crate::calls::Calls::new(true),
            avatars: Default::default(),
            wallpaper: Default::default(),
            privacy: Default::default(),
            blocked: Default::default(),
            communities: crate::communities::Communities::default(),
            statuses: Default::default(),
            focused: window.is_window_active(),
            lock: None,
            lock_form: None,
            last_input: Instant::now(),
            shown: Default::default(),
            thread: None,
            animations: Default::default(),
            drafts: HashMap::new(),
            previews_off: Default::default(),
            typing: HashMap::new(),
            presence: HashMap::new(),
            info_open: false,
            fit: size::fit(1280., false),
            info_person: None,
            frames: None,
            overlay: None,
            linking: None,
            label_fields: Vec::new(),
            renaming: None,
            hidden_shown: false,
            images: crate::images::Images::new(crate::images::LARGEST_SIDE, frame.clone(), cx),
            full_images: crate::images::Images::new(
                crate::images::LARGEST_SIDE_FULL,
                frame.clone(),
                cx,
            ),
            frame,
            settings_number: None,
            settings_page: crate::settings::Page::default(),
            settings_search: None,
            profile_edit: None,
            new_label: None,
            label_edit: None,
            proxy_field: None,
            focus,
            system: Default::default(),
            swept: None,
            uploads: Vec::new(),
            syncing: HashMap::new(),
            pin_limits: HashMap::new(),
            interactive_sending: HashSet::new(),
            verbose: false,
            _quit: quit,
        }
    }

    /// Takes every account's queued events into the store.
    pub fn pump(&mut self, cx: &mut Context<Self>) {
        let events = self.manager.poll();
        if !events.is_empty() {
            for (account, event) in events {
                if let chirpy_core::backend::Event::SearchHits { query, messages } = &event {
                    self.take_search_hits(&account, query, messages);
                }
                if let chirpy_core::backend::Event::DownloadFolderPicked(path) = &event {
                    self.set_download_folder(Some(path.clone()), cx);
                }
                self.follow_refusals(&event, cx);
                self.follow_outcomes(&account, &event, cx);
                self.follow_uploads(&account, &event);
                self.follow_sync(&account, &event, cx);
                self.follow_pack(&account, &event, cx);
                self.follow_starred(&account, &event, cx);
                self.follow_wallpaper(&account, &event, cx);
                self.follow_avatars(&account, &event, cx);
                self.follow_privacy(&account, &event);
                self.follow_blocklist(&account, &event, cx);
                self.follow_clipboard(&event, cx);
                self.follow_activity(&account, &event);
                self.follow_link_previews(&account, &event, cx);
                self.follow_picker(&account, &event, cx);
                self.follow_crops(&account, &event, cx);
                self.follow_business(&account, &event, cx);
                self.follow_sticker_maker(&account, &event, cx);
                self.follow_calls(&account, &event, cx);
                self.follow_alerts(&account, &event, cx);
                self.follow_sounds(&account, &event, cx);
                self.follow_storage(&account, &event);
                self.follow_forwarding(&account, &event);
                self.follow_chat_admin(&account, &event, cx);
                self.follow_new_group(&account, &event, cx);
                self.follow_new_contact(&account, &event);
                self.follow_group_info(&account, &event, cx);
                self.follow_invite(&account, &event, cx);
                self.follow_channels(&account, &event, cx);
                self.follow_communities(&account, &event, cx);
                self.follow_statuses(&account, &event, cx);
                self.follow_chat_search(&account, &event);
                self.follow_pins(&account, &event, cx);
                self.follow_message_info(&account, &event);
                self.follow_shared_media(&account, &event, cx);
                self.follow_media(&account, &event, cx);
                self.follow_thread(&account, event);
            }
            self.follow_linking(cx);
            self.forget_gone(cx);
            self.follow_locked(cx);
            self.reveal_pending(cx);
            cx.notify();
        }
    }

    /// `id`'s profile picture on `account`, asked for when not yet known.
    pub(crate) fn profile_picture(
        &self,
        account: &AccountId,
        id: &str,
        full: bool,
    ) -> Option<PathBuf> {
        self.avatars.get(&self.manager, account, id, full)
    }

    /// The number's own profile picture.
    pub(crate) fn own_picture(&self, account: &AccountId) -> Option<PathBuf> {
        let me = self.store().account(account)?.me.clone()?;
        self.profile_picture(account, &me, false)
    }

    /// Keeps a profile picture that arrived, and lets the window forget the
    /// picture of the same name it drew before.
    fn follow_avatars(
        &mut self,
        account: &AccountId,
        event: &chirpy_core::backend::Event,
        cx: &mut Context<Self>,
    ) {
        for path in self.avatars.apply(account, event) {
            gpui::ImageSource::from(path).remove_asset(cx);
        }
    }

    /// Lets go of a selection or chat whose account was removed.
    fn forget_gone(&mut self, cx: &mut Context<Self>) {
        let store = self.manager.store();
        let gone = |id: &AccountId| store.account(id).is_none();
        let selection_gone = match &self.selection {
            Selection::Account { id, .. } => gone(id),
            Selection::Label(label) => gone(&label.account),
            Selection::Inbox | Selection::Mentions => false,
        };
        let number_gone = self.inbox_number.as_ref().is_some_and(gone);
        if self.open_key().is_some_and(|key| gone(&key.account)) {
            self.close_chat(cx);
        }
        if selection_gone {
            self.select(Selection::Inbox, cx);
        }
        if number_gone {
            self.inbox_number = None;
            self.restart_rows();
        }
    }

    /// Unlinks `account` and deletes what it keeps here, once confirmed.
    pub(crate) fn unlink(&mut self, account: &AccountId, cx: &mut Context<Self>) {
        self.manager.remove(account);
        self.forget_calls(account);
        self.communities.forget(account);
        self.statuses.forget(account);
        self.avatars.forget(account);
        self.forget_privacy(account);
        self.forget_blocklist(account);
        self.shown.clear_account(account, cx);
        self.overlay = Some(Overlay::Settings);
        cx.notify();
    }

    /// The folder the preferences live in: the configuration folder.
    pub(crate) fn prefs_dir(&self) -> PathBuf {
        self.prefs_file
            .parent()
            .map(std::path::Path::to_path_buf)
            .unwrap_or_default()
    }

    pub(crate) fn save_prefs(&self) {
        if let Err(error) = self.prefs.save(&self.prefs_file) {
            log::warn!("could not save the window's preferences: {error}");
        }
    }

    pub(crate) fn select(&mut self, selection: Selection, cx: &mut Context<Self>) {
        if !self.pass_locked(&selection) {
            cx.notify();
            return;
        }
        if self.selection != selection {
            self.selection = selection;
            self.close_chat(cx);
            self.restart_rows();
        }
        self.overlay = None;
        cx.notify();
    }

    fn toggle_sidebar(&mut self, _: &ToggleSidebar, _: &mut Window, cx: &mut Context<Self>) {
        self.prefs.sidebar_collapsed = !self.prefs.sidebar_collapsed;
        self.save_prefs();
        cx.notify();
    }

    fn switch_account(&mut self, action: &SwitchAccount, _: &mut Window, cx: &mut Context<Self>) {
        let Some(profile) = self.profiles().get(action.0 - 1).copied() else {
            return;
        };
        let id = profile.id.clone();
        self.select(
            Selection::Account {
                id,
                folder: Folder::Chats,
            },
            cx,
        );
    }

    fn open_palette(&mut self, _: &OpenPalette, window: &mut Window, cx: &mut Context<Self>) {
        if self.overlay == Some(Overlay::Palette) {
            self.overlay = None;
            self.palette = None;
            cx.notify();
        } else {
            self.show_palette(window, cx);
        }
    }

    fn open_settings(&mut self, _: &OpenSettings, _: &mut Window, cx: &mut Context<Self>) {
        self.overlay = (self.overlay != Some(Overlay::Settings)).then_some(Overlay::Settings);
        cx.notify();
    }

    pub(crate) fn dismiss(&mut self, _: &Dismiss, window: &mut Window, cx: &mut Context<Self>) {
        if self.overlay.is_none() && self.thread.is_some() {
            self.step_out_of_chat(window, cx);
            cx.notify();
            return;
        }
        match self.overlay {
            Some(Overlay::Link) => self.cancel_linking(cx),
            Some(
                Overlay::Unlink(_)
                | Overlay::ConfirmBlock {
                    from_list: true, ..
                },
            ) => self.overlay = Some(Overlay::Settings),
            Some(Overlay::Export(_)) => self.cancel_export(cx),
            Some(Overlay::SharedMedia(_)) => self.dismiss_shared_media(cx),
            Some(Overlay::MessageInfo(ref key, _)) => {
                let key = key.clone();
                self.stop_watching_receipts(&key);
                self.overlay = None;
            }
            Some(Overlay::NewGroup) => {
                self.group_form = None;
                self.overlay = None;
            }
            Some(Overlay::JoinGroup) => {
                self.joining = None;
                self.overlay = None;
            }
            Some(Overlay::StickerMaker) => {
                self.sticker_maker = None;
                self.overlay = None;
            }
            Some(Overlay::StickerPack) => self.close_pack(),
            Some(Overlay::VideoNote) => {
                self.close_video_note(cx);
                self.overlay = None;
            }
            Some(Overlay::ChannelLink) => {
                self.channel_link = None;
                self.overlay = None;
            }
            Some(Overlay::NewChannel) => {
                self.new_channel = None;
                self.overlay = None;
            }
            Some(Overlay::Profile(_)) => {
                self.info_person = None;
                self.overlay = None;
            }
            // A post goes back to the list first, the list then closes.
            Some(Overlay::Updates) => {
                if self.statuses.listing() {
                    self.overlay = None;
                } else {
                    self.stop_video(cx);
                    self.statuses.leave();
                }
            }
            _ => {
                self.overlay = None;
                self.palette = None;
            }
        }
        cx.notify();
    }

    fn toggle_info(&mut self, _: &ToggleInfo, _: &mut Window, cx: &mut Context<Self>) {
        self.info_open = !self.info_open && self.thread.is_some();
        self.forget_group_panel();
        cx.notify();
    }
}

impl Focusable for Shell {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Shell {
    /// A button for something a number does from a page: `choices` for each
    /// shown number, under the number's name when there are several. With one
    /// number and one choice there is nothing to choose, so the button acts.
    /// With an `icon` the button is that icon alone, named by `label`.
    pub(crate) fn number_action<T: Copy + 'static>(
        &self,
        id: &'static str,
        label: SharedString,
        icon: Option<IconName>,
        choices: Vec<(SharedString, T)>,
        act: impl Fn(&mut Shell, AccountId, T, &mut Window, &mut Context<Shell>) + Clone + 'static,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        use gpui_component::button::{Button, ButtonVariants as _};
        use gpui_component::menu::DropdownMenu as _;
        let numbers: Vec<(AccountId, String)> = self
            .manager
            .roster()
            .shown()
            .map(|profile| (profile.id.clone(), self.account_name(profile).to_string()))
            .collect();
        let button = Button::new(id).ghost();
        let button = match icon {
            Some(icon) => button.icon(icon).tooltip(label.clone()),
            None => button.label(label.clone()),
        }
        .accessibility_label(label);
        if let ([(account, _)], [(_, choice)]) = (numbers.as_slice(), choices.as_slice()) {
            let (account, choice) = (account.clone(), *choice);
            return button
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    act(this, account.clone(), choice, window, cx)
                }))
                .into_any_element();
        }
        let shell = cx.entity().downgrade();
        button
            .dropdown_menu_with_anchor(gpui::Anchor::TopRight, move |mut menu, _, _| {
                let several = numbers.len() > 1;
                for (account, name) in numbers.clone() {
                    if several {
                        menu = menu.label(name);
                    }
                    for (text, choice) in choices.clone() {
                        let (shell, account, act) = (shell.clone(), account.clone(), act.clone());
                        menu = menu.item(PopupMenuItem::new(text).on_click(
                            move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                                let _ = shell.update(cx, |shell, cx| {
                                    act(shell, account.clone(), choice, window, cx)
                                });
                            },
                        ));
                    }
                }
                menu
            })
            .into_any_element()
    }

    /// Shows `text` briefly at the next frame.
    pub(crate) fn toast(&mut self, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.toasts.push(text.into());
        cx.notify();
    }
}

impl Shell {
    fn draw(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        if let Some(frames) = &mut self.frames {
            frames.frame();
        }
        // Whatever changed what is on screen (a chat opened, the lock, the
        // window's focus) leads to a frame, so this is where it is noticed.
        self.report_presence();
        self.sync_prefetch();
        self.fit = size::fit(
            crate::scale::points(window.viewport_size().width),
            self.prefs.sidebar_collapsed,
        );
        for toast in std::mem::take(&mut self.toasts) {
            window.defer(cx, move |window, cx| {
                use gpui_component::WindowExt as _;
                window.push_notification(toast, cx);
            });
        }
        if self.overlay == Some(Overlay::Settings) {
            self.prepare_settings(window, cx);
        }
        self.measure_storage();
        self.ask_privacy();
        self.prepare_chat_code(window, cx);
        // A closed overlay can take the focused field with it, and its
        // handle can outlive it: the keys then reach nothing until the
        // shell holds focus again.
        // The same holds for an overlay that has no field of its own: a
        // picture opened from a grid replaces the tile that was focused.
        // The info panel's editor is a field too, new on its first frame,
        // and so is a number's name being renamed in the sidebar.
        let fieldless = self.info_edit.is_none()
            && self.renaming.is_none()
            && self.overlay.as_ref().is_none_or(|overlay| {
                matches!(overlay, Overlay::SharedMedia(_) | Overlay::MessageInfo(..))
            });
        if fieldless && self.lock.is_none() && !self.focus.contains_focused(window, cx) {
            window.focus(&self.focus, cx);
        }
        self.focus_chat_search(window, cx);
        let tokens = *theme::tokens(cx);
        if let Some(lock) = &self.lock {
            let screen = self.lock_screen(lock, &tokens, cx);
            return v_flex()
                .id("shell")
                .key_context("Shell")
                .track_focus(&self.focus)
                .on_action(cx.listener(Self::zoom_in))
                .on_action(cx.listener(Self::zoom_out))
                .on_action(cx.listener(Self::reset_zoom))
                .size_full()
                .bg(tokens.background)
                .text_color(tokens.foreground)
                .text_size(size::body())
                .child(self.title_bar(&tokens, None))
                .child(screen)
                .into_any_element();
        }
        self.sync_rows();
        let pane = self.pane();
        let overlay = self
            .overlay
            .clone()
            .filter(|_| pane.is_none())
            .map(|overlay| self.overlay(overlay, &tokens, window, cx));
        let stage = match pane {
            Some(Overlay::Updates) => self.status_stage(&tokens, window, cx),
            Some(Overlay::Catalog) => Some(self.catalog_stage(&tokens)),
            _ => None,
        };
        let call_bar = self.call_bar(&tokens, cx);
        let call_layer = self.call_layer(&tokens, window, cx);
        v_flex()
            .id("shell")
            .key_context("Shell")
            .track_focus(&self.focus)
            .on_action(cx.listener(Self::zoom_in))
            .on_action(cx.listener(Self::zoom_out))
            .on_action(cx.listener(Self::reset_zoom))
            .on_action(cx.listener(Self::toggle_sidebar))
            .on_action(
                cx.listener(|this, _: &ToggleHiddenNumbers, _, cx| this.toggle_hidden_numbers(cx)),
            )
            .on_action(cx.listener(Self::switch_account))
            .on_action(cx.listener(Self::open_palette))
            .on_action(cx.listener(Self::open_settings))
            .on_action(cx.listener(Self::open_about))
            .on_action(cx.listener(Self::dismiss))
            .capture_action(cx.listener(Self::copy_swept))
            .capture_any_mouse_down(cx.listener(|this, event: &gpui::MouseDownEvent, _, cx| {
                if event.button == gpui::MouseButton::Left {
                    this.forget_swept(cx);
                }
            }))
            .on_action(cx.listener(Self::open_invite))
            .on_action(cx.listener(Self::open_channel_link))
            .on_action(cx.listener(Self::open_call_link))
            .on_action(cx.listener(Self::toggle_info))
            .on_action(cx.listener(Self::next_unread))
            .on_action(cx.listener(Self::previous_unread))
            .on_action(cx.listener(|this, _: &LockApp, window, cx| this.lock_now(window, cx)))
            .on_action(|_: &FocusNext, window, cx| window.focus_next(cx))
            .on_action(|_: &FocusPrevious, window, cx| window.focus_prev(cx))
            .capture_any_mouse_down(cx.listener(|this, _, _, _| this.touched()))
            .capture_key_down(cx.listener(|this, _, _, _| this.touched()))
            .size_full()
            .bg(tokens.window())
            .text_color(tokens.foreground)
            .text_size(size::body())
            .child(self.title_bar(&tokens, Some(cx)))
            .when_some(call_bar, |shell, bar| shell.child(bar))
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .child(if self.fit.rail {
                        self.rail(&tokens, cx)
                    } else {
                        self.sidebar(&tokens, cx)
                    })
                    .child(
                        // Everything right of the sidebar is opaque, so only
                        // the sidebar lets a translucent window through.
                        h_flex()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .bg(tokens.background)
                            .map(|row| {
                                // Before any number is linked there are no
                                // chats to list: the window says what Chirpy
                                // is instead.
                                if self.manager.roster().accounts.is_empty() {
                                    row.child(self.welcome(&tokens, cx))
                                } else if let Some(pane) = &pane {
                                    row.child(self.pane_column(pane, &tokens, cx)).child(
                                        stage.unwrap_or_else(|| self.conversation(&tokens, cx)),
                                    )
                                } else {
                                    row.relative()
                                        .child(self.chat_list(&tokens, cx))
                                        .child(self.conversation(&tokens, cx))
                                        .when(self.info_open, |row| {
                                            row.child(self.info(&tokens, cx))
                                        })
                                }
                            }),
                    ),
            )
            .when_some(overlay, |shell, overlay| shell.child(overlay))
            // A call goes over everything: it rings, or it is on.
            .when_some(call_layer, |shell, layer| shell.child(layer))
            .into_any_element()
    }
}

impl Shell {
    /// `row` drawing its pictures through the window's bounded cache. A
    /// `list` lays its rows out outside the cache the window sets up, so its
    /// rows each carry it, or their pictures fall back to GPUI's own cache,
    /// which keeps every one for good.
    pub(crate) fn with_images(&self, row: impl IntoElement) -> AnyElement {
        gpui::image_cache(self.images.clone())
            .w_full()
            .child(row)
            .into_any_element()
    }

    /// `picture`, one drawn across the window, through the cache that
    /// decodes it large enough for that.
    pub(crate) fn with_full_images(&self, picture: impl IntoElement) -> AnyElement {
        gpui::image_cache(self.full_images.clone())
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .child(picture)
            .into_any_element()
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Pictures from files go through the window's bounded cache, not
        // GPUI's, which keeps every one at full size for good.
        self.frame.set(std::time::Instant::now());
        gpui::image_cache(self.images.clone())
            .size_full()
            .child(self.draw(window, cx))
    }
}

// The pieces of the window.
impl Shell {
    /// The window's title bar: the sidebar's toggle (left out on the lock
    /// screen, which has no sidebar), then the app's name.
    fn title_bar(&self, tokens: &Tokens, cx: Option<&mut Context<Self>>) -> impl IntoElement {
        // In a window too narrow for the whole sidebar there is nothing
        // for the toggle to do, so it is left out until the window widens.
        let narrow = self.fit.rail && !self.prefs.sidebar_collapsed;
        // The lock screen draws the bar without a context, and names nothing.
        let title = if cx.is_some() {
            self.window_title()
        } else {
            translated(self.locale, "Chirpy")
        };
        let toggle = cx.filter(|_| !narrow).map(|cx| {
            let (icon, label) = if self.fit.rail {
                (
                    IconName::PanelLeftOpen,
                    translated(self.locale, "Expand sidebar"),
                )
            } else {
                (
                    IconName::PanelLeftClose,
                    translated(self.locale, "Collapse sidebar"),
                )
            };
            let label = format!("{label} ({})", shortcut("B"));
            div()
                .id("toggle-sidebar")
                .labelled(label.into())
                .p(px(4.))
                .rounded(size::radius())
                .cursor_pointer()
                .hover(|style| style.bg(tokens.muted))
                // A press here is a click, not the start of dragging the window.
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                    this.toggle_sidebar(&ToggleSidebar, window, cx)
                }))
                .child(icon_of(icon, tokens.muted_foreground))
        });
        TitleBar::new().child(
            h_flex()
                .gap(px(8.))
                .items_center()
                .text_size(size::meta())
                .text_color(tokens.muted_foreground)
                .children(toggle)
                .child(div().truncate().child(title)),
        )
    }

    /// What the title bar says: the chat on screen, which the window's own
    /// title (and so the taskbar and a screen share's picker) never names.
    fn window_title(&self) -> SharedString {
        self.pane()
            .is_none()
            .then(|| self.open_key())
            .flatten()
            .and_then(|key| self.store().chat(key))
            .map_or_else(
                || translated(self.locale, "Chirpy"),
                |chat| chat.name.clone().into(),
            )
    }

    pub(crate) fn store(&self) -> &Store {
        self.manager.store()
    }

    /// The numbers the sidebar lists, in order: every one not hidden, and
    /// the hidden ones too while the shortcut has them listed.
    fn profiles(&self) -> Vec<&Profile> {
        let all = self.hidden_shown;
        let listed = |profile: &&Profile| all || !profile.hidden;
        self.manager
            .roster()
            .accounts
            .iter()
            .filter(listed)
            .collect()
    }

    fn sidebar(&self, tokens: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let store = self.store();
        let business = !self.business_numbers().is_empty();
        let mut column = v_flex()
            .id("sidebar")
            .w(size::sidebar())
            .h_full()
            .flex_shrink_0()
            .bg(tokens.sidebar())
            .border_r_1()
            .border_color(tokens.border)
            .p(px(8.))
            .gap(px(2.))
            .overflow_y_scroll()
            .child(self.nav_row(
                "inbox",
                IconName::Inbox,
                translated(self.locale, "Inbox"),
                store.unread_everywhere(),
                self.selection == Selection::Inbox,
                Selection::Inbox,
                tokens,
                cx,
            ))
            .child(self.nav_row(
                "mentions",
                IconName::AtSign,
                translated(self.locale, "Mentions"),
                store.mentions_everywhere(),
                self.selection == Selection::Mentions,
                Selection::Mentions,
                tokens,
                cx,
            ))
            .child(
                row_frame("calls".into(), self.overlay == Some(Overlay::Calls), tokens)
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.open_calls(cx)))
                    .child(icon_of(IconName::Phone, tokens.muted_foreground))
                    .child(div().flex_1().child(translated(self.locale, "Calls"))),
            )
            .child(
                row_frame(
                    "updates".into(),
                    self.overlay == Some(Overlay::Updates),
                    tokens,
                )
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.open_statuses(cx)))
                .child(icon_of(IconName::CircleDashed, tokens.muted_foreground))
                .child(div().flex_1().child(translated(self.locale, "Updates"))),
            )
            .child(
                row_frame(
                    "communities".into(),
                    self.overlay == Some(Overlay::Communities),
                    tokens,
                )
                .on_click(Self::communities_click(cx))
                .child(icon_of(IconName::Building2, tokens.muted_foreground))
                .child(div().flex_1().child(translated(self.locale, "Communities"))),
            )
            // Only where a linked number is a WhatsApp Business account: for
            // everyone else the row would lead nowhere.
            .when(business, |column| {
                column.child(
                    row_frame(
                        "catalog".into(),
                        self.overlay == Some(Overlay::Catalog),
                        tokens,
                    )
                    .on_click(
                        cx.listener(|this, _: &ClickEvent, _, cx| this.open_catalog(None, cx)),
                    )
                    .child(icon_of(IconName::ShoppingBag, tokens.muted_foreground))
                    .child(div().flex_1().child(translated(self.locale, "Catalog"))),
                )
            })
            .child(section(translated(self.locale, "ACCOUNTS"), tokens));

        let now = chirpy_core::util::now();
        for (index, profile) in self.profiles().into_iter().enumerate() {
            let Some(state) = store.account(&profile.id) else {
                continue;
            };
            let selected_here = self.pane().is_none()
                && matches!(&self.selection, Selection::Account { id, .. } if id == &profile.id);
            column = column.child(self.account_row(index, profile, tokens, selected_here, cx));
            if let PhoneAway::Days(days) = store.phone_away(&profile.id, now) {
                let text = i18n::fill(
                    &i18n::ngettext(
                        self.locale,
                        "Phone not heard from for {n} day",
                        "Phone not heard from for {n} days",
                        days as u32,
                    ),
                    &[("n", &days.to_string())],
                );
                column = column.child(
                    div()
                        .pl(px(40.))
                        .pr(px(8.))
                        .text_size(size::meta())
                        .text_color(tokens.warning)
                        .child(text),
                );
            }
            if selected_here {
                for (folder, icon, name) in [
                    (
                        Folder::Chats,
                        IconName::MessageCircle,
                        translated(self.locale, "Chats"),
                    ),
                    (
                        Folder::Groups,
                        IconName::Users,
                        translated(self.locale, "Groups"),
                    ),
                    (
                        Folder::Archived,
                        IconName::Archive,
                        translated(self.locale, "Archived"),
                    ),
                    (
                        Folder::Starred,
                        IconName::Star,
                        translated(self.locale, "Starred"),
                    ),
                ] {
                    let selection = Selection::Account {
                        id: profile.id.clone(),
                        folder,
                    };
                    let unread = store
                        .chats(&selection)
                        .iter()
                        .filter(|key| store.chat(key).is_some_and(is_unread))
                        .count();
                    column = column.child(div().pl(px(16.)).child(self.nav_row(
                        SharedString::from(format!("folder-{}-{folder:?}", profile.id.as_str())),
                        icon,
                        name,
                        unread,
                        self.selection == selection,
                        selection,
                        tokens,
                        cx,
                    )));
                }
                // Shown while there are locked chats; no count, which
                // would say what they hide.
                let locked = Selection::Account {
                    id: profile.id.clone(),
                    folder: Folder::Locked,
                };
                if !store.chats(&locked).is_empty() {
                    column = column.child(div().pl(px(16.)).child(self.nav_row(
                        SharedString::from(format!("folder-{}-locked", profile.id.as_str())),
                        IconName::Lock,
                        translated(self.locale, "Locked"),
                        0,
                        self.selection == locked,
                        locked,
                        tokens,
                        cx,
                    )));
                }
            }
            let _ = state;
        }
        column = column.child(
            row_frame("link-number".into(), false, tokens)
                .on_click(
                    cx.listener(|this, _: &ClickEvent, window, cx| this.start_linking(window, cx)),
                )
                .child(icon_of(IconName::Plus, tokens.muted_foreground))
                .child(
                    div()
                        .flex_1()
                        .text_color(tokens.muted_foreground)
                        .child(translated(self.locale, "Link a number")),
                ),
        );

        let labels: Vec<(LabelKey, String, Option<Hsla>)> = self
            .profiles()
            .into_iter()
            .filter_map(|profile| store.account(&profile.id).map(|state| (profile, state)))
            .flat_map(|(profile, state)| {
                state.labels.iter().map(move |label| {
                    (
                        LabelKey {
                            account: profile.id.clone(),
                            id: label.id.clone(),
                        },
                        label.name.clone(),
                        hex(&label.color_hex),
                    )
                })
            })
            .collect();
        if !labels.is_empty() {
            column = column.child(section(translated(self.locale, "LABELS"), tokens));
            for (key, name, color) in labels {
                let selection = Selection::Label(key.clone());
                // How many chats wear the label, read or not.
                let count = store.chats(&selection).len();
                let active = self.pane().is_none() && self.selection == selection;
                column = column.child(
                    row_frame(
                        SharedString::from(format!("label-{}-{}", key.account.as_str(), key.id)),
                        active,
                        tokens,
                    )
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.select(selection.clone(), cx)
                    }))
                    .child(
                        div()
                            .size(px(8.))
                            .rounded_full()
                            .bg(color.unwrap_or(tokens.muted_foreground)),
                    )
                    .child(div().flex_1().truncate().child(name))
                    .when(count > 0, |row| row.child(count_text(count, tokens))),
                );
            }
        }

        column
            .child(div().flex_1())
            .child(self.sidebar_footer(tokens, cx))
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn nav_row(
        &self,
        id: impl Into<SharedString>,
        icon: IconName,
        label: SharedString,
        count: usize,
        active: bool,
        selection: Selection,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        row_frame(id.into(), active && self.pane().is_none(), tokens)
            .on_click(
                cx.listener(move |this, _: &ClickEvent, _, cx| this.select(selection.clone(), cx)),
            )
            .child(icon_of(icon, tokens.muted_foreground))
            .child(div().flex_1().truncate().child(label))
            .when(count > 0, |row| row.child(count_text(count, tokens)))
    }

    fn account_row(
        &self,
        index: usize,
        profile: &Profile,
        tokens: &Tokens,
        active: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let store = self.store();
        let state = store.account(&profile.id);
        let number = state
            .and_then(|state| state.me.as_deref())
            .map(|me| chirpy_core::util::phone(me.split('@').next().unwrap_or_default()))
            .unwrap_or_default();
        let name = self.account_name(profile);
        let unread = store.unread_chats(&profile.id);
        let status = state.map(|state| &state.link);
        let id = profile.id.clone();
        let renaming = self
            .renaming
            .as_ref()
            .filter(|renaming| renaming.account == profile.id)
            .map(|renaming| renaming.input.clone());
        // The number under the name, unless the name is the number.
        let number = (number != name).then_some(number);
        let title = match renaming {
            Some(input) => div()
                .capture_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                    if event.keystroke.key == "escape" {
                        cx.stop_propagation();
                        this.finish_renaming(false, cx);
                    }
                }))
                .child(Input::new(&input))
                .into_any_element(),
            None => div()
                .truncate()
                .font_weight(FontWeight::MEDIUM)
                .child(name.clone())
                .into_any_element(),
        };
        row_frame(
            SharedString::from(format!("account-{}", profile.id.as_str())),
            active,
            tokens,
        )
        .group("account-row")
        .h(px(44.))
        // Taller than a plain row, so a full sidebar scrolls instead of
        // pressing the numbers together.
        .flex_shrink_0()
        .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
            if event.click_count() >= 2 {
                this.start_renaming(&id, window, cx);
                return;
            }
            this.select(
                Selection::Account {
                    id: id.clone(),
                    folder: Folder::Chats,
                },
                cx,
            )
        }))
        .context_menu(self.account_menu(profile, cx))
        .child(account_avatar(
            &name,
            self.own_picture(&profile.id),
            tokens.tint(profile.tint),
            status,
            tokens,
        ))
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .child(title)
                .when_some(number, |column, number| {
                    column.child(
                        div()
                            .truncate()
                            .text_size(size::meta())
                            .text_color(tokens.muted_foreground)
                            .child(number),
                    )
                }),
        )
        .when(unread > 0, |row| row.child(badge(unread, tokens)))
        // Listed by the shortcut only: the mark says which rows leave again.
        .when(profile.hidden, |row| {
            row.child(icon_of(IconName::EyeOff, tokens.muted_foreground))
        })
        // The key that opens the number shows under the pointer only: on
        // every row at once it was more ink than help.
        .when(index < 9, |row| {
            row.child(
                div()
                    .invisible()
                    .group_hover("account-row", |style| style.visible())
                    .text_size(size::meta())
                    .text_color(tokens.muted_foreground)
                    .child(shortcut(&(index + 1).to_string())),
            )
        })
    }

    /// What the window calls a number: the person's label for it, else
    /// its WhatsApp profile name, else the number itself.
    pub(crate) fn account_name(&self, profile: &Profile) -> String {
        if !profile.label.is_empty() {
            return profile.label.clone();
        }
        self.whatsapp_name(&profile.id)
            .unwrap_or_else(|| translated(self.locale, "New number").to_string())
    }

    /// A number's own name on WhatsApp, else the number, once linked.
    pub(crate) fn whatsapp_name(&self, account: &AccountId) -> Option<String> {
        let state = self.store().account(account)?;
        state
            .name
            .clone()
            .filter(|name| !name.trim().is_empty())
            .or_else(|| {
                state
                    .me
                    .as_deref()
                    .map(|me| chirpy_core::util::phone(me.split('@').next().unwrap_or_default()))
            })
    }

    fn sidebar_footer(&self, tokens: &Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        let store = self.store();
        let shown = || store.accounts().filter(|(id, _)| !store.is_hidden(id));
        let total = shown().count();
        let behind = shown()
            // A number still waiting to be linked is not behind, only new.
            .filter(|(_, state)| {
                !matches!(
                    state.link,
                    LinkStatus::Connected | LinkStatus::Unlinked { .. }
                )
            })
            .count();
        let numbers = i18n::fill(
            &i18n::ngettext(self.locale, "{n} number", "{n} numbers", total as u32),
            &[("n", &total.to_string())],
        );
        let sync = if behind == 0 {
            translated(self.locale, "all synced").to_string()
        } else {
            i18n::fill(
                &i18n::ngettext(
                    self.locale,
                    "{n} reconnecting",
                    "{n} reconnecting",
                    behind as u32,
                ),
                &[("n", &behind.to_string())],
            )
        };
        v_flex()
            .gap(px(2.))
            .pt(px(8.))
            .border_t_1()
            .border_color(tokens.border)
            // With nothing linked there is nothing to count: the welcome
            // says what to do instead.
            .when(total > 0, |footer| {
                footer.child(
                    div()
                        .px(px(8.))
                        .py(px(4.))
                        .text_size(size::meta())
                        .text_color(tokens.muted_foreground)
                        .child(format!("{numbers} · {sync}")),
                )
            })
            .child(
                row_frame("settings".into(), false, tokens)
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.open_settings(&OpenSettings, window, cx)
                    }))
                    .child(icon_of(IconName::Settings, tokens.muted_foreground))
                    .child(div().flex_1().child(translated(self.locale, "Settings")))
                    .child(
                        div()
                            .text_size(size::meta())
                            .text_color(tokens.muted_foreground)
                            .child(shortcut(",")),
                    ),
            )
    }

    fn rail(&self, tokens: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let store = self.store();
        let business = !self.business_numbers().is_empty();
        let mut column = v_flex()
            .id("rail")
            .w(size::rail())
            .h_full()
            .flex_shrink_0()
            .items_center()
            .bg(tokens.sidebar())
            .border_r_1()
            .border_color(tokens.border)
            .py(px(8.))
            .gap(px(6.))
            .child(self.rail_button(
                "rail-inbox",
                IconName::Inbox,
                translated(self.locale, "Inbox"),
                store.unread_everywhere() > 0,
                self.selection == Selection::Inbox,
                Selection::Inbox,
                tokens,
                cx,
            ))
            .child(self.rail_button(
                "rail-mentions",
                IconName::AtSign,
                translated(self.locale, "Mentions"),
                store.mentions_everywhere() > 0,
                self.selection == Selection::Mentions,
                Selection::Mentions,
                tokens,
                cx,
            ))
            .child(
                div()
                    .id("rail-calls")
                    .p(px(10.))
                    .rounded(size::radius())
                    .reachable(tokens)
                    .labelled(translated(self.locale, "Calls"))
                    .cursor_pointer()
                    .hover(|style| style.bg(tokens.muted))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.open_calls(cx)))
                    .child(icon_of(IconName::Phone, tokens.foreground)),
            )
            .child(
                div()
                    .id("rail-updates")
                    .p(px(10.))
                    .rounded(size::radius())
                    .reachable(tokens)
                    .labelled(translated(self.locale, "Updates"))
                    .cursor_pointer()
                    .hover(|style| style.bg(tokens.muted))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.open_statuses(cx)))
                    .child(icon_of(IconName::CircleDashed, tokens.foreground)),
            )
            .child(
                div()
                    .id("rail-communities")
                    .p(px(10.))
                    .rounded(size::radius())
                    .reachable(tokens)
                    .labelled(translated(self.locale, "Communities"))
                    .cursor_pointer()
                    .hover(|style| style.bg(tokens.muted))
                    .on_click(Self::communities_click(cx))
                    .child(icon_of(IconName::Building2, tokens.foreground)),
            )
            .when(business, |rail| {
                rail.child(
                    div()
                        .id("rail-catalog")
                        .p(px(10.))
                        .rounded(size::radius())
                        .reachable(tokens)
                        .labelled(translated(self.locale, "Catalog"))
                        .cursor_pointer()
                        .hover(|style| style.bg(tokens.muted))
                        .on_click(
                            cx.listener(|this, _: &ClickEvent, _, cx| this.open_catalog(None, cx)),
                        )
                        .child(icon_of(IconName::ShoppingBag, tokens.foreground)),
                )
            })
            .child(div().w(px(24.)).h(px(1.)).bg(tokens.border));
        for profile in self.profiles() {
            let id = profile.id.clone();
            let active = matches!(&self.selection, Selection::Account { id: shown, .. } if shown == &profile.id);
            let unread = store.unread_chats(&profile.id);
            let status = store.account(&profile.id).map(|state| &state.link);
            column = column.child(
                div()
                    .id(SharedString::from(format!("rail-{}", profile.id.as_str())))
                    .labelled(self.account_name(profile).into())
                    .relative()
                    .p(px(3.))
                    .rounded_full()
                    .reachable_on(
                        if active {
                            tokens.selected
                        } else {
                            tokens.muted
                        },
                        tokens,
                    )
                    .cursor_pointer()
                    .when(active, |slot| slot.bg(tokens.selected))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.select(
                            Selection::Account {
                                id: id.clone(),
                                folder: Folder::Chats,
                            },
                            cx,
                        )
                    }))
                    .child(account_avatar(
                        &self.account_name(profile),
                        self.own_picture(&profile.id),
                        tokens.tint(profile.tint),
                        status,
                        tokens,
                    ))
                    // The count, as the sidebar shows it: a dot here read as
                    // a second connection dot beside the avatar's own.
                    .when(unread > 0, |slot| {
                        slot.child(
                            div()
                                .absolute()
                                .top(px(-4.))
                                .right(px(-6.))
                                .child(badge(unread, tokens)),
                        )
                    }),
            );
        }
        column
            .child(
                div()
                    .id("rail-link")
                    .p(px(8.))
                    .rounded(size::radius())
                    .reachable(tokens)
                    .cursor_pointer()
                    .hover(|style| style.bg(tokens.muted))
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.start_linking(window, cx)
                    }))
                    .child(icon_of(IconName::Plus, tokens.muted_foreground)),
            )
            .child(div().flex_1())
            .child(
                div()
                    .id("rail-settings")
                    .p(px(8.))
                    .rounded(size::radius())
                    .reachable(tokens)
                    .labelled(translated(self.locale, "Settings"))
                    .cursor_pointer()
                    .hover(|style| style.bg(tokens.muted))
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.open_settings(&OpenSettings, window, cx)
                    }))
                    .child(icon_of(IconName::Settings, tokens.muted_foreground)),
            )
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn rail_button(
        &self,
        id: &'static str,
        icon: IconName,
        label: SharedString,
        unread: bool,
        active: bool,
        selection: Selection,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        div()
            .id(id)
            .labelled(label)
            .relative()
            .p(px(10.))
            .rounded(size::radius())
            .reachable_on(
                if active {
                    tokens.selected
                } else {
                    tokens.muted
                },
                tokens,
            )
            .cursor_pointer()
            .when(active, |button| button.bg(tokens.selected))
            .hover(|style| style.bg(tokens.muted))
            .on_click(
                cx.listener(move |this, _: &ClickEvent, _, cx| this.select(selection.clone(), cx)),
            )
            .child(icon_of(icon, tokens.foreground))
            .when(unread, |button| button.child(dot(tokens.accent)))
    }

    fn selection_title(&self) -> SharedString {
        match &self.selection {
            Selection::Inbox => translated(self.locale, "Inbox"),
            Selection::Mentions => translated(self.locale, "Mentions"),
            Selection::Account { id, folder } => {
                let account = self
                    .manager
                    .roster()
                    .profile(id)
                    .map(|profile| self.account_name(profile))
                    .unwrap_or_default();
                let folder = match folder {
                    Folder::Chats => translated(self.locale, "Chats"),
                    Folder::Groups => translated(self.locale, "Groups"),
                    Folder::Archived => translated(self.locale, "Archived"),
                    Folder::Starred => translated(self.locale, "Starred"),
                    Folder::Locked => translated(self.locale, "Locked"),
                };
                format!("{account} · {folder}").into()
            }
            Selection::Label(key) => self
                .store()
                .account(&key.account)
                .and_then(|state| state.labels.iter().find(|label| label.id == key.id))
                .map(|label| label.name.clone().into())
                .unwrap_or_default(),
        }
    }

    /// Calls, Updates, Communities or Catalog when one is open: they take
    /// the chat list's place, as pages of the sidebar, not dialogs over the
    /// window.
    pub(crate) fn pane(&self) -> Option<Overlay> {
        self.overlay.clone().filter(|overlay| {
            matches!(
                overlay,
                Overlay::Calls | Overlay::Updates | Overlay::Communities | Overlay::Catalog
            )
        })
    }

    /// The column an open pane fills, where the chat list was.
    fn pane_column(&self, pane: &Overlay, tokens: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let body = match pane {
            Overlay::Calls => self.calls_panel(tokens, cx),
            Overlay::Communities => self.communities_panel(tokens, cx),
            Overlay::Catalog => self.catalog_panel(tokens, cx),
            _ => self.statuses_panel(tokens, cx),
        };
        v_flex()
            .w(px(self.fit.list))
            .h_full()
            .flex_shrink_0()
            .bg(tokens.panel)
            .border_r_1()
            .border_color(tokens.border)
            .child(
                div()
                    .id(SharedString::from(format!("pane-{pane:?}")))
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px(px(12.))
                    .pt(px(12.))
                    .pb(px(16.))
                    .child(body),
            )
            .into_any_element()
    }

    fn chat_list(&self, tokens: &Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        let list: AnyElement = if self.entries.is_empty() {
            // An empty list is not the last word while a phone is still
            // sending a number's history.
            let said = if self.syncing.is_empty() {
                translated(self.locale, "No chats here")
            } else {
                translated(
                    self.locale,
                    "Loading your chats. Receiving history from your phone.",
                )
            };
            div()
                .p(px(16.))
                .text_color(tokens.muted_foreground)
                .child(said)
                .into_any_element()
        } else {
            // Only the rows in view are laid out, however many chats there are.
            let tokens = *tokens;
            list(
                self.rows.clone(),
                cx.processor(move |this, index, _, cx| {
                    let row = this.chat_list_entry(index, &tokens, cx);
                    this.with_images(row)
                }),
            )
            .flex_1()
            .px(px(8.))
            .into_any_element()
        };
        let controls = self.inbox_controls(tokens, cx);
        v_flex()
            .w(px(self.fit.list))
            .h_full()
            .flex_shrink_0()
            .bg(tokens.panel)
            .border_r_1()
            .border_color(tokens.border)
            .child(
                h_flex()
                    .h(px(48.))
                    .px(px(16.))
                    .flex_shrink_0()
                    .child(
                        div()
                            .flex_1()
                            .truncate()
                            .text_size(size::title())
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(self.selection_title()),
                    )
                    .child(
                        div()
                            .id("new-chat")
                            .reachable(tokens)
                            .size(px(28.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_full()
                            .cursor_pointer()
                            .hover(|style| style.bg(tokens.muted))
                            .child(icon_of(IconName::Plus, tokens.muted_foreground))
                            .labelled(translated(self.locale, "Chat with a number"))
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.start_new_chat(window, cx)
                            })),
                    )
                    .child(
                        div()
                            .id("open-palette")
                            .reachable(tokens)
                            .size(px(28.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_full()
                            .cursor_pointer()
                            .hover(|style| style.bg(tokens.muted))
                            .child(icon_of(IconName::Search, tokens.muted_foreground))
                            .labelled(SharedString::from(format!(
                                "{} ({})",
                                translated(self.locale, "Search"),
                                shortcut("K")
                            )))
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.open_palette(&OpenPalette, window, cx)
                            })),
                    ),
            )
            .when_some(controls, |column, controls| column.child(controls))
            .when_some(self.trouble_banners(tokens, cx), |column, banners| {
                column.child(banners)
            })
            .when_some(self.update_panel(tokens, cx), |column, update| {
                column.child(div().px(px(8.)).pb(px(8.)).child(update))
            })
            .child(list)
    }

    /// One row of the chat list, all of one height.
    pub(crate) fn chat_list_row(
        &self,
        key: ChatKey,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let store = self.store();
        let Some(chat) = store.chat(&key) else {
            return div().h(size::row() + px(2.)).into_any_element();
        };
        let mixed = self.inbox_tab().is_some()
            && self.inbox_number.is_none()
            && store.accounts().count() > 1;
        let chip = mixed
            .then(|| {
                self.manager
                    .roster()
                    .profile(&key.account)
                    .map(|profile| (self.account_name(profile), tokens.tint(profile.tint)))
            })
            .flatten();
        let active = self.open_key() == Some(&key);
        div()
            .py(px(1.))
            .child(self.chat_row(key, chat, chip, active, tokens, cx))
            .into_any_element()
    }

    fn chat_row(
        &self,
        key: ChatKey,
        chat: &Chat,
        chip: Option<(String, Hsla)>,
        active: bool,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let when = chirpy_core::util::chat_stamp(self.locale, chat.last_activity);
        let group = chat.kind == ChatKind::Group;
        // Someone typing, then an unsent draft, then the last message.
        let lively = self.typing_line(&key, group).or_else(|| {
            let open = self.open_key() == Some(&key);
            let draft = self.drafts.get(&key).filter(|_| !open)?;
            Some(i18n::fill(
                &translated(self.locale, "Draft: {text}"),
                &[("text", &one_line(draft))],
            ))
        });
        let (preview, preview_color) = match lively {
            Some(line) => (line, tokens.accent),
            None => (
                chat.last
                    .as_ref()
                    .map(|last| one_line(&last.summary))
                    .unwrap_or_default(),
                tokens.muted_foreground,
            ),
        };
        let muted = chat.muted(chirpy_core::util::now());
        let menu = self.chat_menu(&key, chat, cx);
        let unread = is_unread(chat);
        let id = SharedString::from(format!("chat-{}-{}", key.account.as_str(), key.chat));
        let picture = self.profile_picture(&key.account, &chat.id, false);
        // A community's group names its community (or Announcements).
        let community = (group && !self.hides_chat(chat))
            .then(|| self.community_line(&key.account, chat))
            .flatten();
        let opened = key.clone();
        let hovered = key.clone();
        // The avatar's dot already says which number; its name shows on
        // the row in hand only. (A style that hides it until hovered
        // would change its layout between prepaint and paint.)
        let named = chip
            .clone()
            .filter(|_| active || self.hovered_chat.as_ref() == Some(&key));
        row_frame(id, active, tokens)
            .on_hover(cx.listener(move |this, over: &bool, _, cx| {
                // Leaving a row clears it only if no other row took over.
                let now = over.then(|| hovered.clone());
                let ours = *over || this.hovered_chat.as_ref() == Some(&hovered);
                if ours && this.hovered_chat != now {
                    this.hovered_chat = now;
                    cx.notify();
                }
            }))
            .h(size::row())
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.open_chat(opened.clone(), window, cx)
            }))
            .child(
                div()
                    .id("chat-row-avatar")
                    .relative()
                    .flex_shrink_0()
                    .cursor_pointer()
                    // The picture shows the profile and leaves the chat shut.
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        cx.stop_propagation();
                        this.open_profile(key.clone(), cx)
                    }))
                    .child(avatar_with(picture, &chat.name, chat.kind, tokens))
                    // Which number the chat is on, at a glance.
                    .when_some(chip.as_ref().map(|(_, tint)| *tint), |avatar, tint| {
                        avatar.child(
                            div()
                                .absolute()
                                .bottom(px(-1.))
                                .right(px(-1.))
                                .size(px(14.))
                                .rounded_full()
                                .border_2()
                                .border_color(tokens.panel)
                                .bg(tint),
                        )
                    }),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(2.))
                    .child(
                        h_flex()
                            .gap(px(6.))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(96.))
                                    .truncate()
                                    .font_weight(if unread {
                                        FontWeight::SEMIBOLD
                                    } else {
                                        FontWeight::MEDIUM
                                    })
                                    .child(chat.name.clone()),
                            )
                            .when_some(community, |row, community| {
                                row.child(
                                    div()
                                        .flex_shrink(1.)
                                        .max_w(px(110.))
                                        .min_w(px(36.))
                                        .truncate()
                                        .px(px(6.))
                                        .rounded_full()
                                        .border_1()
                                        .border_color(tokens.accent.opacity(0.38))
                                        .bg(tokens.accent.opacity(0.12))
                                        .text_size(px(11.))
                                        .text_color(tokens.foreground)
                                        .child(community),
                                )
                            })
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .text_size(size::meta())
                                    .text_color(if chat.unread > 0 {
                                        tokens.accent
                                    } else {
                                        tokens.muted_foreground
                                    })
                                    .child(when),
                            ),
                    )
                    .child(
                        h_flex()
                            .gap(px(6.))
                            .child(
                                div()
                                    .flex_1()
                                    .truncate()
                                    .text_color(preview_color)
                                    .child(preview),
                            )
                            .when_some(named, |row, (name, tint)| {
                                row.child(account_chip(name, tint, tokens))
                            })
                            .when(muted, |row| {
                                row.child(icon_of(IconName::BellOff, tokens.muted_foreground))
                            })
                            .when(chat.pinned, |row| {
                                row.child(icon_of(IconName::Pin, tokens.muted_foreground))
                            })
                            .when(chat.unread_mention.is_some(), |row| {
                                row.child(icon_of(IconName::AtSign, tokens.accent))
                            })
                            .when(chat.unread > 0, |row| {
                                row.child(badge(chat.unread as usize, tokens))
                            })
                            .when(chat.unread == 0 && chat.marked_unread, |row| {
                                row.child(dot(tokens.accent))
                            }),
                    ),
            )
            .context_menu(menu)
    }

    /// A chat row's right-click menu: pin, mute, archive and read state,
    /// each sent to the number that owns the chat.
    fn chat_menu(
        &self,
        key: &ChatKey,
        chat: &Chat,
        cx: &mut Context<Self>,
    ) -> impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static {
        let now = chirpy_core::util::now();
        let muted = chat.muted(now);
        let mut choices = vec![if chat.pinned {
            (translated(self.locale, "Unpin"), ChatChange::Pin(false))
        } else {
            (translated(self.locale, "Pin"), ChatChange::Pin(true))
        }];
        if muted {
            choices.push((translated(self.locale, "Unmute"), ChatChange::Mute(None)));
        } else {
            choices.push((
                translated(self.locale, "Mute for 8 hours"),
                ChatChange::Mute(Some(now + 8 * 3600)),
            ));
            // WhatsApp's "always" is a mute until 0.
            choices.push((
                translated(self.locale, "Mute always"),
                ChatChange::Mute(Some(0)),
            ));
        }
        choices.push(if chat.archived {
            (
                translated(self.locale, "Unarchive"),
                ChatChange::Archive(false),
            )
        } else {
            (
                translated(self.locale, "Archive"),
                ChatChange::Archive(true),
            )
        });
        choices.push(if chat.locked {
            (
                translated(self.locale, "Unlock chat"),
                ChatChange::Lock(false),
            )
        } else {
            (translated(self.locale, "Lock chat"), ChatChange::Lock(true))
        });
        choices.push(if is_unread(chat) {
            (translated(self.locale, "Mark as read"), ChatChange::Read)
        } else {
            (
                translated(self.locale, "Mark as unread"),
                ChatChange::Unread,
            )
        });
        // The number's labels, each a toggle; a chat wears several.
        let labels: Vec<(SharedString, bool, ChatChange)> = self
            .store()
            .account(&key.account)
            .map(|state| {
                state
                    .labels
                    .iter()
                    .map(|label| {
                        let worn = chat.labels.contains(&label.id);
                        let mut next: Vec<String> = chat
                            .labels
                            .iter()
                            .filter(|id| **id != label.id)
                            .cloned()
                            .collect();
                        if !worn {
                            next.push(label.id.clone());
                        }
                        (label.name.clone().into(), worn, ChatChange::Labels(next))
                    })
                    .collect()
            })
            .unwrap_or_default();
        let heading = translated(self.locale, "Labels");
        let shell = cx.entity().downgrade();
        let key = key.clone();
        let send = move |shell: &gpui::WeakEntity<Shell>, key: &ChatKey, change: &ChatChange| {
            let shell = shell.clone();
            let key = key.clone();
            let change = change.clone();
            move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                let _ = shell.update(cx, |shell, cx| {
                    shell.change_chat(&key, change.clone(), cx);
                });
            }
        };
        let locale = self.locale;
        let locked = chat.locked;
        let leave = self.leave_kind(&key, chat);
        let block = self.block_item(&key);
        let sound = chat.notification_sound.clone();
        let favorite = (!chat.is_channel()).then_some(chat.favorite);
        let view_profile = translated(locale, "View profile");
        move |menu, window, cx| {
            let profile = {
                let shell = shell.clone();
                let key = key.clone();
                move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                    let _ = shell.update(cx, |shell, cx| shell.open_profile(key.clone(), cx));
                }
            };
            let menu = menu
                .item(PopupMenuItem::new(view_profile.clone()).on_click(profile))
                .separator();
            let menu = choices.iter().fold(menu, |menu, (label, change)| {
                menu.item(PopupMenuItem::new(label.clone()).on_click(send(&shell, &key, change)))
            });
            let menu = crate::chat_admin::favorite_item(menu, &shell, &key, favorite, locale);
            let menu = if labels.is_empty() {
                menu
            } else {
                labels.iter().fold(
                    menu.separator().item(PopupMenuItem::label(heading.clone())),
                    |menu, (name, worn, change)| {
                        menu.item(
                            PopupMenuItem::new(name.clone())
                                .checked(*worn)
                                .on_click(send(&shell, &key, change)),
                        )
                    },
                )
            };
            let menu = crate::sounds::sound_items(
                menu.separator(),
                window,
                cx,
                &shell,
                &key,
                sound.clone(),
                locale,
            );
            crate::chat_admin::admin_items(menu, &shell, &key, locked, leave, block, locale)
        }
    }

    fn overlay(
        &mut self,
        overlay: Overlay,
        tokens: &Tokens,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        // A picture shown large fills the window, as a viewer does.
        if matches!(overlay, Overlay::SharedMedia(_))
            && self
                .shared
                .as_ref()
                .is_some_and(|shared| shared.is_viewing())
        {
            return self.shared_media_panel(tokens, window, cx);
        }
        let body = match &overlay {
            Overlay::Palette => self.palette_panel(cx),
            Overlay::Settings => self.settings_panel(tokens, cx),
            Overlay::Link => self.link_panel(tokens, cx),
            Overlay::Unlink(account) => self.unlink_panel(account, tokens, cx),
            Overlay::Poll => self.poll_panel(tokens, cx),
            Overlay::Location => self.location_panel(tokens, cx),
            Overlay::VideoNote => self.video_note_panel(tokens, cx),
            Overlay::StickerMaker => self.sticker_maker_panel(tokens, cx),
            Overlay::StickerPack => self.pack_panel(tokens, cx),
            Overlay::ChannelLink => self.channel_link_panel(tokens, cx),
            Overlay::NewChannel => self.new_channel_panel(tokens, cx),
            Overlay::Crop => self.crop_panel(tokens, window, cx),
            Overlay::ConfirmSelection { for_everyone } => {
                self.confirm_selection_panel(*for_everyone, tokens, cx)
            }
            Overlay::Forward => self.forward_panel(tokens, cx),
            Overlay::NewChat => self.new_chat_panel(tokens, cx),
            Overlay::NewGroup => self.new_group_panel(tokens, cx),
            Overlay::JoinGroup => self.join_panel(tokens, cx),
            Overlay::ConfirmLeave(key) => self.confirm_leave_panel(key, tokens, cx),
            Overlay::ConfirmCallLink { token, video } => {
                self.confirm_call_link_panel(token, *video, tokens, cx)
            }
            Overlay::GroupPermissions(key) => self.permissions_panel(key, tokens, cx),
            Overlay::ConfirmResetLink(key) => self.confirm_reset_panel(key, tokens, cx),
            Overlay::ConfirmRemoveMember(key, member) => {
                self.confirm_remove_panel(key, member, tokens, cx)
            }
            Overlay::ConfirmChat(key, danger) => self.confirm_panel(key, *danger, tokens, cx),
            Overlay::StartOver(account) => self.start_over_panel(account, tokens, cx),
            Overlay::Export(_) => self.export_panel(tokens, cx),
            Overlay::MessageInfo(key, id) => self.message_info_panel(key, id, tokens, cx),
            Overlay::SharedMedia(_) => self.shared_media_panel(tokens, window, cx),
            Overlay::ChatCode => self.chat_code_panel(tokens, cx),
            Overlay::About => self.about_panel(tokens, cx),
            Overlay::Profile(key) => self.profile_panel(key, tokens, cx),
            Overlay::Calls => self.calls_panel(tokens, cx),
            Overlay::Communities => self.communities_panel(tokens, cx),
            Overlay::Catalog => self.catalog_panel(tokens, cx),
            Overlay::Updates => self.statuses_panel(tokens, cx),
            Overlay::ConfirmBlock {
                key,
                blocked,
                from_list,
            } => self.confirm_block_panel(key, *blocked, *from_list, tokens, cx),
            Overlay::PollResults(key, id) => self.poll_results_panel(key, id, tokens, cx),
            Overlay::Starred(scope) => self.starred_panel(scope.as_ref(), tokens, cx),
            Overlay::Choose { message, button } => self.choose_panel(message, *button, tokens, cx),
        };
        let width = match overlay {
            Overlay::Settings => (window.viewport_size().width - px(96.)).min(px(1040.)),
            Overlay::Link => px(600.),
            Overlay::SharedMedia(_) => px(660.),
            Overlay::Crop => crate::crop::dialog_width(window.viewport_size()),
            Overlay::Palette
            | Overlay::Unlink(_)
            | Overlay::StartOver(_)
            | Overlay::Poll
            | Overlay::Location
            | Overlay::StickerMaker
            | Overlay::StickerPack
            | Overlay::ChannelLink
            | Overlay::NewChannel
            | Overlay::ConfirmSelection { .. }
            | Overlay::Forward
            | Overlay::NewChat
            | Overlay::NewGroup
            | Overlay::JoinGroup
            | Overlay::ConfirmLeave(_)
            | Overlay::ConfirmCallLink { .. }
            | Overlay::GroupPermissions(_)
            | Overlay::ConfirmResetLink(_)
            | Overlay::ConfirmRemoveMember(..)
            | Overlay::ConfirmChat(..)
            | Overlay::Export(_)
            | Overlay::MessageInfo(..)
            | Overlay::Calls
            | Overlay::Communities
            | Overlay::Catalog
            | Overlay::Updates
            | Overlay::ConfirmBlock { .. }
            | Overlay::PollResults(..)
            | Overlay::Starred(_)
            | Overlay::Choose { .. } => px(520.),
            Overlay::ChatCode | Overlay::About | Overlay::Profile(_) | Overlay::VideoNote => {
                px(420.)
            }
        };
        // The palette drops from the top, where the eye is when it is
        // summoned by key; every other dialog sits in the middle of the
        // window, with a close button on its corner.
        let palette = matches!(overlay, Overlay::Palette);
        // Each kind of dialog scrolls on its own: one opened from another
        // (About from Settings) starts at its top.
        let kind = format!("{overlay:?}");
        let kind = kind.split(['(', ' ', '{']).next().unwrap_or_default();
        // Settings is a window of its own: its two columns scroll apart and
        // it keeps one height whichever page is shown.
        let settings = matches!(overlay, Overlay::Settings);
        let panel = div()
            .id(SharedString::from(format!("overlay-panel-{kind}")))
            .w(width)
            .max_h(window.viewport_size().height - px(96.))
            .when(settings, |panel| {
                panel
                    .h(window.viewport_size().height - px(96.))
                    .overflow_hidden()
            })
            .when(!settings, |panel| panel.overflow_y_scroll().p(px(20.)))
            .bg(tokens.panel)
            .border_1()
            .border_color(tokens.border)
            .rounded(px(12.))
            .shadow_lg()
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(body);
        let panel = div().relative().child(panel).when(!palette, |frame| {
            frame.child(
                div().absolute().top(px(-14.)).right(px(-14.)).child(
                    crate::calls::round("overlay-close", IconName::X, tokens.foreground, tokens)
                        .bg(tokens.panel)
                        .border_1()
                        .border_color(tokens.border)
                        .shadow_sm()
                        .labelled(translated(self.locale, "Close"))
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                            cx.stop_propagation();
                            this.dismiss(&Dismiss, window, cx)
                        })),
                ),
            )
        });
        div()
            .id("overlay")
            .absolute()
            .inset_0()
            // The dialog owns the mouse: a wheel over it, or over the dim
            // around it, never scrolls the chat or the list behind.
            .occlude()
            .flex()
            .justify_center()
            .when(palette, |scrim| scrim.items_start().pt(px(48.)))
            .when(!palette, |scrim| scrim.items_center().py(px(48.)))
            .bg(gpui::black().opacity(0.4))
            .on_click(
                cx.listener(|this, _: &ClickEvent, window, cx| this.dismiss(&Dismiss, window, cx)),
            )
            .child(panel)
            .into_any_element()
    }
}

/// Wakes the window's task when any account has events.
pub struct ChannelWake(pub async_channel::Sender<()>);

impl chirpy_core::Notify for ChannelWake {
    fn wake(&self) {
        let _ = self.0.try_send(());
    }
}

/// Builds the shell and starts pumping its accounts' events. `start` lets
/// the accounts open their archives and link at once.
pub fn open(
    manager: AccountManager<Clients>,
    wakes: async_channel::Receiver<()>,
    waker: chirpy_core::Waker,
    prefs_file: PathBuf,
    start: bool,
    window: &mut Window,
    cx: &mut App,
) -> Entity<Shell> {
    let shell = cx.new(|cx| Shell::new(manager, prefs_file, waker, window, cx));
    let closing = shell.downgrade();
    window.on_window_should_close(cx, move |window, cx| {
        let Some(shell) = closing.upgrade() else {
            return true;
        };
        shell.update(cx, |shell, cx| shell.close_window(window, cx))
    });
    shell.update(cx, |shell, cx| {
        // After an update the accounts wait until the new copy has said it
        // is up (`Shell::start_after`), so a copy that cannot start never
        // touches an archive.
        if start {
            shell.manager.start();
        }
        shell.pump(cx);
        shell.lock_now(window, cx);
        Shell::watch_idle(window, cx);
        Shell::watch_updates(window, cx);
        shell.outside.attach();
        shell.follow_tray(window, cx);
        cx.spawn_in(window, async move |this, cx| {
            while wakes.recv().await.is_ok() {
                let alive = this.update_in(cx, |shell, window, cx| {
                    shell.pump(cx);
                    shell.follow_tray(window, cx);
                    shell.follow_instance(window, cx);
                    shell.follow_themes(window, cx);
                    shell.follow_group_open(window, cx);
                    shell.open_sticker_maker(window, cx);
                    shell.follow_updates(cx);
                    shell.follow_system(cx);
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();
    });
    // A clicked notification opens its chat in this window.
    let handle = window.window_handle();
    let weak = shell.downgrade();
    crate::system_notify::on_response(cx, move |response, cx| {
        let Some(shell) = weak.upgrade() else {
            return;
        };
        handle
            .update(cx, |_, window, cx| {
                shell.update(cx, |shell, cx| {
                    let action = response.action_id.as_deref();
                    if !shell.call_alert(&response.tag, action, window, cx) {
                        shell.open_alert(&response.tag, window, cx);
                    }
                });
            })
            .ok();
    });
    shell
}
