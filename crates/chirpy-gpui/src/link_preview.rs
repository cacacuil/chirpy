//! The card above the composer that previews the first link being typed.
//!
//! Half a second after typing stops, a link the text holds is asked for
//! (`FetchLinkPreview`, answered by `Event::LinkPreview`). The card says it
//! is loading, then shows the page's title, description and picture, and has
//! an X that drops it for this link. A message sent while the card is ready
//! carries it; one sent while it is still loading goes out plain. Nothing is
//! asked while the phone has link previews off, while a message is being
//! edited, while files are staged, or in a chat that cannot be written to.

use std::sync::Arc;
use std::time::Duration;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, ClickEvent, Context, FontWeight, InteractiveElement, IntoElement, ObjectFit,
    ParentElement, RenderImage, StatefulInteractiveElement as _, Styled, StyledImage as _, div,
    img,
};
use gpui_component::{h_flex, v_flex};
use gpui_kit_assets::IconName;

use chirpy_core::backend::{Command, Event};
use chirpy_core::model::{AccountId, ComposedPreview};
use chirpy_core::safety::composer_link;
use chirpy_core::store::ChatKey;

use crate::conversation::Thread;
use crate::scale::px;
use crate::shell::Shell;
use crate::theme::{Tokens, size};
use crate::widgets::{Reachable as _, icon_of, translated};

/// How long the text rests before its link is asked for.
const PAUSE: Duration = Duration::from_millis(500);

/// The preview of the link in the composer.
pub(crate) struct Preview {
    /// The link it was asked for.
    pub(crate) url: String,
    pub(crate) state: PreviewState,
}

/// Where a preview is.
pub(crate) enum PreviewState {
    /// Asked for; the card says so.
    Loading,
    /// Shown above the composer and sent with the message.
    Ready {
        preview: ComposedPreview,
        picture: Option<Arc<RenderImage>>,
    },
    /// Taken away with its X, or nothing usable came back: no card, and this
    /// link is not asked for again.
    Dismissed,
}

/// The preview a message with `text` would carry: only a ready one, for
/// the link `text` still holds.
fn carried(shown: Option<&Preview>, text: &str) -> Option<ComposedPreview> {
    let shown = shown?;
    match &shown.state {
        PreviewState::Ready { preview, .. }
            if composer_link(text).as_deref() == Some(shown.url.as_str()) =>
        {
            Some(preview.clone())
        }
        _ => None,
    }
}

impl Thread {
    /// The preview a message with `text` would carry now.
    pub(crate) fn preview_for(&self, text: &str) -> Option<ComposedPreview> {
        carried(self.preview.as_ref(), text)
    }
}

impl Shell {
    /// The composer's text changed: ask for its link once it has rested.
    pub(crate) fn watch_link_preview(&mut self, cx: &mut Context<Self>) {
        let Some(thread) = &mut self.thread else {
            return;
        };
        thread.preview_pause += 1;
        let (key, generation) = (thread.key.clone(), thread.preview_pause);
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(PAUSE).await;
            this.update(cx, |this, cx| this.ask_link_preview(&key, generation, cx))
                .ok();
        })
        .detach();
    }

    /// Asks for the composer's link, or drops the card when there is none to
    /// ask for; nothing when typing went on since `generation`.
    fn ask_link_preview(&mut self, key: &ChatKey, generation: u64, cx: &mut Context<Self>) {
        let off = self.previews_off.contains(&key.account);
        let writable = self
            .manager
            .store()
            .chat(key)
            .is_some_and(|chat| chat.can_send());
        let Some(thread) = &mut self.thread else {
            return;
        };
        if &thread.key != key || thread.preview_pause != generation {
            return;
        }
        let allowed = writable && !off && thread.editing.is_none() && thread.attached.is_empty();
        let link = allowed
            .then(|| composer_link(&thread.composer.read(cx).value()))
            .flatten();
        let Some(url) = link else {
            // No link to preview: no card, and a dismissed one is forgotten
            // with its text.
            thread.preview = None;
            cx.notify();
            return;
        };
        if thread
            .preview
            .as_ref()
            .is_some_and(|shown| shown.url == url)
        {
            return;
        }
        thread.preview = Some(Preview {
            url: url.clone(),
            state: PreviewState::Loading,
        });
        self.manager
            .send_in_chat(key, Command::FetchLinkPreview { url });
        cx.notify();
    }

    /// Takes what an account says about link previews.
    pub(crate) fn follow_link_previews(
        &mut self,
        account: &AccountId,
        event: &Event,
        cx: &mut Context<Self>,
    ) {
        match event {
            Event::LinkPreviewsDisabled(disabled) => {
                if *disabled {
                    self.previews_off.insert(account.clone());
                    if let Some(thread) = self.thread.as_mut().filter(|t| &t.key.account == account)
                    {
                        thread.preview = None;
                    }
                } else {
                    self.previews_off.remove(account);
                    // Turned back on, the text is asked about afresh.
                    self.watch_link_preview(cx);
                }
            }
            Event::LinkPreview { url, preview } => {
                let Some(thread) = self.thread.as_mut().filter(|t| &t.key.account == account)
                else {
                    return;
                };
                if let Some(shown) = thread.preview.as_mut().filter(|shown| {
                    &shown.url == url && matches!(shown.state, PreviewState::Loading)
                }) {
                    shown.state = match preview {
                        Some(preview) => PreviewState::Ready {
                            picture: picture_of(preview),
                            preview: preview.clone(),
                        },
                        // Nothing usable: no card, and no asking again.
                        None => PreviewState::Dismissed,
                    };
                }
            }
            _ => {}
        }
    }

    /// The card, while the text still holds the link it is for.
    pub(crate) fn link_preview_card(
        &self,
        thread: &Thread,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let shown = thread.preview.as_ref()?;
        if thread.editing.is_some()
            || !thread.attached.is_empty()
            || composer_link(&thread.composer.read(cx).value()).as_deref() != Some(&shown.url)
        {
            return None;
        }
        let (preview, picture) = match &shown.state {
            PreviewState::Dismissed => return None,
            PreviewState::Loading => {
                return Some(
                    div()
                        .px(px(10.))
                        .py(px(6.))
                        .rounded(px(6.))
                        .bg(tokens.muted)
                        .text_size(size::meta())
                        .text_color(tokens.muted_foreground)
                        .child(translated(self.locale, "Loading preview…"))
                        .into_any_element(),
                );
            }
            PreviewState::Ready { preview, picture } => (&preview.preview, picture),
        };
        let site = shown
            .url
            .split("://")
            .nth(1)
            .unwrap_or(&shown.url)
            .split('/')
            .next()
            .unwrap_or_default()
            .to_owned();
        Some(
            h_flex()
                .id("composer-link-preview")
                .gap(px(10.))
                .px(px(10.))
                .py(px(6.))
                .rounded(px(6.))
                .border_l_2()
                .border_color(tokens.accent)
                .bg(tokens.muted)
                .text_size(size::meta())
                .when_some(picture.clone(), |card, picture| {
                    card.child(
                        img(picture)
                            .size(px(48.))
                            .flex_shrink_0()
                            .rounded(px(4.))
                            .object_fit(ObjectFit::Cover),
                    )
                })
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .when_some(preview.title.clone(), |text, title| {
                            text.child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .truncate()
                                    .child(title),
                            )
                        })
                        .when_some(preview.description.clone(), |text, description| {
                            text.child(
                                div()
                                    .text_color(tokens.muted_foreground)
                                    .line_clamp(2)
                                    .child(description),
                            )
                        })
                        .child(
                            div()
                                .truncate()
                                .text_color(tokens.muted_foreground)
                                .child(site),
                        ),
                )
                .child(
                    div()
                        .id("dismiss-link-preview")
                        .flex_shrink_0()
                        .reachable(tokens)
                        .labelled(translated(self.locale, "Remove link preview"))
                        .cursor_pointer()
                        .child(icon_of(IconName::X, tokens.muted_foreground))
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            if let Some(shown) =
                                this.thread.as_mut().and_then(|t| t.preview.as_mut())
                            {
                                shown.state = PreviewState::Dismissed;
                            }
                            cx.notify();
                        })),
                )
                .into_any_element(),
        )
    }
}

/// The preview's picture, decoded for the card.
fn picture_of(preview: &ComposedPreview) -> Option<Arc<RenderImage>> {
    let bytes = preview.thumbnail.as_deref()?;
    let decoded = image::load_from_memory(bytes).ok()?.to_rgba8();
    let (width, height) = decoded.dimensions();
    let frame = chirpy_core::image::Rgba::from_unmultiplied(
        width as usize,
        height as usize,
        decoded.as_raw(),
    );
    crate::calls::render_image(&frame)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chirpy_core::model::LinkPreview;

    fn preview(state: PreviewState) -> Preview {
        Preview {
            url: "https://example.com/a".into(),
            state,
        }
    }

    fn ready() -> PreviewState {
        PreviewState::Ready {
            preview: ComposedPreview {
                preview: LinkPreview {
                    url: "https://example.com/a".into(),
                    title: Some("A".into()),
                    description: None,
                },
                thumbnail: None,
            },
            picture: None,
        }
    }

    #[test]
    fn only_a_ready_preview_for_the_same_link_is_sent() {
        let shown = preview(ready());
        assert!(carried(Some(&shown), "see https://example.com/a").is_some());
        // The text moved on to another link, or lost it.
        assert!(carried(Some(&shown), "see https://example.com/b").is_none());
        assert!(carried(Some(&shown), "see nothing").is_none());
        // Still loading, dismissed, or none at all: the message goes plain.
        for state in [PreviewState::Loading, PreviewState::Dismissed] {
            assert!(carried(Some(&preview(state)), "https://example.com/a").is_none());
        }
        assert!(carried(None, "https://example.com/a").is_none());
    }
}
