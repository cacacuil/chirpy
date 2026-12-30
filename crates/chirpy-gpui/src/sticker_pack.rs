//! A sticker pack someone shared in a chat. Its message is a card with the
//! pack's name, publisher and size; **View stickers** has the worker
//! download the pack (`Command::ViewStickerPack`) and opens a dialog that
//! shows its stickers once they are here, with **Add to my stickers**
//! (`Command::AddStickerPack`), which copies the pack beside the ones made
//! or imported here.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, ClickEvent, Context, FontWeight, InteractiveElement as _, IntoElement, ObjectFit,
    ParentElement, SharedString, StatefulInteractiveElement as _, Styled, StyledImage as _, div,
    img,
};
use gpui_component::{h_flex, v_flex};
use gpui_kit_assets::IconName;

use chirpy_core::backend::{Command, Event};
use chirpy_core::i18n::{self, Locale};
use chirpy_core::model::{AccountId, Message, StickerPack};

use crate::scale::px;
use crate::shell::{Overlay, Shell};
use crate::theme::{Tokens, size};
use crate::widgets::{Look, Reachable as _, button, icon_of, translated};

/// The side of one sticker in the dialog.
const TILE: f32 = 84.;

/// The pack the dialog shows, for the number whose chat it was shared in.
pub(crate) struct Preview {
    account: AccountId,
    /// The pack and its publisher, once downloaded.
    pack: Option<(StickerPack, String)>,
}

/// The line under a pack's name: who published it and how many stickers.
fn detail(locale: Locale, publisher: &str, count: u32) -> String {
    let stickers = i18n::fill(
        &i18n::ngettext(locale, "{n} sticker", "{n} stickers", count),
        &[("n", &count.to_string())],
    );
    match publisher.trim() {
        "" => stickers,
        publisher => format!("{publisher} · {stickers}"),
    }
}

impl Shell {
    /// The card of a shared sticker pack.
    pub(crate) fn pack_card(
        &self,
        message: &Message,
        name: &str,
        publisher: &str,
        count: u32,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = message.id.clone();
        h_flex()
            .w(px(260.))
            .gap(px(10.))
            .items_start()
            .child(icon_of(IconName::Sticker, tokens.accent))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(2.))
                    .child(
                        div()
                            .font_weight(FontWeight::MEDIUM)
                            .truncate()
                            .child(name.to_owned()),
                    )
                    .child(
                        div()
                            .text_size(size::meta())
                            .text_color(tokens.muted_foreground)
                            .child(detail(self.locale, publisher, count)),
                    )
                    .child(
                        div()
                            .id(SharedString::from(format!("view-pack-{}", message.id)))
                            .reachable(tokens)
                            .text_size(size::meta())
                            .text_color(tokens.accent)
                            .cursor_pointer()
                            .hover(|style| style.underline())
                            .child(translated(self.locale, "View stickers"))
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.view_pack(&id, cx)
                            })),
                    ),
            )
            .into_any_element()
    }

    /// Opens the dialog on the pack of message `id` and asks for its
    /// stickers.
    fn view_pack(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(thread) = &self.thread else {
            return;
        };
        self.manager.send_in_chat(
            &thread.key,
            Command::ViewStickerPack {
                chat: thread.key.chat.clone(),
                message: id.to_owned(),
            },
        );
        self.pack_preview = Some(Preview {
            account: thread.key.account.clone(),
            pack: None,
        });
        self.overlay = Some(Overlay::StickerPack);
        cx.notify();
    }

    /// Takes the pack the worker downloaded, or says why it could not.
    pub(crate) fn follow_pack(
        &mut self,
        account: &AccountId,
        event: &Event,
        cx: &mut Context<Self>,
    ) {
        let Event::StickerPackPreview(result) = event else {
            return;
        };
        let Some(preview) = self
            .pack_preview
            .as_mut()
            .filter(|preview| &preview.account == account)
        else {
            return;
        };
        match result {
            Ok(found) => preview.pack = Some(found.clone()),
            Err(error) => {
                self.close_pack();
                self.toast(error.clone(), cx);
            }
        }
        cx.notify();
    }

    /// Lets the pack's dialog go.
    pub(crate) fn close_pack(&mut self) {
        self.pack_preview = None;
        if matches!(self.overlay, Some(Overlay::StickerPack)) {
            self.overlay = None;
        }
    }

    /// The dialog: the pack's stickers, or that they are on their way.
    pub(crate) fn pack_panel(&self, tokens: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let locale = self.locale;
        let found = self
            .pack_preview
            .as_ref()
            .and_then(|preview| preview.pack.as_ref());
        let title = |text: SharedString| {
            div()
                .text_size(size::title())
                .font_weight(FontWeight::SEMIBOLD)
                .child(text)
        };
        let close = button(
            "pack-close",
            translated(locale, "Close"),
            Look::Plain,
            tokens,
        )
        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
            this.close_pack();
            cx.notify();
        }));
        let Some((pack, publisher)) = found else {
            return v_flex()
                .gap(px(12.))
                .child(title(translated(locale, "Sticker pack")))
                .child(
                    div()
                        .text_color(tokens.muted_foreground)
                        .child(translated(locale, "Downloading the pack…")),
                )
                .child(h_flex().justify_end().child(close))
                .into_any_element();
        };
        let (dir, name) = (pack.dir.clone(), pack.name.clone());
        v_flex()
            .gap(px(12.))
            .child(title(pack.name.clone().into()))
            .when(!publisher.trim().is_empty(), |column| {
                column.child(
                    div()
                        .text_color(tokens.muted_foreground)
                        .child(publisher.clone()),
                )
            })
            .child(
                h_flex()
                    .id("pack-stickers")
                    .max_h(px(340.))
                    .overflow_y_scroll()
                    .flex_wrap()
                    .gap(px(4.))
                    .children(pack.stickers.iter().enumerate().map(|(index, path)| {
                        // An id, or GPUI keeps the picture on its first frame.
                        img(path.clone())
                            .id(("pack-sticker", index))
                            .size(px(TILE))
                            .object_fit(ObjectFit::Contain)
                    })),
            )
            .child(
                h_flex().justify_end().gap(px(8.)).child(close).child(
                    button(
                        "pack-add",
                        translated(locale, "Add to my stickers"),
                        Look::Primary,
                        tokens,
                    )
                    .on_click(cx.listener(
                        move |this, _: &ClickEvent, _, cx| {
                            if let Some(preview) = &this.pack_preview {
                                this.manager.send(
                                    &preview.account,
                                    Command::AddStickerPack {
                                        dir: dir.clone(),
                                        name: name.clone(),
                                    },
                                );
                            }
                            this.close_pack();
                            cx.notify();
                        },
                    )),
                ),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pack_names_its_publisher_only_when_it_has_one() {
        let locale = Locale::English;
        assert_eq!(
            detail(locale, "Studio Lume", 12),
            "Studio Lume · 12 stickers"
        );
        assert_eq!(detail(locale, "  ", 1), "1 sticker");
    }
}
