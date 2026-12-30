//! One message in the open chat, and what can be done to it.
//!
//! A bubble shows the text with WhatsApp's markup ([`crate::markup`]), the
//! message it replies to, its reactions and its delivery marks. Hovering it
//! offers quick reactions beside it; a right click (or Shift+F10) opens its
//! menu: reply, edit and delete for everyone while WhatsApp still allows
//! them ([`chirpy_core::messages::can_edit`], [`can_revoke`]), delete here,
//! star and copy.
//!
//! [`can_revoke`]: chirpy_core::messages::can_revoke

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, ClickEvent, ClipboardItem, Context, FontWeight, InteractiveElement, IntoElement,
    ObjectFit, ParentElement, SharedString, StatefulInteractiveElement, Styled, StyledImage as _,
    Window, div, img,
};
use gpui_component::menu::{ContextMenuExt, PopupMenuItem};
use gpui_component::{h_flex, v_flex};

use chirpy_core::backend::Command;
use chirpy_core::messages::{can_edit, can_revoke};
use chirpy_core::model::{Content, LinkPreview, Message, Reaction};
use chirpy_core::text_markup::Mention;

use crate::conversation::Reply;
use crate::markup::Body;
use crate::scale::px;
use crate::shell::Shell;
use crate::theme::{Tokens, size};
use crate::widgets::Reachable as _;
use crate::widgets::{icon_of, translated};
use gpui_kit_assets::IconName;

/// The check box a selecting row starts with; the room is kept for rows that
/// cannot be selected, so the bubbles stay aligned.
fn selection_box(selectable: bool, ticked: bool, tokens: &Tokens) -> impl IntoElement {
    div()
        .w(px(18.))
        .flex_shrink_0()
        .self_center()
        .when(selectable, |slot| {
            slot.child(crate::select::check_box(ticked, tokens))
        })
}

/// The reactions a hover offers, as WhatsApp's quick row does.
/// The room beside a bubble for its React and Forward buttons.
const HOVER_WIDTH: f32 = 66.;

pub const QUICK_REACTIONS: [&str; 6] = ["👍", "❤️", "😂", "😮", "😢", "🙏"];

impl Shell {
    /// The row of message `index` in the open chat.
    pub(crate) fn message_row(
        &self,
        index: usize,
        group: bool,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(thread) = &self.thread else {
            return div().into_any_element();
        };
        let Some(message) = thread.messages.get(index) else {
            return div().into_any_element();
        };
        let store = self.manager.store();
        let account = &thread.key.account;
        let previous = index.checked_sub(1).and_then(|at| thread.messages.get(at));
        let new_day = previous.is_none_or(|previous| {
            chirpy_core::util::day_key(previous.timestamp)
                != chirpy_core::util::day_key(message.timestamp)
        });
        // A group names each run of messages by its sender once.
        let named = group
            && !message.from_me
            && (new_day || previous.is_none_or(|previous| previous.sender != message.sender));
        let mine = message.from_me;
        let name_of = |id: &str, hint: Option<&str>| {
            store
                .person_name(account, id, hint)
                .unwrap_or_else(|| translated(self.locale, "Unknown").to_string())
        };
        let mentions: Vec<Mention> = message
            .mentions
            .iter()
            .map(|mention| Mention {
                user: mention.user.clone(),
                name: name_of(&mention.id, None),
            })
            .collect();
        let preview = match &message.content {
            Content::Text {
                preview: Some(preview),
                ..
            } => Some(link_card(
                &message.id,
                preview,
                self.link_picture(message),
                self.inline_preview(message),
                tokens,
            )),
            _ => None,
        };
        let body = match &message.content {
            Content::Text { text, .. } => Body::new(text, &mentions, tokens).into_swept_element(
                SharedString::from(format!("body-{}", message.id)),
                self.swept.as_ref(),
                tokens,
                cx.entity().downgrade(),
            ),
            _ => self.content_body(message, tokens, cx),
        };
        let hue = chirpy_core::util::hue(&message.sender) / 360.;
        let name_color = gpui::hsla(hue, 0.55, if tokens.dark { 0.7 } else { 0.38 }, 1.);
        let selecting = thread.selecting();
        let selectable = chirpy_core::messages::can_select(&message.content);
        let ticked = thread.is_selected(&message.id);
        let starred = thread.stars.contains(&message.id);
        let pinned = thread.is_pinned(&message.id);
        let meta = {
            let mut meta = chirpy_core::util::clock(message.timestamp);
            if message.edited {
                meta = format!("{} · {meta}", translated(self.locale, "edited"));
            }
            if starred {
                meta = format!("★ {meta}");
            }
            meta
        };
        let quote = message.quoted.as_ref().map(|quoted| {
            let me = store.account(account).and_then(|state| state.me.as_deref());
            let ours = me == Some(quoted.sender.as_str())
                || thread
                    .messages
                    .iter()
                    .any(|loaded| loaded.id == quoted.id && loaded.from_me);
            let who = if ours {
                translated(self.locale, "You").to_string()
            } else {
                name_of(&quoted.sender, quoted.sender_name.as_deref())
            };
            (
                quoted.id.clone(),
                who,
                chirpy_core::text_markup::plain(&quoted.summary_in(self.locale), &[]),
            )
        });
        let unread_here = thread
            .first_unread
            .filter(|(at, _)| *at == index)
            .map(|(_, count)| count);
        let id = message.id.clone();
        let row_group = SharedString::from(format!("message-{index}"));
        v_flex()
            .w_full()
            .px(px(16.))
            .py(px(2.))
            .when(new_day, |row| {
                row.child(divider(
                    chirpy_core::util::day_label(self.locale, message.timestamp),
                    tokens,
                ))
            })
            .when_some(unread_here, |row, count| {
                let text = chirpy_core::i18n::fill(
                    &translated(self.locale, "{count} unread messages"),
                    &[("count", &count.to_string())],
                );
                row.child(divider(text, tokens))
            })
            .child(
                h_flex()
                    .id(SharedString::from(format!("row-{}", message.id)))
                    .group(row_group.clone())
                    .w_full()
                    .gap(px(6.))
                    .when(mine, |row| row.flex_row_reverse())
                    .when(selecting && !mine, |row| {
                        row.child(selection_box(selectable, ticked, tokens))
                    })
                    .child(
                        v_flex()
                            .max_w(size::bubble())
                            // Narrower than its text when the chat is narrow
                            // (the info panel open): it wraps, not clips.
                            .min_w_0()
                            .px(px(10.))
                            .py(px(6.))
                            .gap(px(2.))
                            .rounded(px(10.))
                            .bg(tokens.bubble(mine))
                            .when(named, |bubble| {
                                // The name opens the sender's own panel, as a
                                // member row in the group's info does.
                                let person = self.thread.as_ref().map(|thread| {
                                    chirpy_core::store::ChatKey {
                                        account: thread.key.account.clone(),
                                        chat: message.sender.clone(),
                                    }
                                });
                                bubble.child(
                                    div()
                                        .id(SharedString::from(format!("sender-{}", message.id)))
                                        .text_size(size::meta())
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(name_color)
                                        .cursor_pointer()
                                        .hover(|style| style.underline())
                                        .when_some(person, |name, person| {
                                            name.on_click(cx.listener(
                                                move |this, _: &ClickEvent, _, cx| {
                                                    cx.stop_propagation();
                                                    this.info_open = true;
                                                    this.open_person_panel(person.clone(), cx);
                                                },
                                            ))
                                        })
                                        .child(name_of(
                                            &message.sender,
                                            message.sender_name.as_deref(),
                                        )),
                                )
                            })
                            .when(message.forwarded, |bubble| {
                                bubble.child(
                                    div()
                                        .text_size(size::meta())
                                        .italic()
                                        .text_color(tokens.muted_foreground)
                                        .child(translated(self.locale, "Forwarded")),
                                )
                            })
                            .when_some(quote, |bubble, (quoted, who, summary)| {
                                bubble.child(
                                    v_flex()
                                        .id(SharedString::from(format!("quote-{}", message.id)))
                                        .px(px(8.))
                                        .py(px(4.))
                                        .rounded(px(6.))
                                        .border_l_2()
                                        .border_color(tokens.accent)
                                        .bg(tokens.muted)
                                        .reachable(tokens)
                                        .cursor_pointer()
                                        .text_size(size::meta())
                                        .on_click(cx.listener(
                                            move |this, _: &ClickEvent, _, cx| {
                                                this.go_to_message(&quoted, cx)
                                            },
                                        ))
                                        .child(
                                            div()
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(tokens.accent)
                                                .child(who),
                                        )
                                        .child(
                                            div()
                                                .text_color(tokens.muted_foreground)
                                                .line_clamp(2)
                                                .child(summary),
                                        ),
                                )
                            })
                            .child(body)
                            .children(preview)
                            // Reactions and the time share the last line, as on the
                            // phone, instead of a line each.
                            .child(
                                h_flex()
                                    .items_end()
                                    .gap(px(6.))
                                    .when(!message.reactions.is_empty(), |footer| {
                                        footer.child(self.reactions(message, tokens, cx))
                                    })
                                    .child(
                                        h_flex()
                                            .ml_auto()
                                            .flex_shrink_0()
                                            .items_center()
                                            .gap(px(3.))
                                            .text_size(size::meta())
                                            .text_color(tokens.muted_foreground)
                                            .when(pinned, |meta| {
                                                meta.child(
                                                    icon_of(IconName::Pin, tokens.muted_foreground)
                                                        .size(px(12.)),
                                                )
                                            })
                                            .child(meta)
                                            .when(mine, |meta| {
                                                meta.children(ticks(
                                                    self.shown_delivery(
                                                        account,
                                                        message.status,
                                                        message.from_me,
                                                        chirpy_core::model::ChatKind::from_id(
                                                            &thread.key.chat,
                                                        ),
                                                    ),
                                                    tokens,
                                                ))
                                            }),
                                    ),
                            ),
                    )
                    .when(
                        !selecting && !matches!(message.content, Content::Revoked),
                        |row| row.child(self.hover_actions(message, index, &row_group, tokens, cx)),
                    )
                    .when(selecting && mine, |row| {
                        row.child(selection_box(selectable, ticked, tokens))
                    })
                    .when(selecting && selectable, |row| {
                        let id = id.clone();
                        row.cursor_pointer().on_click(cx.listener(
                            move |this, event: &ClickEvent, _, cx| {
                                this.toggle_select(&id, event.modifiers().shift, cx)
                            },
                        ))
                    })
                    .context_menu(self.message_menu(message, cx)),
            )
            .into_any_element()
    }

    /// Beside a bubble: React and Forward as round buttons, shown while the
    /// pointer is over the row; React opens the bar of quick reactions, whose
    /// + opens the emoji panel to react with any emoji.
    fn hover_actions(
        &self,
        message: &Message,
        index: usize,
        row_group: &SharedString,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let open = self
            .thread
            .as_ref()
            .is_some_and(|thread| thread.reacting.as_deref() == Some(message.id.as_str()));
        if open {
            // The bar floats above where the buttons were, over the messages,
            // so the bubble keeps its width.
            let bar = div()
                .absolute()
                .bottom(px(0.))
                // It opens toward the bubble, where there is room.
                .when(message.from_me, |bar| bar.left(px(0.)))
                .when(!message.from_me, |bar| bar.right(px(0.)))
                .child(self.reaction_bar(message, index, tokens, cx));
            return div()
                .relative()
                .flex_shrink_0()
                .w(px(HOVER_WIDTH))
                .h(px(30.))
                .child(gpui::deferred(bar).with_priority(1))
                .into_any_element();
        }
        let react_id = message.id.clone();
        let forward_id = message.id.clone();
        let button = |id: SharedString, icon: IconName| {
            div()
                .id(id)
                .reachable(tokens)
                .size(px(30.))
                .flex()
                .flex_shrink_0()
                .items_center()
                .justify_center()
                .rounded_full()
                .cursor_pointer()
                .bg(tokens.panel)
                .border_1()
                .border_color(tokens.border)
                .shadow_sm()
                .hover(|style| style.bg(tokens.muted))
                .child(icon_of(icon, tokens.foreground))
        };
        h_flex()
            .invisible()
            .group_hover(row_group.clone(), |style| style.visible())
            .flex_shrink_0()
            .w(px(HOVER_WIDTH))
            .when(message.from_me, |row| row.justify_end())
            .gap(px(6.))
            .child(
                button(
                    SharedString::from(format!("react-open-{index}")),
                    IconName::FaceSlightlySmiling,
                )
                .labelled(translated(self.locale, "React"))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    if let Some(thread) = &mut this.thread {
                        thread.reacting = Some(react_id.clone());
                    }
                    cx.notify();
                })),
            )
            .when(message.content.can_forward(), |row| {
                row.child(
                    button(
                        SharedString::from(format!("forward-open-{index}")),
                        IconName::Forward,
                    )
                    .labelled(translated(self.locale, "Forward…"))
                    .on_click(cx.listener(
                        move |this, _: &ClickEvent, window, cx| {
                            this.start_forward(&forward_id, window, cx)
                        },
                    )),
                )
            })
            .into_any_element()
    }

    /// The open bar: the quick reactions and +, closed by a pick or a click
    /// anywhere else.
    fn reaction_bar(
        &self,
        message: &Message,
        index: usize,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let more_id = message.id.clone();
        h_flex()
            .id(SharedString::from(format!("reaction-bar-{index}")))
            .flex_shrink_0()
            .gap(px(2.))
            .px(px(6.))
            .py(px(4.))
            .rounded_full()
            .bg(tokens.panel)
            .border_1()
            .border_color(tokens.border)
            .shadow_md()
            .text_size(px(22.))
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                if let Some(thread) = &mut this.thread {
                    thread.reacting = None;
                }
                cx.notify();
            }))
            .children(QUICK_REACTIONS.into_iter().map(|emoji| {
                let id = message.id.clone();
                div()
                    .id(SharedString::from(format!("react-{index}-{emoji}")))
                    .size(px(36.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .reachable(tokens)
                    .cursor_pointer()
                    .hover(|style| style.bg(tokens.muted))
                    .child(emoji)
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        if let Some(thread) = &mut this.thread {
                            thread.reacting = None;
                        }
                        this.react_to(&id, emoji, cx)
                    }))
            }))
            .child(
                div()
                    .id(SharedString::from(format!("react-more-{index}")))
                    .size(px(36.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .bg(tokens.muted)
                    .reachable(tokens)
                    .labelled(translated(self.locale, "More reactions"))
                    .cursor_pointer()
                    .child(icon_of(IconName::Plus, tokens.foreground))
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.react_with_any(&more_id, window, cx)
                    })),
            )
            .into_any_element()
    }

    /// The reactions under a bubble, one chip per emoji with its count.
    /// Clicking one we left takes it back; clicking another leaves it.
    fn reactions(
        &self,
        message: &Message,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        h_flex()
            .gap(px(4.))
            .flex_wrap()
            .children(
                tally(&message.reactions)
                    .into_iter()
                    .map(|(emoji, count, ours)| {
                        let id = message.id.clone();
                        let chosen = emoji.clone();
                        h_flex()
                            .id(SharedString::from(format!(
                                "reaction-{}-{emoji}",
                                message.id
                            )))
                            .px(px(6.))
                            .gap(px(3.))
                            .rounded_full()
                            .border_1()
                            .border_color(if ours { tokens.accent } else { tokens.border })
                            .bg(tokens.background)
                            .text_size(size::meta())
                            .reachable(tokens)
                            .cursor_pointer()
                            .child(emoji)
                            .when(count > 1, |chip| chip.child(count.to_string()))
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                let emoji = if ours { "" } else { chosen.as_str() };
                                this.react_to(&id, emoji, cx)
                            }))
                    }),
            )
    }

    /// The right-click menu of one message.
    fn message_menu(
        &self,
        message: &Message,
        cx: &mut Context<Self>,
    ) -> impl Fn(
        gpui_component::menu::PopupMenu,
        &mut Window,
        &mut Context<gpui_component::menu::PopupMenu>,
    ) -> gpui_component::menu::PopupMenu
    + 'static {
        let now = chirpy_core::util::now();
        let revoked = matches!(message.content, Content::Revoked);
        let has_info = chirpy_core::messages::has_message_info(message);
        let forwardable = message.content.can_forward();
        let selectable = chirpy_core::messages::can_select(&message.content);
        // A channel post goes through the channel's own calls for replies,
        // edits and deletions, which Chirpy does not make.
        let channel = message.chat.ends_with("@newsletter");
        let editable = !channel && can_edit(message, now);
        let revocable = !channel && can_revoke(message, now);
        let starred = self
            .thread
            .as_ref()
            .is_some_and(|thread| thread.stars.contains(&message.id));
        let pinned = self
            .thread
            .as_ref()
            .is_some_and(|thread| thread.is_pinned(&message.id));
        let text = match &message.content {
            Content::Text { text, .. } => Some(text.clone()),
            _ => None,
        };
        // Copy text copies the words swept in this message, when some are.
        let text = self
            .swept
            .as_ref()
            .and_then(|swept| swept.words_in(&format!("body-{}", message.id)))
            .map(str::to_owned)
            .or(text);
        // The downloaded file, with the name to offer when it is saved.
        let file = message.content.media().and_then(|media| {
            let path = media.path.clone()?;
            let name = chirpy_core::messages::attachment_name(&message.content, &path);
            Some((path, name))
        });
        // A downloaded photo goes on the clipboard as a picture.
        let picture = match &message.content {
            Content::Image { media, .. } => media.path.clone(),
            _ => None,
        };
        // Asks the phone again for what came before this message, to fill a
        // gap in the history; a message not on WhatsApp yet anchors nothing.
        let reloadable = !matches!(
            message.status,
            chirpy_core::model::Delivery::Pending | chirpy_core::model::Delivery::Failed
        ) && self
            .thread
            .as_ref()
            .is_some_and(|thread| self.connected(&thread.key.account));
        let id = message.id.clone();
        let shell = cx.entity().downgrade();
        let locale = self.locale;
        move |menu, _, _| {
            let act = |run: fn(&mut Shell, &str, &mut Window, &mut Context<Shell>)| {
                let shell = shell.clone();
                let id = id.clone();
                move |_: &ClickEvent, window: &mut Window, cx: &mut gpui::App| {
                    let _ = shell.update(cx, |shell, cx| run(shell, &id, window, cx));
                }
            };
            let mut menu = menu;
            if !revoked && !channel {
                menu = menu.item(
                    PopupMenuItem::new(translated(locale, "Reply")).on_click(act(Shell::reply_to)),
                );
            }
            if let Some(text) = text.clone() {
                menu = menu.item(
                    PopupMenuItem::new(translated(locale, "Copy text")).on_click(
                        move |_, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(text.clone()))
                        },
                    ),
                );
            }
            if let Some(path) = picture.clone() {
                let copy = shell.clone();
                menu = menu.item(
                    PopupMenuItem::new(translated(locale, "Copy image")).on_click(
                        move |_, _, cx| {
                            let _ = copy.update(cx, |shell, _| {
                                if let Some(thread) = &shell.thread {
                                    shell.manager.send_in_chat(
                                        &thread.key,
                                        Command::PrepareClipboardImage(path.clone()),
                                    );
                                }
                            });
                        },
                    ),
                );
            }
            if let Some((path, name)) = file.clone() {
                let (save, show) = (shell.clone(), shell.clone());
                let (message, source) = (id.clone(), path.clone());
                menu = menu
                    .item(PopupMenuItem::new(translated(locale, "Save as…")).on_click(
                        move |_, _, cx| {
                            let _ = save.update(cx, |shell, _| {
                                if let Some(thread) = &shell.thread {
                                    shell.manager.send_in_chat(
                                        &thread.key,
                                        Command::SaveAttachmentAs {
                                            source: path.clone(),
                                            name: name.clone(),
                                        },
                                    );
                                }
                            });
                        },
                    ))
                    .item(
                        PopupMenuItem::new(translated(locale, "Show in folder")).on_click(
                            move |_, _, cx| {
                                let _ = show.update(cx, |shell, _| {
                                    if let Some(thread) = &shell.thread {
                                        shell.manager.send_in_chat(
                                            &thread.key,
                                            Command::ShowFileInFolder {
                                                chat: thread.key.chat.clone(),
                                                message: message.clone(),
                                                path: source.clone(),
                                            },
                                        );
                                    }
                                });
                            },
                        ),
                    );
            }
            if !revoked {
                let label = if starred {
                    translated(locale, "Unstar")
                } else {
                    translated(locale, "Star")
                };
                menu = menu.item(PopupMenuItem::new(label).on_click(act(Shell::toggle_star)));
                let label = if pinned {
                    translated(locale, "Unpin message")
                } else {
                    translated(locale, "Pin message")
                };
                menu = menu.item(PopupMenuItem::new(label).on_click(act(Shell::toggle_pin)));
            }
            if forwardable {
                menu = menu.item(
                    PopupMenuItem::new(translated(locale, "Forward…"))
                        .on_click(act(Shell::start_forward)),
                );
            }
            if selectable {
                menu = menu.item(
                    PopupMenuItem::new(translated(locale, "Select"))
                        .on_click(act(Shell::start_select)),
                );
            }
            if editable {
                menu = menu.item(
                    PopupMenuItem::new(translated(locale, "Edit")).on_click(act(Shell::start_edit)),
                );
            }
            if has_info {
                menu = menu.item(
                    PopupMenuItem::new(translated(locale, "Message info"))
                        .on_click(act(Shell::show_message_info)),
                );
            }
            if reloadable {
                menu = menu.item(
                    PopupMenuItem::new(translated(locale, "Reload earlier messages"))
                        .on_click(act(Shell::reload_history)),
                );
            }
            menu = menu.separator();
            if revocable {
                menu = menu.item(
                    PopupMenuItem::new(translated(locale, "Delete for everyone"))
                        .on_click(act(Shell::revoke)),
                );
            }
            menu.item(
                PopupMenuItem::new(translated(locale, "Delete for me"))
                    .on_click(act(Shell::delete_for_me)),
            )
        }
    }

    /// Asks the phone for the messages before `id` again, for a gap inside
    /// the chat's history; they arrive as any history does.
    fn reload_history(&mut self, id: &str, _: &mut Window, cx: &mut Context<Self>) {
        let Some(thread) = &self.thread else {
            return;
        };
        let key = thread.key.clone();
        self.manager.send_in_chat(
            &key,
            Command::ReloadHistory {
                chat: key.chat.clone(),
                message: id.to_owned(),
            },
        );
        self.toast(
            translated(self.locale, "Requesting earlier messages from your phone"),
            cx,
        );
    }

    pub(crate) fn message(&self, id: &str) -> Option<&Message> {
        let thread = self.thread.as_ref()?;
        thread.messages.iter().find(|message| message.id == id)
    }

    /// Takes the open chat to the message `id`, loading older history
    /// toward it when it is not on screen yet.
    pub(crate) fn go_to_message(&mut self, id: &str, cx: &mut Context<Self>) {
        self.pending_reveal = Some(id.to_owned());
        if let Some(thread) = &mut self.thread {
            thread.until_asked = None;
        }
        self.reveal_pending(cx);
    }

    /// Quotes `id` in the next message.
    pub(crate) fn reply_to(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(message) = self.message(id) else {
            return;
        };
        let who = if message.from_me {
            translated(self.locale, "You").to_string()
        } else {
            self.thread
                .as_ref()
                .and_then(|thread| {
                    self.manager.store().person_name(
                        &thread.key.account,
                        &message.sender,
                        message.sender_name.as_deref(),
                    )
                })
                .unwrap_or_default()
        };
        let reply = Reply {
            id: message.id.clone(),
            who,
            summary: chirpy_core::text_markup::plain(&message.summary_in(self.locale), &[]),
        };
        if let Some(thread) = &mut self.thread {
            thread.editing = None;
            thread.reply = Some(reply);
            // A quote names a message of this number's chat, so the reply
            // goes out from it.
            thread.sender = thread.key.account.clone();
            thread
                .composer
                .update(cx, |composer, cx| composer.focus(window, cx));
        }
        cx.notify();
    }

    /// Puts one of our text messages back in the composer to be edited.
    pub(crate) fn start_edit(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(message) = self.message(id) else {
            return;
        };
        let Content::Text { text, .. } = &message.content else {
            return;
        };
        if !can_edit(message, chirpy_core::util::now()) {
            return;
        }
        let text = text.clone();
        let Some(thread) = &mut self.thread else {
            return;
        };
        thread.reply = None;
        thread.editing = Some(id.to_string());
        thread.sender = thread.key.account.clone();
        thread.composer.update(cx, |composer, cx| {
            composer.set_value(text, window, cx);
            composer.focus(window, cx);
        });
        cx.notify();
    }

    /// Leaves `emoji` on `id`, or takes our reaction back with an empty one.
    /// Leaves `emoji` on the open chat's message `id` (an empty one takes
    /// ours back).
    pub(crate) fn react_to(&mut self, id: &str, emoji: &str, cx: &mut Context<Self>) {
        let Some(thread) = &self.thread else {
            return;
        };
        let command = Command::React {
            chat: thread.key.chat.clone(),
            message: id.to_string(),
            emoji: emoji.to_string(),
        };
        let key = thread.key.clone();
        self.manager.send_in_chat(&key, command);
        cx.notify();
    }

    pub(crate) fn toggle_star(&mut self, id: &str, _: &mut Window, cx: &mut Context<Self>) {
        let Some(thread) = &self.thread else {
            return;
        };
        let command = Command::SetStar {
            chat: thread.key.chat.clone(),
            message: id.to_string(),
            starred: !thread.stars.contains(id),
        };
        let key = thread.key.clone();
        self.manager.send_in_chat(&key, command);
        cx.notify();
    }

    fn revoke(&mut self, id: &str, _: &mut Window, cx: &mut Context<Self>) {
        let Some(thread) = &self.thread else {
            return;
        };
        let command = Command::Revoke {
            chat: thread.key.chat.clone(),
            id: id.to_string(),
        };
        let key = thread.key.clone();
        self.manager.send_in_chat(&key, command);
        cx.notify();
    }

    pub(crate) fn delete_for_me(&mut self, id: &str, _: &mut Window, cx: &mut Context<Self>) {
        let Some(thread) = &self.thread else {
            return;
        };
        let command = Command::DeleteLocal {
            chat: thread.key.chat.clone(),
            id: id.to_string(),
        };
        let key = thread.key.clone();
        self.manager.send_in_chat(&key, command);
        cx.notify();
    }
}

/// The card WhatsApp attached for a link: its picture, its title, a line of
/// its description and its site. Clicking it opens the link. `large` is the
/// picture fetched from WhatsApp's servers, drawn across the card; until it
/// is there, and for a link without one, `small` (the one inside the message)
/// sits beside the words.
fn link_card(
    id: &str,
    preview: &LinkPreview,
    large: Option<std::path::PathBuf>,
    small: Option<std::sync::Arc<gpui::Image>>,
    tokens: &Tokens,
) -> impl IntoElement {
    let url = preview.url.clone();
    let site = url
        .split("://")
        .nth(1)
        .unwrap_or(&url)
        .split('/')
        .next()
        .unwrap_or_default()
        .to_string();
    let words = v_flex()
        .flex_1()
        .min_w_0()
        .when_some(preview.title.clone(), |card, title| {
            card.child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .line_clamp(2)
                    .child(title),
            )
        })
        .when_some(preview.description.clone(), |card, description| {
            card.child(
                div()
                    .text_color(tokens.muted_foreground)
                    .line_clamp(2)
                    .child(description),
            )
        })
        .child(div().text_color(tokens.muted_foreground).child(site));
    let card = div()
        .id(SharedString::from(format!("preview-{id}")))
        .max_w(px(LINK_CARD))
        .rounded(px(6.))
        .overflow_hidden()
        .bg(tokens.muted)
        .reachable(tokens)
        .cursor_pointer()
        .text_size(size::meta())
        .on_click(move |_: &ClickEvent, window, cx| crate::invite::open_url(&url, window, cx));
    match large {
        Some(large) => card
            .w(px(LINK_CARD))
            .flex()
            .flex_col()
            .child(
                img(large)
                    .w_full()
                    .h(px(LINK_CARD / LINK_SHAPE))
                    .object_fit(ObjectFit::Cover),
            )
            .child(div().px(px(8.)).py(px(6.)).child(words)),
        // The picture inside the message is small, so it is drawn small:
        // enlarged to the card's width it would only be a blur.
        None => card
            .flex()
            .gap(px(8.))
            .items_start()
            .px(px(8.))
            .py(px(6.))
            .when_some(small, |card, small| {
                card.child(
                    img(small)
                        .size(px(LINK_SMALL))
                        .flex_shrink_0()
                        .rounded(px(4.))
                        .object_fit(ObjectFit::Cover),
                )
            })
            .child(words),
    }
}

/// The width of a link's card.
const LINK_CARD: f32 = 360.;
/// The shape a link's larger picture is cut to, width to height: the shape
/// pages make their preview pictures in.
const LINK_SHAPE: f32 = 1.91;
/// The side of the small picture beside a link card's words.
const LINK_SMALL: f32 = 64.;

/// A centred pill across the message list: a day, or where unread begins.
fn divider(text: impl Into<SharedString>, tokens: &Tokens) -> impl IntoElement {
    h_flex().w_full().justify_center().py(px(8.)).child(
        div()
            .px(px(10.))
            .py(px(2.))
            .rounded_full()
            .bg(tokens.muted)
            .text_size(size::meta())
            .text_color(tokens.muted_foreground)
            .child(text.into()),
    )
}

/// Reactions grouped by emoji, in the order first left, each with how many
/// left it and whether we did.
fn tally(reactions: &[Reaction]) -> Vec<(String, usize, bool)> {
    let mut tallied: Vec<(String, usize, bool)> = Vec::new();
    for reaction in reactions
        .iter()
        .filter(|reaction| !reaction.emoji.is_empty())
    {
        match tallied
            .iter_mut()
            .find(|(emoji, ..)| *emoji == reaction.emoji)
        {
            Some((_, count, ours)) => {
                *count += 1;
                *ours |= reaction.from_me;
            }
            None => tallied.push((reaction.emoji.clone(), 1, reaction.from_me)),
        }
    }
    tallied
}

/// The delivery marks on one of our messages, drawn as icons: two
/// check marks typed as text sat a space apart.
fn ticks(
    status: chirpy_core::model::Delivery,
    tokens: &Tokens,
) -> Option<impl IntoElement + use<>> {
    use chirpy_core::model::Delivery;
    let (icon, color) = match status {
        Delivery::Pending => (IconName::Clock, tokens.muted_foreground),
        Delivery::Sent => (IconName::Check, tokens.muted_foreground),
        Delivery::Delivered => (IconName::CheckCheck, tokens.muted_foreground),
        Delivery::Read | Delivery::Played => (IconName::CheckCheck, tokens.accent),
        Delivery::Failed => (IconName::CircleAlert, tokens.warning),
        Delivery::None => return None,
    };
    Some(icon_of(icon, color).size(px(14.)))
}

/// The two check marks of a delivered or read message, for the message's
/// details.
pub(crate) fn check_marks(color: gpui::Hsla) -> impl IntoElement {
    icon_of(IconName::CheckCheck, color).size(px(14.))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reactions_are_counted_per_emoji_and_ours_is_marked() {
        let reaction = |sender: &str, emoji: &str, from_me| Reaction {
            sender: sender.into(),
            from_me,
            emoji: emoji.into(),
        };
        let tallied = tally(&[
            reaction("a", "👍", false),
            reaction("b", "❤️", false),
            reaction("me", "👍", true),
            reaction("c", "", false),
        ]);
        assert_eq!(
            tallied,
            vec![("👍".into(), 2, true), ("❤️".into(), 1, false)]
        );
    }
}
