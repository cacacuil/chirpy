//! The desktop's own file choosers, shown for the core's requests.

use std::path::PathBuf;

use chirpy_core::dialogs::{Choose, Dialogs, FileRequest, Pick};

/// The system's choosers, through rfd (the XDG portal on Linux).
#[derive(Debug, Default)]
pub struct Native;

impl Choose for Native {
    fn choose(&self, request: FileRequest) -> Vec<PathBuf> {
        let mut dialog = rfd::FileDialog::new().set_title(&request.title);
        for filter in &request.filters {
            dialog = dialog.add_filter(&filter.name, &filter.extensions);
        }
        if let Some(name) = &request.file_name {
            dialog = dialog.set_file_name(name);
        }
        if let Some(directory) = &request.directory {
            dialog = dialog.set_directory(directory);
        }
        match request.pick {
            Pick::File => dialog.pick_file().into_iter().collect(),
            Pick::Files => dialog.pick_files().unwrap_or_default(),
            Pick::Folder => dialog.pick_folder().into_iter().collect(),
            Pick::Save => dialog.save_file().into_iter().collect(),
        }
    }
}

/// The handle every account's backend shows choosers through.
pub fn native() -> Dialogs {
    Dialogs::new(Native)
}
