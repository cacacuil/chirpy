//! Settings: appearance, the linked numbers, and how the window behaves
//! across them.
//!
//! Each number's row renames it, recolours it, turns its notifications and
//! read receipts on or off, shows its link and its phone, and unlinks it
//! after a confirmation. Rows are dragged to reorder the numbers, which is
//! also their order in the sidebar and their Ctrl+1–9 keys.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    Anchor, AnyElement, AppContext as _, ClickEvent, Context, Entity, FontWeight,
    InteractiveElement, IntoElement, ParentElement, Render, SharedString,
    StatefulInteractiveElement, Styled, Subscription, Window, div,
};
use gpui_component::Disableable as _;
use gpui_component::button::Button;
use gpui_component::input::{Input, InputEvent, InputState};
use gpui_component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_component::switch::Switch;
use gpui_component::{h_flex, v_flex};
use gpui_kit_assets::IconName;

use chirpy_core::accounts::{Profile, Tint};
use chirpy_core::i18n;
use chirpy_core::model::AccountId;
use chirpy_core::store::PhoneAway;

use crate::prefs::OnNewMessage;
use crate::scale::px;
use crate::shell::{Overlay, ResetZoom, Shell, ZoomIn, ZoomOut};
use crate::theme::{Appearance, Tokens, size};
use crate::widgets::{
    Look, Reachable as _, account_avatar, button, icon_of, link_status, row_frame, translated,
};

/// A number's label field in settings, kept while settings is open.
pub struct LabelField {
    account: AccountId,
    input: Entity<InputState>,
    _subscription: Subscription,
}

/// The proxy field in settings, kept while the window lives.
pub struct ProxyField {
    input: Entity<InputState>,
    _subscription: Subscription,
}

/// A number being dragged to a new place.
#[derive(Clone)]
pub struct DraggedNumber {
    account: AccountId,
    name: SharedString,
    tokens: Tokens,
}

impl Render for DraggedNumber {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .px(px(12.))
            .py(px(6.))
            .rounded(size::radius())
            .bg(self.tokens.panel)
            .border_1()
            .border_color(self.tokens.border)
            .shadow_md()
            .text_color(self.tokens.foreground)
            .child(self.name.clone())
    }
}

impl Shell {
    /// Makes a label field for every number that lacks one, and drops the
    /// fields of numbers that are gone.
    pub(crate) fn prepare_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.proxy_field.is_none() {
            let input = cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder("socks5h://127.0.0.1:9050")
                    .default_value(self.prefs.proxy.clone())
            });
            let subscription = cx.subscribe_in(&input, window, |this, state, event, _, cx| {
                if matches!(event, InputEvent::Blur | InputEvent::PressEnter { .. }) {
                    let value = state.read(cx).value();
                    this.set_proxy(value.trim(), cx);
                }
            });
            self.proxy_field = Some(ProxyField {
                input,
                _subscription: subscription,
            });
        }
        if self.settings_search.is_none() {
            let hint = translated(self.locale, "Search settings");
            let input = cx.new(|cx| InputState::new(window, cx).placeholder(hint));
            let subscription = cx.subscribe(&input, |_, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            });
            self.settings_search = Some(SearchField {
                input,
                _subscription: subscription,
            });
        }
        self.prepare_labels(window, cx);
        self.prepare_quick_replies(window, cx);
        let order = self.manager.roster().order();
        self.label_fields
            .retain(|field| order.contains(&field.account));
        for profile in self.manager.roster().accounts.clone() {
            if self
                .label_fields
                .iter()
                .any(|field| field.account == profile.id)
            {
                continue;
            }
            let label = profile.label.clone();
            // An empty label names the number by its WhatsApp name.
            let placeholder = self
                .whatsapp_name(&profile.id)
                .map_or_else(|| translated(self.locale, "Label"), SharedString::from);
            let input = cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(placeholder)
                    .default_value(label)
            });
            let account = profile.id.clone();
            let subscription = cx.subscribe_in(&input, window, move |this, state, event, _, cx| {
                if matches!(event, InputEvent::Change) {
                    let value = state.read(cx).value();
                    this.manager.set_label(&account, value.trim());
                    cx.notify();
                }
            });
            self.label_fields.push(LabelField {
                account: profile.id,
                input,
                _subscription: subscription,
            });
        }
    }

    /// The settings window: the pages on the left, under a search field and
    /// the number's own profile, and the chosen page on the right.
    pub(crate) fn settings_panel(&self, tokens: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let page = self.settings_page;
        let (title, _) = page.words(self.locale);
        h_flex()
            .size_full()
            .items_start()
            .child(self.settings_nav(tokens, cx))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .child(
                        div()
                            .flex_shrink_0()
                            .px(px(28.))
                            .h(px(64.))
                            .flex()
                            .items_center()
                            .border_b_1()
                            .border_color(tokens.border)
                            .text_size(size::title())
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(title),
                    )
                    .child(
                        div()
                            .id(SharedString::from(format!("settings-page-{page:?}")))
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .child(
                                v_flex()
                                    .max_w(px(680.))
                                    .px(px(28.))
                                    .pt(px(20.))
                                    .pb(px(32.))
                                    .gap(px(14.))
                                    .children(self.settings_page_body(page, tokens, cx)),
                            ),
                    ),
            )
            .into_any_element()
    }

    /// The left column: the title, the search field, the profile of the
    /// number being set up, and the pages that match the search.
    fn settings_nav(&self, tokens: &Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        let query = self
            .settings_search
            .as_ref()
            .map(|field| field.input.read(cx).value().trim().to_lowercase())
            .unwrap_or_default();
        let matches = |words: &(SharedString, SharedString)| {
            query.is_empty()
                || words.0.to_lowercase().contains(&query)
                || words.1.to_lowercase().contains(&query)
        };
        let profile = self
            .settings_number()
            .filter(|_| matches(&Page::Profile.words(self.locale)))
            .map(|account| self.settings_profile_item(&account, tokens, cx));
        let pages: Vec<_> = Page::LISTED
            .into_iter()
            .filter(|page| matches(&page.words(self.locale)))
            .collect();
        let empty = profile.is_none() && pages.is_empty();
        v_flex()
            // A small window keeps more of Settings for the page itself.
            .w(px(if self.fit.width < 1000. { 240. } else { 300. }))
            .h_full()
            .flex_shrink_0()
            .border_r_1()
            .border_color(tokens.border)
            .child(
                div()
                    .px(px(20.))
                    .h(px(64.))
                    .flex()
                    .items_center()
                    .flex_shrink_0()
                    .text_size(size::title())
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(translated(self.locale, "Settings")),
            )
            .when_some(self.settings_search.as_ref(), |nav, field| {
                nav.child(
                    div().px(px(16.)).pt(px(12.)).pb(px(8.)).child(
                        Input::new(&field.input)
                            .cleanable(true)
                            .prefix(icon_of(IconName::Search, tokens.muted_foreground)),
                    ),
                )
            })
            .child(
                v_flex()
                    .id("settings-nav")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px(px(8.))
                    .pb(px(12.))
                    .gap(px(2.))
                    .when_some(profile, |nav, profile| {
                        nav.child(profile)
                            .child(div().mx(px(12.)).my(px(6.)).h(px(1.)).bg(tokens.border))
                    })
                    .children(pages.into_iter().map(|page| {
                        let words = page.words(self.locale);
                        nav_item(page, page.icon(), words, page == self.settings_page, tokens)
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.settings_page = page;
                                cx.notify();
                            }))
                    }))
                    .when(empty, |nav| {
                        nav.child(
                            div()
                                .px(px(12.))
                                .py(px(16.))
                                .text_color(tokens.muted_foreground)
                                .child(translated(self.locale, "No settings match.")),
                        )
                    }),
            )
    }

    /// The number's own picture and name at the top of the pages, which
    /// opens its profile.
    fn settings_profile_item(
        &self,
        account: &AccountId,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let store = self.manager.store();
        let me = store
            .account(account)
            .and_then(|state| state.me.clone())
            .unwrap_or_default();
        let name = store
            .account(account)
            .and_then(|state| state.name.clone())
            .filter(|name| !name.is_empty())
            .or_else(|| {
                self.manager
                    .roster()
                    .accounts
                    .iter()
                    .find(|profile| &profile.id == account)
                    .map(|profile| self.account_name(profile))
            })
            .unwrap_or_default();
        let picture = self
            .profile_picture(account, &me, false)
            .or_else(|| self.profile_picture(account, &me, true));
        let (_, about) = Page::Profile.words(self.locale);
        h_flex()
            .id("settings-profile")
            .gap(px(14.))
            .px(px(12.))
            .py(px(10.))
            .rounded(px(8.))
            .cursor_pointer()
            .when(self.settings_page == Page::Profile, |row| {
                row.bg(tokens.selected)
            })
            .hover(|row| row.bg(tokens.muted))
            .child(crate::widgets::avatar_sized(
                picture,
                &name,
                chirpy_core::model::ChatKind::Direct,
                56.,
                tokens,
            ))
            .child(
                v_flex()
                    .min_w_0()
                    .child(
                        div()
                            .truncate()
                            .text_size(px(16.))
                            .font_weight(FontWeight::MEDIUM)
                            .child(name),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(size::meta())
                            .text_color(tokens.muted_foreground)
                            .child(about),
                    ),
            )
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                this.settings_page = Page::Profile;
                cx.notify();
            }))
            .into_any_element()
    }

    /// What the chosen page holds.
    fn settings_page_body(
        &self,
        page: Page,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let locale = self.locale;
        let note = |text: SharedString| {
            div()
                .text_size(size::meta())
                .text_color(tokens.muted_foreground)
                .child(text)
                .into_any_element()
        };
        let section = |text: SharedString| heading(text, tokens).into_any_element();
        let number = self.settings_number();
        let picker = self.number_picker(tokens, cx);
        match page {
            Page::Profile => match number {
                Some(account) => picker
                    .into_iter()
                    .chain([self.profile_section(&account, tokens, cx)])
                    .collect(),
                None => vec![note(translated(
                    locale,
                    "Link a number to set up its profile.",
                ))],
            },
            Page::General => vec![
                self.language_row(tokens, cx).into_any_element(),
                self.zoom_row(tokens, cx).into_any_element(),
                divider(tokens),
                section(translated(locale, "Behaviour")),
                self.behaviour(tokens, cx).into_any_element(),
                divider(tokens),
                section(translated(locale, "Network")),
                self.proxy_settings(tokens).into_any_element(),
            ],
            Page::Numbers => {
                let mut body = vec![
                    h_flex()
                        .child(
                            div()
                                .flex_1()
                                .child(heading(translated(locale, "Linked numbers"), tokens)),
                        )
                        .child(
                            button(
                                "settings-link",
                                translated(locale, "Link a number"),
                                Look::Plain,
                                tokens,
                            )
                            .on_click(cx.listener(
                                |this, _: &ClickEvent, window, cx| this.start_linking(window, cx),
                            )),
                        )
                        .into_any_element(),
                ];
                body.extend(
                    self.manager
                        .roster()
                        .accounts
                        .iter()
                        .map(|profile| self.number_row(profile, tokens, cx)),
                );
                if self.manager.roster().accounts.len() > 1 {
                    body.push(note(translated(
                        locale,
                        "Drag a number to change its place in the sidebar.",
                    )));
                }
                body
            }
            Page::Privacy => {
                let mut body: Vec<AnyElement> = picker.into_iter().collect();
                if let Some(account) = &number {
                    body.push(self.privacy_section(account, tokens, cx));
                    body.push(divider(tokens));
                    body.push(self.blocked_section(account, tokens, cx));
                    body.push(divider(tokens));
                }
                body.push(section(translated(locale, "App lock")));
                body.push(self.lock_settings(tokens, cx));
                body
            }
            Page::Chats => {
                let mut body = vec![
                    section(translated(locale, "Appearance")),
                    self.appearance_choices(tokens, cx).into_any_element(),
                    self.theme_choices(tokens, cx).into_any_element(),
                    divider(tokens),
                    self.wallpaper_choices(tokens, cx).into_any_element(),
                    divider(tokens),
                    section(translated(locale, "Archive and history")),
                    Switch::new("keep-chats-archived")
                        .checked(self.prefs.keep_chats_archived)
                        .label(translated(locale, "Keep chats archived"))
                        .on_click(cx.listener(|this, checked: &bool, _, cx| {
                            this.prefs.keep_chats_archived = *checked;
                            this.manager.set_keep_chats_archived(*checked);
                            this.save_prefs();
                            cx.notify();
                        }))
                        .into_any_element(),
                    note(translated(
                        locale,
                        "When off, a new message brings an archived chat back to the list. Your phone's own setting wins once it has synced.",
                    )),
                    Switch::new("history-prefetch")
                        .checked(self.prefs.history_prefetch)
                        .label(translated(locale, "Fetch older history"))
                        .on_click(cx.listener(|this, checked: &bool, _, cx| {
                            this.prefs.history_prefetch = *checked;
                            this.save_prefs();
                            cx.notify();
                        }))
                        .into_any_element(),
                    note(translated(
                        locale,
                        "Asks your phone in the background for older messages in the open, pinned and ten most recent chats.",
                    )),
                ];
                if let Some(account) = &number {
                    body.push(divider(tokens));
                    body.extend(picker);
                    body.push(
                        self.wallpaper_image_section(account, tokens, cx)
                            .into_any_element(),
                    );
                }
                body
            }
            Page::Notifications => vec![
                Switch::new("notification-content")
                    .checked(self.prefs.notification_content)
                    .label(translated(
                        locale,
                        "Show who wrote and what in notifications",
                    ))
                    .on_click(cx.listener(|this, checked: &bool, _, cx| {
                        this.prefs.notification_content = *checked;
                        this.save_prefs();
                        cx.notify();
                    }))
                    .into_any_element(),
                divider(tokens),
                self.sound_settings(tokens, cx),
            ],
            Page::Calls => vec![
                Switch::new("group-calls")
                    .checked(self.prefs.group_calls)
                    .label(translated(locale, "Group calls (experimental)"))
                    .on_click(cx.listener(|this, checked: &bool, _, cx| {
                        this.prefs.group_calls = *checked;
                        chirpy_core::calls::set_group_calls(*checked);
                        this.save_prefs();
                        cx.notify();
                    }))
                    .into_any_element(),
                note(translated(
                    locale,
                    "Group video can freeze every few seconds. Off, a group's calls ring on your phone only.",
                )),
            ],
            Page::Storage => vec![
                self.download_folder_row(tokens, cx).into_any_element(),
                divider(tokens),
                self.storage_settings(tokens, cx),
            ],
            Page::Business => match number {
                Some(account) => picker
                    .into_iter()
                    .chain([
                        self.business_section(&account, tokens, cx),
                        divider(tokens),
                        self.quick_replies_section(&account, tokens, cx),
                        divider(tokens),
                        self.labels_section(&account, tokens, cx),
                    ])
                    .collect(),
                None => vec![note(translated(
                    locale,
                    "Link a number to keep quick replies and labels.",
                ))],
            },
            Page::Help => vec![
                section(translated(locale, "Updates")),
                self.update_settings(tokens, cx).into_any_element(),
                divider(tokens),
                section(translated(locale, "Troubleshooting")),
                self.log_row(tokens, cx).into_any_element(),
                divider(tokens),
                note(translated(
                    locale,
                    "Chirpy is an unofficial client for WhatsApp accounts. It is not affiliated with Meta.",
                )),
                h_flex()
                    .gap(px(12.))
                    .items_center()
                    .child(
                        div()
                            .flex_1()
                            .text_size(size::meta())
                            .text_color(tokens.muted_foreground)
                            .child(crate::about::version_line()),
                    )
                    .child(
                        button(
                            "settings-about",
                            translated(locale, "About Chirpy"),
                            Look::Plain,
                            tokens,
                        )
                        .on_click(cx.listener(
                            |this, _: &ClickEvent, _, cx| {
                                this.overlay = Some(Overlay::About);
                                cx.notify();
                            },
                        )),
                    )
                    .into_any_element(),
            ],
        }
    }

    /// Where downloads go, for every number.
    fn download_folder_row(&self, tokens: &Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        let custom = self.prefs.download_folder.clone();
        let open = custom.clone();
        h_flex()
            .gap(px(8.))
            .child(translated(self.locale, "Downloads"))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(size::meta())
                    .text_color(tokens.muted_foreground)
                    .child(match &custom {
                        Some(folder) => folder.display().to_string(),
                        None => translated(self.locale, "Media cache").to_string(),
                    }),
            )
            .when_some(open, |row, folder| {
                row.child(
                    button(
                        "downloads-open",
                        translated(self.locale, "Open folder"),
                        Look::Plain,
                        tokens,
                    )
                    .on_click(cx.listener(
                        move |this, _: &ClickEvent, _, cx| {
                            if let Err(error) =
                                chirpy_core::opener::open_or_reveal(this.locale, &folder)
                            {
                                this.toast(error, cx);
                            }
                        },
                    )),
                )
                .child(
                    button(
                        "downloads-default",
                        translated(self.locale, "Use default"),
                        Look::Plain,
                        tokens,
                    )
                    .on_click(
                        cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.set_download_folder(None, cx)
                        }),
                    ),
                )
            })
            .child(
                button(
                    "downloads-change",
                    translated(self.locale, "Change…"),
                    Look::Plain,
                    tokens,
                )
                .on_click(cx.listener(|this, _: &ClickEvent, _, _| {
                    // Any number's backend shows the folder dialog.
                    if let Some(account) = this.manager.roster().order().first() {
                        this.manager
                            .send(account, chirpy_core::backend::Command::PickDownloadFolder);
                    }
                })),
            )
    }

    /// The proxy for WhatsApp, media and updates.
    fn proxy_settings(&self, tokens: &Tokens) -> impl IntoElement {
        let environment = self
            .prefs
            .proxy
            .is_empty()
            .then(chirpy_core::proxy::for_whatsapp)
            .flatten();
        let description = match environment {
            Some(proxy) => i18n::fill(
                &translated(self.locale, "Using {proxy} from the environment."),
                &[("proxy", &proxy.redacted())],
            ),
            None => translated(
                self.locale,
                "For WhatsApp, media, and updates. Empty uses ALL_PROXY or HTTPS_PROXY.",
            )
            .to_string(),
        };
        v_flex()
            .gap(px(6.))
            .child(translated(self.locale, "Proxy"))
            .children(
                self.proxy_field
                    .as_ref()
                    .map(|field| Input::new(&field.input)),
            )
            .child(
                div()
                    .text_size(size::meta())
                    .text_color(tokens.muted_foreground)
                    .child(description),
            )
    }

    /// Sends downloads to `folder` (or back to each number's cache).
    pub(crate) fn set_download_folder(
        &mut self,
        folder: Option<std::path::PathBuf>,
        cx: &mut Context<Self>,
    ) {
        self.prefs.download_folder = folder.clone();
        self.save_prefs();
        self.manager.set_download_folder(folder);
        cx.notify();
    }

    /// Uses `value` as the proxy, once it reads as one; the numbers
    /// reconnect through it. A value that does not is told and not kept.
    fn set_proxy(&mut self, value: &str, cx: &mut Context<Self>) {
        if value == self.prefs.proxy {
            return;
        }
        if !value.is_empty()
            && let Err(error) = chirpy_core::proxy::Proxy::parse(value)
        {
            self.toast(error, cx);
            return;
        }
        self.prefs.proxy = value.to_owned();
        self.save_prefs();
        chirpy_core::proxy::configure(value);
        self.manager.set_proxy(value);
        cx.notify();
    }

    /// The opt-in update check, and what it found.
    fn update_settings(&self, tokens: &Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .gap(px(8.))
            .child(
                Switch::new("check-for-updates")
                    .checked(self.prefs.check_for_updates)
                    .label(translated(self.locale, "Check for updates"))
                    .on_click(cx.listener(|this, checked: &bool, _, cx| {
                        this.set_check_for_updates(*checked, cx)
                    })),
            )
            .child(
                div()
                    .text_size(size::meta())
                    .text_color(tokens.muted_foreground)
                    .child(translated(
                        self.locale,
                        "Asks GitHub once a day, sending only the Chirpy version.",
                    )),
            )
            .children(self.update_panel(tokens, cx))
    }

    /// The log a bug report attaches, with a button that opens it. Private
    /// data is kept out of it (`ff-log`'s redaction and the protocol summary).
    fn log_row(&self, tokens: &Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        h_flex()
            .gap(px(8.))
            .child(translated(self.locale, "Log"))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(size::meta())
                    .text_color(tokens.muted_foreground)
                    .child(self.log_file.display().to_string()),
            )
            .child(
                button(
                    "settings-open-log",
                    translated(self.locale, "Open"),
                    Look::Plain,
                    tokens,
                )
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    if let Err(error) =
                        chirpy_core::opener::open_or_reveal(this.locale, &this.log_file)
                    {
                        this.toast(error, cx);
                    }
                })),
            )
    }

    /// The custom palettes: the Omarchy desktop's first, then the shared
    /// presets and the person's own files, with what went wrong listing them.
    fn theme_choices(&self, tokens: &Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        use ff_theme::{Problem, Status};
        let selected = self.prefs.custom_theme.as_deref();
        let detail = match self.themes.status(selected) {
            Some(Status::Loading) => Some(translated(self.locale, "Loading local themes…")),
            Some(Status::SelectedUnavailable) => Some(translated(
                self.locale,
                "The selected theme is unavailable. Keeping the last usable appearance. See the log for details.",
            )),
            Some(Status::Problem(Problem::Unreadable)) => Some(translated(
                self.locale,
                "The themes folder could not be read. See the log for details.",
            )),
            Some(Status::Problem(Problem::TooManyEntries)) => Some(translated(
                self.locale,
                "The themes folder has more than 512 entries. Keep fewer files there to list the custom palettes.",
            )),
            Some(Status::Problem(Problem::TooManyThemes)) => Some(translated(
                self.locale,
                "Only 128 custom palettes can be listed. Keep fewer JSON files in the themes folder to see the rest.",
            )),
            Some(Status::Problem(Problem::OmarchyUnreadable)) => Some(translated(
                self.locale,
                "The Omarchy palette could not be loaded. Keeping the last usable appearance. See the log for details.",
            )),
            Some(Status::Problem(_)) => Some(translated(
                self.locale,
                "Custom themes could not be loaded. Run chirpy reload-themes to try again.",
            )),
            None if self.themes.follows_omarchy() => Some(translated(
                self.locale,
                "Follow system uses your Omarchy colours.",
            )),
            None => None,
        };
        let names: Vec<(String, String)> = self
            .themes
            .picker_themes()
            .map(|theme| {
                (
                    theme.filename.clone(),
                    ff_theme::display_name(&theme.filename).to_owned(),
                )
            })
            .collect();
        v_flex()
            .gap(px(8.))
            .when(!names.is_empty(), |column| {
                column.child(
                    h_flex()
                        .gap(px(8.))
                        .flex_wrap()
                        .children(names.into_iter().map(|(filename, name)| {
                            let active = selected == Some(filename.as_str());
                            row_frame(
                                SharedString::from(format!("theme-{filename}")),
                                active,
                                tokens,
                            )
                            .border_1()
                            .border_color(tokens.border)
                            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                this.set_custom_theme(&filename, window, cx);
                                cx.notify();
                            }))
                            .child(name)
                        })),
                )
            })
            .when_some(detail, |column, detail| {
                column.child(
                    div()
                        .text_size(size::meta())
                        .text_color(tokens.muted_foreground)
                        .child(detail),
                )
            })
            .child(
                h_flex().child(
                    button(
                        "themes-folder",
                        translated(self.locale, "Open themes folder"),
                        Look::Plain,
                        tokens,
                    )
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        let folder = crate::themes::folder(&this.prefs_dir());
                        let opened = std::fs::create_dir_all(&folder)
                            .map_err(|error| error.to_string())
                            .and_then(|()| {
                                chirpy_core::opener::open_or_reveal(this.locale, &folder)
                            });
                        if let Err(error) = opened {
                            this.toast(error, cx);
                        }
                    })),
                ),
            )
    }

    /// The interface language: the system's, or one of the shipped catalogs,
    /// each named in its own language. It applies at once.
    fn language_row(&self, _tokens: &Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        let locale = self.locale;
        let chosen = self.prefs.interface_language;
        let current = match chosen {
            Some(choice) => SharedString::from(choice.label()),
            None => translated(locale, "System"),
        };
        let shell = cx.entity().downgrade();
        h_flex()
            .gap(px(8.))
            .child(
                div()
                    .flex_1()
                    .font_weight(FontWeight::MEDIUM)
                    .child(translated(locale, "Language")),
            )
            .child(
                Button::new("interface-language")
                    .outline()
                    .label(current)
                    .icon(IconName::ChevronDown)
                    .accessibility_label(translated(locale, "Language"))
                    .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, _| {
                        let choices = std::iter::once((None, translated(locale, "System")))
                            .chain(
                                i18n::Locale::ALL
                                    .into_iter()
                                    .map(|one| (Some(one), SharedString::from(one.label()))),
                            );
                        choices.fold(
                            menu.scrollable(true).max_h(px(360.)),
                            |menu, (choice, label)| {
                                let shell = shell.clone();
                                menu.item(PopupMenuItem::new(label).checked(chosen == choice).on_click(
                                    move |_: &ClickEvent, window: &mut Window, cx: &mut gpui::App| {
                                        let _ = shell.update(cx, |shell, cx| {
                                            shell.set_interface_language(choice, window, cx);
                                        });
                                    },
                                ))
                            },
                        )
                    }),
            )
    }

    /// The interface zoom: smaller and larger buttons around the level, and
    /// a reset. The keyboard does the same anywhere.
    fn zoom_row(&self, tokens: &Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        let locale = self.locale;
        let zoom = self.prefs.zoom;
        let step =
            |id: &'static str, icon: IconName, label: SharedString, delta: i32, enabled: bool| {
                Button::new(id)
                    .outline()
                    .icon(icon)
                    .disabled(!enabled)
                    .tooltip(label.clone())
                    .accessibility_label(label)
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.zoom_to(crate::scale::stepped(this.prefs.zoom, delta), window, cx)
                    }))
            };
        v_flex()
            .gap(px(4.))
            .child(
                h_flex()
                    .gap(px(8.))
                    .child(
                        div()
                            .flex_1()
                            .font_weight(FontWeight::MEDIUM)
                            .child(translated(locale, "Zoom")),
                    )
                    .child(step(
                        "zoom-out",
                        IconName::Minus,
                        translated(locale, "Smaller"),
                        -1,
                        zoom > crate::scale::MIN,
                    ))
                    .child(
                        div()
                            .min_w(px(48.))
                            .flex()
                            .justify_center()
                            .child(zoom_label(zoom)),
                    )
                    .child(step(
                        "zoom-in",
                        IconName::Plus,
                        translated(locale, "Larger"),
                        1,
                        zoom < crate::scale::MAX,
                    ))
                    .child(
                        button(
                            "zoom-reset",
                            translated(locale, "Reset zoom"),
                            Look::Plain,
                            tokens,
                        )
                        .on_click(cx.listener(
                            |this, _: &ClickEvent, window, cx| this.zoom_to(1., window, cx),
                        )),
                    ),
            )
            .when(!cfg!(target_os = "macos"), |column| {
                column.child(
                    div()
                        .text_size(size::meta())
                        .text_color(tokens.muted_foreground)
                        .child(translated(
                            locale,
                            "Ctrl+Plus and Ctrl+Minus work anywhere, and Ctrl+0 resets it.",
                        )),
                )
            })
    }

    pub(crate) fn zoom_in(&mut self, _: &ZoomIn, window: &mut Window, cx: &mut Context<Self>) {
        self.zoom_to(crate::scale::stepped(self.prefs.zoom, 1), window, cx);
    }

    pub(crate) fn zoom_out(&mut self, _: &ZoomOut, window: &mut Window, cx: &mut Context<Self>) {
        self.zoom_to(crate::scale::stepped(self.prefs.zoom, -1), window, cx);
    }

    pub(crate) fn reset_zoom(
        &mut self,
        _: &ResetZoom,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.zoom_to(1., window, cx);
    }

    /// Zooms to `zoom` (kept inside its limits), remembers it and draws
    /// everything again at the new size.
    pub(crate) fn zoom_to(&mut self, zoom: f32, window: &mut Window, cx: &mut Context<Self>) {
        let zoom = crate::scale::clamp(zoom);
        if zoom == self.prefs.zoom {
            return;
        }
        self.prefs.zoom = zoom;
        self.save_prefs();
        crate::scale::set(zoom);
        window.set_rem_size(crate::scale::rem());
        // The theme holds the body size and the corner radius.
        self.apply_theme(window, cx);
        // Rows and bubbles are measured again at the new size.
        self.rows.remeasure();
        if let Some(thread) = &self.thread {
            thread.list.remeasure();
        }
        window.refresh();
        cx.notify();
    }

    /// Chooses the interface language (`None` follows the system's) and
    /// says everything in it from the next frame: the window, the tray's
    /// menu, the macOS menu bar and every number's own words.
    pub(crate) fn set_interface_language(
        &mut self,
        choice: Option<i18n::Locale>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.prefs.interface_language = choice;
        self.save_prefs();
        self.apply_locale(i18n::resolve(choice), window, cx);
    }

    fn apply_locale(&mut self, locale: i18n::Locale, window: &mut Window, cx: &mut Context<Self>) {
        self.locale = locale;
        self.manager.set_locale(locale);
        self.outside.relabel(locale);
        if cfg!(target_os = "macos") {
            crate::system::set_menus(locale, cx);
        }
        // Rows and bubbles measured in the old words are measured again.
        self.rows.remeasure();
        if let Some(thread) = &self.thread {
            thread.list.remeasure();
        }
        window.refresh();
        cx.notify();
    }

    fn appearance_choices(&self, tokens: &Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        h_flex().gap(px(8.)).children(
            [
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
            ]
            .map(|(appearance, icon, name)| {
                let active =
                    self.prefs.custom_theme.is_none() && self.prefs.appearance == appearance;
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
                .child(name)
            }),
        )
    }

    fn number_row(&self, profile: &Profile, tokens: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let store = self.manager.store();
        let state = store.account(&profile.id);
        let name = self.account_name(profile);
        let account = profile.id.clone();
        let number = state
            .and_then(|state| state.me.as_deref())
            .map(|me| chirpy_core::util::phone(me.split('@').next().unwrap_or_default()));
        let mut facts = vec![link_status(self.locale, state.map(|state| &state.link)).to_string()];
        if let Some(number) = number {
            facts.insert(0, number);
        }
        if let Some(seen) = state.and_then(|state| state.phone_seen) {
            facts.push(i18n::fill(
                &translated(self.locale, "phone seen {when}"),
                &[("when", &chirpy_core::util::chat_stamp(self.locale, seen))],
            ));
        }
        if let Some(bytes) = self.manager.archive_size(&profile.id) {
            facts.push(chirpy_core::util::bytes(bytes));
        }
        let away = store.phone_away(&profile.id, chirpy_core::util::now());
        let field = self
            .label_fields
            .iter()
            .find(|field| field.account == profile.id);
        let dragged = DraggedNumber {
            account: account.clone(),
            name: name.clone().into(),
            tokens: *tokens,
        };
        let drop_on = account.clone();
        let (for_notify, for_receipts, for_hide, for_remove) = (
            account.clone(),
            account.clone(),
            account.clone(),
            account.clone(),
        );

        v_flex()
            .id(SharedString::from(format!("number-{}", account.as_str())))
            .gap(px(10.))
            .p(px(12.))
            .rounded(size::radius())
            .border_1()
            .border_color(tokens.border)
            .bg(tokens.background)
            .on_drag(dragged, |dragged, _, _, cx| cx.new(|_| dragged.clone()))
            .drag_over::<DraggedNumber>({
                let accent = tokens.accent;
                move |style, _, _, _| style.border_color(accent)
            })
            .on_drop(cx.listener(move |this, dragged: &DraggedNumber, _, cx| {
                this.drop_number(&dragged.account, &drop_on, cx)
            }))
            .child(
                h_flex()
                    .gap(px(10.))
                    .child(
                        div()
                            .cursor_grab()
                            .child(icon_of(IconName::GripVertical, tokens.muted_foreground)),
                    )
                    .child(account_avatar(
                        &name,
                        self.own_picture(&profile.id),
                        tokens.tint(profile.tint),
                        state.map(|state| &state.link),
                        tokens,
                    ))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(px(2.))
                            .map(|column| match field {
                                Some(field) => column.child(Input::new(&field.input)),
                                None => column.child(name.clone()),
                            })
                            .child(
                                div()
                                    .truncate()
                                    .text_size(size::meta())
                                    .text_color(tokens.muted_foreground)
                                    .child(facts.join(" · ")),
                            ),
                    )
                    .child(self.tint_choices(profile, tokens, cx)),
            )
            .when_some(warning(self.locale, away), |row, text| {
                row.child(
                    h_flex()
                        .gap(px(8.))
                        .text_size(size::meta())
                        .text_color(tokens.warning)
                        .child(icon_of(IconName::TriangleAlert, tokens.warning))
                        .child(div().flex_1().min_w_0().child(text)),
                )
            })
            .child(
                h_flex()
                    .gap(px(16.))
                    .child(
                        Switch::new(SharedString::from(format!("notify-{}", account.as_str())))
                            .checked(profile.notifications)
                            .label(translated(self.locale, "Notifications"))
                            .on_click(cx.listener(move |this, checked: &bool, _, cx| {
                                let checked = *checked;
                                this.manager
                                    .edit(&for_notify, |profile| profile.notifications = checked);
                                cx.notify();
                            })),
                    )
                    .child(
                        Switch::new(SharedString::from(format!("receipts-{}", account.as_str())))
                            .checked(profile.read_receipts)
                            .label(translated(self.locale, "Read receipts"))
                            .on_click(cx.listener(move |this, checked: &bool, _, cx| {
                                let checked = *checked;
                                this.manager
                                    .edit(&for_receipts, |profile| profile.read_receipts = checked);
                                cx.notify();
                            })),
                    )
                    .child(
                        Switch::new(SharedString::from(format!("hidden-{}", account.as_str())))
                            .checked(profile.hidden)
                            .label(translated(self.locale, "Hidden"))
                            .on_click(cx.listener(move |this, checked: &bool, _, cx| {
                                this.set_account_hidden(&for_hide, *checked, cx);
                            })),
                    )
                    .child(div().flex_1())
                    .child(
                        button(
                            SharedString::from(format!("unlink-{}", account.as_str())),
                            translated(self.locale, "Unlink…"),
                            Look::Danger,
                            tokens,
                        )
                        .on_click(cx.listener(
                            move |this, _: &ClickEvent, _, cx| {
                                this.overlay = Some(Overlay::Unlink(for_remove.clone()));
                                cx.notify();
                            },
                        )),
                    ),
            )
            .into_any_element()
    }

    fn tint_choices(
        &self,
        profile: &Profile,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        h_flex().gap(px(6.)).children(Tint::ALL.map(|tint| {
            let account = profile.id.clone();
            let chosen = profile.tint == tint;
            div()
                .id(SharedString::from(format!(
                    "tint-{}-{tint:?}",
                    profile.id.as_str()
                )))
                .size(px(20.))
                .rounded_full()
                .reachable_on(tokens.tint(tint), tokens)
                .cursor_pointer()
                .border_2()
                .border_color(if chosen {
                    tokens.foreground
                } else {
                    tokens.background
                })
                .bg(tokens.tint(tint))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.manager.set_tint(&account, tint);
                    cx.notify();
                }))
        }))
    }

    fn drop_number(&mut self, dragged: &AccountId, onto: &AccountId, cx: &mut Context<Self>) {
        let mut order = self.manager.roster().order();
        let Some(from) = order.iter().position(|id| id == dragged) else {
            return;
        };
        let Some(to) = order.iter().position(|id| id == onto) else {
            return;
        };
        let moved = order.remove(from);
        order.insert(to, moved);
        self.manager.reorder(&order);
        cx.notify();
    }

    fn behaviour(&self, tokens: &Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        let choices = h_flex().gap(px(8.)).children(
            [
                (
                    OnNewMessage::NotifyOnly,
                    translated(self.locale, "Notify only"),
                ),
                (
                    OnNewMessage::SwitchToNumber,
                    translated(self.locale, "Switch to that number"),
                ),
            ]
            .map(|(choice, name)| {
                row_frame(
                    SharedString::from(format!("on-new-{choice:?}")),
                    self.prefs.on_new_message == choice,
                    tokens,
                )
                .border_1()
                .border_color(tokens.border)
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.prefs.on_new_message = choice;
                    this.save_prefs();
                    cx.notify();
                }))
                .child(name)
            }),
        );
        v_flex()
            .gap(px(10.))
            .child(div().text_color(tokens.muted_foreground).child(translated(
                self.locale,
                "When a message arrives in a number that is not on screen",
            )))
            .child(choices)
            .child(
                Switch::new("lock-replies")
                    .checked(self.prefs.lock_replies)
                    .label(translated(
                        self.locale,
                        "Always reply from the number that owns the chat",
                    ))
                    .on_click(cx.listener(|this, checked: &bool, _, cx| {
                        this.prefs.lock_replies = *checked;
                        this.save_prefs();
                        cx.notify();
                    })),
            )
            // Only where this installation can start at login; the switch
            // shows what the platform has, and moves once it answered.
            .children(self.system.start_at_login.map(|on| {
                Switch::new("start-at-login")
                    .checked(on)
                    .label(translated(self.locale, "Start at login"))
                    .on_click(
                        cx.listener(|this, checked: &bool, _, _| this.set_start_at_login(*checked)),
                    )
            }))
            // macOS has no public way to pause other apps' media.
            .when(chirpy_core::media_pause::SUPPORTED, |panel| {
                panel
                    .child(
                        Switch::new("pause-other-media")
                            .checked(self.prefs.pause_other_media)
                            .label(translated(
                                self.locale,
                                "Pause other media while recording or playing",
                            ))
                            .on_click(cx.listener(|this, checked: &bool, _, cx| {
                                this.prefs.pause_other_media = *checked;
                                this.save_prefs();
                                this.hold_media();
                                cx.notify();
                            })),
                    )
                    .child(
                        div()
                            .text_size(size::meta())
                            .text_color(tokens.muted_foreground)
                            .child(translated(
                                self.locale,
                                "Music and videos in other apps resume afterwards.",
                            )),
                    )
            })
    }

    /// Asks before unlinking a number and deleting what it keeps here.
    pub(crate) fn unlink_panel(
        &self,
        account: &AccountId,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let name = self
            .manager
            .roster()
            .profile(account)
            .map(|profile| self.account_name(profile))
            .unwrap_or_default();
        let title = i18n::fill(
            &translated(self.locale, "Unlink {name}?"),
            &[("name", &name)],
        );
        let account = account.clone();
        v_flex()
            .gap(px(12.))
            .child(
                div()
                    .text_size(size::title())
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            )
            .child(translated(
                self.locale,
                "Chirpy logs this number out of WhatsApp here and deletes its chats, media and keys from this computer. The phone and your other devices keep everything.",
            ))
            .child(
                h_flex()
                    .gap(px(8.))
                    .justify_end()
                    .child(
                        button(
                            "unlink-cancel",
                            translated(self.locale, "Cancel"),
                            Look::Plain,
                            tokens,
                        )
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.overlay = Some(Overlay::Settings);
                            cx.notify();
                        })),
                    )
                    .child(
                        button(
                            "unlink-confirm",
                            translated(self.locale, "Unlink"),
                            Look::Danger,
                            tokens,
                        )
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.unlink(&account, cx)
                        })),
                    ),
            )
            .into_any_element()
    }
}

/// The zoom as a percentage, "125%".
fn zoom_label(zoom: f32) -> String {
    format!("{:.0}%", zoom * 100.)
}

/// The unlink warning for a phone away this long, if it is worth one.
fn warning(locale: i18n::Locale, away: PhoneAway) -> Option<String> {
    let PhoneAway::Days(days) = away else {
        return None;
    };
    let left = (chirpy_core::store::PHONE_UNLINK_DAYS - days).max(0);
    Some(i18n::fill(
        &i18n::ngettext(
            locale,
            "The phone has been away for {days} days. WhatsApp unlinks this number if it stays away {left} more day; open WhatsApp on the phone to keep it.",
            "The phone has been away for {days} days. WhatsApp unlinks this number if it stays away {left} more days; open WhatsApp on the phone to keep it.",
            left as u32,
        ),
        &[("days", &days.to_string()), ("left", &left.to_string())],
    ))
}

pub(crate) fn heading(text: SharedString, tokens: &Tokens) -> impl IntoElement {
    div()
        .text_size(size::meta())
        .font_weight(FontWeight::MEDIUM)
        .text_color(tokens.accent)
        .child(text)
}

/// A thin line between the sections of a settings page.
fn divider(tokens: &Tokens) -> AnyElement {
    crate::widgets::rule(tokens).my(px(4.)).into_any_element()
}

/// A page of the left column: its icon, its name and what it holds.
fn nav_item(
    page: Page,
    icon: IconName,
    (title, about): (SharedString, SharedString),
    chosen: bool,
    tokens: &Tokens,
) -> gpui::Stateful<gpui::Div> {
    h_flex()
        .id(SharedString::from(format!("settings-nav-{page:?}")))
        .gap(px(16.))
        .px(px(12.))
        .py(px(10.))
        .rounded(px(8.))
        .cursor_pointer()
        .when(chosen, |row| row.bg(tokens.selected))
        .hover(|row| row.bg(tokens.muted))
        .child(icon_of(icon, tokens.muted_foreground).size(px(20.)))
        .child(
            v_flex()
                .min_w_0()
                .child(div().truncate().child(title))
                .child(
                    div()
                        .truncate()
                        .text_size(size::meta())
                        .text_color(tokens.muted_foreground)
                        .child(about),
                ),
        )
}

/// A page of settings.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Page {
    /// The number's name, About and picture.
    Profile,
    /// Language, zoom, behaviour and the network.
    #[default]
    General,
    /// The linked numbers, their names, colours and order.
    Numbers,
    /// Who sees what, blocked contacts and the app lock.
    Privacy,
    /// Theme and wallpaper.
    Chats,
    /// Notification previews and sounds.
    Notifications,
    /// Group calls.
    Calls,
    /// The download folder and the space used.
    Storage,
    /// Quick replies and labels.
    Business,
    /// Updates, the log and the version.
    Help,
}

impl Page {
    /// The pages listed under the profile, in order.
    const LISTED: [Page; 9] = [
        Page::General,
        Page::Numbers,
        Page::Privacy,
        Page::Chats,
        Page::Notifications,
        Page::Calls,
        Page::Storage,
        Page::Business,
        Page::Help,
    ];

    fn icon(self) -> IconName {
        match self {
            Page::Profile => IconName::User,
            Page::General => IconName::Laptop,
            Page::Numbers => IconName::Smartphone,
            Page::Privacy => IconName::Lock,
            Page::Chats => IconName::MessageCircle,
            Page::Notifications => IconName::Bell,
            Page::Calls => IconName::Phone,
            Page::Storage => IconName::HardDrive,
            Page::Business => IconName::Briefcase,
            Page::Help => IconName::CircleQuestionMark,
        }
    }

    /// The page's name and a line on what it holds, which the search reads.
    fn words(self, locale: i18n::Locale) -> (SharedString, SharedString) {
        match self {
            Page::Profile => (
                translated(locale, "Profile"),
                translated(locale, "Name, about and profile photo"),
            ),
            Page::General => (
                translated(locale, "General"),
                translated(locale, "Language, zoom and network"),
            ),
            Page::Numbers => (
                translated(locale, "Linked numbers"),
                translated(locale, "Link, name and order your numbers"),
            ),
            Page::Privacy => (
                translated(locale, "Privacy"),
                translated(locale, "Blocked contacts, app lock"),
            ),
            Page::Chats => (
                translated(locale, "Chats"),
                translated(locale, "Theme, wallpaper and archive"),
            ),
            Page::Notifications => (
                translated(locale, "Notifications"),
                translated(locale, "Previews and sounds"),
            ),
            Page::Calls => (
                translated(locale, "Calls"),
                translated(locale, "Group calls"),
            ),
            Page::Storage => (
                translated(locale, "Storage"),
                translated(locale, "Downloads and space used"),
            ),
            Page::Business => (
                translated(locale, "Business tools"),
                translated(locale, "Profile, catalog, quick replies, labels"),
            ),
            Page::Help => (
                translated(locale, "Help and about"),
                translated(locale, "Updates, log and version"),
            ),
        }
    }
}

/// The search field above the pages, kept while settings is open.
pub struct SearchField {
    pub(crate) input: Entity<InputState>,
    _subscription: Subscription,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The picker offers a language for every catalog the app ships, and
    /// every one of them says "Language" in its own words.
    #[test]
    fn the_language_picker_offers_every_shipped_catalog() {
        let shipped = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/locales");
        let mut folders: Vec<String> = std::fs::read_dir(shipped)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        let mut offered: Vec<String> = i18n::Locale::ALL
            .iter()
            .map(|locale| locale.tag().to_owned())
            .collect();
        folders.sort();
        offered.sort();
        assert_eq!(offered, folders);
        for locale in i18n::Locale::ALL {
            let word = translated(locale, "Language");
            assert!(!word.is_empty() && !locale.label().is_empty());
            if locale != i18n::Locale::English {
                assert_ne!(word, "Language", "{locale:?} has no word for it");
            }
        }
    }

    #[test]
    fn the_zoom_reads_as_a_percentage() {
        assert_eq!(zoom_label(1.), "100%");
        assert_eq!(zoom_label(0.6), "60%");
        assert_eq!(zoom_label(1.25), "125%");
    }

    /// A choice made in one language is read back as that language, and
    /// following the system is the absence of a choice.
    #[test]
    fn a_stored_choice_wins_over_the_system() {
        assert_eq!(
            i18n::resolve(Some(i18n::Locale::Polish)),
            i18n::Locale::Polish
        );
        assert_eq!(i18n::resolve(None), i18n::detect());
    }
}
