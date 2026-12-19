//! The window: title bar, sidebar, chat list, conversation and info panel.
//!
//! Everything a view shows is read from the [`Store`] each frame (unread
//! counts, badges, link status), never kept a second time here. The shell
//! keeps only what is its own: what is selected, what is open, and the
//! remembered preferences.

use std::path::PathBuf;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, AppContext as _, ClickEvent, Context, Entity, FocusHandle, Focusable,
    FontWeight, Hsla, InteractiveElement, IntoElement, KeyBinding, ParentElement, Render,
    SharedString, StatefulInteractiveElement, Styled, Window, actions, div, px,
};
use gpui_component::{Icon, TitleBar, h_flex, v_flex};
use gpui_kit_assets::IconName;

use chirpy_core::accounts::{AccountManager, BackendFactory, ClientFactory, Profile, WaClient};
use chirpy_core::backend::LinkStatus;
use chirpy_core::i18n::{self, Locale};
use chirpy_core::model::{AccountId, Chat, ChatKind};
use chirpy_core::store::{ChatKey, Folder, LabelKey, PhoneAway, Selection, Store, is_unread};

use crate::demo::{DemoClient, DemoFactory};
use crate::prefs::Prefs;
use crate::theme::{self, Appearance, Tokens, size};

actions!(
    chirpy,
    [
        /// Widens the rail into the sidebar, or narrows it back.
        ToggleSidebar,
        /// Opens the command palette.
        OpenPalette,
        /// Opens settings.
        OpenSettings,
        /// Closes whatever overlay is open.
        Dismiss,
        /// Shows or hides the chat's info panel.
        ToggleInfo,
    ]
);

/// Shows one account's chats: the first nine accounts have ⌃1 to ⌃9.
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
        KeyBinding::new("escape", Dismiss, None),
    ];
    const KEYS: [&str; 9] = [
        "ctrl-1", "ctrl-2", "ctrl-3", "ctrl-4", "ctrl-5", "ctrl-6", "ctrl-7", "ctrl-8", "ctrl-9",
    ];
    for (index, keys) in KEYS.into_iter().enumerate() {
        bindings.push(KeyBinding::new(keys, SwitchAccount(index + 1), None));
    }
    cx.bind_keys(bindings);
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
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Overlay {
    Palette,
    Settings,
}

/// The window's root view.
pub struct Shell {
    manager: AccountManager<Clients>,
    prefs: Prefs,
    prefs_file: PathBuf,
    locale: Locale,
    selection: Selection,
    chat: Option<ChatKey>,
    info_open: bool,
    overlay: Option<Overlay>,
    focus: FocusHandle,
}

impl Shell {
    /// A shell over `manager`, remembering its preferences in `prefs_file`.
    pub fn new(
        manager: AccountManager<Clients>,
        prefs_file: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let prefs = Prefs::load(&prefs_file);
        theme::apply(prefs.appearance, window, cx);
        cx.observe_window_appearance(window, |this, window, cx| {
            theme::apply(this.prefs.appearance, window, cx);
            cx.notify();
        })
        .detach();
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        Self {
            manager,
            prefs,
            prefs_file,
            locale: i18n::detect(),
            selection: Selection::Inbox,
            chat: None,
            info_open: false,
            overlay: None,
            focus,
        }
    }

    /// Takes every account's queued events into the store.
    pub fn pump(&mut self, cx: &mut Context<Self>) {
        if !self.manager.poll().is_empty() {
            cx.notify();
        }
    }

    fn save_prefs(&self) {
        if let Err(error) = self.prefs.save(&self.prefs_file) {
            log::warn!("could not save the window's preferences: {error}");
        }
    }

    fn select(&mut self, selection: Selection, cx: &mut Context<Self>) {
        if self.selection != selection {
            self.selection = selection;
            self.chat = None;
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
        let Some(profile) = self.manager.roster().accounts.get(action.0 - 1) else {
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

    fn open_palette(&mut self, _: &OpenPalette, _: &mut Window, cx: &mut Context<Self>) {
        self.overlay = (self.overlay != Some(Overlay::Palette)).then_some(Overlay::Palette);
        cx.notify();
    }

    fn open_settings(&mut self, _: &OpenSettings, _: &mut Window, cx: &mut Context<Self>) {
        self.overlay = (self.overlay != Some(Overlay::Settings)).then_some(Overlay::Settings);
        cx.notify();
    }

    fn dismiss(&mut self, _: &Dismiss, _: &mut Window, cx: &mut Context<Self>) {
        self.overlay = None;
        cx.notify();
    }

    fn toggle_info(&mut self, _: &ToggleInfo, _: &mut Window, cx: &mut Context<Self>) {
        self.info_open = !self.info_open && self.chat.is_some();
        cx.notify();
    }

    fn set_appearance(&mut self, appearance: Appearance, window: &mut Window, cx: &mut App) {
        self.prefs.appearance = appearance;
        self.save_prefs();
        theme::apply(appearance, window, cx);
    }
}

impl Focusable for Shell {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = *theme::tokens(cx);
        v_flex()
            .id("shell")
            .key_context("Shell")
            .track_focus(&self.focus)
            .on_action(cx.listener(Self::toggle_sidebar))
            .on_action(cx.listener(Self::switch_account))
            .on_action(cx.listener(Self::open_palette))
            .on_action(cx.listener(Self::open_settings))
            .on_action(cx.listener(Self::dismiss))
            .on_action(cx.listener(Self::toggle_info))
            .size_full()
            .bg(tokens.background)
            .text_color(tokens.foreground)
            .text_size(size::BODY)
            .child(self.title_bar(&tokens))
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .child(if self.prefs.sidebar_collapsed {
                        self.rail(&tokens, cx)
                    } else {
                        self.sidebar(&tokens, cx)
                    })
                    .child(self.chat_list(&tokens, cx))
                    .child(self.conversation(&tokens, cx))
                    .when(self.info_open, |row| row.child(self.info(&tokens))),
            )
            .when_some(self.overlay, |shell, overlay| {
                shell.child(self.overlay(overlay, &tokens, window, cx))
            })
    }
}

// The pieces of the window.
impl Shell {
    fn title_bar(&self, tokens: &Tokens) -> impl IntoElement {
        TitleBar::new().child(
            h_flex()
                .gap(px(8.))
                .text_size(size::META)
                .text_color(tokens.muted_foreground)
                .child(translated(self.locale, "Chirpy")),
        )
    }

    fn store(&self) -> &Store {
        self.manager.store()
    }

    fn profiles(&self) -> &[Profile] {
        &self.manager.roster().accounts
    }

    fn sidebar(&self, tokens: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let store = self.store();
        let mut column = v_flex()
            .id("sidebar")
            .w(size::SIDEBAR)
            .h_full()
            .flex_shrink_0()
            .bg(tokens.panel)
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
            .child(section(translated(self.locale, "ACCOUNTS"), tokens));

        let now = chirpy_core::util::now();
        for (index, profile) in self.profiles().iter().enumerate() {
            let Some(state) = store.account(&profile.id) else {
                continue;
            };
            let selected_here =
                matches!(&self.selection, Selection::Account { id, .. } if id == &profile.id);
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
                        .text_size(size::META)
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
            }
            let _ = state;
        }

        let labels: Vec<(LabelKey, String, Option<Hsla>)> = self
            .profiles()
            .iter()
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
                let count = store
                    .chats(&selection)
                    .iter()
                    .filter(|chat| store.chat(chat).is_some_and(is_unread))
                    .count();
                let active = self.selection == selection;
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
        row_frame(id.into(), active, tokens)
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
        row_frame(
            SharedString::from(format!("account-{}", profile.id.as_str())),
            active,
            tokens,
        )
        .h(px(44.))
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
            &name,
            tokens.tint(profile.tint),
            status,
            tokens,
        ))
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .child(div().truncate().font_weight(FontWeight::MEDIUM).child(name))
                .child(
                    div()
                        .truncate()
                        .text_size(size::META)
                        .text_color(tokens.muted_foreground)
                        .child(number),
                ),
        )
        .when(unread > 0, |row| row.child(badge(unread, tokens)))
        .when(index < 9, |row| {
            row.child(
                div()
                    .text_size(size::META)
                    .text_color(tokens.muted_foreground)
                    .child(format!("⌃{}", index + 1)),
            )
        })
    }

    fn account_name(&self, profile: &Profile) -> String {
        if !profile.label.is_empty() {
            return profile.label.clone();
        }
        self.store()
            .account(&profile.id)
            .and_then(|state| state.me.clone())
            .map(|me| chirpy_core::util::phone(me.split('@').next().unwrap_or_default()))
            .unwrap_or_else(|| translated(self.locale, "New number").to_string())
    }

    fn sidebar_footer(&self, tokens: &Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        let store = self.store();
        let total = store.accounts().count();
        let behind = store
            .accounts()
            .filter(|(_, state)| state.link != LinkStatus::Connected)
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
            .child(
                div()
                    .px(px(8.))
                    .py(px(4.))
                    .text_size(size::META)
                    .text_color(tokens.muted_foreground)
                    .child(format!("{numbers} · {sync}")),
            )
            .child(
                row_frame("settings".into(), false, tokens)
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.open_settings(&OpenSettings, window, cx)
                    }))
                    .child(icon_of(IconName::Settings, tokens.muted_foreground))
                    .child(div().flex_1().child(translated(self.locale, "Settings")))
                    .child(
                        div()
                            .text_size(size::META)
                            .text_color(tokens.muted_foreground)
                            .child(shortcut(",")),
                    ),
            )
    }

    fn rail(&self, tokens: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let store = self.store();
        let mut column = v_flex()
            .id("rail")
            .w(size::RAIL)
            .h_full()
            .flex_shrink_0()
            .items_center()
            .bg(tokens.panel)
            .border_r_1()
            .border_color(tokens.border)
            .py(px(8.))
            .gap(px(6.))
            .child(self.rail_button(
                "rail-inbox",
                IconName::Inbox,
                store.unread_everywhere() > 0,
                self.selection == Selection::Inbox,
                Selection::Inbox,
                tokens,
                cx,
            ))
            .child(self.rail_button(
                "rail-mentions",
                IconName::AtSign,
                store.mentions_everywhere() > 0,
                self.selection == Selection::Mentions,
                Selection::Mentions,
                tokens,
                cx,
            ))
            .child(div().w(px(24.)).h(px(1.)).bg(tokens.border));
        for profile in self.profiles() {
            let id = profile.id.clone();
            let active = matches!(&self.selection, Selection::Account { id: shown, .. } if shown == &profile.id);
            let unread = store.unread_chats(&profile.id) > 0;
            let status = store.account(&profile.id).map(|state| &state.link);
            column = column.child(
                div()
                    .id(SharedString::from(format!("rail-{}", profile.id.as_str())))
                    .relative()
                    .p(px(3.))
                    .rounded_full()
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
                        tokens.tint(profile.tint),
                        status,
                        tokens,
                    ))
                    .when(unread, |slot| slot.child(dot(tokens.accent))),
            );
        }
        column
            .child(div().flex_1())
            .child(
                div()
                    .id("rail-settings")
                    .p(px(8.))
                    .rounded(size::RADIUS)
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
        unread: bool,
        active: bool,
        selection: Selection,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        div()
            .id(id)
            .relative()
            .p(px(10.))
            .rounded(size::RADIUS)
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

    fn chat_list(&self, tokens: &Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        let store = self.store();
        let keys = store.chats(&self.selection);
        let mixed = matches!(self.selection, Selection::Inbox | Selection::Mentions)
            && store.accounts().count() > 1;
        let mut list = v_flex()
            .id("chat-list")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(px(8.))
            .gap(px(2.));
        if keys.is_empty() {
            list = list.child(
                div()
                    .p(px(16.))
                    .text_color(tokens.muted_foreground)
                    .child(translated(self.locale, "No chats here")),
            );
        }
        for key in keys {
            let Some(chat) = store.chat(&key) else {
                continue;
            };
            let profile = self.manager.roster().profile(&key.account);
            let chip = mixed
                .then(|| {
                    profile.map(|profile| (self.account_name(profile), tokens.tint(profile.tint)))
                })
                .flatten();
            let active = self.chat.as_ref() == Some(&key);
            list = list.child(self.chat_row(key, chat, chip, active, tokens, cx));
        }
        v_flex()
            .w(size::CHAT_LIST)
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
                            .text_size(size::TITLE)
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(self.selection_title()),
                    )
                    .child(
                        div()
                            .text_size(size::META)
                            .text_color(tokens.muted_foreground)
                            .child(shortcut("K")),
                    ),
            )
            .child(list)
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
        let preview = chat
            .last
            .as_ref()
            .map(|last| last.summary.clone())
            .unwrap_or_default();
        let unread = is_unread(chat);
        let id = SharedString::from(format!("chat-{}-{}", key.account.as_str(), key.chat));
        row_frame(id, active, tokens)
            .h(size::ROW)
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.chat = Some(key.clone());
                cx.notify();
            }))
            .child(avatar(&chat.name, chat.kind, tokens))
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
                                    .truncate()
                                    .font_weight(if unread {
                                        FontWeight::SEMIBOLD
                                    } else {
                                        FontWeight::MEDIUM
                                    })
                                    .child(chat.name.clone()),
                            )
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .text_size(size::META)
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
                                    .text_color(tokens.muted_foreground)
                                    .child(preview),
                            )
                            .when_some(chip, |row, (name, tint)| {
                                row.child(account_chip(name, tint, tokens))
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
    }

    fn conversation(&self, tokens: &Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        let shown = self
            .chat
            .as_ref()
            .and_then(|key| self.store().chat(key).map(|chat| (key, chat)));
        let Some((key, chat)) = shown else {
            return v_flex()
                .flex_1()
                .min_w_0()
                .h_full()
                .items_center()
                .justify_center()
                .text_color(tokens.muted_foreground)
                .child(translated(self.locale, "Select a chat to read it"))
                .into_any_element();
        };
        let owner = self
            .manager
            .roster()
            .profile(&key.account)
            .map(|profile| (self.account_name(profile), tokens.tint(profile.tint)));
        v_flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .child(
                h_flex()
                    .id("conversation-header")
                    .h(px(56.))
                    .px(px(16.))
                    .gap(px(12.))
                    .flex_shrink_0()
                    .border_b_1()
                    .border_color(tokens.border)
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.toggle_info(&ToggleInfo, window, cx)
                    }))
                    .child(avatar(&chat.name, chat.kind, tokens))
                    .child(
                        div()
                            .flex_1()
                            .truncate()
                            .text_size(size::TITLE)
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(chat.name.clone()),
                    ),
            )
            .child(
                v_flex()
                    .flex_1()
                    .items_center()
                    .justify_center()
                    .text_color(tokens.muted_foreground)
                    .child(translated(self.locale, "No messages loaded yet")),
            )
            .child(
                h_flex()
                    .h(px(52.))
                    .px(px(16.))
                    .gap(px(8.))
                    .flex_shrink_0()
                    .border_t_1()
                    .border_color(tokens.border)
                    .text_color(tokens.muted_foreground)
                    .child(translated(self.locale, "Reply as"))
                    .when_some(owner, |row, (name, tint)| {
                        row.child(account_chip(name, tint, tokens))
                    }),
            )
            .into_any_element()
    }

    fn info(&self, tokens: &Tokens) -> impl IntoElement {
        let chat = self.chat.as_ref().and_then(|key| self.store().chat(key));
        v_flex()
            .w(size::INFO)
            .h_full()
            .flex_shrink_0()
            .p(px(16.))
            .gap(px(8.))
            .bg(tokens.panel)
            .border_l_1()
            .border_color(tokens.border)
            .items_center()
            .when_some(chat, |panel, chat| {
                panel.child(avatar(&chat.name, chat.kind, tokens)).child(
                    div()
                        .text_size(size::TITLE)
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(chat.name.clone()),
                )
            })
    }

    fn overlay(
        &self,
        overlay: Overlay,
        tokens: &Tokens,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let panel = v_flex()
            .id("overlay-panel")
            .w(px(520.))
            .p(px(16.))
            .gap(px(12.))
            .bg(tokens.panel)
            .border_1()
            .border_color(tokens.border)
            .rounded(px(12.))
            .shadow_lg()
            .on_click(|_, _, cx| cx.stop_propagation());
        let panel = match overlay {
            Overlay::Palette => panel
                .child(
                    h_flex()
                        .gap(px(8.))
                        .text_color(tokens.muted_foreground)
                        .child(icon_of(IconName::Search, tokens.muted_foreground))
                        .child(translated(
                            self.locale,
                            "Search chats, messages and commands",
                        )),
                )
                .child(
                    div()
                        .text_size(size::META)
                        .text_color(tokens.muted_foreground)
                        .child(translated(
                            self.locale,
                            "The command palette is not ready yet.",
                        )),
                ),
            Overlay::Settings => {
                let mut choices = h_flex().gap(px(8.));
                for (appearance, icon, name) in [
                    (
                        Appearance::System,
                        IconName::Monitor,
                        translated(self.locale, "System"),
                    ),
                    (
                        Appearance::Dark,
                        IconName::Moon,
                        translated(self.locale, "Dark"),
                    ),
                    (
                        Appearance::Light,
                        IconName::Sun,
                        translated(self.locale, "Light"),
                    ),
                ] {
                    let active = self.prefs.appearance == appearance;
                    choices = choices.child(
                        row_frame(
                            SharedString::from(format!("appearance-{appearance:?}")),
                            active,
                            tokens,
                        )
                        .border_1()
                        .border_color(tokens.border)
                        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                            this.set_appearance(appearance, window, cx);
                            cx.notify();
                        }))
                        .child(icon_of(icon, tokens.foreground))
                        .child(name),
                    );
                }
                panel
                    .child(
                        div()
                            .text_size(size::TITLE)
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(translated(self.locale, "Settings")),
                    )
                    .child(
                        div()
                            .text_color(tokens.muted_foreground)
                            .child(translated(self.locale, "Appearance")),
                    )
                    .child(choices)
                    .child(
                        div()
                            .text_size(size::META)
                            .text_color(tokens.muted_foreground)
                            .child(translated(
                                self.locale,
                                "Chirpy is an unofficial client for WhatsApp accounts. It is not affiliated with Meta.",
                            )),
                    )
            }
        };
        div()
            .id("overlay")
            .absolute()
            .inset_0()
            .flex()
            .justify_center()
            .items_start()
            .pt(px(96.))
            .bg(gpui::black().opacity(0.4))
            .on_click(
                cx.listener(|this, _: &ClickEvent, window, cx| this.dismiss(&Dismiss, window, cx)),
            )
            .child(panel)
    }
}

// Small shared pieces.

/// `source` in the interface language. Named as the egui window's helper
/// is, so `scripts/l10n.py` finds every literal passed to it.
fn translated(locale: Locale, source: &'static str) -> SharedString {
    i18n::gettext(locale, source).into_owned().into()
}

fn row_frame(id: SharedString, active: bool, tokens: &Tokens) -> gpui::Stateful<gpui::Div> {
    h_flex()
        .id(id)
        .min_h(size::NAV_ROW)
        .px(px(8.))
        .gap(px(10.))
        .rounded(size::RADIUS)
        .cursor_pointer()
        .when(active, |row| row.bg(tokens.selected))
        .when(!active, |row| row.hover(|style| style.bg(tokens.muted)))
}

fn section(text: SharedString, tokens: &Tokens) -> impl IntoElement {
    div()
        .pt(px(12.))
        .pb(px(4.))
        .px(px(8.))
        .text_size(px(11.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(tokens.muted_foreground)
        .child(text)
}

fn icon_of(name: IconName, color: Hsla) -> Icon {
    Icon::empty()
        .path(name.path())
        .text_color(color)
        .size(px(16.))
}

fn count_text(count: usize, tokens: &Tokens) -> impl IntoElement {
    div()
        .text_size(size::META)
        .text_color(tokens.muted_foreground)
        .child(count.to_string())
}

fn badge(count: usize, tokens: &Tokens) -> impl IntoElement {
    div()
        .flex_shrink_0()
        .min_w(px(18.))
        .h(px(18.))
        .px(px(5.))
        .rounded_full()
        .bg(tokens.accent)
        .text_color(tokens.accent_foreground)
        .text_size(px(11.))
        .font_weight(FontWeight::SEMIBOLD)
        .flex()
        .items_center()
        .justify_center()
        .child(if count > 99 {
            "99+".to_string()
        } else {
            count.to_string()
        })
}

fn dot(color: Hsla) -> impl IntoElement {
    div()
        .absolute()
        .top(px(2.))
        .right(px(2.))
        .size(px(8.))
        .rounded_full()
        .bg(color)
}

fn shortcut(key: &str) -> String {
    if cfg!(target_os = "macos") {
        format!("⌘{key}")
    } else {
        format!("Ctrl+{key}")
    }
}

fn avatar(name: &str, kind: ChatKind, tokens: &Tokens) -> impl IntoElement {
    // The core gives degrees; gpui wants a turn.
    let hue = chirpy_core::util::hue(name) / 360.;
    let background = gpui::hsla(hue, 0.35, if tokens.dark { 0.28 } else { 0.86 }, 1.);
    div()
        .size(px(40.))
        .flex_shrink_0()
        .rounded_full()
        .bg(background)
        .flex()
        .items_center()
        .justify_center()
        .text_size(size::META)
        .font_weight(FontWeight::SEMIBOLD)
        .map(|avatar| match kind {
            ChatKind::Group => avatar.child(icon_of(IconName::Users, tokens.foreground)),
            _ => avatar.child(chirpy_core::util::initials(name)),
        })
}

fn account_avatar(
    name: &str,
    tint: Hsla,
    status: Option<&LinkStatus>,
    tokens: &Tokens,
) -> impl IntoElement {
    let status_color = match status {
        Some(LinkStatus::Connected) => Some(tokens.accent),
        Some(LinkStatus::Connecting | LinkStatus::Disconnected { .. } | LinkStatus::Starting) => {
            Some(tokens.warning)
        }
        _ => None,
    };
    div()
        .relative()
        .size(px(32.))
        .flex_shrink_0()
        .rounded_full()
        .border_2()
        .border_color(tint)
        .bg(tokens.muted)
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(11.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(chirpy_core::util::initials(name))
        .when_some(status_color, |avatar, color| {
            avatar.child(
                div()
                    .absolute()
                    .bottom(px(-2.))
                    .right(px(-2.))
                    .size(px(10.))
                    .rounded_full()
                    .border_2()
                    .border_color(tokens.panel)
                    .bg(color),
            )
        })
}

fn account_chip(name: String, tint: Hsla, tokens: &Tokens) -> impl IntoElement {
    h_flex()
        .flex_shrink_0()
        .gap(px(4.))
        .px(px(6.))
        .h(px(18.))
        .rounded_full()
        .border_1()
        .border_color(tokens.border)
        .text_size(px(11.))
        .text_color(tokens.muted_foreground)
        .child(div().size(px(6.)).rounded_full().bg(tint))
        .child(name)
}

/// `#rrggbb` as a colour.
fn hex(value: &str) -> Option<Hsla> {
    let digits = value.strip_prefix('#')?;
    let number = u32::from_str_radix(digits, 16).ok()?;
    (digits.len() == 6).then(|| gpui::rgb(number).into())
}

/// Wakes the window's task when any account has events.
pub struct ChannelWake(pub async_channel::Sender<()>);

impl chirpy_core::Notify for ChannelWake {
    fn wake(&self) {
        let _ = self.0.try_send(());
    }
}

/// Builds the shell and starts pumping its accounts' events.
pub fn open(
    manager: AccountManager<Clients>,
    wakes: async_channel::Receiver<()>,
    prefs_file: PathBuf,
    window: &mut Window,
    cx: &mut App,
) -> Entity<Shell> {
    let shell = cx.new(|cx| Shell::new(manager, prefs_file, window, cx));
    shell.update(cx, |shell, cx| {
        shell.manager.start();
        shell.pump(cx);
        cx.spawn(async move |this, cx| {
            while wakes.recv().await.is_ok() {
                if this.update(cx, |shell, cx| shell.pump(cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
    });
    shell
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn label_colours_parse_and_bad_ones_do_not() {
        assert!(hex("#22c55e").is_some());
        assert!(hex("22c55e").is_none());
        assert!(hex("#22c").is_none());
        assert!(hex("#zzzzzz").is_none());
    }
}
