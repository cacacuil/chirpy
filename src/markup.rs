//! WhatsApp message markup for egui.
//!
//! `*bold*`, `_italic_`, `~struck~`, `` `mono` ``, fenced blocks, `> `
//! quotes, `* ` lists, links, phone numbers, email addresses, and named
//! `@mentions`. Emoji go through [`crate::emoji`].

use std::ops::Range;
use std::sync::Arc;

use egui::text::LayoutJob;
use egui::{Color32, FontId, Galley, Pos2, Stroke, TextFormat};
use fastframe_text::snap_to_pixels;

use crate::text_markup::parse;
pub use crate::text_markup::{Mention, links, name_mentions, plain};

use crate::bidi;
use crate::emoji;
use crate::theme;

#[derive(Clone, Copy, Debug)]
pub struct Style {
    pub size: f32,
    pub color: Color32,
    pub secondary: Color32,
    pub link: Color32,
    pub mention: Color32,
}

/// Message text prepared for painting.
pub struct Text {
    pub galley: Arc<Galley>,
    placements: Vec<String>,
    /// Character ranges linked to web addresses.
    pub links: Vec<(Range<usize>, String)>,
    /// Whether the message is emoji-only and should use a larger size.
    pub big: bool,
    accessible_text: String,
}

impl Text {
    /// Emoji sequences represented by placeholder glyphs.
    pub fn placements(&self) -> &[String] {
        &self.placements
    }

    /// Returns the link at a character index.
    pub fn link_at(&self, character: usize) -> Option<&str> {
        self.links
            .iter()
            .find(|(range, _)| range.contains(&character))
            .map(|(_, url)| url.as_str())
    }
}

/// Lays text out within `max_width`.
pub fn layout(
    ui: &egui::Ui,
    text: &str,
    mentions: &[Mention],
    style: &Style,
    max_width: f32,
) -> Text {
    let prepared = prepared(ui, text, mentions, style);
    let mut job = prepared.job.clone();
    job.wrap.max_width = max_width;
    // egui keeps the galley for a job it laid out last frame, and lays it out
    // again when its fonts change, so only the parse above is cached here.
    let galley = bidi::layout_job(ui, job);
    Text {
        galley,
        placements: prepared.placements.clone(),
        links: prepared.links.clone(),
        big: prepared.big,
        accessible_text: prepared.accessible_text.clone(),
    }
}

/// A message's text parsed into styled runs, before it is wrapped to a width.
struct Prepared {
    job: LayoutJob,
    placements: Vec<String>,
    links: Vec<(Range<usize>, String)>,
    big: bool,
    accessible_text: String,
}

/// Parsed texts kept between frames. Scrolling a chat of long messages spent
/// a third of each frame parsing markup, links and emoji it had parsed the
/// frame before.
#[derive(Default)]
struct Cache {
    entries: std::collections::HashMap<u64, (Arc<Prepared>, u64)>,
}

/// Parsed texts kept before the ones not drawn in the last two frames go.
const CACHE_ENTRIES: usize = 2048;

fn cache(ctx: &egui::Context) -> Arc<std::sync::Mutex<Cache>> {
    ctx.data_mut(|data| {
        data.get_temp_mut_or_default::<Arc<std::sync::Mutex<Cache>>>(egui::Id::unique(
            "chirpy-markup-cache",
        ))
        .clone()
    })
}

/// Drops every parsed text: the emoji placeholders were measured with the
/// fonts in place when they were parsed.
pub fn fonts_changed(ctx: &egui::Context) {
    cache(ctx)
        .lock()
        .unwrap_or_else(|poison| poison.into_inner())
        .entries
        .clear();
}

/// What a parse depends on: everything but the width it is wrapped to.
fn cache_key(ui: &egui::Ui, text: &str, mentions: &[Mention], style: &Style) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    text.hash(&mut hasher);
    for mention in mentions {
        mention.user.hash(&mut hasher);
        mention.name.hash(&mut hasher);
    }
    mentions.len().hash(&mut hasher);
    style.size.to_bits().hash(&mut hasher);
    for color in [style.color, style.secondary, style.link, style.mention] {
        color.to_array().hash(&mut hasher);
    }
    ui.pixels_per_point().to_bits().hash(&mut hasher);
    hasher.finish()
}

fn prepared(ui: &egui::Ui, text: &str, mentions: &[Mention], style: &Style) -> Arc<Prepared> {
    let key = cache_key(ui, text, mentions, style);
    let frame = ui.ctx().cumulative_frame_nr();
    let cache = cache(ui.ctx());
    if let Some((prepared, used)) = cache
        .lock()
        .unwrap_or_else(|poison| poison.into_inner())
        .entries
        .get_mut(&key)
    {
        *used = frame;
        return Arc::clone(prepared);
    }
    let prepared = Arc::new(prepare(ui, text, mentions, style));
    let mut cache = cache.lock().unwrap_or_else(|poison| poison.into_inner());
    if cache.entries.len() >= CACHE_ENTRIES {
        cache
            .entries
            .retain(|_, (_, used)| used.saturating_add(1) >= frame);
    }
    cache.entries.insert(key, (Arc::clone(&prepared), frame));
    prepared
}

fn prepare(ui: &egui::Ui, text: &str, mentions: &[Mention], style: &Style) -> Prepared {
    let big = emoji::only_emoji(text).is_some_and(|count| count <= 3);
    let size = if big { style.size * 2.4 } else { style.size };
    let mut job = LayoutJob::default();
    let mut placements = Vec::new();
    let mut links = Vec::new();
    let mut characters = 0;
    for span in parse(text, mentions) {
        let font_id = if span.mono {
            FontId::monospace(size * 0.95)
        } else if span.bold || span.mention {
            theme::bold(size)
        } else {
            theme::regular(size)
        };
        let color = if span.link.is_some() {
            style.link
        } else if span.mention {
            style.mention
        } else if span.quote && span.text.starts_with('▎') {
            style.secondary
        } else {
            style.color
        };
        let format = TextFormat {
            font_id,
            color,
            italics: span.italic,
            underline: if span.link.is_some() {
                Stroke::new(1.0, style.link)
            } else {
                Stroke::NONE
            },
            strikethrough: if span.strike {
                Stroke::new(1.0, color)
            } else {
                Stroke::NONE
            },
            ..Default::default()
        };
        let before = characters;
        let after = before + emoji::append(ui, &mut job, &mut placements, &span.text, &format);
        if let Some(url) = span.link {
            links.push((before..after, url));
        }
        characters = after;
    }
    if job.text.is_empty() {
        job.append(
            " ",
            0.0,
            TextFormat::simple(theme::regular(size), style.color),
        );
    }
    Prepared {
        job,
        placements,
        links,
        big,
        accessible_text: plain(text, mentions),
    }
}

/// Paints laid-out text at `pos`.
pub fn paint(ui: &egui::Ui, text: &Text, pos: Pos2, fallback: Color32) {
    ui.painter().galley(pos, text.galley.clone(), fallback);
    emoji::paint(ui, &text.galley, pos, &text.placements);
}

/// Paints selectable text. The response must sense clicks and drags. Set
/// `visible` false for off-screen galleys kept only for selection state.
pub fn paint_selectable(
    ui: &egui::Ui,
    text: &Text,
    response: &egui::Response,
    pos: Pos2,
    fallback: Color32,
    visible: bool,
) {
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Label, ui.is_enabled(), &text.accessible_text)
    });
    // egui treats non-overlapping text bounds as separate columns. Incoming
    // and outgoing bubbles are one transcript even when both contain short
    // text. Give selection a shared column while keeping every glyph in its
    // original screen position; layout, hit targets, and link offsets stay put.
    let mut galley = (*text.galley).clone();
    let column = ui.clip_rect().x_range();
    // Both ends on whole physical pixels: egui rounds where it paints the
    // galley, not this shift, so a fractional offset left every glyph of a
    // bubble between pixels and blurred it (0.21 px at 133%).
    let ppp = ui.pixels_per_point();
    let pos = Pos2::new(snap_to_pixels(pos.x, ppp), pos.y);
    let offset = pos.x - snap_to_pixels(column.min, ppp);
    for row in &mut galley.rows {
        row.pos.x += offset;
    }
    galley.rect.min.x = 0.0;
    galley.rect.max.x = column.span();
    galley.mesh_bounds = galley.mesh_bounds.translate(egui::vec2(offset, 0.0));
    let selection_pos = Pos2::new(snap_to_pixels(column.min, ppp), pos.y);
    egui::text_selection::LabelSelectionState::label_text_selection(
        ui,
        response,
        selection_pos,
        Arc::new(galley),
        fallback,
        egui::Stroke::NONE,
    );
    if visible {
        emoji::paint(ui, &text.galley, pos, &text.placements);
    }
}

#[cfg(test)]
mod monospace_tests {
    use super::*;

    fn mono(text: &str) -> Vec<(String, bool)> {
        parse(text, &[])
            .into_iter()
            .map(|span| (span.text, span.mono))
            .collect()
    }

    #[test]
    fn triple_backticks_mark_monospace_on_a_line() {
        assert_eq!(
            mono("say ```hello``` now"),
            vec![
                ("say ".into(), false),
                ("hello".into(), true),
                (" now".into(), false),
            ]
        );
        assert_eq!(mono("```hello```"), vec![("hello".into(), true)]);
        // Preserve all text after an unmatched marker.
        assert_eq!(
            mono("```a```\nb"),
            vec![
                ("a".into(), true),
                ("\n".into(), false),
                ("b".into(), false)
            ]
        );
    }

    #[test]
    fn a_fence_line_still_opens_a_block() {
        let spans = mono("```\ncode\n```\nafter");
        assert!(spans.iter().any(|(text, mono)| text == "code" && *mono));
        assert!(spans.iter().any(|(text, mono)| text == "after" && !*mono));
    }

    #[test]
    fn web_links_are_listed_once_without_mail_addresses() {
        assert_eq!(
            links("see https://a.b/c, then spotifast.rocks and https://a.b/c again"),
            vec!["https://a.b/c", "https://spotifast.rocks"]
        );
        assert!(links("mail hello@section8berlin.com or nothing").is_empty());
        assert!(links("version 0.3.0 of main.rs").is_empty());
    }

    fn style() -> Style {
        Style {
            size: 14.0,
            color: Color32::WHITE,
            secondary: Color32::GRAY,
            link: Color32::LIGHT_BLUE,
            mention: Color32::GREEN,
        }
    }

    fn cached(ctx: &egui::Context) -> usize {
        cache(ctx).lock().unwrap().entries.len()
    }

    /// A text drawn frame after frame is parsed once, at any width, and lays
    /// out the same as a fresh parse; another text, style or mention list is
    /// a parse of its own.
    #[test]
    fn a_drawn_text_is_parsed_once_and_laid_out_the_same() {
        let ctx = egui::Context::default();
        let text = "*bold* and https://example.com with @Ada 😀";
        let mentions = [Mention {
            user: "ada".into(),
            name: "Ada".into(),
        }];
        let mut laid = Vec::new();
        for width in [300.0, 300.0, 120.0] {
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                let text = layout(ui, text, &mentions, &style(), width);
                laid.push((
                    text.galley.text().to_owned(),
                    text.galley.rows.len(),
                    text.links.clone(),
                    text.placements.clone(),
                    text.accessible_text.clone(),
                ));
            });
            output.textures_delta.clear();
        }
        assert_eq!(cached(&ctx), 1, "one parse for one text");
        assert_eq!(laid[0], laid[1]);
        assert!(laid[2].1 > laid[0].1, "the narrower width wraps more");
        let fresh = {
            let mut fresh = None;
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                let prepared = prepare(ui, text, &mentions, &style());
                fresh = Some((prepared.job.text, prepared.links, prepared.placements));
            });
            output.textures_delta.clear();
            fresh.unwrap()
        };
        assert_eq!(
            fresh,
            (laid[0].0.clone(), laid[0].2.clone(), laid[0].3.clone())
        );

        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            layout(ui, "another text", &mentions, &style(), 300.0);
            layout(ui, text, &[], &style(), 300.0);
            let bigger = Style {
                size: 20.0,
                ..style()
            };
            layout(ui, text, &mentions, &bigger, 300.0);
        });
        output.textures_delta.clear();
        assert_eq!(cached(&ctx), 4);
        fonts_changed(&ctx);
        assert_eq!(cached(&ctx), 0, "new fonts parse again");
    }

    /// The cache stays bounded: past its size, texts not drawn in the last
    /// two frames go, and the ones on screen stay.
    #[test]
    fn the_parse_cache_keeps_only_what_is_drawn_once_full() {
        let ctx = egui::Context::default();
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            for index in 0..CACHE_ENTRIES {
                layout(ui, &format!("old {index}"), &[], &style(), 300.0);
            }
        });
        output.textures_delta.clear();
        assert_eq!(cached(&ctx), CACHE_ENTRIES);
        for _ in 0..2 {
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                layout(ui, "on screen", &[], &style(), 300.0);
            });
            output.textures_delta.clear();
        }
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            layout(ui, "on screen", &[], &style(), 300.0);
            layout(ui, "new", &[], &style(), 300.0);
        });
        output.textures_delta.clear();
        assert_eq!(cached(&ctx), 2, "only what the last frames drew stays");
    }
}
