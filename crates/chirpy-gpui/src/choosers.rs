//! The core's file choosers, shown by the window.
//!
//! The core asks for a file or a folder from a blocking thread
//! (`chirpy_core::dialogs`); the system's chooser belongs to the window's
//! thread. [`channel`] joins the two: [`Host`] is what the core holds, and
//! [`Answers::serve`] shows each request through GPUI, one at a time, and
//! hands the paths back.
//!
//! GPUI's choosers take no title and no file types, so those parts of a
//! request are not shown; the core checks what it is given.

use std::path::PathBuf;
use std::sync::mpsc;

use chirpy_core::dialogs::{Choose, FileRequest, Pick};
use gpui::{App, PathPromptOptions};

type Ask = (FileRequest, mpsc::SyncSender<Vec<PathBuf>>);

/// The core's side: asks the window and waits for the answer.
pub struct Host(async_channel::Sender<Ask>);

/// The window's side: shows what the core asks for.
pub struct Answers(async_channel::Receiver<Ask>);

/// A host for the core and the window's side that answers it.
pub fn channel() -> (Host, Answers) {
    let (asks, answers) = async_channel::unbounded();
    (Host(asks), Answers(answers))
}

impl Choose for Host {
    fn choose(&self, request: FileRequest) -> Vec<PathBuf> {
        let (reply, answer) = mpsc::sync_channel(1);
        if self.0.send_blocking((request, reply)).is_err() {
            return Vec::new();
        }
        // A window that closes drops the reply, which reads as a cancel.
        answer.recv().unwrap_or_default()
    }
}

impl Answers {
    /// Shows every request from now on, until the app stops.
    pub fn serve(self, cx: &mut App) {
        cx.spawn(async move |cx| {
            while let Ok((request, reply)) = self.0.recv().await {
                let picked = match request.pick {
                    Pick::Save => {
                        let directory = request
                            .directory
                            .clone()
                            .or_else(std::env::home_dir)
                            .unwrap_or_default();
                        let asked = cx.update(|cx| {
                            cx.prompt_for_new_path(&directory, request.file_name.as_deref())
                        });
                        match asked.await {
                            Ok(Ok(Some(path))) => vec![path],
                            Ok(Err(error)) => {
                                log::warn!("the save chooser failed: {error:#}");
                                Vec::new()
                            }
                            _ => Vec::new(),
                        }
                    }
                    pick => {
                        let asked = cx.update(|cx| cx.prompt_for_paths(options(pick)));
                        match asked.await {
                            Ok(Ok(Some(paths))) => kept(pick, paths),
                            Ok(Err(error)) => {
                                log::warn!("the file chooser failed: {error:#}");
                                Vec::new()
                            }
                            _ => Vec::new(),
                        }
                    }
                };
                reply.send(picked).ok();
            }
        })
        .detach();
    }
}

/// What GPUI's open chooser offers for `pick`.
fn options(pick: Pick) -> PathPromptOptions {
    PathPromptOptions {
        files: pick != Pick::Folder,
        directories: pick == Pick::Folder,
        multiple: pick == Pick::Files,
        prompt: None,
    }
}

/// At most one path, unless several were asked for.
fn kept(pick: Pick, mut paths: Vec<PathBuf>) -> Vec<PathBuf> {
    if pick != Pick::Files {
        paths.truncate(1);
    }
    paths
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(pick: Pick) -> FileRequest {
        FileRequest {
            pick,
            title: String::new(),
            filters: Vec::new(),
            file_name: None,
            directory: None,
        }
    }

    #[test]
    fn each_pick_opens_the_matching_chooser() {
        let folder = options(Pick::Folder);
        assert!(folder.directories && !folder.files && !folder.multiple);
        let file = options(Pick::File);
        assert!(file.files && !file.directories && !file.multiple);
        assert!(options(Pick::Files).multiple);
    }

    #[test]
    fn one_path_unless_several_were_asked_for() {
        let two = vec![PathBuf::from("/a"), PathBuf::from("/b")];
        assert_eq!(kept(Pick::File, two.clone()), vec![PathBuf::from("/a")]);
        assert_eq!(kept(Pick::Files, two.clone()), two);
    }

    #[test]
    fn a_window_that_is_gone_answers_nothing_instead_of_waiting() {
        let (host, answers) = channel();
        drop(answers);
        assert!(host.choose(request(Pick::Folder)).is_empty());
    }

    #[test]
    fn the_window_answers_the_core() {
        let (host, answers) = channel();
        let window = std::thread::spawn(move || {
            let (asked, reply) = answers.0.recv_blocking().unwrap();
            assert_eq!(asked.pick, Pick::Folder);
            reply.send(vec![PathBuf::from("/picked")]).unwrap();
        });
        assert_eq!(
            host.choose(request(Pick::Folder)),
            vec![PathBuf::from("/picked")]
        );
        window.join().unwrap();
    }
}
