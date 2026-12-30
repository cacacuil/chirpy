//! WhatsApp's text markup as GPUI text: the core parses it
//! ([`chirpy_core::text_markup::parse`]) and this lays the runs out as one
//! string with highlights, so a message keeps one layout however many runs
//! it has.
//!
//! GPUI's highlights cannot change the font family, so monospace runs are
//! shown on a tinted ground instead of in a fixed-width face.
//!
//! GPUI's text cannot be selected either, so a message's words are swept
//! here: the mouse is followed over the text's own layout, the swept run is
//! one more highlight, and the copy keys take it ([`Swept`]). One text at a
//! time: sweeping does not cross from one bubble into the next.

use std::ops::Range;

use gpui::{
    AnyElement, Context, CursorStyle, DispatchPhase, ElementId, FontStyle, FontWeight,
    HighlightStyle, InteractiveElement as _, InteractiveText, IntoElement, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement as _, SharedString,
    StrikethroughStyle, Styled as _, StyledText, TextLayout, UnderlineStyle, WeakEntity, Window,
    div,
};

use chirpy_core::text_markup::{Mention, parse};

use crate::scale::px;
use crate::shell::Shell;
use crate::theme::Tokens;
use crate::widgets::translated;

/// The words swept in one message's text.
#[derive(Clone, Debug)]
pub(crate) struct Swept {
    /// Which text they are in: its element's id.
    key: SharedString,
    /// That text, as shown.
    text: SharedString,
    /// Where the sweep began and where it has reached, in bytes.
    anchor: usize,
    head: usize,
    /// The mouse is still held.
    dragging: bool,
}

impl Swept {
    fn range(&self) -> Range<usize> {
        self.anchor.min(self.head)..self.anchor.max(self.head)
    }

    /// The swept words of the text `key`, if any.
    pub(crate) fn words_in(&self, key: &str) -> Option<&str> {
        (self.key.as_ref() == key).then(|| self.words()).flatten()
    }

    /// The swept words, if any.
    fn words(&self) -> Option<&str> {
        let range = self.range();
        self.text.get(range).filter(|words| !words.is_empty())
    }
}

/// `index` moved back onto a character's start, and inside `text`.
fn boundary(text: &str, index: usize) -> usize {
    let mut index = index.min(text.len());
    while !text.is_char_boundary(index) {
        index -= 1;
    }
    index
}

/// The word around `index`, or the one character there when it is no word's.
fn word_at(text: &str, index: usize) -> Range<usize> {
    let index = boundary(text, index);
    let in_word = |c: char| c.is_alphanumeric() || c == '_' || c == '\'';
    let Some(at) = text[index..].chars().next() else {
        return index..index;
    };
    if !in_word(at) {
        return index..index + at.len_utf8();
    }
    let start = text[..index]
        .char_indices()
        .rev()
        .take_while(|(_, c)| in_word(*c))
        .last()
        .map_or(index, |(start, _)| start);
    let end = text[index..]
        .char_indices()
        .find(|(_, c)| !in_word(*c))
        .map_or(text.len(), |(end, _)| index + end);
    start..end
}

/// The place in the text nearest the mouse.
fn index_at(layout: &TextLayout, position: gpui::Point<gpui::Pixels>) -> usize {
    match layout.index_for_position(position) {
        Ok(index) | Err(index) => index,
    }
}

impl Shell {
    /// A press on a text: one starts a sweep, two take the word, three the
    /// whole text.
    fn sweep_from(
        &mut self,
        key: SharedString,
        text: SharedString,
        index: usize,
        clicks: usize,
        cx: &mut Context<Self>,
    ) {
        let index = boundary(&text, index);
        let (anchor, head) = match clicks {
            0 | 1 => (index, index),
            2 => {
                let word = word_at(&text, index);
                (word.start, word.end)
            }
            _ => (0, text.len()),
        };
        self.swept = Some(Swept {
            key,
            text,
            anchor,
            head,
            dragging: clicks <= 1,
        });
        cx.notify();
    }

    /// The held mouse moved to `index` of the text being swept.
    fn sweep_to(&mut self, key: &SharedString, index: usize, cx: &mut Context<Self>) {
        let Some(swept) = self
            .swept
            .as_mut()
            .filter(|swept| swept.dragging && &swept.key == key)
        else {
            return;
        };
        let index = boundary(&swept.text, index);
        if swept.head != index {
            swept.head = index;
            cx.notify();
        }
    }

    /// The mouse was let go: a press that swept nothing leaves nothing.
    fn sweep_end(&mut self, cx: &mut Context<Self>) {
        let Some(swept) = self.swept.as_mut().filter(|swept| swept.dragging) else {
            return;
        };
        swept.dragging = false;
        if swept.words().is_none() {
            self.swept = None;
        }
        cx.notify();
    }

    /// A press anywhere lets the swept words go; one on a text then starts
    /// its own sweep.
    pub(crate) fn forget_swept(&mut self, cx: &mut Context<Self>) {
        if self.swept.take().is_some() {
            cx.notify();
        }
    }

    /// The copy keys: the swept words, when there are any. Otherwise the
    /// keys go on to whatever field has them.
    pub(crate) fn copy_swept(
        &mut self,
        _: &gpui_component::input::Copy,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(words) = self.swept.as_ref().and_then(Swept::words) else {
            return;
        };
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(words.to_owned()));
        cx.stop_propagation();
        self.toast(translated(self.locale, "Copied"), cx);
    }
}

/// A message body, laid out.
pub struct Body {
    text: SharedString,
    highlights: Vec<(Range<usize>, HighlightStyle)>,
    links: Vec<(Range<usize>, String)>,
}

impl Body {
    /// Parses `text`, naming `mentions` in place of their numbers.
    pub fn new(text: &str, mentions: &[Mention], tokens: &Tokens) -> Self {
        let mut joined = String::with_capacity(text.len());
        let mut highlights = Vec::new();
        let mut links = Vec::new();
        for span in parse(text, mentions) {
            let start = joined.len();
            joined.push_str(&span.text);
            let range = start..joined.len();
            if range.is_empty() {
                continue;
            }
            let mut style = HighlightStyle::default();
            if span.bold {
                style.font_weight = Some(FontWeight::BOLD);
            }
            if span.italic {
                style.font_style = Some(FontStyle::Italic);
            }
            if span.strike {
                style.strikethrough = Some(StrikethroughStyle {
                    thickness: px(1.),
                    color: None,
                });
            }
            if span.mono {
                style.background_color = Some(tokens.muted);
            }
            if span.quote {
                style.color = Some(tokens.muted_foreground);
            }
            if span.mention {
                style.color = Some(tokens.accent);
                style.font_weight = Some(FontWeight::MEDIUM);
            }
            if let Some(link) = span.link {
                style.color = Some(tokens.accent);
                style.underline = Some(UnderlineStyle {
                    thickness: px(1.),
                    color: None,
                    wavy: false,
                });
                links.push((range.clone(), link));
            }
            if style != HighlightStyle::default() {
                highlights.push((range, style));
            }
        }
        Self {
            text: joined.into(),
            highlights,
            links,
        }
    }

    /// The text as shown, markers removed.
    #[cfg(test)]
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The body as an element whose links open in the browser.
    pub fn into_element(self, id: impl Into<ElementId>) -> AnyElement {
        let styled = StyledText::new(self.text).with_highlights(self.highlights);
        linked(id, styled, self.links)
    }

    /// The body as an element whose words can be swept with the mouse and
    /// copied, `swept` being what the window holds swept now.
    pub(crate) fn into_swept_element(
        self,
        key: SharedString,
        swept: Option<&Swept>,
        tokens: &Tokens,
        shell: WeakEntity<Shell>,
    ) -> AnyElement {
        let text = self.text.clone();
        let marked = swept
            .filter(|swept| swept.key == key && swept.text == text)
            .map(Swept::range)
            .filter(|range| !range.is_empty());
        let highlights = match marked {
            Some(range) => {
                let ground = HighlightStyle {
                    background_color: Some(tokens.accent.opacity(0.3)),
                    ..Default::default()
                };
                gpui::combine_highlights(self.highlights, [(range, ground)]).collect()
            }
            None => self.highlights,
        };
        let styled = StyledText::new(self.text).with_highlights(highlights);
        let layout = styled.layout().clone();
        let press = {
            let (shell, key, layout) = (shell.clone(), key.clone(), layout.clone());
            move |event: &MouseDownEvent, _: &mut Window, cx: &mut gpui::App| {
                let index = index_at(&layout, event.position);
                let _ = shell.update(cx, |shell, cx| {
                    shell.sweep_from(key.clone(), text.clone(), index, event.click_count, cx)
                });
            }
        };
        // The held mouse is followed wherever it goes, not only over the
        // text, so a sweep can run past the end of a line.
        let follow = {
            let key = key.clone();
            gpui::canvas(
                |_, _, _| (),
                move |_, (), window, _| {
                    let (moved, layout) = (shell.clone(), layout);
                    window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                        if phase != DispatchPhase::Bubble
                            || event.pressed_button != Some(MouseButton::Left)
                        {
                            return;
                        }
                        let _ = moved.update(cx, |shell, cx| {
                            if shell.swept.as_ref().is_some_and(|swept| swept.dragging) {
                                shell.sweep_to(&key, index_at(&layout, event.position), cx);
                            }
                        });
                    });
                    window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                        if phase == DispatchPhase::Bubble {
                            let _ = shell.update(cx, |shell, cx| shell.sweep_end(cx));
                        }
                    });
                },
            )
            .absolute()
            .size_0()
        };
        div()
            .relative()
            .cursor(CursorStyle::IBeam)
            .on_mouse_down(MouseButton::Left, press)
            .child(linked(key, styled, self.links))
            .child(follow)
            .into_any_element()
    }
}

/// `styled` with its links opening in the browser.
fn linked(
    id: impl Into<ElementId>,
    styled: StyledText,
    links: Vec<(Range<usize>, String)>,
) -> AnyElement {
    if links.is_empty() {
        return styled.into_any_element();
    }
    let (ranges, targets): (Vec<_>, Vec<_>) = links.into_iter().unzip();
    InteractiveText::new(id, styled)
        .on_click(ranges, move |index, window, cx| {
            if let Some(target) = targets.get(index) {
                crate::invite::open_url(target, window, cx);
            }
        })
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_clicks_take_the_word_under_them() {
        let text = "Meet at Café Ünal, don't be late 🙂 ok";
        let word = |at: &str| {
            let index = text.find(at).unwrap();
            &text[word_at(text, index)]
        };
        assert_eq!(word("eet"), "Meet");
        assert_eq!(word("fé"), "Café");
        assert_eq!(word("nal"), "Ünal");
        assert_eq!(word("n't"), "don't");
        assert_eq!(word(","), ",");
        assert_eq!(word("🙂"), "🙂");
        // Past the end, or inside a character: nothing breaks.
        assert_eq!(word_at(text, text.len()), text.len()..text.len());
        let inside = text.find('é').unwrap() + 1;
        assert_eq!(&text[word_at(text, inside)], "Café");
    }

    #[test]
    fn swept_words_are_the_run_between_press_and_release_either_way() {
        let swept = |anchor, head| Swept {
            key: "body-1".into(),
            text: "one two three".into(),
            anchor,
            head,
            dragging: false,
        };
        assert_eq!(swept(4, 7).words(), Some("two"));
        assert_eq!(swept(7, 4).words(), Some("two"), "swept backwards");
        assert_eq!(swept(4, 4).words(), None, "a press alone sweeps nothing");
        assert_eq!(swept(4, 7).words_in("body-1"), Some("two"));
        assert_eq!(swept(4, 7).words_in("body-2"), None, "another bubble's");
    }

    #[test]
    fn markers_go_and_their_runs_are_marked() {
        let tokens = Tokens::light();
        let body = Body::new(
            "*bold* _it_ ~gone~ `code` see example.com @15550100011",
            &[Mention {
                user: "15550100011".into(),
                name: "Mara".into(),
            }],
            &tokens,
        );
        assert_eq!(body.text(), "bold it gone code see example.com @Mara");
        let marked = |word: &str| {
            let start = body.text().find(word).unwrap();
            body.highlights
                .iter()
                .find(|(range, _)| range.start == start)
                .map(|(_, style)| *style)
                .unwrap()
        };
        assert_eq!(marked("bold").font_weight, Some(FontWeight::BOLD));
        assert_eq!(marked("it").font_style, Some(FontStyle::Italic));
        assert!(marked("gone").strikethrough.is_some());
        assert_eq!(marked("code").background_color, Some(tokens.muted));
        assert_eq!(marked("@Mara").color, Some(tokens.accent));
        assert_eq!(body.links.len(), 1);
        assert_eq!(body.links[0].1, "https://example.com");
    }
}
