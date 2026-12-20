//! What Chirpy owes the system outside its window: the machine's sleep and
//! wake, the login item, other apps' music while Chirpy needs quiet, the
//! macOS application menu, and where the window was left.

use gpui::{Context, Window};

use chirpy_core::i18n::{self, Locale};

use crate::prefs::SavedWindow;
use crate::shell::Shell;
use crate::widgets::translated;

/// The system's side of a running Chirpy. A demo has an idle one: it reads
/// nothing from the machine and changes nothing on it.
pub(crate) struct System {
    /// Sleep and wake as the system reports them.
    power: fastframe_power::Power,
    /// The read or change of the login item running on its thread.
    login: crate::autostart::LoginItem,
    /// Whether Chirpy starts at login, where this installation can; `None`
    /// until read, and where it cannot.
    pub(crate) start_at_login: Option<bool>,
    /// Other apps' media, paused while Chirpy plays or records.
    media: Option<chirpy_core::media_pause::Hold>,
    /// The window as last seen, for the next start.
    window: Option<SavedWindow>,
    /// A real run: a demo holds no media and remembers no window.
    live: bool,
    /// After an update: whether the new copy's receipt was acknowledged,
    /// which the accounts wait for before they start.
    receipt: Option<std::sync::mpsc::Receiver<bool>>,
}

impl Default for System {
    fn default() -> Self {
        Self {
            power: fastframe_power::Power::fixed(Default::default()),
            login: Default::default(),
            start_at_login: None,
            media: None,
            window: None,
            live: false,
            receipt: None,
        }
    }
}

/// The macOS application menu. Other platforms have none: the window's own
/// controls and the tray carry these.
pub(crate) fn set_menus(locale: Locale, cx: &mut gpui::App) {
    use gpui::{Menu, MenuItem, SystemMenuType};
    cx.set_menus([Menu::new("Chirpy").items([
        MenuItem::action(
            translated(locale, "Settings").to_string(),
            crate::shell::OpenSettings,
        ),
        MenuItem::action(
            translated(locale, "Lock Chirpy").to_string(),
            crate::shell::LockApp,
        ),
        MenuItem::separator(),
        MenuItem::os_submenu("Services", SystemMenuType::Services),
        MenuItem::separator(),
        MenuItem::action(translated(locale, "Quit").to_string(), crate::shell::Quit),
    ])]);
}

/// Whether Chirpy needs other apps quiet: a voice message recording or
/// playing, a call, or a video playing with its sound on.
fn wants_quiet(setting: bool, recording: bool, call: bool, voice: bool, video: bool) -> bool {
    setting && (recording || call || voice || video)
}

impl Shell {
    /// Starts following the system in a real run: sleep and wake, the login
    /// item as the platform has it, and the window's place.
    pub(crate) fn start_outside(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let waker = self.waker.clone();
        self.system.power = fastframe_power::Power::spawn(move || waker.wake());
        let waker = self.waker.clone();
        self.system.login.read(move || waker.wake());
        self.system.live = true;
        self.system.window = Some(SavedWindow::of(window.window_bounds()));
        cx.observe_window_bounds(window, |this, window, _| {
            this.system.window = Some(SavedWindow::of(window.window_bounds()));
        })
        .detach();
    }

    /// Starts the accounts once `acknowledge` has told the update helper
    /// that this copy is up. An update the helper is about to take back
    /// (the receipt could not be acknowledged) starts nothing.
    pub(crate) fn start_after(
        &mut self,
        acknowledge: impl FnOnce() -> Result<(), String> + Send + 'static,
    ) {
        let (sender, receiver) = std::sync::mpsc::channel();
        let waker = self.waker.clone();
        self.system.receipt = Some(receiver);
        std::thread::spawn(move || {
            let acknowledged = acknowledge()
                .inspect_err(|error| log::warn!("could not acknowledge the update: {error}"))
                .is_ok();
            let _ = sender.send(acknowledged);
            waker.wake();
        });
    }

    /// Lets the accounts start once the update's receipt is acknowledged.
    fn follow_receipt(&mut self, cx: &mut Context<Self>) {
        let Some(receipt) = &self.system.receipt else {
            return;
        };
        match receipt.try_recv() {
            Ok(true) => {
                self.system.receipt = None;
                self.manager.start();
                self.pump(cx);
            }
            Ok(false) | Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.system.receipt = None;
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
        }
    }

    /// Answers what the system reported since the last wake of the window.
    pub(crate) fn follow_system(&mut self, cx: &mut Context<Self>) {
        self.follow_receipt(cx);
        self.follow_power();
        self.follow_login_item(cx);
        self.hold_media();
    }

    /// Sleep and wake. Every number reconnects its link after a wake (Linux
    /// and Windows report it; macOS does not, so there the worker's link
    /// watch notices the sleep on its own). Before the machine sleeps or the
    /// session ends the window's place is saved; every other preference and
    /// the roster are written the moment they change.
    fn follow_power(&mut self) {
        for event in self.system.power.events() {
            match event {
                fastframe_power::Event::Suspending(ack)
                | fastframe_power::Event::EndingSession(ack) => {
                    self.save_window();
                    ack.done();
                }
                fastframe_power::Event::Resumed => self.manager.resumed(),
                _ => {}
            }
        }
    }

    /// Remembers where the window is, for the next start.
    pub(crate) fn save_window(&mut self) {
        if !self.system.live || self.system.window.is_none() {
            return;
        }
        if self.prefs.window != self.system.window {
            self.prefs.window = self.system.window;
            self.save_prefs();
        }
    }

    /// Collects a finished read or change of the login item.
    fn follow_login_item(&mut self, cx: &mut Context<Self>) {
        let Some(outcome) = self.system.login.poll() else {
            return;
        };
        match outcome.state {
            Ok(state) => {
                self.system.start_at_login = crate::autostart::switch(state);
                if outcome.changed && matches!(state, fastframe_autostart::State::NeedsApproval(_))
                {
                    let text = i18n::gettext(
                        self.locale,
                        "Allow Chirpy in System Settings, under Login Items.",
                    );
                    self.toast(text.into_owned(), cx);
                }
            }
            Err(error) => {
                if outcome.changed {
                    let text = i18n::fill(
                        &i18n::gettext(self.locale, "Could not change the login item: {error}"),
                        &[("error", &error)],
                    );
                    self.toast(text, cx);
                }
            }
        }
        cx.notify();
    }

    /// Starts Chirpy at login, hidden, or not at all. The switch moves once
    /// the platform has answered.
    pub(crate) fn set_start_at_login(&mut self, on: bool) {
        let waker = self.waker.clone();
        self.system.login.set(on, move || waker.wake());
    }

    /// Pauses other apps' music while Chirpy records or plays, as the
    /// setting allows, and resumes it once nothing needs quiet.
    pub(crate) fn hold_media(&mut self) {
        let wanted = self.system.live
            && wants_quiet(
                self.prefs.pause_other_media,
                self.recording.is_some(),
                self.calls.screen.live(),
                self.player.is_playing(),
                self.video.player.is_active() && !self.video.player.muted(),
            );
        if wanted != self.system.media.is_some() {
            self.system.media = wanted.then(chirpy_core::media_pause::hold);
        }
    }

    /// Lets music resume before the process ends.
    pub(crate) fn release_media(&mut self) {
        if self.system.media.take().is_some() {
            chirpy_core::media_pause::settle(std::time::Duration::from_secs(2));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quiet_is_wanted_only_while_something_plays_or_records_and_the_setting_allows() {
        assert!(!wants_quiet(true, false, false, false, false));
        assert!(wants_quiet(true, true, false, false, false));
        assert!(wants_quiet(true, false, true, false, false));
        assert!(wants_quiet(true, false, false, true, false));
        assert!(wants_quiet(true, false, false, false, true));
        assert!(!wants_quiet(false, true, true, true, true));
    }
}
