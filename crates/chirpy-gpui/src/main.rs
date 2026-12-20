//! Chirpy's GPUI window.
//!
//! `chirpy-gpui` opens the linked accounts; `chirpy-gpui --demo` opens
//! made-up ones with no network (`--demo-long` gives one chat ten thousand
//! messages, `--demo-numbers N` only its first N numbers). `--startup-time`
//! prints how long the first frame took and quits, and `--frame-times`
//! prints the gaps between frames on quit, both for BENCHMARKS.md.

mod account_privacy;
mod animation;
mod avatars;
mod blocked;
mod bubble;
mod calls;
mod chat_admin;
mod chat_search;
mod communities;
mod compose;
mod conversation;
mod crop;
mod demo;
mod demo_calls;
mod demo_statuses;
mod forward;
mod group_info;
mod inbox;
mod instance;
mod invite;
mod label_settings;
mod link;
mod link_preview;
mod location;
mod lock;
mod locked;
mod markup;
mod media;
mod message_info;
mod motion;
mod new_group;
mod newchat;
mod notify;
mod number_settings;
mod palette;
mod picker;
mod pins;
mod poll_results;
mod prefs;
mod probe;
mod select;
mod settings;
mod shared_media;
mod shell;
mod showcase;
mod sounds;
mod states;
mod statuses;
mod stickers;
mod storage;
mod suggest;
mod theme;
mod themes;
mod tray;
mod updates;
mod video;
mod wallpaper;
mod widgets;

/// The identity the desktop entry, the macOS bundle and Windows share.
const APP_ID: &str = "io.github.cacacuil.chirpy";

use std::time::Instant;

use gpui::{App, AppContext as _, Bounds, TaskExt as _, WindowBounds, WindowOptions, px, size};
use gpui_component::{Root, TitleBar};

use chirpy_core::accounts::{AccountManager, BackendFactory, Roster};
use chirpy_core::{AppDirs, Waker};

use crate::shell::{ChannelWake, Clients};

fn main() {
    // First, before anything is read or touched: the update helper runs when
    // asked (`--apply-update`, then exits), and the arguments the helper
    // adds on relaunch are taken off the command line.
    let launch = chirpy_core::updates::intercept(&chirpy_core::updates::CONFIG);
    let started = Instant::now();
    let demo = std::env::args().any(|arg| arg == "--demo" || arg == "--demo-long");
    let measure = std::env::args().any(|arg| arg == "--startup-time");
    let long = std::env::args().any(|arg| arg == "--demo-long");
    // `--demo-numbers N` starts the demo with its first N numbers, to
    // measure memory per number (docs/BENCHMARKS.md).
    let numbers = std::env::args()
        .skip_while(|arg| arg != "--demo-numbers")
        .nth(1)
        .and_then(|count| count.parse().ok())
        .unwrap_or(3);
    let frame_times = std::env::args().any(|arg| arg == "--frame-times");

    let target = match launch_target(&launch.arguments) {
        Ok(target) => target,
        Err(argument) => {
            eprintln!("Chirpy cannot read a phone number or group invite link from {argument}");
            std::process::exit(2);
        }
    };
    let dirs = AppDirs::discover();
    let (wake_tx, wakes) = async_channel::unbounded();
    let waker = Waker::new(ChannelWake(wake_tx));
    let window_waker = waker.clone();
    // One Chirpy per person: a second launch hands over what it was asked
    // (to show the window, or to open a chat) and exits. Demos and the
    // start-up measurement run beside a real one.
    let instance = if demo || measure {
        None
    } else {
        let request = target.clone().unwrap_or(instance::Request::Show);
        match instance::acquire(&dirs.runtime, &request, &window_waker) {
            // Nothing is running to reload: palettes are read at start-up.
            Ok(guard) if request == instance::Request::ReloadThemes => {
                drop(guard);
                eprintln!("Chirpy is not running; it reads its themes when it starts");
                std::process::exit(1);
            }
            Ok(guard) => Some(guard),
            Err(message) => {
                eprintln!("{message}");
                return;
            }
        }
    };
    // The log a bug report attaches: a file for a real run (replaced by the
    // next one, so only after the instance check), stderr for a demo.
    if let Err(error) = dirs.ensure() {
        eprintln!("could not prepare Chirpy's folders: {error}");
        std::process::exit(1);
    }
    let logging = ff_log::Logging::new("chirpy", env!("CARGO_PKG_VERSION"))
        .filter(LOG_FILTER)
        .panic_log(dirs.panic_log())
        .redact(redact_protocol);
    let _ = if instance.is_some() {
        logging.file(dirs.log_file())
    } else {
        logging
    }
    .init();
    let requests = instance.as_ref().map(|guard| guard.requests.clone());
    let (clients, roster, saved) = if demo {
        let now = chirpy_core::util::now();
        (
            Clients::Demo(demo::DemoFactory {
                now,
                long,
                waker,
                media: dirs.cache.join("demo-media"),
            }),
            demo::roster(numbers),
            None,
        )
    } else {
        let roster = Roster::load(&dirs).unwrap_or_else(|error| {
            log::warn!("could not read the account roster, starting with none: {error}");
            Roster::default()
        });
        (
            Clients::Live(BackendFactory {
                dirs: dirs.clone(),
                locale: chirpy_core::i18n::detect(),
                waker,
                dialogs: Default::default(),
            }),
            roster,
            Some(dirs.clone()),
        )
    };
    let manager = match AccountManager::new(clients, roster, saved) {
        Ok(manager) => manager,
        Err(error) => {
            log::error!("could not open the accounts: {error}");
            std::process::exit(1);
        }
    };
    let prefs_file = prefs::Prefs::file(&dirs.config);
    let log_file = dirs.log_file();

    gpui_platform::application()
        .with_assets(gpui_kit_assets::AllAssets)
        .run(move |cx: &mut App| {
            gpui_component::init(cx);
            cx.set_reduce_motion(motion::system_reduces_motion());
            shell::bind_keys(cx);
            palette::bind_keys(cx);
            // The Windows AppUserModelID and the name notifications carry;
            // the same id as the desktop entry and the macOS bundle.
            cx.set_app_identity(APP_ID, "Chirpy");
            // One window: closing it quits (which stops the accounts) unless the
            // tray keeps Chirpy running (`Shell::close_window`).
            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();
            let bounds = Bounds::centered(None, size(px(1280.), px(800.)), cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitleBar::title_bar_options()),
                window_min_size: Some(size(px(720.), px(480.))),
                app_id: Some(APP_ID.into()),
                ..Default::default()
            };
            cx.open_window(options, move |window, cx| {
                let view = shell::open(manager, wakes, window_waker, prefs_file, window, cx);
                if frame_times {
                    view.update(cx, |shell, _| shell.frames = Some(Default::default()));
                }
                view.update(cx, |shell, cx| {
                    shell.requests = requests;
                    shell.log_file = log_file;
                    shell.demo = demo;
                    if demo {
                        shell.video.player.silence();
                    }
                    shell.start_themes();
                    if demo {
                        shell.calls = crate::calls::Calls::new(false);
                    }
                    // The first check, if the person turned it on.
                    shell.follow_updates(cx);
                });
                if let Some(error) = launch.error {
                    view.update(cx, |shell, cx| shell.toast(error, cx));
                }
                let receipt = launch.receipt;
                window.on_next_frame(move |window, _| {
                    // The frame after the first starts once the first is
                    // presented, so this bounds the time to a visible window.
                    window.on_next_frame(move |_, cx| {
                        // An update the helper just installed is kept only
                        // once the new copy says it is up.
                        if let Some(receipt) = receipt {
                            std::thread::spawn(move || {
                                if let Err(error) = receipt.acknowledge() {
                                    log::warn!("could not acknowledge the update: {error:#}");
                                }
                            });
                        }
                        let elapsed = started.elapsed();
                        log::info!("first frame after {} ms", elapsed.as_millis());
                        if measure {
                            println!("{}", elapsed.as_micros());
                            cx.quit();
                        }
                    });
                });
                if let Some(request) = target {
                    view.update(cx, |shell, cx| shell.follow_request(request, window, cx));
                }
                cx.new(|cx| Root::new(view, window, cx))
            })
            .detach_and_log_err(cx);
        });
}

/// What the log keeps when `RUST_LOG` is unset. The WhatsApp library's
/// `Client` lines are kept only as the fixed categories `redact_protocol`
/// reduces them to.
const LOG_FILTER: &str = "warn,chirpy_gpui=info,Client=info";

/// Summarises the WhatsApp library's lines, which can quote protocol
/// payloads, into fixed categories.
fn redact_protocol(
    record: &log::Record<'_>,
    message: &str,
) -> Option<std::borrow::Cow<'static, str>> {
    use chirpy_core::diagnostics::{is_protocol_target, protocol_summary};
    (is_protocol_target(record.target())
        || is_protocol_target(record.module_path().unwrap_or_default()))
    .then(|| protocol_summary(message))
}

/// What a number or link on the command line asks for, if one is given: the
/// chat a number or link names, or the group a group invite link leads to.
/// `Err` carries an argument that is neither.
fn launch_target(arguments: &[std::ffi::OsString]) -> Result<Option<instance::Request>, String> {
    let mut args = arguments
        .iter()
        .skip(1)
        .map(|argument| argument.to_string_lossy().into_owned());
    while let Some(argument) = args.next() {
        if argument == "--demo-numbers" {
            args.next();
        } else if !argument.starts_with("--") {
            return instance::Request::from_argument(&argument)
                .map(Some)
                .ok_or(argument);
        }
    }
    Ok(None)
}
