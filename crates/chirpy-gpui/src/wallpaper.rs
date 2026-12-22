//! The chat wallpaper behind the transcript: a colour, the default doodles
//! over it, or an image of the reader's own in place of both. What can be
//! chosen comes from `chirpy_core::wallpaper`, as in the egui window.

use std::cell::{OnceCell, RefCell};
use std::sync::Arc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, Bounds, ClickEvent, Context, Corners, Hsla, InteractiveElement as _, IntoElement,
    ObjectFit, ParentElement, RenderImage, Rgba, SharedString, StatefulInteractiveElement as _,
    Styled, StyledImage as _, Window, canvas, div, img, point, size,
};
use gpui_component::switch::Switch;
use gpui_component::{h_flex, v_flex};
use gpui_kit_assets::IconName;

use chirpy_core::backend::{Command, Event};
use chirpy_core::model::AccountId;
use chirpy_core::wallpaper::{Tile, WallpaperColor, doodle_tint, rasterize_tile};

use crate::scale::px;
use crate::settings::heading;
use crate::shell::Shell;
use crate::theme::Tokens;
use crate::widgets::{Look, Reachable as _, button, icon_of, translated};

/// A tile and the tint (ink, alpha) it was made for.
type Tinted = ((u8, u8), Arc<RenderImage>);

/// The doodle tile, rasterized once, and its tint for the last background.
#[derive(Default)]
pub struct Wallpaper {
    mask: OnceCell<Option<Tile>>,
    tinted: RefCell<Option<Tinted>>,
}

impl Wallpaper {
    /// The doodle tile tinted for `background`, as GPUI draws it, and its
    /// size in points.
    fn tile(&self, background: [u8; 3]) -> Option<(Arc<RenderImage>, (f32, f32))> {
        let mask = self.mask.get_or_init(rasterize_tile).as_ref()?;
        let tint = doodle_tint(background);
        let mut cached = self.tinted.borrow_mut();
        if cached.as_ref().is_none_or(|(known, _)| *known != tint) {
            *cached = Some((tint, Arc::new(tinted(mask, tint)?)));
        }
        let image = cached.as_ref()?.1.clone();
        Some((image, (mask.width as f32, mask.height as f32)))
    }
}

/// `mask` as ink of the grey level `tint.0` at the alpha byte `tint.1`: the
/// premultiplied BGRA GPUI draws.
fn tinted(mask: &Tile, (ink, alpha): (u8, u8)) -> Option<RenderImage> {
    let mut bytes = Vec::with_capacity(mask.rgba.len());
    for pixel in mask.rgba.as_chunks::<4>().0 {
        let covered = u32::from(pixel[3]) * u32::from(alpha) / 255;
        let value = (u32::from(ink) * covered / 255) as u8;
        bytes.extend_from_slice(&[value, value, value, covered as u8]);
    }
    let buffer = image::RgbaImage::from_raw(mask.width, mask.height, bytes)?;
    Some(RenderImage::new([image::Frame::new(buffer)]))
}

/// A colour of the wallpaper as bytes.
fn bytes(color: Hsla) -> [u8; 3] {
    let rgba: Rgba = color.into();
    [rgba.r, rgba.g, rgba.b].map(|channel| (channel * 255.0).round() as u8)
}

/// What a choice looks like under `tokens`: [`WallpaperColor::Theme`] is the
/// window's own background.
fn fill_of(choice: WallpaperColor, tokens: &Tokens) -> Hsla {
    match choice.rgb() {
        Some([red, green, blue]) => {
            gpui::rgb((u32::from(red) << 16) | (u32::from(green) << 8) | u32::from(blue)).into()
        }
        None => tokens.background,
    }
}

impl Shell {
    /// The colour chosen for the palette on screen.
    fn wallpaper_choice(&self, tokens: &Tokens) -> WallpaperColor {
        if tokens.dark {
            self.prefs.dark_wallpaper_color
        } else {
            self.prefs.wallpaper_color
        }
    }

    /// The wallpaper of `account`'s conversation, filling its positioned
    /// parent: the image if the number has one, else the colour with the
    /// doodles over it.
    pub(crate) fn wallpaper_layer(&self, account: &AccountId, tokens: &Tokens) -> AnyElement {
        let fill = fill_of(self.wallpaper_choice(tokens), tokens);
        let layer = div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .overflow_hidden()
            .bg(fill);
        if let Some(path) = self.prefs.wallpaper_images.get(account.as_str()) {
            return layer
                .child(
                    self.with_full_images(
                        img(path.clone()).size_full().object_fit(ObjectFit::Cover),
                    ),
                )
                .into_any_element();
        }
        let tile = self
            .prefs
            .show_wallpaper
            .then(|| self.wallpaper.tile(bytes(fill)))
            .flatten();
        layer
            .when_some(tile, |layer, (tile, (width, height))| {
                layer.child(
                    canvas(
                        |_, _, _| (),
                        move |bounds, (), window, _| {
                            paint_tiles(window, bounds, &tile, width, height)
                        },
                    )
                    .size_full(),
                )
            })
            .into_any_element()
    }

    /// Keeps the image a number chose, or says why it could not be used.
    pub(crate) fn follow_wallpaper(
        &mut self,
        account: &AccountId,
        event: &Event,
        cx: &mut Context<Self>,
    ) {
        match event {
            Event::WallpaperImagePicked(Ok(path)) => {
                // The copy may keep the earlier one's name: draw it anew.
                gpui::ImageSource::from(path.clone()).remove_asset(cx);
                self.prefs
                    .wallpaper_images
                    .insert(account.as_str().to_owned(), path.clone());
                self.save_prefs();
            }
            Event::WallpaperImagePicked(Err(error)) => {
                let message = translated(self.locale, "Could not use this image");
                self.toast(format!("{message}: {error}"), cx);
            }
            _ => {}
        }
    }

    /// Drops a number's wallpaper image, and deletes our copy of it.
    fn remove_wallpaper_image(&mut self, account: &AccountId, cx: &mut Context<Self>) {
        if let Some(path) = self.prefs.wallpaper_images.remove(account.as_str()) {
            gpui::ImageSource::from(path).remove_asset(cx);
            self.save_prefs();
        }
        self.manager.send(account, Command::RemoveWallpaperImage);
    }

    /// Settings > Appearance: whether the doodles show, and the colours.
    pub(crate) fn wallpaper_choices(
        &self,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let current = self.wallpaper_choice(tokens);
        let dark = tokens.dark;
        v_flex()
            .gap(px(8.))
            .child(heading(translated(self.locale, "Wallpaper"), tokens))
            .child(
                Switch::new("wallpaper-doodles")
                    .checked(self.prefs.show_wallpaper)
                    .label(translated(self.locale, "Add doodles"))
                    .on_click(cx.listener(|this, checked: &bool, _, cx| {
                        this.prefs.show_wallpaper = *checked;
                        this.save_prefs();
                        cx.notify();
                    })),
            )
            .child(h_flex().gap(px(6.)).flex_wrap().children(
                WallpaperColor::choices(dark).iter().map(|choice| {
                    let choice = *choice;
                    let name: SharedString = match choice {
                        WallpaperColor::Theme => {
                            chirpy_core::i18n::pgettext(self.locale, "wallpaper colour", "Theme")
                                .into_owned()
                                .into()
                        }
                        other => other.label().into(),
                    };
                    let selected = choice == current;
                    div()
                        .id(SharedString::from(format!("wallpaper-{choice:?}")))
                        .reachable(tokens)
                        .cursor_pointer()
                        .size(px(28.))
                        .rounded_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(fill_of(choice, tokens))
                        .border_1()
                        .border_color(if selected {
                            tokens.accent
                        } else {
                            tokens.border
                        })
                        .when(selected, |swatch| swatch.border_2())
                        .labelled(name)
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            if dark {
                                this.prefs.dark_wallpaper_color = choice;
                            } else {
                                this.prefs.wallpaper_color = choice;
                            }
                            this.save_prefs();
                            cx.notify();
                        }))
                        .when(choice == WallpaperColor::Theme, |swatch| {
                            swatch.child(icon_of(IconName::Palette, tokens.muted_foreground))
                        })
                }),
            ))
    }

    /// A number's own wallpaper image: choose one, or remove it.
    pub(crate) fn wallpaper_image_section(
        &self,
        account: &AccountId,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let has_image = self.prefs.wallpaper_images.contains_key(account.as_str());
        let (picking, removing) = (account.clone(), account.clone());
        v_flex()
            .gap(px(8.))
            .child(heading(translated(self.locale, "Wallpaper"), tokens))
            .child(
                h_flex()
                    .gap(px(8.))
                    .child(
                        button(
                            "wallpaper-choose",
                            translated(self.locale, "Choose image…"),
                            Look::Plain,
                            tokens,
                        )
                        .on_click(cx.listener(
                            move |this, _: &ClickEvent, _, _| {
                                this.manager.send(&picking, Command::PickWallpaperImage);
                            },
                        )),
                    )
                    .when(has_image, |row| {
                        row.child(
                            button(
                                "wallpaper-remove",
                                translated(self.locale, "Remove image"),
                                Look::Plain,
                                tokens,
                            )
                            .on_click(cx.listener(
                                move |this, _: &ClickEvent, _, cx| {
                                    this.remove_wallpaper_image(&removing, cx);
                                    cx.notify();
                                },
                            )),
                        )
                    }),
            )
    }
}

/// Repeats `tile` over `area`, from its top left corner.
fn paint_tiles(
    window: &mut Window,
    area: Bounds<gpui::Pixels>,
    tile: &Arc<RenderImage>,
    width: f32,
    height: f32,
) {
    let tile_size = size(px(width), px(height));
    let mut y = area.origin.y;
    while y < area.bottom() {
        let mut x = area.origin.x;
        while x < area.right() {
            let _ = window.paint_image(
                area,
                Bounds::new(point(x, y), tile_size),
                Corners::default(),
                tile.clone(),
                0,
                false,
            );
            x += px(width);
        }
        y += px(height);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tile_is_tinted_faintly_for_its_background() {
        let wallpaper = Wallpaper::default();
        let (light, (width, height)) = wallpaper.tile([245, 241, 235]).expect("a tile");
        assert_eq!((width, height), (374.0, 666.0));
        let strongest = |image: &RenderImage| {
            image
                .as_bytes(0)
                .map(|bytes| bytes.chunks(4).map(|pixel| pixel[3]).max().unwrap_or(0))
        };
        let alpha = strongest(&light).expect("frame");
        assert!(alpha > 0 && alpha < 30, "doodles are faint, not {alpha}");
        // A dark background changes the tint, and the cache follows it.
        let (dark, _) = wallpaper.tile([22, 23, 23]).expect("a tile");
        assert!(!Arc::ptr_eq(&light, &dark));
        let (again, _) = wallpaper.tile([22, 23, 23]).expect("a tile");
        assert!(Arc::ptr_eq(&dark, &again));
    }

    #[test]
    fn colours_become_bytes_and_back() {
        let tokens = Tokens::light();
        assert_eq!(
            bytes(fill_of(WallpaperColor::Beige, &tokens)),
            [245, 241, 235]
        );
        assert_eq!(fill_of(WallpaperColor::Theme, &tokens), tokens.background);
    }

    #[test]
    fn a_number_keeps_its_own_image() {
        let mut prefs = crate::prefs::Prefs::default();
        assert!(prefs.show_wallpaper);
        prefs
            .wallpaper_images
            .insert("1".into(), std::path::PathBuf::from("/state/wallpaper.png"));
        let text = serde_json::to_string(&prefs).unwrap();
        let back: crate::prefs::Prefs = serde_json::from_str(&text).unwrap();
        assert_eq!(
            back.wallpaper_images.get("1"),
            prefs.wallpaper_images.get("1")
        );
    }
}
