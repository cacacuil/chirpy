//! Turns a picture or a short video into a WhatsApp sticker: a square crop
//! scaled to 512 pixels, with the chosen emojis in its metadata. A still
//! picture becomes a still WebP under WhatsApp's 100 KB limit. A video (MP4)
//! or a moving picture (GIF, APNG) becomes an animated WebP of its first
//! seconds, under the 500 KB limit for those.

use std::path::Path;

use super::sticker_import::{animation_frames, encode_animated};
use crate::model::StickerCrop;

/// WhatsApp's sticker side, in pixels.
pub const SIDE: u32 = 512;
/// WhatsApp rejects still stickers larger than this.
const LIMIT: usize = 100 * 1024;
/// WhatsApp rejects moving stickers larger than this.
const MOVING_LIMIT: usize = 500 * 1024;
/// How much of a video or moving picture a sticker keeps, from its start.
const LONGEST_MS: u32 = 5_000;
/// The shortest a moving sticker's frame shows: fifteen a second at most.
const FRAME_MS: u32 = 66;
/// The widest still shown for a video in the dialog.
const POSTER_WIDTH: u32 = 960;

/// What the dialog needs to know of a chosen file.
pub struct Source {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// Whether it has any transparent pixel.
    pub transparent: bool,
    /// A video's first picture as PNG, for a window that cannot draw the
    /// file itself. `None` for a picture.
    pub poster: Option<Vec<u8>>,
}

/// Whether the file is a video by its name.
fn is_video(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            ["mp4", "m4v", "mov"]
                .iter()
                .any(|video| extension.eq_ignore_ascii_case(video))
        })
}

/// A chosen file's size, whether it has see-through pixels, and a still to
/// show for it when it is a video.
pub fn inspect(path: &Path) -> Result<Source, String> {
    if is_video(path) {
        let first = video_frames(path, 1, Some)?
            .into_iter()
            .next()
            .ok_or("This video could not be read")?
            .0;
        let (width, height) = first.dimensions();
        let shown = if width > POSTER_WIDTH {
            let shown_height =
                (u64::from(height) * u64::from(POSTER_WIDTH) / u64::from(width)).max(1) as u32;
            image::imageops::thumbnail(&first, POSTER_WIDTH, shown_height)
        } else {
            first
        };
        let mut poster = Vec::new();
        image::DynamicImage::ImageRgba8(shown)
            .write_to(
                &mut std::io::Cursor::new(&mut poster),
                image::ImageFormat::Png,
            )
            .map_err(|_| "This video could not be read")?;
        return Ok(Source {
            width,
            height,
            transparent: false,
            poster: Some(poster),
        });
    }
    let bytes = std::fs::read(path).map_err(|error| error.to_string())?;
    let picture = image::load_from_memory(&bytes)
        .map_err(|error| format!("This picture could not be read: {error}"))?;
    let transparent =
        picture.color().has_alpha() && picture.to_rgba8().pixels().any(|pixel| pixel[3] < 255);
    Ok(Source {
        width: picture.width(),
        height: picture.height(),
        transparent,
        poster: None,
    })
}

/// Up to `limit` pictures of a video, each through `convert`.
fn video_frames<T>(
    path: &Path,
    limit: usize,
    convert: impl FnMut(image::RgbaImage) -> Option<T>,
) -> Result<Vec<(T, std::time::Duration)>, String> {
    let file = std::fs::File::open(path).map_err(|error| error.to_string())?;
    let size = file.metadata().map_err(|error| error.to_string())?.len();
    crate::mp4_video::decode_each(std::io::BufReader::new(file), size, limit, convert)
        .ok_or_else(|| "This video could not be read".to_owned())
}

/// Makes the sticker. Without `transparent`, see-through areas become white.
pub fn make(
    path: &Path,
    crop: StickerCrop,
    transparent: bool,
    emojis: &[String],
) -> Result<Vec<u8>, String> {
    use image::imageops::FilterType;
    let webp = if is_video(path) {
        moving(video_squares(path, crop)?)?
    } else {
        let bytes = std::fs::read(path).map_err(|error| error.to_string())?;
        match animation_frames(&bytes) {
            Some(frames) => moving(
                frames
                    .iter()
                    .map(|(frame, delay)| {
                        (
                            square(frame, crop, transparent, FilterType::Triangle),
                            *delay,
                        )
                    })
                    .collect(),
            )?,
            None => {
                let picture = image::load_from_memory(&bytes)
                    .map_err(|error| format!("This picture could not be read: {error}"))?
                    .to_rgba8();
                encode(&square(&picture, crop, transparent, FilterType::Lanczos3))?
            }
        }
    };
    let info = crate::sticker_meta::StickerInfo {
        pack_id: "chirpy".to_owned(),
        pack_name: "Chirpy".to_owned(),
        emojis: emojis.to_vec(),
        ..Default::default()
    };
    Ok(crate::sticker_meta::write(&webp, &info).unwrap_or(webp))
}

/// The crop of one picture at sticker size. Without `transparent`,
/// see-through areas become white.
fn square(
    picture: &image::RgbaImage,
    crop: StickerCrop,
    transparent: bool,
    filter: image::imageops::FilterType,
) -> image::RgbaImage {
    let crop = crop.clamped(picture.width(), picture.height());
    let square =
        image::imageops::crop_imm(picture, crop.x, crop.y, crop.side, crop.side).to_image();
    let mut sticker = image::imageops::resize(&square, SIDE, SIDE, filter);
    if !transparent {
        for pixel in sticker.pixels_mut() {
            let alpha = f32::from(pixel[3]) / 255.0;
            for channel in 0..3 {
                pixel[channel] =
                    (f32::from(pixel[channel]) * alpha + 255.0 * (1.0 - alpha)).round() as u8;
            }
            pixel[3] = 255;
        }
    }
    sticker
}

/// The crop of a video's first seconds at sticker size, with each picture's
/// time in milliseconds. Only every nth picture is kept, cropped as it is
/// decoded, so a long or large video never sits in memory whole.
fn video_squares(path: &Path, crop: StickerCrop) -> Result<Vec<(image::RgbaImage, u32)>, String> {
    let rate = std::fs::File::open(path)
        .ok()
        .and_then(|file| {
            let size = file.metadata().ok()?.len();
            crate::mp4_video::frame_rate(std::io::BufReader::new(file), size)
        })
        .unwrap_or(30.0);
    let limit = (rate * f64::from(LONGEST_MS) / 1000.0).ceil().max(1.0) as usize;
    let nth = (rate * f64::from(FRAME_MS) / 1000.0).ceil().max(1.0) as usize;
    let mut seen = 0usize;
    let decoded = video_frames(path, limit, |frame| {
        let kept = seen.is_multiple_of(nth);
        seen += 1;
        // Video is opaque, so nothing is see-through to keep.
        Some(kept.then(|| square(&frame, crop, true, image::imageops::FilterType::Triangle)))
    })?;
    // A picture left out gives its time to the one kept before it.
    let mut frames: Vec<(image::RgbaImage, u32)> = Vec::new();
    for (frame, delay) in decoded {
        let delay = delay.as_millis() as u32;
        match (frame, frames.last_mut()) {
            (Some(frame), _) => frames.push((frame, delay)),
            (None, Some(last)) => last.1 += delay,
            (None, None) => {}
        }
    }
    Ok(frames)
}

/// A moving sticker from square frames and their times: its first
/// `LONGEST_MS`, at fifteen frames a second at most, encoded lower and then
/// thinner until it fits WhatsApp's limit.
fn moving(frames: Vec<(image::RgbaImage, u32)>) -> Result<Vec<u8>, String> {
    let mut kept: Vec<(image::RgbaImage, u32)> = Vec::new();
    let mut clock = 0u32;
    for (frame, delay) in frames {
        if clock >= LONGEST_MS {
            break;
        }
        let delay = delay.clamp(10, LONGEST_MS - clock);
        clock += delay;
        match kept.last_mut() {
            // Too soon after the last one: its time is added instead.
            Some(last) if last.1 < FRAME_MS => last.1 += delay,
            _ => kept.push((frame, delay)),
        }
    }
    let failed = || "Could not encode the sticker".to_owned();
    let mut smallest: Option<Vec<u8>> = None;
    for (quality, halved) in [
        (75.0, false),
        (55.0, false),
        (40.0, false),
        (40.0, true),
        (20.0, true),
    ] {
        let webp = if halved {
            encode_animated(&every_other(&kept), quality)
        } else {
            encode_animated(&kept, quality)
        }
        .ok_or_else(failed)?;
        if webp.len() <= MOVING_LIMIT {
            return Ok(webp);
        }
        smallest = Some(webp);
    }
    smallest.ok_or_else(failed)
}

/// Every other frame, each showing for the time of the two it stands for.
fn every_other(frames: &[(image::RgbaImage, u32)]) -> Vec<(image::RgbaImage, u32)> {
    frames
        .chunks(2)
        .map(|pair| (pair[0].0.clone(), pair.iter().map(|(_, delay)| delay).sum()))
        .collect()
}

/// A lossy still WebP, lowering quality until it fits WhatsApp's limit.
fn encode(sticker: &image::RgbaImage) -> Result<Vec<u8>, String> {
    let mut smallest = Vec::new();
    for quality in [85.0, 70.0, 55.0, 40.0, 25.0] {
        let webp = encode_at(sticker, quality)?;
        if webp.len() <= LIMIT {
            return Ok(webp);
        }
        smallest = webp;
    }
    Ok(smallest)
}

/// One pass of libwebp's simple lossy encoder, which keeps the alpha channel.
fn encode_at(sticker: &image::RgbaImage, quality: f32) -> Result<Vec<u8>, String> {
    let (width, height) = sticker.dimensions();
    let mut output: *mut u8 = std::ptr::null_mut();
    // SAFETY: the buffer holds width * height RGBA pixels with a stride of
    // width * 4, and libwebp allocates `output`, which is copied out and
    // released with WebPFree before returning.
    let bytes = unsafe {
        let size = libwebp_sys::WebPEncodeRGBA(
            sticker.as_raw().as_ptr(),
            width as i32,
            height as i32,
            (width * 4) as i32,
            quality,
            &mut output,
        );
        if output.is_null() {
            return Err("Could not encode the sticker".to_owned());
        }
        let bytes = std::slice::from_raw_parts(output, size).to_vec();
        libwebp_sys::WebPFree(output.cast());
        bytes
    };
    if bytes.is_empty() {
        return Err("Could not encode the sticker".to_owned());
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    const VIDEO: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/video/sample.mp4"
    );

    fn png(dir: &Path, width: u32, height: u32, see_through: bool) -> std::path::PathBuf {
        let picture = image::RgbaImage::from_fn(width, height, |x, _| {
            let alpha = if see_through && x < width / 2 { 0 } else { 255 };
            image::Rgba([200, (x % 256) as u8, 40, alpha])
        });
        let path = dir.join(format!("{width}x{height}-{see_through}.png"));
        picture.save(&path).expect("saves");
        path
    }

    /// The frames of a moving WebP with how long it runs, in milliseconds.
    fn frames_of(webp: &[u8]) -> (usize, i32) {
        let frames: Vec<_> = webp_animation::Decoder::new(webp)
            .expect("decodes")
            .into_iter()
            .collect();
        let dimensions = frames.first().expect("a frame").dimensions();
        assert_eq!(dimensions, (SIDE, SIDE));
        (frames.len(), frames.last().expect("a frame").timestamp())
    }

    #[test]
    fn a_picture_becomes_a_still_512_pixel_sticker_with_its_emojis() {
        let dir = tempfile::tempdir().expect("a folder");
        let source = png(dir.path(), 800, 600, true);
        let seen = inspect(&source).expect("reads");
        assert_eq!(
            (seen.width, seen.height, seen.transparent),
            (800, 600, true)
        );
        assert!(seen.poster.is_none(), "the window draws a picture itself");
        let crop = StickerCrop::centered(800, 600);
        assert_eq!((crop.x, crop.y, crop.side), (100, 0, 600));
        let sticker = make(&source, crop, true, &["🎨".to_owned()]).expect("makes");
        assert!(sticker.len() <= LIMIT);
        let decoder =
            image::codecs::webp::WebPDecoder::new(std::io::Cursor::new(&sticker)).expect("webp");
        assert!(!decoder.has_animation(), "a still sticker");
        let picture = image::load_from_memory(&sticker)
            .expect("decodes")
            .to_rgba8();
        assert_eq!(picture.dimensions(), (SIDE, SIDE));
        assert!(
            picture.get_pixel(5, 256)[3] < 16,
            "the see-through half stays"
        );
        assert_eq!(crate::sticker_meta::emojis(&sticker), vec!["🎨"]);
    }

    #[test]
    fn without_transparency_the_background_turns_white() {
        let dir = tempfile::tempdir().expect("a folder");
        let source = png(dir.path(), 64, 64, true);
        let sticker = make(&source, StickerCrop::centered(64, 64), false, &[]).expect("makes");
        let picture = image::load_from_memory(&sticker)
            .expect("decodes")
            .to_rgba8();
        let corner = picture.get_pixel(5, 256);
        assert_eq!(corner[3], 255);
        assert!(corner[0] > 240 && corner[1] > 240 && corner[2] > 240);
        let opaque = png(dir.path(), 8, 8, false);
        assert!(!inspect(&opaque).expect("reads").transparent);
    }

    /// A video is shown by its first picture and becomes a moving sticker of
    /// its start, with its emojis, within WhatsApp's limit for those.
    #[test]
    fn a_video_becomes_a_moving_sticker() {
        let source = Path::new(VIDEO);
        let seen = inspect(source).expect("reads");
        assert!(seen.width > 0 && seen.height > 0 && !seen.transparent);
        let poster =
            image::load_from_memory(&seen.poster.expect("a still to show")).expect("a picture");
        assert_eq!(
            u64::from(poster.width()) * u64::from(seen.height),
            u64::from(poster.height()) * u64::from(seen.width),
            "the still keeps the video's shape"
        );

        let crop = StickerCrop::centered(seen.width, seen.height);
        let sticker = make(source, crop, false, &["🎬".to_owned()]).expect("makes");
        assert!(sticker.len() <= MOVING_LIMIT);
        assert!(crate::animation::webp_moves(&sticker), "a moving sticker");
        // Three seconds at fifteen pictures a second, all of it kept.
        let (count, length) = frames_of(&sticker);
        assert_eq!(count, 45);
        assert!((2_900..=3_100).contains(&length), "ran {length} ms");
        assert_eq!(crate::sticker_meta::emojis(&sticker), vec!["🎬"]);
    }

    /// A moving picture keeps its motion; one longer than a sticker may run
    /// is cut at the limit, and frames faster than fifteen a second merge.
    #[test]
    fn a_moving_picture_keeps_its_motion_up_to_the_limit() {
        let frame =
            |shade: u8| image::RgbaImage::from_pixel(64, 64, image::Rgba([shade, 0, 0, 255]));
        let slow: Vec<_> = (0..8u8).map(|step| (frame(step * 30), 1_000)).collect();
        let (count, length) = frames_of(&moving(slow_squares(slow)).expect("encodes"));
        assert_eq!((count, length), (5, 5_000), "cut at five seconds");

        let fast: Vec<_> = (0..30u8).map(|step| (frame(step * 8), 20)).collect();
        let (count, length) = frames_of(&moving(slow_squares(fast)).expect("encodes"));
        assert_eq!(length, 600, "the time is kept");
        assert!(count <= 10, "{count} frames in 600 ms");
    }

    fn slow_squares(frames: Vec<(image::RgbaImage, u32)>) -> Vec<(image::RgbaImage, u32)> {
        let crop = StickerCrop::centered(64, 64);
        frames
            .into_iter()
            .map(|(frame, delay)| {
                (
                    square(&frame, crop, true, image::imageops::FilterType::Triangle),
                    delay,
                )
            })
            .collect()
    }

    #[test]
    fn a_file_that_is_no_video_says_so() {
        let dir = tempfile::tempdir().expect("a folder");
        let path = dir.path().join("broken.mp4");
        std::fs::write(&path, b"not a video").expect("writes");
        assert_eq!(
            inspect(&path).err().as_deref(),
            Some("This video could not be read")
        );
        assert!(make(&path, StickerCrop::centered(8, 8), false, &[]).is_err());
    }
}
