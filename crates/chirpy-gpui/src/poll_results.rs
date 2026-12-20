//! Who voted for what: the poll's results dialog, opened by "Show votes" on
//! the poll. It reads the poll as the open chat holds it, so a vote that
//! arrives while it is open shows at once. A poll that hides its voters' names
//! shows counts only.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, ClickEvent, Context, FontWeight, IntoElement, ParentElement,
    StatefulInteractiveElement as _, Styled, div,
};
use gpui_component::{h_flex, v_flex};

use chirpy_core::i18n;
use chirpy_core::model::{ChatKind, Content};
use chirpy_core::store::ChatKey;

use crate::scale::px;
use crate::shell::{Overlay, Shell};
use crate::theme::{Tokens, size};
use crate::widgets::{Look, avatar_with, button, translated};

impl Shell {
    /// Opens the results of poll `id` in the open chat.
    pub(crate) fn show_poll_results(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(thread) = &self.thread else {
            return;
        };
        self.overlay = Some(Overlay::PollResults(thread.key.clone(), id.to_owned()));
        cx.notify();
    }

    /// The dialog: the question, then each option with its voters.
    pub(crate) fn poll_results_panel(
        &self,
        key: &ChatKey,
        id: &str,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let locale = self.locale;
        let message = self
            .thread
            .as_ref()
            .filter(|thread| &thread.key == key)
            .and_then(|thread| thread.messages.iter().find(|message| message.id == id));
        let title = div()
            .text_size(size::title())
            .font_weight(FontWeight::SEMIBOLD)
            .child(translated(locale, "Poll results"));
        let Some((question, options, state)) = message.and_then(|message| match &message.content {
            Content::Poll {
                question,
                options,
                state,
            } => Some((question, options, state)),
            _ => None,
        }) else {
            return v_flex()
                .gap(px(12.))
                .child(title)
                .child(
                    div()
                        .text_color(tokens.muted_foreground)
                        .child(translated(locale, "This poll is no longer available.")),
                )
                .child(self.close_row(tokens, cx))
                .into_any_element();
        };
        let store = self.manager.store();
        v_flex()
            .gap(px(12.))
            .child(title)
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(question.clone()),
            )
            .when(!state.history_complete, |column| {
                column.child(
                    div()
                        .text_size(size::meta())
                        .text_color(tokens.muted_foreground)
                        .child(translated(
                            locale,
                            "Earlier votes may still be missing. Results update as they arrive.",
                        )),
                )
            })
            .children(options.iter().enumerate().map(|(index, option)| {
                let count = state.counts.get(index).copied().unwrap_or(0);
                let voters: Vec<_> = state
                    .votes
                    .iter()
                    .filter(|vote| vote.choices.contains(&index))
                    .collect();
                v_flex()
                    .gap(px(6.))
                    .child(
                        h_flex()
                            .gap(px(8.))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(option.clone()),
                            )
                            .child(
                                div()
                                    .text_size(size::meta())
                                    .text_color(tokens.muted_foreground)
                                    .child(
                                        i18n::ngettext(locale, "{} vote", "{} votes", count as u32)
                                            .replace("{}", &count.to_string()),
                                    ),
                            ),
                    )
                    .children(voters.iter().map(|voter| {
                        // Our own vote names us as the contacts do.
                        let name = store
                            .person_name(&key.account, &voter.id, Some(&voter.name))
                            .filter(|_| !voter.from_me)
                            .unwrap_or_else(|| voter.name.clone());
                        h_flex()
                            .gap(px(10.))
                            .child(avatar_with(
                                self.profile_picture(&key.account, &voter.id, false),
                                &name,
                                ChatKind::Direct,
                                tokens,
                            ))
                            .child(
                                v_flex().child(name).child(
                                    div()
                                        .text_size(size::meta())
                                        .text_color(tokens.muted_foreground)
                                        .child(chirpy_core::util::moment_stamp(
                                            locale,
                                            voter.timestamp,
                                        )),
                                ),
                            )
                    }))
                    .when(!state.hide_voter_names && voters.len() < count, |column| {
                        column.child(
                            div()
                                .text_size(size::meta())
                                .text_color(tokens.muted_foreground)
                                .child(translated(
                                    locale,
                                    "Participant details are not available yet",
                                )),
                        )
                    })
            }))
            .child(self.close_row(tokens, cx))
            .into_any_element()
    }
}

/// The "Show votes" button under a poll.
pub(crate) fn show_votes_button(
    id: &str,
    enabled: bool,
    locale: i18n::Locale,
    tokens: &Tokens,
    cx: &mut Context<Shell>,
) -> AnyElement {
    let message = id.to_owned();
    button(
        gpui::SharedString::from(format!("poll-votes-{id}")),
        translated(locale, "Show votes"),
        Look::Plain,
        tokens,
    )
    .when(!enabled, |button| button.opacity(0.6))
    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
        if enabled {
            this.show_poll_results(&message, cx);
        }
    }))
    .into_any_element()
}
