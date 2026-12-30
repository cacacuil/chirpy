//! In-process MP4 video: the H.264 track WhatsApp sends, decoded with
//! openh264 after the `mp4` crate demuxes it. Shared by the window's
//! animations and the worker, which takes a poster frame for a video it
//! sends.

use std::time::Duration;

use crate::image::Rgba;

/// Widest frame decoded for an animation; wider videos are scaled down.
const MAX_WIDTH: u32 = 320;

/// Decodes the video track of an MP4 of `size` bytes read from `reader`.
pub fn decode_frames<R: std::io::Read + std::io::Seek>(
    reader: R,
    size: u64,
    limit: usize,
) -> Option<Vec<(Rgba, Duration)>> {
    decode_each(reader, size, limit, scaled)
}

/// The video track's pictures a second, as the MP4's header gives them.
pub fn frame_rate<R: std::io::Read + std::io::Seek>(reader: R, size: u64) -> Option<f64> {
    let mp4 = mp4::Mp4Reader::read_header(reader, size).ok()?;
    let track = mp4
        .tracks()
        .values()
        .find(|track| track.track_type().ok() == Some(mp4::TrackType::Video))?;
    Some(track.frame_rate()).filter(|rate| rate.is_finite() && *rate > 0.0)
}

/// Decodes up to `limit` pictures of the video track, handing each at its
/// full size to `convert`, which keeps what it needs of it: a caller that
/// wants less than every whole picture never holds them all.
pub fn decode_each<R: std::io::Read + std::io::Seek, T>(
    reader: R,
    size: u64,
    limit: usize,
    mut convert: impl FnMut(image::RgbaImage) -> Option<T>,
) -> Option<Vec<(T, Duration)>> {
    let mut mp4 = mp4::Mp4Reader::read_header(reader, size).ok()?;
    let (track_id, timescale, shift, end, sps, pps, count) = {
        let track = mp4
            .tracks()
            .values()
            .find(|track| track.track_type().ok() == Some(mp4::TrackType::Video))?;
        (
            track.track_id(),
            u64::from(track.timescale().max(1)),
            edit_shift(track) as i64,
            track.duration(),
            track.sequence_parameter_set().ok()?.to_vec(),
            track.picture_parameter_set().ok()?.to_vec(),
            track.sample_count(),
        )
    };
    let end = (end.as_nanos() * u128::from(timescale) / 1_000_000_000) as i64;
    // Flushing after every packet, the default, breaks streams with
    // B-frames: the decoder then gives up at the first one. Reordered frames
    // come out on their own and the rest with `flush_remaining`.
    let mut decoder = openh264::decoder::Decoder::with_api_config(
        openh264::OpenH264API::from_source(),
        openh264::decoder::DecoderConfig::new()
            .flush_after_decode(openh264::decoder::Flush::NoFlush),
    )
    .ok()?;
    let mut images = Vec::new();
    // Presentation times of the samples fed. H.264 returns frames in display
    // order, so sorting these lines them up with the images.
    let mut times: Vec<i64> = Vec::new();
    // Send parameter sets and samples to the decoder in Annex B format.
    let mut parameters = Vec::new();
    push_annex_b(&mut parameters, &sps);
    push_annex_b(&mut parameters, &pps);
    let _ = decoder.decode(&parameters);
    let mut truncated = false;
    for sample_id in 1..=count {
        if images.len() >= limit {
            truncated = true;
            break;
        }
        let Ok(Some(sample)) = mp4.read_sample(track_id, sample_id) else {
            break;
        };
        times.push(sample.start_time as i64 + i64::from(sample.rendering_offset));
        let mut annex_b = Vec::with_capacity(sample.bytes.len() + 16);
        avcc_to_annex_b(&mut annex_b, &sample.bytes);
        if let Ok(Some(yuv)) = decoder.decode(&annex_b)
            && let Some(image) = whole(&yuv).and_then(&mut convert)
        {
            images.push(image);
        }
    }
    if let Ok(rest) = decoder.flush_remaining() {
        for yuv in &rest {
            if images.len() >= limit {
                truncated = true;
                break;
            }
            if let Some(image) = whole(yuv).and_then(&mut convert) {
                images.push(image);
            }
        }
    }
    if images.is_empty() {
        return None;
    }
    times.sort_unstable();
    let delay = |ticks: i64| {
        Duration::from_millis(
            (u64::try_from(ticks.max(0)).unwrap_or(0) * 1000 / timescale).clamp(20, 1000),
        )
    };
    let mut frames = Vec::with_capacity(images.len());
    for (index, image) in images.into_iter().enumerate() {
        let delay = if let Some(next) = times.get(index + 1) {
            delay(next - times[index])
        } else if truncated {
            frames
                .last()
                .map_or(Duration::from_millis(20), |(_, delay)| *delay)
        } else {
            delay(end - (times[index] - shift))
        };
        frames.push((image, delay));
    }
    Some(frames)
}

/// What an MP4 says about itself, with a picture from its start: what the
/// message sending it carries, so it shows as a video before it is downloaded.
pub struct Poster {
    /// A frame about a second in (openings are often black), scaled down.
    /// `None` when the codec is not one decoded in-process.
    pub picture: Option<image::RgbImage>,
    /// The video's width in pixels.
    pub width: u32,
    /// The video's height in pixels.
    pub height: u32,
    /// The video's length, rounded to whole seconds.
    pub seconds: u32,
}

/// Reads the size, length, and a poster frame of the MP4 in `bytes`.
pub fn poster(bytes: &[u8]) -> Option<Poster> {
    let size = bytes.len() as u64;
    let mp4 = mp4::Mp4Reader::read_header(std::io::Cursor::new(bytes), size).ok()?;
    let track = mp4
        .tracks()
        .values()
        .find(|track| track.track_type().ok() == Some(mp4::TrackType::Video))?;
    let (width, height) = (u32::from(track.width()), u32::from(track.height()));
    let seconds = mp4.duration().as_secs_f64().round() as u32;
    // A second in, within what a sixty-frame clip costs to decode.
    let frames = (track.frame_rate().round() as usize).clamp(1, 60);
    let picture = decode_frames(std::io::Cursor::new(bytes), size, frames)
        .and_then(|decoded| decoded.into_iter().last())
        .and_then(|(frame, _)| {
            // Decoded video is opaque, so its bytes are straight RGB.
            let rgb = frame
                .pixels
                .as_chunks::<4>()
                .0
                .iter()
                .flat_map(|pixel| [pixel[0], pixel[1], pixel[2]])
                .collect();
            image::RgbImage::from_raw(frame.width as u32, frame.height as u32, rgb)
        });
    (width > 0 && height > 0).then_some(Poster {
        picture,
        width,
        height,
        seconds,
    })
}

/// One decoded frame at its full size.
fn whole(yuv: &openh264::decoder::DecodedYUV<'_>) -> Option<image::RgbaImage> {
    use openh264::formats::YUVSource;

    let (width, height) = yuv.dimensions();
    if width == 0 || height == 0 {
        return None;
    }
    let mut rgba = vec![0u8; width * height * 4];
    yuv.write_rgba8(&mut rgba);
    image::RgbaImage::from_raw(width as u32, height as u32, rgba)
}

/// A frame at the width an animation is drawn at.
fn scaled(image: image::RgbaImage) -> Option<Rgba> {
    let (width, height) = (image.width(), image.height());
    let out_width = width.min(MAX_WIDTH);
    let out_height = ((u64::from(height) * u64::from(out_width) / u64::from(width)) as u32).max(1);
    let scaled = if out_width == width {
        image
    } else {
        image::imageops::resize(
            &image,
            out_width,
            out_height,
            image::imageops::FilterType::Triangle,
        )
    };
    let (width, height) = (scaled.width() as usize, scaled.height() as usize);
    Some(Rgba::new(width, height, scaled.into_raw()))
}

/// Media time an MP4's edit list starts showing from, in track time units.
pub fn edit_shift(track: &mp4::Mp4Track) -> u64 {
    track
        .trak
        .edts
        .as_ref()
        .and_then(|edts| edts.elst.as_ref())
        .and_then(|elst| {
            // An empty edit, a delay before the track starts, has a
            // media time of -1.
            elst.entries
                .iter()
                .map(|entry| entry.media_time)
                .find(|&time| time != u64::from(u32::MAX) && time != u64::MAX)
        })
        .unwrap_or(0)
}

/// Appends `nal` to `out` behind an Annex B start code.
pub fn push_annex_b(out: &mut Vec<u8>, nal: &[u8]) {
    out.extend_from_slice(&[0, 0, 0, 1]);
    out.extend_from_slice(nal);
}

/// Converts length-prefixed AVCC NAL units to Annex B start codes.
pub fn avcc_to_annex_b(out: &mut Vec<u8>, sample: &[u8]) {
    let mut rest = sample;
    while rest.len() >= 4 {
        let length = u32::from_be_bytes([rest[0], rest[1], rest[2], rest[3]]) as usize;
        rest = &rest[4..];
        if length == 0 || length > rest.len() {
            break;
        }
        push_annex_b(out, &rest[..length]);
        rest = &rest[length..];
    }
}
