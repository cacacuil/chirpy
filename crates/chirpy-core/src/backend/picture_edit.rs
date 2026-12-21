//! Crops and turns a picture on its way out, and draws what was put on it
//! (lines, text, emoji), so an attachment can be trimmed and marked up
//! before it is sent. The marks are written as SVG and drawn with resvg, in
//! the system's own fonts, emoji included.

use std::borrow::Cow;
use std::path::{Path, PathBuf};

use std::sync::{Arc, OnceLock};

use crate::model::{MarkColor, PictureCrop, PictureMark, PictureSource, contrast};

/// Quality of an opaque picture written back. The send path passes a JPEG
/// through untouched, so this is the only lossy step for one.
const QUALITY: u8 = 92;

/// A cropped picture, encoded, with the extension its format goes by.
#[derive(Debug)]
pub struct Edited {
    /// The encoded picture.
    pub bytes: Vec<u8>,
    /// File extension of the encoded format, without the dot.
    pub extension: &'static str,
}

/// Largest side of a staged picture's review texture.
pub const PREVIEW_SIDE: usize = 1024;

/// Resize pasted pixels on a blocking worker, premultiplying transparent colours first.
pub fn preview(width: usize, height: usize, rgba: &[u8]) -> Option<crate::image::Rgba> {
    let (width, height) = (u32::try_from(width).ok()?, u32::try_from(height).ok()?);
    if width == 0 || height == 0 {
        return None;
    }
    // Validate before allocating; opaque pastes can keep borrowing their source.
    image::ImageBuffer::<image::Rgba<u8>, _>::from_raw(width, height, rgba)?;
    let mut pixels = Cow::Borrowed(rgba);
    if rgba.as_chunks::<4>().0.iter().any(|pixel| pixel[3] != 255) {
        for pixel in pixels.to_mut().as_chunks_mut::<4>().0 {
            *pixel = crate::image::premultiply(*pixel);
        }
    }
    let picture = image::ImageBuffer::<image::Rgba<u8>, _>::from_raw(width, height, &*pixels)?;
    let scale = (PREVIEW_SIDE as f32 / width.max(height) as f32).min(1.0);
    let (w, h) = (
        ((width as f32 * scale) as u32).max(1),
        ((height as f32 * scale) as u32).max(1),
    );
    let small = image::imageops::resize(&picture, w, h, image::imageops::FilterType::Triangle);
    Some(crate::image::Rgba::new(
        w as usize,
        h as usize,
        small.into_raw(),
    ))
}

/// A picture's size, read without keeping its pixels.
pub fn inspect(bytes: &[u8]) -> Result<(u32, u32), String> {
    let picture = image::load_from_memory(bytes)
        .map_err(|error| format!("This picture could not be read: {error}"))?;
    Ok((picture.width(), picture.height()))
}

/// The picture turned by whole quarter turns clockwise, marked, then
/// cropped. The crop and the marks are measured in the turned picture, which
/// is what the editor showed.
pub fn edit(
    bytes: &[u8],
    crop: PictureCrop,
    turns: u8,
    marks: &[PictureMark],
) -> Result<Edited, String> {
    let picture = image::load_from_memory(bytes)
        .map_err(|error| format!("This picture could not be read: {error}"))?
        .to_rgba8();
    turned_and_cropped(picture, crop, turns, marks)
}

/// The same for a pasted picture, which has no file to read back.
pub fn edit_pasted(
    rgba: &[u8],
    width: u32,
    height: u32,
    crop: PictureCrop,
    turns: u8,
    marks: &[PictureMark],
) -> Result<Edited, String> {
    let picture = image::RgbaImage::from_raw(width.max(1), height.max(1), rgba.to_vec())
        .ok_or_else(|| "This picture could not be read".to_owned())?;
    turned_and_cropped(picture, crop, turns, marks)
}

/// Turns and crops a staged picture, writes the result in `dir` beside the
/// other media, and answers with the file it wrote. The name comes from the
/// picture's own bytes, so the same crop of the same picture is written once.
pub fn write(
    source: &PictureSource,
    width: u32,
    height: u32,
    crop: PictureCrop,
    turns: u8,
    marks: &[PictureMark],
    dir: &Path,
) -> Result<PathBuf, String> {
    let picture = match source {
        PictureSource::File(path) => std::fs::read(path)
            .map_err(|error| error.to_string())
            .and_then(|bytes| edit(&bytes, crop, turns, marks)),
        PictureSource::Pasted(rgba) => edit_pasted(rgba, width, height, crop, turns, marks),
    }?;
    std::fs::create_dir_all(dir).map_err(|error| error.to_string())?;
    let name = super::sticker_store::content_hash(&picture.bytes);
    let path = dir.join(format!("{name}.{}", picture.extension));
    std::fs::write(&path, picture.bytes).map_err(|error| error.to_string())?;
    Ok(path)
}

/// Turns the picture, draws the marks, keeps the region, and writes it out.
fn turned_and_cropped(
    picture: image::RgbaImage,
    crop: PictureCrop,
    turns: u8,
    marks: &[PictureMark],
) -> Result<Edited, String> {
    let mut picture = match turns % 4 {
        1 => image::imageops::rotate90(&picture),
        2 => image::imageops::rotate180(&picture),
        3 => image::imageops::rotate270(&picture),
        _ => picture,
    };
    draw_marks(&mut picture, marks)?;
    let (width, height) = picture.dimensions();
    let crop = crop.clamped(width, height);
    let kept =
        image::imageops::crop_imm(&picture, crop.x, crop.y, crop.width, crop.height).to_image();
    encode(&kept)
}

/// Fonts tried for text, in order; the first one installed is used.
const TEXT_FONTS: &str =
    "'Segoe UI', 'Helvetica Neue', Helvetica, Arial, 'Noto Sans', 'DejaVu Sans', sans-serif";
/// Fonts tried first for a mark that is only emoji, so it comes out in colour.
const EMOJI_FONTS: &str = "'Apple Color Emoji', 'Segoe UI Emoji', 'Noto Color Emoji', sans-serif";

/// What a picture that cannot be drawn on says.
const DRAW_FAILED: &str = "Could not draw on the picture";

/// Draws the marks on the picture, in its own pixels.
pub fn draw_marks(picture: &mut image::RgbaImage, marks: &[PictureMark]) -> Result<(), String> {
    if marks.is_empty() {
        return Ok(());
    }
    let (width, height) = picture.dimensions();
    let svg = marks_svg(width, height, marks);
    let mut options = resvg::usvg::Options::default();
    if marks
        .iter()
        .any(|mark| matches!(mark, PictureMark::Text { .. }))
    {
        options.fontdb = fonts();
    }
    let tree = resvg::usvg::Tree::from_str(&svg, &options).map_err(|_| DRAW_FAILED.to_owned())?;
    let size =
        resvg::tiny_skia::IntSize::from_wh(width, height).ok_or_else(|| DRAW_FAILED.to_owned())?;
    let premultiplied = picture
        .as_raw()
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|pixel| crate::image::premultiply(*pixel))
        .collect();
    let mut pixmap = resvg::tiny_skia::Pixmap::from_vec(premultiplied, size)
        .ok_or_else(|| DRAW_FAILED.to_owned())?;
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::identity(),
        &mut pixmap.as_mut(),
    );
    for (pixel, drawn) in picture.pixels_mut().zip(pixmap.pixels()) {
        let color = drawn.demultiply();
        *pixel = image::Rgba([color.red(), color.green(), color.blue(), color.alpha()]);
    }
    Ok(())
}

/// The system's fonts, read once: reading them takes a moment, and only
/// text needs them.
fn fonts() -> Arc<resvg::usvg::fontdb::Database> {
    static FONTS: OnceLock<Arc<resvg::usvg::fontdb::Database>> = OnceLock::new();
    FONTS
        .get_or_init(|| {
            let mut fonts = resvg::usvg::fontdb::Database::new();
            fonts.load_system_fonts();
            Arc::new(fonts)
        })
        .clone()
}

/// The marks as an SVG document the size of the picture.
fn marks_svg(width: u32, height: u32, marks: &[PictureMark]) -> String {
    use std::fmt::Write as _;
    let mut svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}" viewBox="0 0 {width} {height}">"#
    );
    for mark in marks {
        match mark {
            PictureMark::Stroke {
                color,
                width,
                points,
            } => {
                let mut line = points
                    .iter()
                    .map(|(x, y)| format!("{x:.1},{y:.1}"))
                    .collect::<Vec<_>>();
                // A single press still leaves a dot.
                if let [(x, y)] = points.as_slice() {
                    line.push(format!("{:.1},{y:.1}", x + 0.1));
                }
                let _ = write!(
                    svg,
                    r#"<polyline points="{}" fill="none" stroke="{}" stroke-width="{width:.1}" stroke-linecap="round" stroke-linejoin="round"/>"#,
                    line.join(" "),
                    rgb(*color),
                );
            }
            PictureMark::Text {
                text,
                color,
                size,
                at: (x, y),
                boxed,
            } => {
                let fonts = if only_emoji(text) {
                    EMOJI_FONTS
                } else {
                    TEXT_FONTS
                };
                let mut ink = *color;
                if *boxed {
                    let wide = text_width(text, *size, fonts)
                        .or_else(|| mark.reach().map(|(left, _, right, _)| right - left))
                        .unwrap_or(*size);
                    let (pad, high) = (size * 0.35, size * 1.4);
                    let _ = write!(
                        svg,
                        r#"<rect x="{:.1}" y="{:.1}" width="{:.1}" height="{high:.1}" rx="{:.1}" fill="{}"/>"#,
                        x - wide / 2. - pad,
                        y - high / 2.,
                        wide + pad * 2.,
                        size * 0.3,
                        rgb(*color),
                    );
                    ink = contrast(*color);
                }
                // The baseline sits a third of the size below the middle.
                let _ = write!(
                    svg,
                    r#"<text x="{x:.1}" y="{:.1}" font-size="{size:.1}" font-family="{fonts}" font-weight="bold" text-anchor="middle" fill="{}">{}</text>"#,
                    y + size * 0.35,
                    rgb(ink),
                    escaped(text),
                );
            }
            PictureMark::Sticker {
                path,
                side,
                at: (x, y),
            } => {
                let _ = write!(
                    svg,
                    r#"<image x="{:.1}" y="{:.1}" width="{side:.1}" height="{side:.1}" href="{}"/>"#,
                    x - side / 2.,
                    y - side / 2.,
                    escaped(&path.to_string_lossy()),
                );
            }
        }
    }
    svg.push_str("</svg>");
    svg
}

/// How wide the text comes out in bold at `size`, measured by laying it
/// out in the same fonts.
fn text_width(text: &str, size: f32, family: &str) -> Option<f32> {
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="1" height="1"><text x="0" y="0" font-size="{size:.1}" font-family="{family}" font-weight="bold">{}</text></svg>"#,
        escaped(text)
    );
    let options = resvg::usvg::Options {
        fontdb: fonts(),
        ..Default::default()
    };
    let tree = resvg::usvg::Tree::from_str(&svg, &options).ok()?;
    let wide = tree.root().abs_bounding_box().width();
    (wide > 0.).then_some(wide)
}

fn rgb([red, green, blue]: MarkColor) -> String {
    format!("rgb({red},{green},{blue})")
}

/// Whether the text has no letters or digits, so it is drawn as emoji.
pub fn only_emoji(text: &str) -> bool {
    !text.trim().is_empty()
        && !text
            .chars()
            .any(|letter| letter.is_alphanumeric() || letter.is_ascii_punctuation())
}

/// Text made safe to put inside an SVG element.
fn escaped(text: &str) -> String {
    text.chars()
        .map(|letter| match letter {
            '&' => "&amp;".to_owned(),
            '<' => "&lt;".to_owned(),
            '>' => "&gt;".to_owned(),
            '"' => "&quot;".to_owned(),
            letter if letter.is_control() => String::new(),
            letter => letter.to_string(),
        })
        .collect()
}

/// Writes the picture as a PNG when any of it is see-through, so the crop
/// keeps its transparency, and as a JPEG otherwise.
fn encode(picture: &image::RgbaImage) -> Result<Edited, String> {
    use image::ImageEncoder;
    let (width, height) = picture.dimensions();
    let mut bytes = Vec::new();
    if picture.pixels().any(|pixel| pixel[3] < u8::MAX) {
        image::codecs::png::PngEncoder::new(&mut bytes)
            .write_image(
                picture.as_raw(),
                width,
                height,
                image::ExtendedColorType::Rgba8,
            )
            .map_err(|error| format!("Could not write the picture: {error}"))?;
        return Ok(Edited {
            bytes,
            extension: "png",
        });
    }
    let opaque = image::DynamicImage::ImageRgba8(picture.clone()).to_rgb8();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, QUALITY)
        .write_image(
            opaque.as_raw(),
            width,
            height,
            image::ExtendedColorType::Rgb8,
        )
        .map_err(|error| format!("Could not write the picture: {error}"))?;
    Ok(Edited {
        bytes,
        extension: "jpg",
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Both orientations are bounded, alpha is retained, and malformed buffers are refused.
    #[test]
    fn pasted_preview_is_bounded_and_rejects_bad_pixels() {
        for (width, height, expected) in [
            (2048, 1024, [1024, 512]),
            (1024, 2048, [512, 1024]),
            (8, 4, [8, 4]),
        ] {
            let pixels = [80, 120, 180, 100].repeat(width * height);
            let result = preview(width, height, &pixels).unwrap();
            assert_eq!(result.size(), expected);
            assert_eq!(
                result.pixel(0, 0),
                crate::image::premultiply([80, 120, 180, 100])
            );
            assert_eq!(&pixels[..4], &[80, 120, 180, 100]);
        }
        assert!(preview(0, 1, &[]).is_none());
        assert!(preview(2, 2, &[255; 4]).is_none());
        assert!(preview(usize::MAX, 2, &[255; 4]).is_none());
    }

    /// Hidden RGB values cannot bleed through a transparent edge during downsampling.
    #[test]
    fn pasted_preview_transparent_edges_ignore_hidden_colour() {
        let pixels = |hidden: [u8; 4]| {
            [vec![255, 0, 0, 255], hidden.to_vec()]
                .concat()
                .repeat(1024)
        };
        let blue = preview(2048, 1, &pixels([0, 0, 255, 0])).unwrap();
        let black = preview(2048, 1, &pixels([0, 0, 0, 0])).unwrap();
        assert_eq!(blue.pixels, black.pixels);
        for pixel in blue.colors() {
            let [red, green, blue, alpha] = pixel;
            assert_eq!(red, alpha);
            assert_eq!((green, blue), (0, 0));
            assert!((100..=155).contains(&alpha));
        }
    }

    /// A picture whose top-left pixel is red, so a turn can be told apart
    /// from the other direction.
    fn png(width: u32, height: u32) -> Vec<u8> {
        use image::ImageEncoder;
        let picture = image::RgbaImage::from_fn(width, height, |x, y| {
            if x == 0 && y == 0 {
                image::Rgba([255, 0, 0, 255])
            } else {
                image::Rgba([0, 0, 255, 255])
            }
        });
        let mut bytes = Vec::new();
        image::codecs::png::PngEncoder::new(&mut bytes)
            .write_image(&picture, width, height, image::ExtendedColorType::Rgba8)
            .expect("encodes");
        bytes
    }

    fn decoded(edited: &Edited) -> image::RgbaImage {
        image::load_from_memory(&edited.bytes)
            .expect("decodes")
            .to_rgba8()
    }

    #[test]
    fn a_picture_reports_its_size() {
        assert_eq!(inspect(&png(800, 600)).expect("reads"), (800, 600));
        assert!(inspect(b"not a picture").is_err());
    }

    #[test]
    fn a_crop_keeps_only_the_region_it_names() {
        let bytes = edit(
            &png(800, 600),
            PictureCrop {
                x: 100,
                y: 50,
                width: 200,
                height: 120,
            },
            0,
            &[],
        )
        .expect("edits");
        assert_eq!(decoded(&bytes).dimensions(), (200, 120));
    }

    #[test]
    fn a_quarter_turn_clockwise_moves_the_top_left_to_the_top_right() {
        let bytes = edit(&png(4, 2), PictureCrop::full(2, 4), 1, &[]).expect("edits");
        let picture = decoded(&bytes);
        assert_eq!(picture.dimensions(), (2, 4));
        // The red corner started top-left of a wide picture, so turning
        // clockwise carries it to the top-right of a tall one. The write is
        // lossy, so the channels are compared rather than their exact values.
        let top_right = picture.get_pixel(1, 0);
        assert!(
            top_right[0] > 200 && top_right[2] < 60,
            "red at the top right, got {top_right:?}"
        );
        let top_left = picture.get_pixel(0, 0);
        assert!(
            top_left[2] > 200 && top_left[0] < 60,
            "blue at the top left, got {top_left:?}"
        );
    }

    #[test]
    fn turning_and_cropping_measure_the_crop_after_the_turn() {
        // The same region the editor showed, in the turned picture.
        let bytes = edit(
            &png(4, 2),
            PictureCrop {
                x: 1,
                y: 0,
                width: 1,
                height: 2,
            },
            1,
            &[],
        )
        .expect("edits");
        let picture = decoded(&bytes);
        assert_eq!(picture.dimensions(), (1, 2));
        let corner = picture.get_pixel(0, 0);
        assert!(
            corner[0] > 200 && corner[2] < 60,
            "the red corner, got {corner:?}"
        );
    }

    #[test]
    fn see_through_pixels_stay_see_through() {
        use image::ImageEncoder;
        let mut source = Vec::new();
        image::codecs::png::PngEncoder::new(&mut source)
            .write_image(
                image::RgbaImage::from_fn(8, 8, |x, _| {
                    image::Rgba([10, 20, 30, if x < 4 { 0 } else { 128 }])
                })
                .as_raw(),
                8,
                8,
                image::ExtendedColorType::Rgba8,
            )
            .expect("encodes");
        let edited = edit(&source, PictureCrop::full(8, 8), 0, &[]).expect("edits");
        assert_eq!(edited.extension, "png");
        let picture = decoded(&edited);
        assert_eq!(picture.get_pixel(2, 2)[3], 0);
        assert_eq!(*picture.get_pixel(6, 2), image::Rgba([10, 20, 30, 128]));
    }

    #[test]
    fn an_opaque_picture_is_written_as_a_jpeg() {
        let edited = edit(&png(8, 8), PictureCrop::full(8, 8), 0, &[]).expect("edits");
        assert_eq!(edited.extension, "jpg");
    }

    #[test]
    fn a_pasted_picture_is_turned_and_cropped_like_a_file() {
        // The same red corner as the encoded fixture, as straight RGBA.
        let (width, height) = (4u32, 2u32);
        let mut rgba = [0u8, 0, 255, 255].repeat((width * height) as usize);
        rgba[..4].copy_from_slice(&[255, 0, 0, 255]);
        let bytes =
            edit_pasted(&rgba, width, height, PictureCrop::full(2, 4), 1, &[]).expect("edits");
        let picture = decoded(&bytes);
        assert_eq!(picture.dimensions(), (2, 4));
        let top_right = picture.get_pixel(1, 0);
        assert!(
            top_right[0] > 200 && top_right[2] < 60,
            "red at the top right, got {top_right:?}"
        );
    }

    #[test]
    fn a_pasted_picture_that_is_not_rgba_is_refused() {
        assert!(edit_pasted(&[0, 0, 0], 4, 4, PictureCrop::full(4, 4), 0, &[]).is_err());
    }

    #[test]
    fn writing_a_crop_puts_it_under_its_own_bytes() {
        let root = tempfile::tempdir().expect("makes the directory");
        let dir = root.path().to_path_buf();
        let source = dir.join("source.png");
        std::fs::write(&source, png(800, 600)).expect("writes the source");
        let crop = PictureCrop {
            x: 100,
            y: 50,
            width: 200,
            height: 120,
        };
        let written = write(
            &PictureSource::File(source.clone()),
            800,
            600,
            crop,
            0,
            &[],
            &dir,
        )
        .expect("writes the crop");
        assert_eq!(
            written.extension().and_then(|kind| kind.to_str()),
            Some("jpg")
        );
        assert_eq!(read(&written).dimensions(), (200, 120));
        // The same crop of the same picture lands on the same name, so a
        // second look at it writes nothing new.
        let again = write(&PictureSource::File(source), 800, 600, crop, 0, &[], &dir)
            .expect("writes it again");
        assert_eq!(again, written);
        // A pasted picture goes the same way, from the pixels it was given.
        let pasted = std::sync::Arc::new([0u8, 0, 255, 255].repeat(800 * 600));
        let pasted = write(&PictureSource::Pasted(pasted), 800, 600, crop, 0, &[], &dir)
            .expect("writes the pasted crop");
        assert_eq!(read(&pasted).dimensions(), (200, 120));
    }

    #[test]
    fn a_stroke_is_drawn_where_it_was_made_and_the_crop_keeps_it() {
        // A red line across the middle of a blue picture, then the right
        // half kept: the line is still across the middle.
        let marks = [PictureMark::Stroke {
            color: [255, 0, 0],
            width: 4.,
            points: vec![(0., 10.), (40., 10.)],
        }];
        let crop = PictureCrop {
            x: 20,
            y: 0,
            width: 20,
            height: 20,
        };
        let edited = edit(&png(40, 20), crop, 0, &marks).expect("edits");
        let picture = decoded(&edited);
        assert_eq!(picture.dimensions(), (20, 20));
        let on = picture.get_pixel(10, 10);
        assert!(on[0] > 200 && on[2] < 60, "red on the line, got {on:?}");
        let off = picture.get_pixel(10, 2);
        assert!(off[2] > 200 && off[0] < 60, "blue off it, got {off:?}");
    }

    #[test]
    fn text_is_escaped_and_centred_on_its_point() {
        let svg = marks_svg(
            100,
            50,
            &[PictureMark::Text {
                text: "<a & b>".into(),
                color: [1, 2, 3],
                size: 20.,
                at: (50., 25.),
                boxed: false,
            }],
        );
        assert!(svg.contains("&lt;a &amp; b&gt;"));
        assert!(svg.contains(r#"text-anchor="middle""#));
        assert!(svg.contains("rgb(1,2,3)"));
        assert!(!svg.contains("<a &"));
        // An emoji asks for the colour fonts first.
        let emoji = marks_svg(
            10,
            10,
            &[PictureMark::Text {
                text: "\u{1F600}".into(),
                color: [0, 0, 0],
                size: 5.,
                at: (5., 5.),
                boxed: false,
            }],
        );
        assert!(emoji.contains("Color Emoji"));
        assert!(only_emoji("\u{1F600}\u{2764}\u{FE0F}"));
        assert!(!only_emoji("hi \u{1F600}"));
        assert!(!only_emoji(" "));
    }

    #[test]
    fn written_text_changes_the_picture_when_a_font_is_installed() {
        let marks = [PictureMark::Text {
            text: "Hi".into(),
            color: [255, 255, 255],
            size: 30.,
            at: (40., 20.),
            boxed: false,
        }];
        let mut picture = image::RgbaImage::from_pixel(80, 40, image::Rgba([0, 0, 0, 255]));
        draw_marks(&mut picture, &marks).expect("draws");
        // A machine with no fonts at all draws nothing, which is no error.
        if fonts().is_empty() {
            return;
        }
        assert!(picture.pixels().any(|pixel| pixel[0] > 200));
        // An emoji comes out of a colour font, as a picture inside it.
        let colour_font = fonts().faces().any(|face| {
            face.families
                .iter()
                .any(|(name, _)| name.contains("Color Emoji"))
        });
        if colour_font {
            let mut picture = image::RgbaImage::from_pixel(80, 80, image::Rgba([255; 4]));
            let emoji = [PictureMark::Text {
                text: "\u{1F600}".into(),
                color: [0, 0, 0],
                size: 40.,
                at: (40., 40.),
                boxed: false,
            }];
            draw_marks(&mut picture, &emoji).expect("draws");
            assert!(picture.pixels().any(|pixel| pixel.0 != [255; 4]));
        }
    }

    #[test]
    fn boxed_text_sits_on_its_colour_in_black_or_white() {
        let svg = marks_svg(
            100,
            50,
            &[PictureMark::Text {
                text: "hi".into(),
                color: [251, 188, 4],
                size: 20.,
                at: (50., 25.),
                boxed: true,
            }],
        );
        let rect = svg.find("<rect").expect("a box");
        let text = svg.find("<text").expect("the text");
        assert!(rect < text, "the box goes under the text");
        assert!(svg.contains(r#"fill="rgb(251,188,4)""#));
        assert!(svg.contains(r#"fill="rgb(0,0,0)""#));
    }

    #[test]
    fn a_sticker_is_drawn_in_its_square() {
        let root = tempfile::tempdir().expect("makes the directory");
        let sticker = root.path().join("red & sticker.png");
        image::RgbaImage::from_pixel(8, 8, image::Rgba([255, 0, 0, 255]))
            .save(&sticker)
            .expect("writes the sticker");
        let marks = [PictureMark::Sticker {
            path: sticker,
            side: 20.,
            at: (20., 20.),
        }];
        let mut picture = image::RgbaImage::from_pixel(40, 40, image::Rgba([0, 0, 255, 255]));
        draw_marks(&mut picture, &marks).expect("draws");
        let inside = picture.get_pixel(20, 20);
        assert!(
            inside[0] > 200 && inside[2] < 60,
            "red inside, got {inside:?}"
        );
        let outside = picture.get_pixel(2, 2);
        assert!(outside[2] > 200, "blue outside, got {outside:?}");
    }

    fn read(path: &Path) -> image::RgbaImage {
        image::open(path).expect("decodes").to_rgba8()
    }

    #[test]
    fn writing_a_crop_of_a_missing_picture_says_so() {
        let root = tempfile::tempdir().expect("makes the directory");
        let dir = root.path().to_path_buf();
        let error = write(
            &PictureSource::File(dir.join("gone.png")),
            4,
            4,
            PictureCrop::full(4, 4),
            0,
            &[],
            &dir,
        )
        .expect_err("refuses");
        assert!(!error.is_empty());
    }
}
