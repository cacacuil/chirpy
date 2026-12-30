//! The demo's media: one chat holding each kind of message that is not
//! plain text, and the files its "downloads" produce, made up here (BMP
//! pictures drawn as gradients, a voice note encoded from a tone with the
//! core's own Opus encoder). Nothing is fetched and no real file is read.

use std::path::{Path, PathBuf};

use chirpy_core::model::{
    Chat, Content, Delivery, InteractiveAction, InteractiveButton, InteractiveCard,
    InteractiveOption, Media, MediaState, Message, PollState,
};

/// The chat that holds the showcase.
pub const CHAT_NAME: &str = "Priya Nair";

/// Seconds of the made-up voice note.
const VOICE_SECONDS: u32 = 5;

pub(crate) fn media(mime: &str, size: u64, width: Option<u32>, height: Option<u32>) -> Media {
    Media {
        mime: mime.into(),
        size,
        width,
        height,
        album: None,
        path: None,
        state: MediaState::Idle,
    }
}

/// The voice note's samples: a soft tone that rises and falls, at 48 kHz.
fn tone() -> Vec<f32> {
    let rate = chirpy_core::voice::RATE as f32;
    let count = (rate * VOICE_SECONDS as f32) as usize;
    (0..count)
        .map(|n| {
            let t = n as f32 / rate;
            let swell = (t * 1.3).sin().abs() * 0.4 + 0.05;
            (t * 2. * std::f32::consts::PI * 330.).sin() * swell
        })
        .collect()
}

/// Every kind of message the showcase holds, before the chat's own lines.
pub fn messages(chat: &Chat, before: i64) -> Vec<Message> {
    let contents = vec![
        (
            false,
            Content::Image {
                caption: Some("The view from the ridge".into()),
                media: media("image/bmp", 240_000, Some(1200), Some(800)),
                motion: None,
            },
        ),
        (
            false,
            Content::Audio {
                media: media("audio/ogg; codecs=opus", 9_000, None, None),
                seconds: Some(VOICE_SECONDS),
                voice_note: true,
                waveform: chirpy_core::voice::waveform(&tone()),
            },
        ),
        (
            true,
            Content::Document {
                media: media("application/pdf", 1_240_000, None, None),
                file_name: "Trail map.pdf".into(),
                caption: None,
                pages: Some(2),
            },
        ),
        (
            false,
            Content::Location {
                latitude: 38.7166,
                longitude: -9.1308,
                name: Some("Miradouro da Graça".into()),
                address: Some("Lisbon".into()),
            },
        ),
        (
            false,
            Content::Contact {
                display_name: "Ana Costa".into(),
                vcard: "BEGIN:VCARD\nVERSION:3.0\nFN:Ana Costa\nTEL;type=CELL:+1 555 0100 77\nEND:VCARD"
                    .into(),
            },
        ),
        (
            false,
            Content::StickerPack {
                name: "Round faces".into(),
                publisher: "Studio Lume".into(),
                count: 6,
                caption: Some("Made these for the group".into()),
            },
        ),
        (
            true,
            Content::Poll {
                question: "Dinner on Friday?".into(),
                options: vec!["Pizza".into(), "Sushi".into(), "Tacos".into()],
                state: PollState {
                    selectable: 1,
                    counts: vec![2, 1, 0],
                    selected: vec![0],
                    voters: 3,
                    can_vote: true,
                    // As a poll that came with history: its votes are
                    // asked of the phone once it is in view.
                    history_complete: false,
                    refresh_needed: true,
                    votes: vec![
                        poll_voter("15550100901@s.whatsapp.net", "Jonas", false, 0),
                        poll_voter("me", "You", true, 0),
                        poll_voter("15550100903@s.whatsapp.net", "Rosa", false, 1),
                    ],
                    ..PollState::default()
                },
            },
        ),
        (
            false,
            Content::Interactive {
                text: "Your order #1042 is on its way".into(),
                card: Some(Box::new(InteractiveCard {
                    body: "Your order *#1042* is on its way".into(),
                    buttons: vec![
                        InteractiveButton {
                            label: "Thanks!".into(),
                            url: None,
                            action: InteractiveAction::Reply,
                        },
                        InteractiveButton {
                            label: "Copy tracking code".into(),
                            url: None,
                            action: InteractiveAction::Copy("TRACK-1042".into()),
                        },
                        InteractiveButton {
                            label: "Track package".into(),
                            url: Some("https://example.com/track".into()),
                            action: InteractiveAction::Unavailable,
                        },
                        InteractiveButton {
                            label: "Pick a delivery slot".into(),
                            url: None,
                            action: InteractiveAction::Select(vec![
                                slot("Tomorrow", "Morning", "8:00 to 12:00"),
                                slot("Tomorrow", "Afternoon", "13:00 to 18:00"),
                                slot("Saturday", "All day", "9:00 to 17:00"),
                            ]),
                        },
                        InteractiveButton {
                            label: "Rate delivery".into(),
                            url: None,
                            action: InteractiveAction::Unavailable,
                        },
                    ],
                    ..InteractiveCard::default()
                })),
            },
        ),
        (
            false,
            Content::Sticker {
                media: media("image/bmp", 30_000, Some(128), Some(128)),
                animated: false,
                audio: None,
            },
        ),
        (
            false,
            Content::Sticker {
                media: media("image/gif", 6_000, Some(128), Some(128)),
                animated: true,
                audio: Some(chirpy_core::model::Motion::default()),
            },
        ),
        (
            true,
            Content::Video {
                caption: None,
                media: media("video/mp4", 35_000, Some(320), Some(180)),
                seconds: Some(3),
                gif: true,
                note: false,
            },
        ),
        (
            true,
            Content::Video {
                caption: None,
                media: media("video/mp4", 35_000, Some(320), Some(180)),
                seconds: Some(3),
                gif: false,
                note: false,
            },
        ),
        (
            false,
            Content::Video {
                caption: None,
                media: media("video/mp4", 600_000, Some(320), Some(180)),
                seconds: Some(3),
                gif: false,
                note: true,
            },
        ),
        (
            false,
            Content::PhoneOnly {
                view_once: true,
                live_location: false,
                once: Some(chirpy_core::model::OnceMedia::Photo),
            },
        ),
    ];
    let count = contents.len() as i64;
    contents
        .into_iter()
        .enumerate()
        .map(|(index, (from_me, content))| {
            // A video carries its JPEG preview, as WhatsApp's do, to stand
            // in for the picture until the file is fetched.
            let thumbnail = matches!(content, Content::Video { gif: false, .. })
                .then(|| gallery_thumbnail(index as u8));
            Message {
                id: format!("show-{}-{index}", chat.id),
                chat: chat.id.clone(),
                sender: if from_me {
                    String::new()
                } else {
                    chat.id.to_string()
                },
                sender_name: None,
                from_me,
                timestamp: before - (count - index as i64) * 600,
                history_order: None,
                content,
                status: if from_me {
                    Delivery::Read
                } else {
                    Delivery::None
                },
                delivered_at: None,
                read_at: None,
                quoted: None,
                reactions: Vec::new(),
                edited: false,
                mentions: Vec::new(),
                forwarded: false,
                thumbnail,
            }
        })
        .collect()
}

/// The three-second clip every demo video message plays: the core's own
/// test fixture, a made-up picture with a tone.
pub(crate) const SAMPLE_VIDEO: &[u8] =
    include_bytes!("../../chirpy-core/tests/fixtures/video/sample.mp4");

/// A made-up animated sticker: a bright square going round a dark one, as a
/// GIF of twelve frames.
/// `bmp` as a PNG.
fn png(bmp: &[u8]) -> Vec<u8> {
    let picture = image::load_from_memory(bmp).expect("the made-up picture");
    let mut out = std::io::Cursor::new(Vec::new());
    picture
        .write_to(&mut out, image::ImageFormat::Png)
        .expect("a PNG");
    out.into_inner()
}

fn spinner() -> Vec<u8> {
    let mut out = Vec::new();
    {
        let mut encoder = image::codecs::gif::GifEncoder::new(&mut out);
        encoder
            .set_repeat(image::codecs::gif::Repeat::Infinite)
            .expect("repeat");
        for step in 0..12u32 {
            let angle = step as f32 / 12. * std::f32::consts::TAU;
            let (cx, cy) = (32. + 18. * angle.cos(), 32. + 18. * angle.sin());
            let picture = image::RgbaImage::from_fn(64, 64, |x, y| {
                let near = (x as f32 - cx).abs() < 9. && (y as f32 - cy).abs() < 9.;
                if near {
                    image::Rgba([250, 200, 60, 255])
                } else {
                    image::Rgba([70, 60, 130, 255])
                }
            });
            encoder
                .encode_frame(image::Frame::from_parts(
                    picture,
                    0,
                    0,
                    image::Delay::from_numer_denom_ms(100, 1),
                ))
                .expect("frame");
        }
    }
    out
}

/// Makes the file a showcase message's download would bring, in `dir`.
pub fn fetch(message: &Message, dir: &Path) -> Result<PathBuf, String> {
    std::fs::create_dir_all(dir).map_err(|error| error.to_string())?;
    let (name, bytes) = match &message.content {
        // A PNG, as a phone sends: the viewer shows it in the window.
        Content::Image { .. } => (
            "view.png",
            png(&bmp(360, 240, [40, 110, 170], [230, 170, 90])),
        ),
        Content::Sticker { animated: true, .. } => ("sticker.gif", spinner()),
        Content::Sticker { .. } => ("sticker.bmp", bmp(128, 128, [250, 200, 60], [240, 90, 120])),
        Content::Video { .. } => ("clip.mp4", SAMPLE_VIDEO.to_vec()),
        Content::Audio { .. } => ("voice.ogg", chirpy_core::voice::encode(&tone())?),
        Content::Document { .. } => (
            "trail-map.pdf",
            b"%PDF-1.1\n% A made-up demo file, not a real map.\n".to_vec(),
        ),
        _ => return Err("The demo has no file for this message".into()),
    };
    let path = dir.join(format!("{}-{name}", message.id.replace(['@', '.'], "_")));
    std::fs::write(&path, bytes).map_err(|error| error.to_string())?;
    Ok(path)
}

/// The sound an audio sticker's download brings, in `dir`.
pub fn sticker_sound(message: &str, dir: &Path) -> Result<PathBuf, String> {
    std::fs::create_dir_all(dir).map_err(|error| error.to_string())?;
    let path = dir.join(format!("{}-sound.ogg", message.replace(['@', '.'], "_")));
    std::fs::write(&path, chirpy_core::voice::encode(&tone())?)
        .map_err(|error| error.to_string())?;
    Ok(path)
}

/// Writes the picture a made-up shared-media item downloads, a gradient
/// whose colours follow `seed`.
pub fn gallery_picture(id: &str, seed: u8, dir: &Path) -> Result<PathBuf, String> {
    std::fs::create_dir_all(dir).map_err(|error| error.to_string())?;
    let path = dir.join(format!("{}-gallery.bmp", id.replace(['@', '.'], "_")));
    let tint = seed.wrapping_mul(37);
    let bytes = bmp(
        360,
        240,
        [40, 80u8.wrapping_add(tint / 2), 170],
        [230, 170, tint],
    );
    std::fs::write(&path, bytes).map_err(|error| error.to_string())?;
    Ok(path)
}

/// The clip a made-up shared-media video downloads.
pub fn gallery_clip(id: &str, dir: &Path) -> Result<PathBuf, String> {
    std::fs::create_dir_all(dir).map_err(|error| error.to_string())?;
    let path = dir.join(format!("{}-gallery.mp4", id.replace(['@', '.'], "_")));
    std::fs::write(&path, SAMPLE_VIDEO).map_err(|error| error.to_string())?;
    Ok(path)
}

/// A small JPEG preview in the colours `seed` picks, as a message's stored
/// thumbnail would be.
pub fn gallery_thumbnail(seed: u8) -> Vec<u8> {
    let tint = seed.wrapping_mul(37);
    let mut pixels = Vec::with_capacity(32 * 32 * 3);
    for y in 0..32u32 {
        for x in 0..32u32 {
            let mix = ((x + y) * 4) as u8;
            pixels.extend_from_slice(&[
                40u8.saturating_add(mix),
                80u8.wrapping_add(tint / 2).saturating_add(mix / 4),
                tint.saturating_add(170 - mix / 2),
            ]);
        }
    }
    let mut out = Vec::new();
    let _ = image::codecs::jpeg::JpegEncoder::new(&mut out).encode(
        &pixels,
        32,
        32,
        image::ExtendedColorType::Rgb8,
    );
    out
}

/// One option of the showcase's delivery list.
fn slot(section: &str, title: &str, description: &str) -> InteractiveOption {
    InteractiveOption {
        section: section.into(),
        title: title.into(),
        description: description.into(),
    }
}

/// A 24-bit BMP of `width` × `height`, a diagonal gradient from `from` to `to`.
fn bmp(width: u32, height: u32, from: [u8; 3], to: [u8; 3]) -> Vec<u8> {
    let row = (width * 3).div_ceil(4) * 4;
    let pixels = row * height;
    let mut out = Vec::with_capacity(54 + pixels as usize);
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&(54 + pixels).to_le_bytes());
    out.extend_from_slice(&[0; 4]);
    out.extend_from_slice(&54u32.to_le_bytes());
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&width.to_le_bytes());
    out.extend_from_slice(&height.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&24u16.to_le_bytes());
    out.extend_from_slice(&[0; 4]);
    out.extend_from_slice(&pixels.to_le_bytes());
    out.extend_from_slice(&[0; 16]);
    for y in 0..height {
        for x in 0..width {
            let t = (x + y) as f32 / (width + height) as f32;
            let mix = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t) as u8;
            // BMP stores blue, green, red.
            out.extend_from_slice(&[
                mix(from[2], to[2]),
                mix(from[1], to[1]),
                mix(from[0], to[0]),
            ]);
        }
        out.extend(std::iter::repeat_n(0, (row - width * 3) as usize));
    }
    out
}

/// A made-up vote for the sample poll, cast a few minutes ago.
fn poll_voter(id: &str, name: &str, from_me: bool, choice: usize) -> chirpy_core::model::PollVoter {
    chirpy_core::model::PollVoter {
        id: id.into(),
        name: name.into(),
        from_me,
        timestamp: chirpy_core::util::now() - 300,
        choices: vec![choice],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bmp_is_the_size_its_header_says() {
        let bytes = bmp(3, 2, [0, 0, 0], [255, 255, 255]);
        // Rows of 9 bytes are padded to 12.
        assert_eq!(bytes.len(), 54 + 12 * 2);
        assert_eq!(&bytes[0..2], b"BM");
        assert_eq!(u32::from_le_bytes(bytes[2..6].try_into().unwrap()), 78);
    }

    #[test]
    fn the_demo_sticker_is_an_animation_the_core_decodes() {
        let path = std::env::temp_dir().join("chirpy-showcase-spinner.gif");
        std::fs::write(&path, spinner()).expect("write");
        let decoded = chirpy_core::animation::decode(&path, 50);
        std::fs::remove_file(&path).ok();
        assert_eq!(decoded.expect("decodes").frames.len(), 12);
    }

    #[test]
    fn the_showcase_holds_one_message_of_each_kind_in_order() {
        let chat = Chat::new("15550100013@s.whatsapp.net".into(), CHAT_NAME.into());
        let shown = messages(&chat, 10_000);
        assert_eq!(shown.len(), 14);
        assert!(
            shown
                .windows(2)
                .all(|pair| pair[0].timestamp < pair[1].timestamp)
        );
        assert!(shown.last().unwrap().timestamp < 10_000);
    }
}
