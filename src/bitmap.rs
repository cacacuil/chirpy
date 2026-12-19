//! The window's edge for the core's pictures: [`Rgba`] to egui and back.

use crate::image::Rgba;
use egui::ColorImage;

/// The egui picture of `image`, for a texture.
pub fn color_image(image: &Rgba) -> ColorImage {
    ColorImage::from_rgba_premultiplied(image.size(), &image.pixels)
}

/// The core picture of an egui one, as tests and the demo hand over.
pub fn rgba(image: &ColorImage) -> Rgba {
    let [width, height] = image.resolution();
    let pixels: Vec<u8> = image
        .pixels()
        .iter()
        .flat_map(|pixel| pixel.to_array())
        .collect();
    Rgba::new(width, height, pixels)
}
