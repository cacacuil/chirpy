//! Channels found by a link and channels made here.
//!
//! A channel link (`whatsapp.com/channel/<code>`) is looked up first, so the
//! window can show its name, description and followers; following it is a
//! button press. A channel created here is ours, so we may post in it, which
//! `chats.group_admin` records for channels as it does for groups. The code
//! in a link is not secret, but it is still never logged.

use super::*;
use crate::model::ChannelPreview;
use whatsapp_rust::features::{NewsletterMetadata, NewsletterRole, NewsletterVerification};

fn preview_of(channel: &NewsletterMetadata) -> ChannelPreview {
    ChannelPreview {
        id: channel.jid.to_string(),
        name: channel.name.clone(),
        description: channel
            .description
            .clone()
            .filter(|text| !text.trim().is_empty()),
        followers: channel.subscriber_count,
        verified: channel.verification == NewsletterVerification::Verified,
    }
}

/// Whether our role lets us post.
pub(super) fn may_post(role: Option<&NewsletterRole>) -> bool {
    matches!(role, Some(NewsletterRole::Owner | NewsletterRole::Admin))
}

impl Worker {
    pub(super) fn preview_channel(&mut self, code: String) {
        let Some(client) = self.connected_client() else {
            let error =
                crate::i18n::gettext(self.locale, "Connect this number to look up channels");
            self.emit(Event::ChannelPreview {
                code,
                result: Err(error.into_owned()),
            });
            return;
        };
        let commands = self.commands.clone();
        tokio::spawn(async move {
            let result = client
                .newsletter()
                .get_metadata_by_invite(&code)
                .await
                .map(|channel| preview_of(&channel))
                .map_err(|error| error.to_string());
            let _ = commands.send(Command::ChannelPreviewed { code, result });
        });
    }

    pub(super) fn channel_previewed(
        &mut self,
        code: String,
        result: Result<ChannelPreview, String>,
    ) {
        let result = result.map_err(|error| {
            tracing::debug!("channel link not looked up: {error}");
            crate::i18n::gettext(self.locale, "That channel link does not work.").into_owned()
        });
        self.emit(Event::ChannelPreview { code, result });
    }

    pub(super) fn follow_channel(&mut self, code: String) {
        let Some(client) = self.connected_client() else {
            let error = crate::i18n::gettext(self.locale, "Connect this number to follow channels");
            self.emit(Event::ChannelFollowed {
                code,
                result: Err(error.into_owned()),
            });
            return;
        };
        let commands = self.commands.clone();
        tokio::spawn(async move {
            let newsletter = client.newsletter();
            let result = async {
                let found = newsletter.get_metadata_by_invite(&code).await?;
                let joined = newsletter.join(&found.jid).await?;
                Ok::<_, whatsapp_rust::features::NewsletterError>((
                    preview_of(&joined),
                    may_post(joined.role.as_ref()),
                ))
            }
            .await
            .map_err(|error| error.to_string());
            let _ = commands.send(Command::ChannelFollowed { code, result });
        });
    }

    pub(super) fn channel_followed(
        &mut self,
        code: String,
        result: Result<(ChannelPreview, bool), String>,
    ) {
        let result = match result {
            Ok((channel, admin)) => {
                self.file_channel(&channel, admin);
                Ok(channel.id)
            }
            Err(error) => {
                tracing::debug!("channel not followed: {error}");
                Err(
                    crate::i18n::gettext(self.locale, "Could not follow the channel. Try again.")
                        .into_owned(),
                )
            }
        };
        self.emit(Event::ChannelFollowed { code, result });
    }

    pub(super) fn create_channel(
        &mut self,
        request: u64,
        name: String,
        description: Option<String>,
    ) {
        let name = name.trim().to_owned();
        if name.is_empty() {
            return;
        }
        let Some(client) = self.connected_client() else {
            let error =
                crate::i18n::gettext(self.locale, "Connect this number to create a channel");
            self.emit(Event::ChannelCreated {
                request,
                result: Err(error.into_owned()),
            });
            return;
        };
        let description = description
            .map(|text| text.trim().to_owned())
            .filter(|text| !text.is_empty());
        let commands = self.commands.clone();
        tokio::spawn(async move {
            let result = client
                .newsletter()
                .create(&name, description.as_deref())
                .await
                .map(|channel| preview_of(&channel))
                .map_err(|error| error.to_string());
            let _ = commands.send(Command::ChannelMade { request, result });
        });
    }

    pub(super) fn channel_made(&mut self, request: u64, result: Result<ChannelPreview, String>) {
        let result = match result {
            Ok(channel) => {
                self.file_channel(&channel, true);
                Ok(channel.id)
            }
            Err(error) => {
                tracing::warn!("could not create a channel: {error}");
                Err(
                    crate::i18n::gettext(self.locale, "Could not create the channel. Try again.")
                        .into_owned(),
                )
            }
        };
        self.emit(Event::ChannelCreated { request, result });
    }

    /// Files a channel we now follow, named, with whether we may post.
    fn file_channel(&mut self, channel: &ChannelPreview, admin: bool) {
        if self
            .archive
            .ensure_chat(&channel.id, &channel.name)
            .is_err()
        {
            tracing::warn!("could not file a channel");
            return;
        }
        let _ = self.archive.rename_chat(&channel.id, &channel.name);
        let _ = self.archive.set_channel_admin(&channel.id, admin);
        let _ = self.archive.touch_activity(&channel.id, now_unix());
        self.emit_chat(&channel.id);
    }
}

fn now_unix() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs() as i64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_created_channel_is_filed_as_ours() {
        let (mut worker, events, _, _) = super::super::receipt_tests::worker();
        let channel = ChannelPreview {
            id: "120363000000000009@newsletter".into(),
            name: "Fixture news".into(),
            ..ChannelPreview::default()
        };
        worker.channel_made(7, Ok(channel.clone()));
        let filed = worker.archive.chat(&channel.id).unwrap().unwrap();
        assert_eq!(filed.name, "Fixture news");
        assert!(filed.admin);
        let created = std::iter::from_fn(|| events.try_recv().ok())
            .find(|event| matches!(event, Event::ChannelCreated { .. }));
        assert!(matches!(
            created,
            Some(Event::ChannelCreated { request: 7, result: Ok(id) }) if id == channel.id
        ));
    }

    #[test]
    fn only_owners_and_admins_may_post() {
        assert!(may_post(Some(&NewsletterRole::Owner)));
        assert!(may_post(Some(&NewsletterRole::Admin)));
        assert!(!may_post(Some(&NewsletterRole::Subscriber)));
        assert!(!may_post(None));
    }
}
