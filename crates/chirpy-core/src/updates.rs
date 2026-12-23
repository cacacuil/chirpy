//! Self-update from GitHub releases, through ff-update.
//!
//! The crate checks for a newer release, refuses package-managed copies,
//! downloads and verifies the update against the publisher signature, and
//! hands it to a helper that installs it and rolls back if it does not start.
//! Update checks are opt-in (off by default). The publisher keys in
//! `assets/update-public-key*.hex` are Chirpy's own since 0.1.0-beta.9
//! (packaging/UPDATE_SIGNING.md): a copy older than that carries upstream's
//! key, verifies no Chirpy release, and is replaced by hand once.

use std::sync::mpsc;

pub use ff_update::{
    CHECK_INTERVAL, DownloadState, Installation, Kind, Prepared, Release, Source, Unsupported,
    Updater, intercept,
};
use ff_update::{MacConfig, Prereleases, ReqwestTransport, UpdateConfig};

/// Chirpy's releases.
pub const CONFIG: UpdateConfig = UpdateConfig {
    legacy_names: &[],
    macos: MacConfig {
        bundle_ids: &["io.github.cacacuil.chirpy"],
        executable_names: &[],
        legacy_bundle_names: &[],
    },
    publisher_key: Some(include_str!("../../../assets/update-public-key.hex")),
    // The next release key, backed up outside GitHub. Releases stay signed
    // with the current key until installs trust this one too.
    additional_publisher_keys: &[include_str!("../../../assets/update-public-key-next.hex")],
    // A beta hears of the next beta: GitHub's latest release, all a stable
    // build reads, is never a prerelease, so a beta would wait for 0.1.0.
    prereleases: Prereleases::WhenRunningPrerelease,
    ..UpdateConfig::new(
        "cacacuil/chirpy",
        "Chirpy",
        "chirpy",
        env!("CARGO_PKG_VERSION"),
    )
};

/// An updater on the proxy-aware reqwest client.
pub fn updater() -> anyhow::Result<Updater> {
    crate::proxy::https_ready();
    let mut builder = reqwest::blocking::Client::builder();
    if let Some(proxy) = crate::proxy::reqwest_proxy() {
        builder = builder.proxy(proxy);
    }
    Ok(Updater::new(CONFIG, ReqwestTransport::new(builder)?))
}

/// Work the updater does off the interface thread.
#[derive(Debug)]
pub enum Task {
    /// Asks GitHub whether a newer release exists.
    Check,
    /// Asks whether this copy can update itself.
    Inspect,
    /// Downloads and verifies `release`.
    Download {
        /// The release to fetch.
        release: Release,
        /// Where to fetch it from.
        source: Source,
    },
    /// Hands a downloaded update to the helper that installs it.
    Install {
        /// The verified download.
        prepared: Box<Prepared>,
        /// What the new copy is started with.
        arguments: Vec<String>,
    },
}

/// What a [`Task`] answers.
#[derive(Debug)]
pub enum Answer {
    /// A newer release than this build exists.
    Available {
        /// The release's version.
        version: String,
        /// Its release page.
        url: String,
    },
    /// Whether, and how, this copy can update itself.
    Support(Result<Installation, String>),
    /// How much of the download has arrived.
    Progress {
        /// Bytes received.
        received: u64,
        /// Bytes expected; 0 until known.
        total: u64,
    },
    /// The download's end: verified, or why not.
    Downloaded(Result<Box<Prepared>, String>),
    /// The helper took the update over (the app should quit), or why not.
    Installing(Result<(), String>),
}

/// Runs update tasks on threads of their own and queues their answers.
#[derive(Debug)]
pub struct Tasks {
    answers: (mpsc::Sender<Answer>, mpsc::Receiver<Answer>),
    waker: crate::Waker,
}

impl Tasks {
    /// An updater whose answers wake `waker`.
    pub fn new(waker: crate::Waker) -> Self {
        Self {
            answers: mpsc::channel(),
            waker,
        }
    }

    /// Starts `task`; its answers arrive through [`Tasks::poll`].
    pub fn run(&self, task: Task) {
        let answers = self.answers.0.clone();
        let waker = self.waker.clone();
        let spawned = std::thread::Builder::new()
            .name("chirpy-update".into())
            .spawn(move || {
                let send = |answer| {
                    let _ = answers.send(answer);
                    waker.wake();
                };
                perform(task, &send);
            });
        if let Err(error) = spawned {
            tracing::warn!("could not start the updater: {error}");
        }
    }

    /// The answers that arrived since the last poll.
    pub fn poll(&self) -> Vec<Answer> {
        self.answers.1.try_iter().collect()
    }
}

fn perform(task: Task, send: &dyn Fn(Answer)) {
    match task {
        Task::Check => match updater().and_then(|updater| updater.check()) {
            Ok(Some(release)) => send(Answer::Available {
                version: release.version,
                url: release.url,
            }),
            Ok(None) => tracing::debug!("this is the newest release"),
            Err(error) => tracing::debug!("could not check for a newer release: {error:#}"),
        },
        Task::Inspect => send(Answer::Support(
            updater()
                .map_err(|error| format!("{error:#}"))
                .and_then(|updater| updater.installation().map_err(|reason| reason.to_string())),
        )),
        Task::Download { release, source } => {
            let result = updater()
                .and_then(|updater| {
                    updater
                        .with_source(source)
                        .download(&release, |received, total| {
                            send(Answer::Progress { received, total });
                        })
                })
                .map(Box::new)
                .map_err(|error| format!("{error:#}"));
            send(Answer::Downloaded(result));
        }
        Task::Install {
            prepared,
            arguments,
        } => send(Answer::Installing(
            updater()
                .and_then(|updater| updater.handoff(*prepared, arguments))
                .map_err(|error| format!("{error:#}")),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn update_config_is_valid() {
        CONFIG.validate().unwrap();
        assert_eq!(CONFIG.current_version, env!("CARGO_PKG_VERSION"));
        assert_eq!(CONFIG.slug, "chirpy");
    }

    /// The keys built in are Chirpy's own: 32 bytes each, the current one
    /// and the next one apart, and neither the key of the app Chirpy was
    /// forked from, whose releases must never install here.
    #[test]
    fn the_publisher_keys_are_chirpys_own() {
        let upstream =
            include_str!("../../../vendor/ff-update/tests/fixtures/zapfast-public-key.hex").trim();
        let current = CONFIG.publisher_key.expect("a publisher key").trim();
        let next = CONFIG.additional_publisher_keys[0].trim();
        for key in [current, next] {
            assert_eq!(key.len(), 64);
            assert!(key.bytes().all(|byte| byte.is_ascii_hexdigit()));
            assert_ne!(key, upstream);
        }
        assert_ne!(current, next);
    }

    /// A beta is offered the next beta; a stable build never a prerelease
    /// (ff-update decides that from the running version).
    #[test]
    fn a_beta_is_offered_the_next_beta() {
        assert_eq!(CONFIG.prereleases, Prereleases::WhenRunningPrerelease);
    }

    #[test]
    fn the_updater_starts_on_github() {
        assert!(updater().unwrap().source().is_github());
    }
}
