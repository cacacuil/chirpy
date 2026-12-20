//! The opt-in update check.
//!
//! Off by default (Settings, Updates). When on, Chirpy asks GitHub once a day
//! for a newer release, sending only its own version, and says so; the person
//! chooses to download it and then to restart, so nothing installs by itself.
//! The download is verified against the publisher key (`chirpy_core::updates`),
//! and a copy that cannot update itself (a package manager or Flatpak owns it)
//! only offers the release notes.

use std::time::{Duration, Instant};

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, ClickEvent, Context, FontWeight, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, Window, div,
};
use gpui_component::{h_flex, v_flex};
use gpui_kit_assets::IconName;

use chirpy_core::i18n;
use chirpy_core::updates::{
    Answer, CHECK_INTERVAL, DownloadState, Installation, Release, Source, Task, Tasks,
};

use crate::scale::px;
use crate::shell::Shell;
use crate::theme::{Tokens, size};
use crate::widgets::{Look, button, icon_of, translated};

/// How often the clock is looked at to see whether a check is due.
const TICK: Duration = Duration::from_secs(60);

/// What the updater knows.
pub(crate) struct Updates {
    tasks: Tasks,
    /// The newer release found.
    release: Option<Release>,
    /// Whether this copy can update itself, once asked.
    support: Option<Result<Installation, String>>,
    inspecting: bool,
    /// The person asked to download, waiting for `support`.
    wanted: bool,
    download: DownloadState,
    last_check: Option<Instant>,
}

impl Updates {
    pub(crate) fn new(waker: chirpy_core::Waker) -> Self {
        Self {
            tasks: Tasks::new(waker),
            release: None,
            support: None,
            inspecting: false,
            wanted: false,
            download: DownloadState::Idle,
            last_check: None,
        }
    }
}

impl Shell {
    /// Looks at the clock every [`TICK`], to check when one is due.
    pub(crate) fn watch_updates(window: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(TICK).await;
                if this
                    .update(cx, |shell, cx| shell.follow_updates(cx))
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
    }

    /// Takes what the updater answered, and asks for a check when one is
    /// due. Never asks while the setting is off.
    pub(crate) fn follow_updates(&mut self, cx: &mut Context<Self>) {
        // The demo's numbers are made up and it never goes to the network: a
        // pretend release stands in, which this copy cannot install.
        if self.demo {
            if self.prefs.check_for_updates && self.updates.release.is_none() {
                self.updates.release = Some(Release {
                    version: "9.9.9".into(),
                    url: "https://github.com/cacacuil/chirpy/releases".into(),
                    published_at: None,
                });
                // Like the library's own reasons, this one is not translated.
                self.updates.support = Some(Err(
                    "This copy is updated by its package manager.".to_owned()
                ));
                cx.notify();
            }
            return;
        }
        let answers = self.updates.tasks.poll();
        let changed = !answers.is_empty();
        for answer in answers {
            self.update_answered(answer, cx);
        }
        if self.prefs.check_for_updates
            && self
                .updates
                .last_check
                .is_none_or(|at| at.elapsed() >= CHECK_INTERVAL)
        {
            self.updates.last_check = Some(Instant::now());
            self.updates.tasks.run(Task::Check);
        }
        if changed {
            cx.notify();
        }
    }

    fn update_answered(&mut self, answer: Answer, cx: &mut Context<Self>) {
        let updates = &mut self.updates;
        match answer {
            Answer::Available { version, url } => {
                if !self.prefs.check_for_updates {
                    return;
                }
                let found = Release {
                    version,
                    url,
                    published_at: None,
                };
                if updates.release.as_ref() != Some(&found) {
                    let text = i18n::fill(
                        &translated(self.locale, "Chirpy {version} is available"),
                        &[("version", &found.version)],
                    );
                    self.toast(text, cx);
                }
                self.updates.release = Some(found);
            }
            Answer::Support(result) => {
                updates.support = Some(result);
                updates.inspecting = false;
                if updates.wanted {
                    self.start_download();
                }
            }
            Answer::Progress { received, total } => {
                updates.download = DownloadState::Downloading { received, total };
            }
            Answer::Downloaded(result) => {
                updates.download = match result {
                    Ok(prepared) => DownloadState::Ready(prepared),
                    Err(error) => DownloadState::Failed(error),
                };
            }
            Answer::Installing(result) => match result {
                // The helper replaces this copy once it has quit.
                Ok(()) => cx.quit(),
                Err(error) => updates.download = DownloadState::Failed(error),
            },
        }
    }

    /// Turns the check on or off. Off forgets what was found.
    pub(crate) fn set_check_for_updates(&mut self, on: bool, cx: &mut Context<Self>) {
        self.prefs.check_for_updates = on;
        self.save_prefs();
        if on {
            self.follow_updates(cx);
        } else if matches!(
            self.updates.download,
            DownloadState::Idle | DownloadState::Failed(_)
        ) {
            self.updates.release = None;
            self.updates.wanted = false;
            self.updates.download = DownloadState::Idle;
        }
        cx.notify();
    }

    /// The person chose to download the release found.
    fn download_update(&mut self, cx: &mut Context<Self>) {
        let updates = &mut self.updates;
        updates.wanted = true;
        if updates.support.is_none() {
            if !updates.inspecting {
                updates.inspecting = true;
                updates.tasks.run(Task::Inspect);
            }
        } else {
            self.start_download();
        }
        cx.notify();
    }

    fn start_download(&mut self) {
        let updates = &mut self.updates;
        if !matches!(
            updates.download,
            DownloadState::Idle | DownloadState::Failed(_)
        ) || !matches!(updates.support, Some(Ok(_)))
        {
            return;
        }
        if let Some(release) = updates.release.clone() {
            updates.download = DownloadState::Downloading {
                received: 0,
                total: 0,
            };
            updates.tasks.run(Task::Download {
                release,
                source: Source::github(),
            });
        }
    }

    /// The person chose to restart into the downloaded update.
    fn install_update(&mut self, cx: &mut Context<Self>) {
        let updates = &mut self.updates;
        if !matches!(updates.download, DownloadState::Ready(_)) {
            return;
        }
        if let DownloadState::Ready(prepared) =
            std::mem::replace(&mut updates.download, DownloadState::Installing)
        {
            updates.tasks.run(Task::Install {
                prepared,
                arguments: relaunch_arguments(self.verbose),
            });
        }
        cx.notify();
    }

    /// The update found, what it needs of the person and its button, or
    /// nothing while the check is off or no newer release is known.
    pub(crate) fn update_panel(
        &self,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let release = self
            .updates
            .release
            .as_ref()
            .filter(|_| self.prefs.check_for_updates)?;
        let locale = self.locale;
        let title = i18n::fill(
            &translated(locale, "Chirpy {version} is available"),
            &[("version", &release.version)],
        );
        let unsupported = match &self.updates.support {
            Some(Err(reason)) => Some(reason.clone()),
            _ => None,
        };
        let (note, action): (Option<String>, Option<AnyElement>) = match &self.updates.download {
            DownloadState::Downloading { received, total } => (
                Some(if *total > 0 {
                    i18n::fill(
                        &translated(locale, "{received} of {total} MB"),
                        &[
                            ("received", &format!("{:.1}", *received as f64 / 1e6)),
                            ("total", &format!("{:.1}", *total as f64 / 1e6)),
                        ],
                    )
                } else {
                    translated(locale, "Downloading update…").to_string()
                }),
                None,
            ),
            DownloadState::Ready(_) => (
                Some(
                    translated(
                        locale,
                        "Finish any unsent messages or recordings before restarting. Chirpy will briefly disconnect, then reconnect automatically.",
                    )
                    .to_string(),
                ),
                Some(
                    button(
                        "update-install",
                        translated(locale, "Restart to update"),
                        Look::Primary,
                        tokens,
                    )
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.install_update(cx)))
                    .into_any_element(),
                ),
            ),
            DownloadState::Installing => {
                (Some(translated(locale, "Preparing to restart…").to_string()), None)
            }
            DownloadState::Failed(error) => (
                Some(error.clone()),
                Some(self.download_button(translated(locale, "Try again"), tokens, cx)),
            ),
            _ => match unsupported {
                Some(reason) => (Some(reason), None),
                None if self.updates.wanted => {
                    (Some(translated(locale, "Downloading update…").to_string()), None)
                }
                None => (None, Some(self.download_button(translated(locale, "Download update"), tokens, cx))),
            },
        };
        let url = release.url.clone();
        // Only the project's own release page is opened from here.
        let notes = url.starts_with("https://github.com/").then(|| {
            button(
                "update-notes",
                translated(locale, "Release notes"),
                Look::Plain,
                tokens,
            )
            .on_click(move |_: &ClickEvent, _, cx| cx.open_url(&url))
        });
        Some(
            v_flex()
                .gap(px(6.))
                .p(px(10.))
                .rounded(size::radius())
                .border_1()
                .border_color(tokens.accent)
                .text_size(size::meta())
                .child(
                    h_flex()
                        .gap(px(8.))
                        .items_start()
                        .child(icon_of(IconName::Download, tokens.accent))
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
                                .when_some(note, |column, note| {
                                    column.child(
                                        div().text_color(tokens.muted_foreground).child(note),
                                    )
                                }),
                        ),
                )
                .child(h_flex().gap(px(8.)).children(action).children(notes))
                .into_any_element(),
        )
    }

    fn download_button(
        &self,
        label: SharedString,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        button("update-download", label, Look::Primary, tokens)
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.download_update(cx)))
            .into_any_element()
    }
}

/// What the updated copy is started with: what this one was asked for that
/// still applies after a restart.
fn relaunch_arguments(verbose: bool) -> Vec<String> {
    verbose
        .then(|| "--verbose".to_owned())
        .into_iter()
        .collect()
}
