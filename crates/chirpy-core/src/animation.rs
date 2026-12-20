//! Decoding animated pictures without a toolkit: GIFs, animated WebP, the
//! H.264 MP4s WhatsApp sends as GIFs, Lottie stickers and a photo's small
//! poster, on whatever thread the caller chooses. A window turns the frames
//! into its own textures and decides when each decode is wanted (a paused
//! animation asks for the poster only, one frame).

use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

use crate::image::Rgba;

pub mod lottie;

/// Maximum frame width kept.
pub const MAX_WIDTH: u32 = 320;
/// Maximum frames kept per animation.
pub const MAX_FRAMES: usize = 150;
/// Bound source pixels before either poster decoder allocates its full canvas.
pub const MAX_IMAGE_SIDE: u32 = 4096;
/// Encoded sources and each image decoder use at most this allocation allowance.
pub const MAX_IMAGE_BYTES: u64 = 64 * 1024 * 1024;

/// Decoded frames with how long each shows.
#[derive(Debug, Clone)]
pub struct Decoded {
    /// The frames in order.
    pub frames: Vec<(Rgba, Duration)>,
}

/// Whether a WebP file's header announces an animation, without decoding it.
/// The format requires an animated file to start with a VP8X chunk whose
/// flags carry the animation bit; the ANIM chunk itself can come after a
/// colour profile, far from the start.
pub fn webp_moves(head: &[u8]) -> bool {
    if head.len() < 12 || &head[0..4] != b"RIFF" || &head[8..12] != b"WEBP" {
        return false;
    }
    let flagged = head.len() >= 21 && &head[12..16] == b"VP8X" && head[20] & 0x02 != 0;
    flagged
        || head[..head.len().min(64)]
            .windows(4)
            .any(|window| window == b"ANIM")
}

/// Whether `ffmpeg` is available for other MP4 codecs.
fn ffmpeg_present() -> bool {
    static KNOWN: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *KNOWN.get_or_init(|| {
        Command::new("ffmpeg")
            .arg("-version")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
    })
}

/// Decodes up to `limit` frames.
pub fn decode(path: &Path, limit: usize) -> Option<Decoded> {
    let extension = path
        .extension()
        .and_then(|extension| extension.to_str())
        .map(|extension| extension.to_ascii_lowercase())
        .unwrap_or_default();
    match extension.as_str() {
        "jpg" | "jpeg" | "png" => decode_still(path),
        "webp" if limit == 1 => {
            decode_image(path, &extension, limit).or_else(|| decode_still(path))
        }
        "webp" | "gif" => decode_image(path, &extension, limit),
        "was" => lottie::decode(path, limit).map(|frames| Decoded { frames }),
        _ => decode_video(path, limit),
    }
}

/// Strict source dimensions plus a decoder allocation allowance, applied before decoding.
pub fn image_limits() -> image::Limits {
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_IMAGE_SIDE);
    limits.max_image_height = Some(MAX_IMAGE_SIDE);
    limits.max_alloc = Some(MAX_IMAGE_BYTES);
    limits
}

/// Read a bounded encoded source even if its file grows while it is being read.
pub fn image_source(path: &Path) -> Option<Vec<u8>> {
    let file = std::fs::File::open(path).ok()?;
    if file.metadata().ok()?.len() > MAX_IMAGE_BYTES {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(MAX_IMAGE_BYTES + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    (bytes.len() as u64 <= MAX_IMAGE_BYTES).then_some(bytes)
}

/// Header parsing enforces dimensions before the image or WebP canvas is allocated.
pub fn image_reader(bytes: &[u8]) -> Option<image::ImageReader<std::io::Cursor<&[u8]>>> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    reader.limits(image_limits());
    Some(reader)
}

/// A downloaded photo's small poster, built on the decoder thread, never the UI thread.
pub fn decode_still(path: &Path) -> Option<Decoded> {
    use image::ImageDecoder;
    let bytes = image_source(path)?;
    let mut decoder = image_reader(&bytes)?.into_decoder().ok()?;
    let orientation = decoder.orientation().ok()?;
    let mut limits = image_limits();
    limits.reserve(decoder.total_bytes()).ok()?;
    decoder.set_limits(limits).ok()?;
    let mut image = image::DynamicImage::from_decoder(decoder).ok()?;
    if image.width() > MAX_WIDTH || image.height() > MAX_WIDTH {
        image = image.thumbnail(MAX_WIDTH, MAX_WIDTH);
    }
    image.apply_orientation(orientation);
    let image = image.to_rgba8();
    Some(Decoded {
        frames: vec![(to_rgba(&image), Duration::ZERO)],
    })
}

/// Decodes animated GIF with the `image` crate.
pub fn decode_image(path: &Path, extension: &str, limit: usize) -> Option<Decoded> {
    use image::AnimationDecoder;
    if extension != "gif" {
        return decode_webp(path, limit);
    }
    let file = std::fs::File::open(path).ok()?;
    let reader = std::io::BufReader::new(file);
    let frames = image::codecs::gif::GifDecoder::new(reader)
        .ok()?
        .into_frames();
    let mut decoded = Vec::new();
    for frame in frames.take(limit) {
        let frame = frame.ok()?;
        let (numerator, denominator) = frame.delay().numer_denom_ms();
        let delay = Duration::from_millis(u64::from(numerator / denominator.max(1)).max(20));
        let image = frame.into_buffer();
        decoded.push((to_rgba(&image), delay));
    }
    Some(Decoded { frames: decoded })
}

/// Decodes animated WebP with libwebp. It returns complete canvas frames,
/// unlike the `image` decoder, which did not apply frame disposal correctly.
pub fn decode_webp(path: &Path, limit: usize) -> Option<Decoded> {
    let bytes = image_source(path)?;
    let announced = webp_moves(&bytes);
    // libwebp allocates its canvas in Decoder::new, so inspect with the
    // dimension-limited header reader first, including for animated files.
    image_reader(&bytes)?.into_dimensions().ok()?;
    let decoder = webp_animation::Decoder::new(&bytes).ok()?;
    let (width, height) = decoder.dimensions();
    let mut decoded = Vec::new();
    let mut previous = 0i64;
    // A second frame tells an animation from a still, even for a poster.
    for frame in decoder.into_iter().take(limit.max(2)) {
        let image = image::RgbaImage::from_raw(width, height, frame.data().to_vec())?;
        let delay = (i64::from(frame.timestamp()) - previous).max(20) as u64;
        previous = i64::from(frame.timestamp());
        let image = if limit == 1 && (width > MAX_WIDTH || height > MAX_WIDTH) {
            image::DynamicImage::ImageRgba8(image)
                .thumbnail(MAX_WIDTH, MAX_WIDTH)
                .to_rgba8()
        } else {
            image
        };
        decoded.push((to_rgba(&image), Duration::from_millis(delay)));
    }
    // A single frame is a still for the static-image path, unless the file
    // announces an animation: callers draw such a file only through this
    // path, so its one frame shows here.
    if decoded.is_empty() || (decoded.len() < 2 && !announced) {
        return None;
    }
    decoded.truncate(limit);
    Some(Decoded { frames: decoded })
}

fn to_rgba(image: &image::RgbaImage) -> Rgba {
    let image = if image.width() > MAX_WIDTH {
        let height = (image.height() * MAX_WIDTH / image.width()).max(1);
        image::imageops::resize(
            image,
            MAX_WIDTH,
            height,
            image::imageops::FilterType::Triangle,
        )
    } else {
        image.clone()
    };
    Rgba::from_unmultiplied(
        image.width() as usize,
        image.height() as usize,
        image.as_raw(),
    )
}

/// Decodes MP4 to scaled RGBA frames with `ffmpeg`.
pub fn decode_video(path: &Path, limit: usize) -> Option<Decoded> {
    // Decode WhatsApp's H.264 MP4s in-process and use ffmpeg for other codecs.
    decode_mp4(path, limit).or_else(|| decode_with_ffmpeg(path, limit))
}

/// Decodes an MP4 video track in-process.
pub fn decode_mp4(path: &Path, limit: usize) -> Option<Decoded> {
    let file = std::fs::File::open(path).ok()?;
    let size = file.metadata().ok()?.len();
    decode_mp4_from(std::io::BufReader::new(file), size, limit)
}

/// Decodes the video track of an MP4 of `size` bytes read from `reader`.
pub fn decode_mp4_from<R: std::io::Read + std::io::Seek>(
    reader: R,
    size: u64,
    limit: usize,
) -> Option<Decoded> {
    let frames = crate::mp4_video::decode_frames(reader, size, limit)?;
    Some(Decoded { frames })
}

/// Decodes through the `ffmpeg` command line tool, the fallback for other codecs.
pub fn decode_with_ffmpeg(path: &Path, limit: usize) -> Option<Decoded> {
    if !ffmpeg_present() {
        return None;
    }
    let probe = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=width,height",
            "-of",
            "csv=p=0",
        ])
        .arg(path)
        .output()
        .ok()?;
    let dimensions = String::from_utf8_lossy(&probe.stdout);
    let mut parts = dimensions.trim().split(',');
    let width: u32 = parts.next()?.trim().parse().ok()?;
    let height: u32 = parts.next()?.trim().parse().ok()?;
    if width == 0 || height == 0 {
        return None;
    }
    let out_width = width.min(MAX_WIDTH);
    // Use even dimensions and preserve aspect ratio.
    let out_height = ((height as u64 * out_width as u64 / width as u64) as u32).max(2) & !1;
    let fps = 15u32;
    let mut child = Command::new("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(path)
        .args([
            "-an",
            "-vf",
            &format!("fps={fps},scale={out_width}:{out_height}"),
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgba",
            "pipe:1",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .stdin(Stdio::null())
        .spawn()
        .ok()?;
    let mut stdout = child.stdout.take()?;
    let frame_bytes = (out_width * out_height * 4) as usize;
    let mut frames = Vec::new();
    let delay = Duration::from_millis(1000 / u64::from(fps));
    let mut buffer = vec![0u8; frame_bytes];
    while frames.len() < limit {
        if stdout.read_exact(&mut buffer).is_err() {
            break;
        }
        frames.push((
            Rgba::from_unmultiplied(out_width as usize, out_height as usize, &buffer),
            delay,
        ));
    }
    let _ = child.kill();
    let _ = child.wait();
    (!frames.is_empty()).then_some(Decoded { frames })
}
