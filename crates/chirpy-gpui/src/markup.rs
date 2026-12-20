//! WhatsApp's text markup as GPUI text: the core parses it
//! ([`chirpy_core::text_markup::parse`]) and this lays the runs out as one
//! string with highlights, so a message keeps one layout however many runs
//! it has.
//!
//! GPUI's highlights cannot change the font family, so monospace runs are
//! shown on a tinted ground instead of in a fixed-width face.

use std::ops::Range;

use gpui::{
    AnyElement, ElementId, FontStyle, FontWeight, HighlightStyle, InteractiveText, IntoElement,
    SharedString, StrikethroughStyle, StyledText, UnderlineStyle,
};

use chirpy_core::text_markup::{Mention, parse};

use crate::scale::px;
use crate::theme::Tokens;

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
        if self.links.is_empty() {
            return styled.into_any_element();
        }
        let (ranges, targets): (Vec<_>, Vec<_>) = self.links.into_iter().unzip();
        InteractiveText::new(id, styled)
            .on_click(ranges, move |index, window, cx| {
                if let Some(target) = targets.get(index) {
                    crate::invite::open_url(target, window, cx);
                }
            })
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
