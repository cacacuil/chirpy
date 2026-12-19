//! Links one account and reports the link's state: a development aid for the
//! core without a window.
//!
//! ```sh
//! cargo run -p chirpy-core --example link_status -- <empty folder>
//! ```
//!
//! Everything (session, archive, cache) lives under the folder given, never
//! in Chirpy's own data folders, so link a burner number only and delete the
//! folder afterwards. The example draws the pairing QR for scanning and
//! prints nothing but the link's state: no message, contact, number or key
//! ever reaches the terminal, and it sends nothing. The archive's key lives
//! in the system keyring, so a machine without one stops at "failed".

use std::path::PathBuf;
use std::sync::mpsc;

use chirpy_core::backend::LinkStatus;
use chirpy_core::i18n::Locale;
use chirpy_core::model::AccountId;
use chirpy_core::{AppDirs, Backend, Dialogs, Event, Waker};
use qrcode::QrCode;
use qrcode::render::unicode::Dense1x2;

fn main() {
    let Some(root) = std::env::args_os().nth(1).map(PathBuf::from) else {
        eprintln!("usage: link_status <empty folder for a burner account>");
        std::process::exit(2);
    };
    let (tx, rx) = mpsc::channel::<()>();
    let waker = Waker::new(move || {
        let _ = tx.send(());
    });
    let dirs = AppDirs::under(&root).account(&AccountId::first());
    let mut backend = Backend::spawn(dirs, Locale::English, waker, Dialogs::default());
    // The runtime waits for this permit before it opens anything; a window
    // gives it after its first frame, and there is no window here.
    if let Some(permit) = backend.take_startup() {
        let _ = permit.send(());
    }
    let mut shown: Option<String> = None;
    while rx.recv().is_ok() {
        for event in backend.poll() {
            let Event::Link(status) = event else {
                // Every other event may carry chats or contacts: never shown.
                continue;
            };
            if let LinkStatus::Unlinked { qr: Some(qr), .. } = &status
                && shown.as_ref() != Some(qr)
            {
                draw(qr);
                shown = Some(qr.clone());
            }
            println!("link: {}", status.log_label());
            if matches!(status, LinkStatus::LoggedOut | LinkStatus::Failed(_)) {
                backend.shutdown();
                return;
            }
        }
    }
}

/// Draws the QR for the phone's camera. The payload itself is never printed.
fn draw(payload: &str) {
    match QrCode::new(payload.as_bytes()) {
        Ok(code) => println!(
            "Scan with WhatsApp > Linked devices > Link a device:\n{}",
            code.render::<Dense1x2>().quiet_zone(true).build()
        ),
        Err(_) => println!("link: the pairing code could not be drawn"),
    }
}
