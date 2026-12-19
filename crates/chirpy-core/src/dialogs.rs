//! File choosers, opened by the host for the core.
//!
//! Picking a picture to send or a folder to save into starts in the core (a
//! command asks for it, and the answer goes on with the work), but the
//! window belongs to the interface. The core describes the chooser in a
//! [`FileRequest`] and the host's [`Choose`] shows it, on whichever thread the
//! toolkit needs. The core always asks from a blocking task, never from its
//! runtime's own threads, so a host may block until the person answers.

use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;

/// What a chooser picks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    /// One existing file.
    File,
    /// Any number of existing files.
    Files,
    /// One folder.
    Folder,
    /// Where to save a new file.
    Save,
}

/// A file type a chooser offers: its name and the extensions it covers,
/// without dots.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Filter {
    /// The name shown beside the type.
    pub name: String,
    /// Extensions such as `jpg`, without the dot.
    pub extensions: Vec<String>,
}

/// A chooser to show.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileRequest {
    /// What to pick.
    pub pick: Pick,
    /// The chooser's title, already in the person's language.
    pub title: String,
    /// The types offered; empty offers every file.
    pub filters: Vec<Filter>,
    /// The suggested name, when saving.
    pub file_name: Option<String>,
    /// The folder to start in.
    pub directory: Option<PathBuf>,
}

/// Shows choosers for the core. Implemented by the host.
pub trait Choose: Send + Sync {
    /// Shows `request` and returns what the person picked: nothing when they
    /// cancel, at most one path unless [`Pick::Files`] was asked for.
    fn choose(&self, request: FileRequest) -> Vec<PathBuf>;
}

/// A cheap, cloneable handle to the host's [`Choose`]. The default picks
/// nothing, for tests and hosts without a window.
#[derive(Clone, Default)]
pub struct Dialogs(Option<Arc<dyn Choose>>);

impl Dialogs {
    /// Shows choosers through `host` from now on.
    pub fn new(host: impl Choose + 'static) -> Self {
        Self(Some(Arc::new(host)))
    }

    /// Starts describing a chooser that picks `pick`.
    pub fn request(&self, pick: Pick) -> Request<'_> {
        Request {
            dialogs: self,
            request: FileRequest {
                pick,
                title: String::new(),
                filters: Vec::new(),
                file_name: None,
                directory: None,
            },
        }
    }

    fn choose(&self, request: FileRequest) -> Vec<PathBuf> {
        self.0
            .as_ref()
            .map(|host| host.choose(request))
            .unwrap_or_default()
    }
}

impl fmt::Debug for Dialogs {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Dialogs")
            .field("attached", &self.0.is_some())
            .finish()
    }
}

/// A chooser being described; show it with [`Request::paths`] or
/// [`Request::path`].
#[derive(Debug)]
pub struct Request<'a> {
    dialogs: &'a Dialogs,
    request: FileRequest,
}

impl Request<'_> {
    /// Sets the title.
    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.request.title = title.into();
        self
    }

    /// Offers a type of file.
    pub fn filter(mut self, name: impl Into<String>, extensions: &[&str]) -> Self {
        self.request.filters.push(Filter {
            name: name.into(),
            extensions: extensions
                .iter()
                .map(|&extension| extension.into())
                .collect(),
        });
        self
    }

    /// Suggests a name to save under.
    pub fn file_name(mut self, name: impl Into<String>) -> Self {
        self.request.file_name = Some(name.into());
        self
    }

    /// Starts in `directory`.
    pub fn directory(mut self, directory: impl Into<PathBuf>) -> Self {
        self.request.directory = Some(directory.into());
        self
    }

    /// Shows the chooser and returns every path picked.
    pub fn paths(self) -> Vec<PathBuf> {
        self.dialogs.choose(self.request)
    }

    /// Shows the chooser and returns the path picked, if any.
    pub fn path(self) -> Option<PathBuf> {
        self.paths().into_iter().next()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    struct Answer(Mutex<Vec<FileRequest>>);

    impl Choose for Arc<Answer> {
        fn choose(&self, request: FileRequest) -> Vec<PathBuf> {
            self.0.lock().unwrap().push(request);
            vec![PathBuf::from("/picked/one.jpg")]
        }
    }

    #[test]
    fn the_host_sees_the_whole_request_and_answers_it() {
        let answer = Arc::new(Answer(Mutex::new(Vec::new())));
        let dialogs = Dialogs::new(answer.clone());
        let path = dialogs
            .request(Pick::Save)
            .title("Export chat")
            .filter("Text file", &["txt"])
            .file_name("Chat export.txt")
            .directory("/home")
            .path();
        assert_eq!(path, Some(PathBuf::from("/picked/one.jpg")));
        let asked = answer.0.lock().unwrap();
        assert_eq!(
            asked[0],
            FileRequest {
                pick: Pick::Save,
                title: "Export chat".into(),
                filters: vec![Filter {
                    name: "Text file".into(),
                    extensions: vec!["txt".into()],
                }],
                file_name: Some("Chat export.txt".into()),
                directory: Some(PathBuf::from("/home")),
            }
        );
    }

    #[test]
    fn without_a_host_nothing_is_picked() {
        assert_eq!(
            Dialogs::default().request(Pick::Files).paths(),
            Vec::<PathBuf>::new()
        );
    }
}
