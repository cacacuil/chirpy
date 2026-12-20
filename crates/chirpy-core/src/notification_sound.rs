//! The sounds a new-message notification makes, and which one a message gets.
//!
//! Pidgin's message and alert sounds are bundled (GPL-2.0, see
//! `assets/sounds/README.md`); a person may also choose a file of their own.

use crate::model::NotificationSound;

/// Pidgin's message and alert sounds.
const RECEIVE: &[u8] = include_bytes!("../../../assets/sounds/receive.wav");
const ALERT: &[u8] = include_bytes!("../../../assets/sounds/alert.wav");

/// The sound a notification plays. A chat's own sound wins, even for
/// mentions, so a chat set to no sound stays silent. Otherwise a group message
/// that mentions or answers us plays the mention sound, and other group
/// messages stay silent while group sounds are off.
pub fn choose(
    message_sound: &NotificationSound,
    mention_sound: &NotificationSound,
    group_sounds: bool,
    chat_sound: Option<NotificationSound>,
    is_group: bool,
    for_us: bool,
) -> NotificationSound {
    match chat_sound {
        Some(sound) => sound,
        None if for_us => mention_sound.clone(),
        None if is_group && !group_sounds => NotificationSound::None,
        None => message_sound.clone(),
    }
}

trait ReadSeek: std::io::Read + std::io::Seek + Send + Sync {}
impl<T: std::io::Read + std::io::Seek + Send + Sync> ReadSeek for T {}

/// Plays a notification sound on its own thread, for notifications and
/// their preview in Settings. System sounds and silence play nothing here.
pub fn play(sound: NotificationSound) {
    let source: Box<dyn Fn() -> std::io::Result<Box<dyn ReadSeek>> + Send> = match sound {
        NotificationSound::Receive => Box::new(|| Ok(Box::new(std::io::Cursor::new(RECEIVE)))),
        NotificationSound::Alert => Box::new(|| Ok(Box::new(std::io::Cursor::new(ALERT)))),
        NotificationSound::Custom(path) => Box::new(move || {
            Ok(Box::new(std::io::BufReader::new(std::fs::File::open(
                &path,
            )?)))
        }),
        NotificationSound::System | NotificationSound::None => return,
    };
    let spawned = std::thread::Builder::new()
        .name("notification-sound".into())
        .spawn(move || {
            let played = (|| -> Result<(), String> {
                let reader = source().map_err(|error| error.to_string())?;
                let decoder = rodio::Decoder::new(reader).map_err(|error| error.to_string())?;
                let device = crate::audio::open_output(None)?;
                let player = rodio::Player::connect_new(device.mixer());
                player.append(decoder);
                // Not `sleep_until_end`: a stream that keeps failing plays nothing, so the
                // sound would never end and the stream would stay open (#507).
                while !player.empty() {
                    if device.failed() {
                        return Err("the sound output failed".to_owned());
                    }
                    std::thread::sleep(std::time::Duration::from_millis(50));
                }
                Ok(())
            })();
            if let Err(error) = played {
                tracing::debug!("notification sound not played: {error}");
            }
        });
    if let Err(error) = spawned {
        tracing::debug!("no thread for a notification sound: {error}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chat_sound_wins_and_mentions_sound_in_quiet_groups() {
        let (message, mention) = (NotificationSound::Receive, NotificationSound::Alert);
        let pick = |group_sounds, chat, is_group, for_us| {
            choose(&message, &mention, group_sounds, chat, is_group, for_us)
        };
        assert_eq!(pick(true, None, true, false), message);
        assert_eq!(pick(true, None, true, true), mention);
        assert_eq!(pick(false, None, true, false), NotificationSound::None);
        assert_eq!(pick(false, None, true, true), mention);
        assert_eq!(pick(false, None, false, false), message);
        assert_eq!(
            pick(true, Some(NotificationSound::None), true, true),
            NotificationSound::None
        );
    }
}
