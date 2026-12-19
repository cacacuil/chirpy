//! Web links clicked in the window, opened by a launcher that is reaped.

#[cfg(all(unix, not(target_os = "macos")))]
use crate::opener::{Attempt, first_success};

/// Opens the window's web links the way attachments and folders are opened.
///
/// eframe hands `ctx.open_url` to the `webbrowser` crate, which on Linux and
/// the BSDs starts the browser as a child of Chirpy and never waits for it,
/// so each clicked link left a defunct process behind until the app quit
/// (#446). This takes every `OpenUrl` out of the frame's output before eframe
/// sees it and queues it for [`Links`], which opens it with a launcher that is
/// reaped. Every link, from message bodies to egui's own `Hyperlink`, goes
/// through it. macOS and Windows open links through the system without a
/// child process, so they keep eframe's own handling.
#[cfg(all(unix, not(target_os = "macos")))]
pub struct DetachedLinks {
    waiting: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
}

#[cfg(all(unix, not(target_os = "macos")))]
impl egui::plugin::Plugin for DetachedLinks {
    fn debug_name(&self) -> &'static str {
        "chirpy-links"
    }

    fn output_hook(&mut self, _ctx: &egui::Context, output: &mut egui::FullOutput) {
        let mut waiting = self
            .waiting
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let before = waiting.len();
        output.platform_output.commands.retain(|command| {
            let egui::OutputCommand::OpenUrl(link) = command else {
                return true;
            };
            waiting.push(link.url.clone());
            false
        });
        if waiting.len() > before
            && let Some(root) = output.viewport_output.get_mut(&egui::ViewportId::ROOT)
        {
            // The next pass asks for the activation token.
            root.repaint_delay = std::time::Duration::ZERO;
        }
    }
}

/// Opens the links [`DetachedLinks`] queued, each with a fresh activation
/// token, so the compositor lets the browser take the focus (#1205).
///
/// On Wayland a browser that is already running is only brought forward by a
/// token from the window the click happened in, passed to the launcher in
/// `XDG_ACTIVATION_TOKEN` (and `DESKTOP_STARTUP_ID`, X11's name for it).
/// eframe asks for one and hands the answer back a frame or more later; a
/// link whose token does not come within [`Links::TOKEN_WAIT`] opens without.
/// The variables Chirpy itself was started with are never passed on: that
/// token was used up by its own window.
#[cfg(all(unix, not(target_os = "macos")))]
pub struct Links {
    waiting: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    asked: Option<std::time::Instant>,
    open: fn(Vec<String>, Option<String>),
}

#[cfg(all(unix, not(target_os = "macos")))]
impl Default for Links {
    fn default() -> Self {
        Self {
            waiting: Default::default(),
            asked: None,
            open: |links, token| {
                // A launcher can take a moment to say whether it worked.
                std::thread::spawn(move || {
                    for link in links {
                        open_link(&link, token.as_deref());
                    }
                });
            },
        }
    }
}

/// What [`Links::step`] wants done this pass.
#[cfg(all(unix, not(target_os = "macos")))]
#[derive(Debug, PartialEq)]
enum LinkStep {
    Idle,
    /// Ask the window for an activation token.
    Ask,
    /// Wait for the token this long at most.
    Wait(std::time::Duration),
    /// Open these links, with the token if one came.
    Open(Vec<String>, Option<String>),
}

#[cfg(all(unix, not(target_os = "macos")))]
impl Links {
    /// How long a link waits for its activation token. Compositors answer
    /// within a frame; one without the protocol never does.
    pub const TOKEN_WAIT: std::time::Duration = std::time::Duration::from_millis(500);

    /// The plugin that queues this window's links for these.
    pub fn plugin(&self) -> DetachedLinks {
        DetachedLinks {
            waiting: std::sync::Arc::clone(&self.waiting),
        }
    }

    /// Asks for a token for waiting links, and opens them once it came or
    /// the wait is over. Call it from `eframe::App::logic` every pass.
    pub fn drive(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        let token = frame.take_activation_token();
        match self.step(token, std::time::Instant::now()) {
            LinkStep::Idle => {}
            LinkStep::Ask => {
                frame.request_activation_token();
                ctx.request_repaint_after(Self::TOKEN_WAIT);
            }
            LinkStep::Wait(wait) => ctx.request_repaint_after(wait),
            LinkStep::Open(links, token) => (self.open)(links, token),
        }
    }

    fn step(&mut self, token: Option<String>, now: std::time::Instant) -> LinkStep {
        let mut waiting = self
            .waiting
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if waiting.is_empty() {
            // A token that came for nothing (or too late) is dropped.
            self.asked = None;
            return LinkStep::Idle;
        }
        let Some(asked) = self.asked else {
            self.asked = Some(now);
            return LinkStep::Ask;
        };
        let waited = now.saturating_duration_since(asked);
        if token.is_none() && waited < Self::TOKEN_WAIT {
            return LinkStep::Wait(Self::TOKEN_WAIT - waited);
        }
        if token.is_none() {
            log::debug!("no activation token came for a link; opening it without one");
        }
        self.asked = None;
        LinkStep::Open(std::mem::take(&mut *waiting), token)
    }
}

/// Opens a web link with the first launcher that works, handing it the
/// activation token, or none at all.
#[cfg(all(unix, not(target_os = "macos")))]
fn open_link(link: &str, token: Option<&str>) {
    let attempts: Vec<Attempt<'_>> = open::commands(link)
        .into_iter()
        .map(|mut command| -> Attempt<'_> {
            // Its own process group, as a detached launcher has, so a Ctrl+C
            // in the terminal Chirpy was started from leaves the browser.
            std::os::unix::process::CommandExt::process_group(&mut command, 0);
            for name in ["XDG_ACTIVATION_TOKEN", "DESKTOP_STARTUP_ID"] {
                match token {
                    Some(token) => command.env(name, token),
                    None => command.env_remove(name),
                };
            }
            let command = std::cell::RefCell::new(command);
            Box::new(move || crate::opener::linux::launch(&mut command.borrow_mut()))
        })
        .collect();
    // The address may come from a message, so it is not logged.
    if let Err(error) = first_success(&attempts) {
        log::warn!("could not open a link: {error}");
    }
}

#[cfg(test)]
mod tests {
    #[allow(unused_imports)]
    use super::*;

    #[cfg(all(unix, not(target_os = "macos")))]
    #[test]
    fn links_are_queued_for_a_token_instead_of_opened_by_eframe() {
        let links = Links::default();
        let ctx = egui::Context::default();
        ctx.add_plugin(links.plugin());
        let mut output = ctx.run_ui(Default::default(), |ui| {
            ui.ctx()
                .open_url(egui::OpenUrl::new_tab("https://example.invalid/a"));
            ui.ctx().copy_text("kept".into());
            ui.ctx()
                .open_url(egui::OpenUrl::same_tab("https://example.invalid/b"));
        });
        output.textures_delta.clear();
        assert_eq!(
            *links.waiting.lock().unwrap(),
            ["https://example.invalid/a", "https://example.invalid/b"]
        );
        // eframe sees no link to open itself; other commands pass through.
        assert!(matches!(
            output.platform_output.commands.as_slice(),
            [egui::OutputCommand::CopyText(text)] if text == "kept"
        ));
        assert_eq!(
            output.viewport_output[&egui::ViewportId::ROOT].repaint_delay,
            std::time::Duration::ZERO,
            "the next pass asks for the token at once"
        );
    }

    /// #1205: a link waits for a fresh activation token, and opens without
    /// one if none comes in time.
    #[cfg(all(unix, not(target_os = "macos")))]
    #[test]
    fn links_open_with_their_token_or_after_the_wait() {
        use std::time::{Duration, Instant};
        let mut links = Links::default();
        let start = Instant::now();
        assert_eq!(links.step(None, start), LinkStep::Idle);

        links
            .waiting
            .lock()
            .unwrap()
            .push("https://example.invalid/a".into());
        assert_eq!(links.step(None, start), LinkStep::Ask);
        let soon = start + Duration::from_millis(100);
        assert_eq!(
            links.step(None, soon),
            LinkStep::Wait(Duration::from_millis(400))
        );
        assert_eq!(
            links.step(Some("token-1".into()), soon),
            LinkStep::Open(
                vec!["https://example.invalid/a".into()],
                Some("token-1".into())
            )
        );
        assert_eq!(links.step(None, soon), LinkStep::Idle);

        links
            .waiting
            .lock()
            .unwrap()
            .push("https://example.invalid/b".into());
        assert_eq!(links.step(None, soon), LinkStep::Ask);
        assert_eq!(
            links.step(None, soon + Links::TOKEN_WAIT),
            LinkStep::Open(vec!["https://example.invalid/b".into()], None)
        );
        // A token arriving after its links were opened is not kept for
        // the next ones.
        assert_eq!(links.step(Some("late".into()), soon), LinkStep::Idle);
    }
}
