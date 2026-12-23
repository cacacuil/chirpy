//! The command palette (⌘K): chats, people, messages, commands and numbers
//! from every linked number in one list, each result wearing the chip of
//! the number it belongs to, so it is always clear which number a chat or
//! a message is on before it opens.
//!
//! Chats, people, commands and numbers are matched here, ignoring case and
//! accents ([`rank`]); messages are searched in each number's own archive
//! (`Command::SearchMessages`, answered by `Event::SearchHits`), across every
//! number or only the one picked in the palette.

use std::collections::HashMap;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, AppContext as _, ClickEvent, Context, Entity, FontWeight, Hsla,
    InteractiveElement, IntoElement, KeyBinding, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, Window, actions, div,
};
use gpui_component::IndexPath;
use gpui_component::command::{Command as CommandList, CommandGroup, CommandItem, CommandState};
use gpui_component::{h_flex, v_flex};
use gpui_kit_assets::IconName;

use chirpy_core::backend::Command;
use chirpy_core::model::{AccountId, ChatKind, Message};
use chirpy_core::store::{ChatKey, Selection, is_unread};
use chirpy_core::util::search_key;

use crate::scale::px;
use crate::shell::{Overlay, Shell};
use crate::theme::{self, size};
use crate::widgets::{Reachable as _, account_chip, avatar_sized, icon_of, one_line, translated};

actions!(
    palette,
    [
        /// Looks through the next kind of result.
        NextScope,
        /// Looks through the kind of result before.
        PreviousScope,
    ]
);

/// The palette's key context: Tab there changes scope instead of focus.
const CONTEXT: &str = "Palette";

/// The palette's keys.
pub(crate) fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("tab", NextScope, Some(CONTEXT)),
        KeyBinding::new("shift-tab", PreviousScope, Some(CONTEXT)),
    ]);
}

/// How many results a group shows in the All scope; a scope of its own
/// shows up to [`MANY`].
const FEW: usize = 5;
const MANY: usize = 50;

/// Message search starts from this many characters: one letter matches
/// nearly every message and only makes the archive work.
const SEARCH_FROM: usize = 2;

/// What the palette looks through.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Scope {
    #[default]
    All,
    Chats,
    Contacts,
    Messages,
    Commands,
    Numbers,
}

impl Scope {
    const ORDER: [Self; 6] = [
        Self::All,
        Self::Chats,
        Self::Contacts,
        Self::Messages,
        Self::Commands,
        Self::Numbers,
    ];

    /// The scope after this one, as Tab moves; Shift+Tab goes back.
    pub(crate) fn step(self, forward: bool) -> Self {
        let at = Self::ORDER
            .iter()
            .position(|scope| *scope == self)
            .unwrap_or(0);
        let count = Self::ORDER.len();
        Self::ORDER[if forward {
            (at + 1) % count
        } else {
            (at + count - 1) % count
        }]
    }

    fn shows(self, part: Self) -> bool {
        self == Self::All || self == part
    }

    fn limit(self) -> usize {
        if self == Self::All { FEW } else { MANY }
    }
}

/// What a result does when picked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Pick {
    /// Opens a chat (a person's opens or starts theirs).
    Open(ChatKey),
    /// Opens a chat at one of its messages.
    Message(ChatKey, String),
    /// Shows one number's chats.
    Number(AccountId),
    /// Runs a command.
    Run(Act),
}

/// A palette command.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Act {
    /// Lists people to start a chat with.
    NewChat,
    /// Starts a chat with a number typed in.
    ChatWithNumber,
    /// Links another number.
    LinkNumber,
    /// Widens or narrows the sidebar.
    ToggleSidebar,
    /// Opens settings.
    Settings,
    /// Opens About Chirpy.
    About,
    /// Marks every chat of a number read, without read receipts.
    MarkAllRead(AccountId),
}

/// The open palette.
pub(crate) struct Palette {
    pub(crate) state: Entity<CommandState>,
    pub(crate) scope: Scope,
    /// The number searched, or every number.
    pub(crate) number: Option<AccountId>,
    pub(crate) query: String,
    /// Each number's newest messages matching `query`.
    pub(crate) hits: HashMap<AccountId, Vec<Message>>,
    /// What each shown result does, by group and row.
    pub(crate) picks: Vec<Vec<Pick>>,
}

/// How well `text` matches `query` (already folded by [`search_key`]): 0
/// when it starts the text, 1 when it starts a word, 2 anywhere else, and
/// `None` when it is not there. An empty query matches everything alike.
pub(crate) fn rank(query: &str, text: &str) -> Option<u8> {
    if query.is_empty() {
        return Some(0);
    }
    let text = search_key(text);
    let at = text.find(query)?;
    if at == 0 {
        return Some(0);
    }
    let word_start = text.match_indices(query).any(|(at, _)| {
        !text[..at]
            .chars()
            .next_back()
            .is_some_and(char::is_alphanumeric)
    });
    Some(if word_start { 1 } else { 2 })
}

/// The side of a row's avatar.
const FACE: f32 = 28.;

/// Who a chat or person row stands for, drawn as their avatar.
#[derive(Clone)]
struct Face {
    picture: Option<std::path::PathBuf>,
    kind: ChatKind,
}

/// A result as the palette draws it.
struct Row {
    icon: IconName,
    /// A chat's or person's picture, drawn in place of the icon.
    face: Option<Face>,
    title: String,
    detail: String,
    chip: Option<(String, Hsla)>,
}

impl Shell {
    /// Opens the palette over the window, scoped to the number on screen.
    pub(crate) fn show_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let state = cx.new(|cx| CommandState::new(window, cx));
        state.update(cx, |state, cx| state.focus(window, cx));
        let number = match &self.selection {
            Selection::Account { id, .. } => Some(id.clone()),
            Selection::Label(label) => Some(label.account.clone()),
            Selection::Inbox | Selection::Mentions => self.inbox_number.clone(),
        };
        self.palette = Some(Palette {
            state,
            scope: Scope::All,
            number,
            query: String::new(),
            hits: HashMap::new(),
            picks: Vec::new(),
        });
        self.overlay = Some(Overlay::Palette);
        cx.notify();
    }

    /// The numbers the palette looks through.
    fn palette_numbers(&self) -> Vec<AccountId> {
        let number = self
            .palette
            .as_ref()
            .and_then(|palette| palette.number.clone());
        self.manager
            .roster()
            .shown()
            .map(|profile| profile.id.clone())
            .filter(|id| number.as_ref().is_none_or(|number| number == id))
            .collect()
    }

    /// Takes a new query and asks the numbers' archives for its messages.
    fn palette_query(&mut self, query: &str, cx: &mut Context<Self>) {
        let Some(palette) = &mut self.palette else {
            return;
        };
        palette.query = query.to_owned();
        self.search_messages(cx);
    }

    /// Asks each number in scope for the query's messages, when the scope
    /// shows messages.
    fn search_messages(&mut self, cx: &mut Context<Self>) {
        let numbers = self.palette_numbers();
        let Some(palette) = &mut self.palette else {
            return;
        };
        palette.hits.clear();
        let query = palette.query.trim().to_owned();
        if palette.scope.shows(Scope::Messages) && query.chars().count() >= SEARCH_FROM {
            for number in numbers {
                self.manager.send(
                    &number,
                    Command::SearchMessages {
                        query: query.clone(),
                    },
                );
            }
        }
        cx.notify();
    }

    /// Files one number's answer to a search, if it answers the query the
    /// palette still shows.
    pub(crate) fn take_search_hits(&mut self, number: &AccountId, query: &str, hits: &[Message]) {
        if let Some(palette) = &mut self.palette
            && palette.query.trim() == query
        {
            palette.hits.insert(number.clone(), hits.to_vec());
        }
    }

    fn set_scope(&mut self, scope: Scope, cx: &mut Context<Self>) {
        if let Some(palette) = &mut self.palette {
            palette.scope = scope;
        }
        self.search_messages(cx);
    }

    fn set_palette_number(&mut self, number: Option<AccountId>, cx: &mut Context<Self>) {
        if let Some(palette) = &mut self.palette {
            palette.number = number;
        }
        self.search_messages(cx);
    }

    pub(crate) fn next_scope(&mut self, _: &NextScope, _: &mut Window, cx: &mut Context<Self>) {
        self.step_scope(true, cx);
    }

    pub(crate) fn previous_scope(
        &mut self,
        _: &PreviousScope,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.step_scope(false, cx);
    }

    fn step_scope(&mut self, forward: bool, cx: &mut Context<Self>) {
        if let Some(scope) = self.palette.as_ref().map(|palette| palette.scope) {
            self.set_scope(scope.step(forward), cx);
        }
    }

    /// Runs the result at `path`.
    fn palette_pick(&mut self, path: IndexPath, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pick) = self
            .palette
            .as_ref()
            .and_then(|palette| palette.picks.get(path.section)?.get(path.row).cloned())
        else {
            return;
        };
        if let Pick::Run(Act::NewChat) = pick {
            self.set_scope(Scope::Contacts, cx);
            if let Some(palette) = &self.palette {
                palette
                    .state
                    .update(cx, |state, cx| state.set_query("", window, cx));
            }
            return;
        }
        self.overlay = None;
        self.palette = None;
        match pick {
            Pick::Open(key) => self.show_chat(key, None, window, cx),
            Pick::Message(key, id) => self.show_chat(key, Some(id), window, cx),
            Pick::Number(id) => {
                // A hidden number opens under its row in the sidebar.
                if self.store().is_hidden(&id) {
                    self.hidden_open = true;
                }
                self.select(
                    Selection::Account {
                        id,
                        folder: chirpy_core::store::Folder::Chats,
                    },
                    cx,
                )
            }
            Pick::Run(act) => self.run(act, window, cx),
        }
        cx.notify();
    }

    /// Opens `key` where the list shows it, and at `message` when given.
    pub(crate) fn show_chat(
        &mut self,
        key: ChatKey,
        message: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.listed().contains(&key) {
            self.inbox_unread = false;
            self.inbox_number = None;
            self.select(Selection::Inbox, cx);
            self.restart_rows();
        }
        self.open_chat(key, window, cx);
        self.reveal_open = true;
        self.pending_reveal = message;
        self.reveal_pending(cx);
    }

    fn run(&mut self, act: Act, window: &mut Window, cx: &mut Context<Self>) {
        match act {
            Act::NewChat => {}
            Act::ChatWithNumber => self.start_new_chat(window, cx),
            Act::LinkNumber => self.start_linking(window, cx),
            Act::ToggleSidebar => {
                self.prefs.sidebar_collapsed = !self.prefs.sidebar_collapsed;
                self.save_prefs();
            }
            Act::Settings => self.overlay = Some(Overlay::Settings),
            Act::About => self.overlay = Some(Overlay::About),
            Act::MarkAllRead(number) => {
                let selection = Selection::Account {
                    id: number.clone(),
                    folder: chirpy_core::store::Folder::Chats,
                };
                let store = self.manager.store();
                let unread: Vec<ChatKey> = store
                    .chats(&selection)
                    .into_iter()
                    .filter(|key| store.chat(key).is_some_and(is_unread))
                    .collect();
                for key in unread {
                    self.manager.send_in_chat(
                        &key,
                        Command::MarkRead {
                            chat: key.chat.clone(),
                            receipts: false,
                        },
                    );
                }
            }
        }
    }

    /// The palette's results, by group, with what each does.
    fn palette_results(&self, tokens: &theme::Tokens) -> Vec<(SharedString, Vec<(Pick, Row)>)> {
        let Some(palette) = &self.palette else {
            return Vec::new();
        };
        let store = self.manager.store();
        let numbers = self.palette_numbers();
        let query = search_key(palette.query.trim());
        let scope = palette.scope;
        let limit = scope.limit();
        let many = self.manager.roster().accounts.len() > 1;
        let chip = |number: &AccountId| {
            many.then(|| {
                let profile = self.manager.roster().profile(number)?;
                Some((self.account_name(profile), tokens.tint(profile.tint)))
            })
            .flatten()
        };
        let mut groups = Vec::new();

        if scope.shows(Scope::Chats) {
            let mut found: Vec<(u8, i64, ChatKey)> = numbers
                .iter()
                .filter_map(|number| store.account(number).map(|state| (number, state)))
                .flat_map(|(number, state)| {
                    state
                        .chats
                        .values()
                        .filter(|chat| !chat.locked)
                        .filter_map(|chat| {
                            let score = rank(&query, &chat.name)?;
                            Some((
                                score,
                                chat.last_activity,
                                ChatKey::new(number.clone(), chat.id.clone()),
                            ))
                        })
                })
                .collect();
            found.sort_by(|a, b| a.0.cmp(&b.0).then(b.1.cmp(&a.1)));
            let rows = found
                .into_iter()
                .take(limit)
                .filter_map(|(_, _, key)| {
                    let chat = store.chat(&key)?;
                    let detail = chat
                        .last
                        .as_ref()
                        .map(|last| one_line(&last.summary))
                        .unwrap_or_default();
                    Some((
                        Pick::Open(key.clone()),
                        Row {
                            icon: if chat.kind == ChatKind::Group {
                                IconName::Users
                            } else {
                                IconName::MessageCircle
                            },
                            face: Some(Face {
                                picture: self.profile_picture(&key.account, &key.chat, false),
                                kind: chat.kind,
                            }),
                            title: chat.name.clone(),
                            detail,
                            chip: chip(&key.account),
                        },
                    ))
                })
                .collect::<Vec<_>>();
            groups.push((translated(self.locale, "Chats"), rows));
        }

        // People are listed once asked for, or once a query names them.
        if scope == Scope::Contacts || (scope == Scope::All && !query.is_empty()) {
            let mut found: Vec<(u8, String, ChatKey)> = numbers
                .iter()
                .filter_map(|number| store.account(number).map(|state| (number, state)))
                .flat_map(|(number, state)| {
                    state.contacts.values().filter_map(|contact| {
                        let key = ChatKey::new(number.clone(), contact.id.clone());
                        // In the All scope a person with a chat is a chat.
                        if scope == Scope::All && store.chat(&key).is_some() {
                            return None;
                        }
                        let name = store.person_name(number, &contact.id, None)?;
                        let digits = contact.id.split('@').next().unwrap_or_default();
                        let score = rank(&query, &name).or_else(|| {
                            (!query.is_empty() && digits.contains(query.as_str())).then_some(2)
                        })?;
                        Some((score, name, key))
                    })
                })
                .collect();
            found.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
            let rows = found
                .into_iter()
                .take(limit)
                .map(|(_, name, key)| {
                    let digits = key.chat.split('@').next().unwrap_or_default();
                    (
                        Pick::Open(key.clone()),
                        Row {
                            icon: IconName::User,
                            face: Some(Face {
                                picture: self.profile_picture(&key.account, &key.chat, false),
                                kind: ChatKind::Direct,
                            }),
                            title: name,
                            detail: chirpy_core::util::phone(digits),
                            chip: chip(&key.account),
                        },
                    )
                })
                .collect();
            groups.push((translated(self.locale, "Contacts"), rows));
        }

        if scope.shows(Scope::Messages) {
            let mut found: Vec<(&AccountId, &Message)> = palette
                .hits
                .iter()
                .flat_map(|(number, hits)| hits.iter().map(move |hit| (number, hit)))
                .collect();
            found.sort_by_key(|(_, hit)| std::cmp::Reverse(hit.timestamp));
            let rows = found
                .into_iter()
                .take(limit)
                .map(|(number, hit)| {
                    let key = ChatKey::new(number.clone(), hit.chat.clone());
                    let title = store.chat(&key).map_or_else(
                        || {
                            store
                                .person_name(number, &hit.chat, None)
                                .unwrap_or_else(|| hit.chat.to_string())
                        },
                        |chat| chat.name.clone(),
                    );
                    let summary =
                        chirpy_core::text_markup::plain(&hit.summary_in(self.locale), &[]);
                    let when = chirpy_core::util::chat_stamp(self.locale, hit.timestamp);
                    (
                        Pick::Message(key, hit.id.clone()),
                        Row {
                            icon: IconName::Search,
                            face: None,
                            title,
                            detail: format!("{when} · {}", one_line(&summary)),
                            chip: chip(number),
                        },
                    )
                })
                .collect();
            groups.push((translated(self.locale, "Messages"), rows));
        }

        if scope.shows(Scope::Commands) {
            let mut commands = vec![
                (
                    Act::NewChat,
                    translated(self.locale, "New chat").to_string(),
                    None,
                ),
                (
                    Act::ChatWithNumber,
                    translated(self.locale, "Chat with a number").to_string(),
                    None,
                ),
                (
                    Act::LinkNumber,
                    translated(self.locale, "Link a number").to_string(),
                    None,
                ),
                (
                    Act::ToggleSidebar,
                    translated(self.locale, "Toggle sidebar").to_string(),
                    None,
                ),
                (
                    Act::Settings,
                    translated(self.locale, "Settings").to_string(),
                    None,
                ),
                (
                    Act::About,
                    translated(self.locale, "About Chirpy").to_string(),
                    None,
                ),
            ];
            let mut switches = Vec::new();
            for number in &numbers {
                let Some(profile) = self.manager.roster().profile(number) else {
                    continue;
                };
                let name = self.account_name(profile);
                switches.push((
                    number.clone(),
                    chirpy_core::i18n::fill(
                        &translated(self.locale, "Switch to {number}"),
                        &[("number", &name)],
                    ),
                ));
                if store.unread_chats(number) > 0 {
                    commands.push((
                        Act::MarkAllRead(number.clone()),
                        chirpy_core::i18n::fill(
                            &translated(self.locale, "Mark all as read in {number}"),
                            &[("number", &name)],
                        ),
                        Some(number.clone()),
                    ));
                }
            }
            let mut rows: Vec<(u8, Pick, Row)> = switches
                .into_iter()
                .filter_map(|(number, title)| {
                    let score = rank(&query, &title)?;
                    Some((
                        score,
                        Pick::Number(number.clone()),
                        Row {
                            icon: IconName::ArrowRight,
                            face: None,
                            title,
                            detail: String::new(),
                            chip: chip(&number),
                        },
                    ))
                })
                .chain(commands.into_iter().filter_map(|(act, title, number)| {
                    let score = rank(&query, &title)?;
                    Some((
                        score,
                        Pick::Run(act),
                        Row {
                            icon: IconName::ChevronRight,
                            face: None,
                            title,
                            detail: String::new(),
                            chip: number.as_ref().and_then(chip),
                        },
                    ))
                }))
                .collect();
            rows.sort_by_key(|row| row.0);
            groups.push((
                translated(self.locale, "Commands"),
                rows.into_iter()
                    .take(limit.max(FEW * 2))
                    .map(|(_, pick, row)| (pick, row))
                    .collect(),
            ));
        }

        if scope.shows(Scope::Numbers) {
            // A hidden number is found by typing its name, never listed.
            let rows = self
                .manager
                .roster()
                .accounts
                .iter()
                .filter(|profile| !profile.hidden || !query.is_empty())
                .filter_map(|profile| {
                    let name = self.account_name(profile);
                    rank(&query, &name)?;
                    let unread = store.unread_chats(&profile.id);
                    let detail = if profile.hidden {
                        translated(self.locale, "Hidden").to_string()
                    } else if unread > 0 {
                        chirpy_core::i18n::fill(
                            &chirpy_core::i18n::ngettext(
                                self.locale,
                                "{n} unread chat",
                                "{n} unread chats",
                                unread as u32,
                            ),
                            &[("n", &unread.to_string())],
                        )
                    } else {
                        String::new()
                    };
                    Some((
                        Pick::Number(profile.id.clone()),
                        Row {
                            icon: IconName::Smartphone,
                            face: None,
                            title: name.clone(),
                            detail,
                            chip: Some((name, tokens.tint(profile.tint))),
                        },
                    ))
                })
                .take(limit)
                .collect();
            groups.push((translated(self.locale, "Numbers"), rows));
        }
        groups
    }

    /// The palette's panel: scopes, numbers, then the results.
    pub(crate) fn palette_panel(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let tokens = *theme::tokens(cx);
        let groups = self.palette_results(&tokens);
        let Some(palette) = &mut self.palette else {
            return div().into_any_element();
        };
        palette.picks = groups
            .iter()
            .map(|(_, rows)| rows.iter().map(|(pick, _)| pick.clone()).collect())
            .collect();
        let state = palette.state.clone();
        let scope = palette.scope;
        let chosen = palette.number.clone();
        let searching =
            scope.shows(Scope::Messages) && palette.query.trim().chars().count() >= SEARCH_FROM;

        let mut list = CommandList::new(&state)
            .filterable(false)
            .placeholder(translated(
                self.locale,
                "Search chats, messages and commands",
            ))
            .max_h(px(420.))
            .bordered(false);
        for (heading, rows) in groups {
            if rows.is_empty() {
                // An empty group still counts as a section, so the picks
                // keep lining up with the list's index paths.
                list = list.group(CommandGroup::new());
                continue;
            }
            let items = rows.into_iter().map(|(_, row)| {
                let Row {
                    icon,
                    face,
                    title,
                    detail,
                    chip,
                } = row;
                CommandItem::new()
                    .label(title.clone())
                    .child(move |_, cx: &mut App| {
                        let tokens = theme::tokens(cx);
                        h_flex()
                            .w_full()
                            .gap(px(10.))
                            .py(px(2.))
                            .child(match face.clone() {
                                Some(face) => {
                                    avatar_sized(face.picture, &title, face.kind, FACE, tokens)
                                        .into_any_element()
                                }
                                None => div()
                                    .size(px(FACE))
                                    .flex()
                                    .flex_shrink_0()
                                    .items_center()
                                    .justify_center()
                                    .child(icon_of(icon, tokens.muted_foreground))
                                    .into_any_element(),
                            })
                            .child(
                                v_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .child(
                                        div()
                                            .truncate()
                                            .font_weight(FontWeight::MEDIUM)
                                            .child(title.clone()),
                                    )
                                    .when(!detail.is_empty(), |column| {
                                        column.child(
                                            div()
                                                .truncate()
                                                .text_size(size::meta())
                                                .text_color(tokens.muted_foreground)
                                                .child(detail.clone()),
                                        )
                                    }),
                            )
                            .when_some(chip.clone(), |row, (name, tint)| {
                                row.child(account_chip(name, tint, tokens))
                            })
                    })
            });
            list = list.group(CommandGroup::new().label(heading).items(items));
        }
        let shell = cx.entity().downgrade();
        let on_query = shell.clone();
        let on_confirm = shell.clone();
        let on_cancel = shell;
        let list = list
            .on_query(move |query, _, cx| {
                let _ = on_query.update(cx, |shell, cx| shell.palette_query(query, cx));
            })
            .on_confirm(move |path, window, cx| {
                let _ = on_confirm.update(cx, |shell, cx| shell.palette_pick(path, window, cx));
            })
            .on_cancel(move |_, cx| {
                let _ = on_cancel.update(cx, |shell, cx| {
                    shell.overlay = None;
                    shell.palette = None;
                    cx.notify();
                });
            })
            .empty({
                let nothing = translated(self.locale, "Nothing found");
                move |_, _, _| div().p(px(12.)).child(nothing.clone())
            });

        let scopes = Scope::ORDER.iter().map(|&choice| {
            let name = match choice {
                Scope::All => translated(self.locale, "All"),
                Scope::Chats => translated(self.locale, "Chats"),
                Scope::Contacts => translated(self.locale, "Contacts"),
                Scope::Messages => translated(self.locale, "Messages"),
                Scope::Commands => translated(self.locale, "Commands"),
                Scope::Numbers => translated(self.locale, "Numbers"),
            };
            chip_toggle(
                SharedString::from(format!("scope-{choice:?}")),
                choice == scope,
                &tokens,
            )
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.set_scope(choice, cx)))
            .child(name)
        });
        let profiles: Vec<_> = self.manager.roster().shown().collect();
        let numbers = (profiles.len() > 1).then(|| {
            let every = chip_toggle("palette-every".into(), chosen.is_none(), &tokens)
                .on_click(
                    cx.listener(|this, _: &ClickEvent, _, cx| this.set_palette_number(None, cx)),
                )
                .child(translated(self.locale, "Every number"));
            h_flex()
                .gap(px(4.))
                .flex_wrap()
                .child(every)
                .children(profiles.iter().map(|profile| {
                    let id = profile.id.clone();
                    chip_toggle(
                        SharedString::from(format!("palette-number-{}", id.as_str())),
                        chosen.as_ref() == Some(&id),
                        &tokens,
                    )
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.set_palette_number(Some(id.clone()), cx)
                    }))
                    .child(
                        div()
                            .size(px(6.))
                            .rounded_full()
                            .bg(tokens.tint(profile.tint)),
                    )
                    .child(self.account_name(profile))
                }))
        });
        let hint = if searching {
            translated(self.locale, "Tab changes what is searched · Enter opens")
        } else {
            translated(self.locale, "Tab changes what is searched · Enter runs")
        };
        v_flex()
            .id("palette")
            .gap(px(10.))
            .key_context(CONTEXT)
            .on_action(cx.listener(Self::next_scope))
            .on_action(cx.listener(Self::previous_scope))
            .child(h_flex().gap(px(4.)).flex_wrap().children(scopes))
            .when_some(numbers, |column, numbers| column.child(numbers))
            .child(list)
            .child(
                div()
                    .text_size(size::meta())
                    .text_color(tokens.muted_foreground)
                    .child(hint),
            )
            .into_any_element()
    }

    /// Scrolls the open chat to the message a search picked. One that is not
    /// loaded is asked for through the archive, back from the oldest message
    /// on screen; when that brings nothing new the message is not stored here.
    pub(crate) fn reveal_pending(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.pending_reveal.clone() else {
            return;
        };
        let Some(thread) = &mut self.thread else {
            self.pending_reveal = None;
            return;
        };
        if let Some(at) = thread.messages.iter().position(|message| message.id == id) {
            thread.list.scroll_to_reveal_item(at);
            self.pending_reveal = None;
            cx.notify();
            return;
        }
        // Wait for the page being loaded, or for the first one.
        let Some(first) = thread.messages.first() else {
            if thread.complete {
                self.pending_reveal = None;
            }
            return;
        };
        if thread.loading_older {
            return;
        }
        let before = (first.timestamp, first.id.clone());
        let asked = Some((id.clone(), before.1.clone()));
        if thread.complete || thread.until_asked == asked {
            self.pending_reveal = None;
            let text = translated(self.locale, "This message is not stored on this computer");
            self.toast(text, cx);
            return;
        }
        thread.until_asked = asked;
        thread.loading_older = true;
        let key = thread.key.clone();
        self.manager.send_in_chat(
            &key,
            Command::LoadUntil {
                chat: key.chat.clone(),
                id,
                before,
            },
        );
    }
}

/// A small rounded toggle, lit when `active`.
fn chip_toggle(
    id: SharedString,
    active: bool,
    tokens: &theme::Tokens,
) -> gpui::Stateful<gpui::Div> {
    h_flex()
        .id(id)
        .gap(px(6.))
        .px(px(10.))
        .h(px(24.))
        .rounded_full()
        .border_1()
        .border_color(if active { tokens.accent } else { tokens.border })
        .when(active, |chip| chip.bg(tokens.selected))
        .text_size(size::meta())
        .hover(|style| style.bg(tokens.muted))
        .reachable_on(
            if active {
                tokens.selected
            } else {
                tokens.muted
            },
            tokens,
        )
        .cursor_pointer()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_match_at_the_start_beats_a_word_beats_anywhere() {
        assert_eq!(rank("", "anything"), Some(0));
        assert_eq!(rank("mar", "Mara Okafor"), Some(0));
        assert_eq!(rank("oka", "Mara Okafor"), Some(1));
        assert_eq!(rank("afo", "Mara Okafor"), Some(2));
        assert_eq!(rank("zed", "Mara Okafor"), None);
        // Folded like the archive's search: accents and case go.
        assert_eq!(rank(&search_key("Jose"), "José Núñez"), Some(0));
        assert_eq!(rank(&search_key("nunez"), "José Núñez"), Some(1));
    }

    #[test]
    fn tab_walks_the_scopes_round() {
        assert_eq!(Scope::All.step(true), Scope::Chats);
        assert_eq!(Scope::Numbers.step(true), Scope::All);
        assert_eq!(Scope::All.step(false), Scope::Numbers);
    }
}
