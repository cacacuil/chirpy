//! Made-up status updates for `--demo`: a few contacts' posts (a picture, a
//! picture that failed to download, a video, text on colours), one of ours,
//! and answers to posting, viewing and fetching them. Nothing leaves the
//! machine.

use std::path::PathBuf;

use chirpy_core::backend::{Command, Event};
use chirpy_core::model::{Content, StatusUpdate};
use chirpy_core::status_feed::BACKGROUNDS;

/// One demo number's status feed.
pub struct DemoStatuses {
    posts: Vec<StatusUpdate>,
    /// Where made-up pictures are written.
    dir: PathBuf,
    /// How many posts we made, for their ids.
    posted: u32,
}

impl DemoStatuses {
    /// The feed of the number `account`, as of `now`: the first number has
    /// the full sample, the others a short one.
    pub fn new(account: &str, now: i64, dir: PathBuf) -> Self {
        let status =
            |id: &str, sender: &str, name: Option<&str>, minutes: i64, content| StatusUpdate {
                id: id.into(),
                sender: sender.into(),
                sender_name: name.map(Into::into),
                timestamp: now - minutes * 60,
                from_me: false,
                content,
                background: Some(BACKGROUNDS[(minutes as usize) % BACKGROUNDS.len()]),
                viewed: false,
                download_failed: false,
            };
        let picture = |caption: Option<&str>, path: Option<PathBuf>| {
            let mut media = crate::showcase::media("image/png", 0, Some(480), Some(480));
            media.path = path;
            Content::Image {
                caption: caption.map(Into::into),
                media,
                motion: None,
            }
        };
        let mara = "15550100011@s.whatsapp.net";
        let dad = "15550100012@s.whatsapp.net";
        let priya = "15550100013@s.whatsapp.net";
        let mut posts = Vec::new();
        if account == "1" {
            let sunset = crate::demo::demo_art(&dir, "status-sunset.png", 3, 480);
            let mut seen = status(
                "demo-status-mara-1",
                mara,
                Some("Mara Okafor"),
                180,
                Content::text("Notes from the harbour, part one"),
            );
            seen.viewed = true;
            let mut failed = status("demo-status-dad", dad, Some("Dad"), 95, picture(None, None));
            failed.download_failed = true;
            let video_media = crate::showcase::media("video/mp4", 0, Some(640), Some(360));
            posts.extend([
                StatusUpdate {
                    from_me: true,
                    sender: "me@s.whatsapp.net".into(),
                    sender_name: None,
                    viewed: true,
                    ..status(
                        "demo-status-mine",
                        "",
                        None,
                        240,
                        Content::text("Slides from tonight's meetup are up"),
                    )
                },
                seen,
                status(
                    "demo-status-mara-2",
                    mara,
                    Some("Mara Okafor"),
                    25,
                    Content::text("The tide comes in at six, bring a coat"),
                ),
                status(
                    "demo-status-priya",
                    priya,
                    Some("Priya Nair"),
                    12,
                    picture(Some("Sunset over the harbour"), sunset),
                ),
                failed,
                status(
                    "demo-status-clip",
                    "15550100014@s.whatsapp.net",
                    Some("Tomás Ruiz"),
                    40,
                    Content::Video {
                        caption: Some("Liftoff, seen from the causeway".into()),
                        media: video_media,
                        seconds: Some(12),
                        gif: false,
                        note: false,
                    },
                ),
            ]);
        } else if account == "2" {
            posts.push(status(
                "demo-status-work",
                "15550100021@s.whatsapp.net",
                Some("Design lead"),
                50,
                Content::text("Review moved to Thursday"),
            ));
        }
        Self {
            posts,
            dir,
            posted: 0,
        }
    }

    fn feed(&self) -> Event {
        Event::Statuses(self.posts.iter().rev().cloned().collect())
    }

    fn post(&mut self, me: &str, now: i64, content: Content, background: Option<u32>) {
        self.posted += 1;
        // One poster for all our own posts, as the worker files them.
        let sender = self
            .posts
            .iter()
            .find(|post| post.from_me)
            .map_or_else(|| me.to_owned(), |post| post.sender.clone());
        self.posts.push(StatusUpdate {
            id: format!("demo-status-ours-{}", self.posted),
            sender,
            sender_name: None,
            timestamp: now,
            from_me: true,
            content,
            background,
            viewed: true,
            download_failed: false,
        });
    }

    /// Answers a status command; `None` when `command` is not one.
    pub fn command(&mut self, command: &Command, me: &str, now: i64) -> Option<Vec<Event>> {
        match command {
            Command::LoadStatuses => Some(vec![self.feed()]),
            Command::SendStatusText {
                attempt,
                text,
                background,
            } => {
                self.post(me, now, Content::text(text.clone()), Some(*background));
                Some(vec![Event::StatusPosted { attempt: *attempt }, self.feed()])
            }
            Command::SendStatusImage {
                attempt,
                path,
                caption,
            } => {
                let mut media = crate::showcase::media("image/png", 0, None, None);
                media.path = Some(path.clone());
                self.post(
                    me,
                    now,
                    Content::Image {
                        caption: caption.clone(),
                        media,
                        motion: None,
                    },
                    None,
                );
                Some(vec![Event::StatusPosted { attempt: *attempt }, self.feed()])
            }
            Command::PickStatusImage { token } => {
                let path = crate::demo::demo_art(&self.dir, "status-picked.png", 9, 360);
                Some(vec![Event::StatusImagePicked {
                    token: *token,
                    path,
                }])
            }
            Command::MarkStatusViewed { id, .. } => {
                if let Some(post) = self.posts.iter_mut().find(|post| post.id == *id) {
                    post.viewed = true;
                }
                Some(vec![self.feed()])
            }
            Command::FetchStatusMedia { id } => {
                let dir = self.dir.clone();
                if let Some(post) = self.posts.iter_mut().find(|post| post.id == *id) {
                    post.download_failed = false;
                    match &mut post.content {
                        Content::Image { media, .. } => {
                            media.path = crate::demo::demo_art(&dir, &format!("{id}.png"), 5, 480);
                        }
                        Content::Video { media, .. } => {
                            let path = dir.join(format!("{id}.mp4"));
                            let _ = std::fs::create_dir_all(&dir);
                            media.path = std::fs::write(&path, crate::showcase::SAMPLE_VIDEO)
                                .ok()
                                .map(|()| path);
                        }
                        _ => {}
                    }
                }
                Some(vec![self.feed()])
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feed(statuses: &mut DemoStatuses) -> Vec<StatusUpdate> {
        match statuses.command(&Command::LoadStatuses, "me@s.whatsapp.net", 0) {
            Some(events) => match events.into_iter().next() {
                Some(Event::Statuses(posts)) => posts,
                _ => panic!("the feed comes"),
            },
            None => panic!("LoadStatuses is answered"),
        }
    }

    fn demo() -> DemoStatuses {
        let dir = std::env::temp_dir().join("chirpy-demo-test-statuses");
        DemoStatuses::new("1", chirpy_core::util::now(), dir)
    }

    #[test]
    fn a_posted_text_status_joins_our_own_run_and_is_answered() {
        let mut statuses = demo();
        let before = feed(&mut statuses).len();
        let events = statuses
            .command(
                &Command::SendStatusText {
                    attempt: 4,
                    text: "Hello".into(),
                    background: BACKGROUNDS[2],
                },
                "me@s.whatsapp.net",
                chirpy_core::util::now(),
            )
            .unwrap();
        assert!(matches!(events[0], Event::StatusPosted { attempt: 4 }));
        let after = feed(&mut statuses);
        assert_eq!(after.len(), before + 1);
        assert!(after[0].from_me && after[0].background == Some(BACKGROUNDS[2]));
    }

    #[test]
    fn viewing_and_fetching_change_the_post() {
        let mut statuses = demo();
        statuses.command(
            &Command::MarkStatusViewed {
                id: "demo-status-mara-2".into(),
                sender: "15550100011@s.whatsapp.net".into(),
                receipts: true,
            },
            "me@s.whatsapp.net",
            0,
        );
        statuses.command(
            &Command::FetchStatusMedia {
                id: "demo-status-dad".into(),
            },
            "me@s.whatsapp.net",
            0,
        );
        let posts = feed(&mut statuses);
        let viewed = |id: &str| posts.iter().find(|post| post.id == id).unwrap();
        assert!(viewed("demo-status-mara-2").viewed);
        let dad = viewed("demo-status-dad");
        assert!(!dad.download_failed);
        assert!(matches!(&dad.content, Content::Image { media, .. } if media.path.is_some()));
    }
}
