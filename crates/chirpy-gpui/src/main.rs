//! Chirpy's desktop entry point and window.
//!
//! `chirpy` opens the linked accounts; `chirpy --demo` opens
//! made-up ones with no network (`--demo-long` gives one chat ten thousand
//! messages, `--demo-numbers N` only its first N numbers). `--startup-time`
//! prints how long the first frame took and quits, and `--frame-times`
//! prints the gaps between frames on quit, both for BENCHMARKS.md.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod about;
mod account_menu;
mod account_privacy;
mod animation;
mod autostart;
mod avatars;
mod blocked;
mod bubble;
mod business;
mod calls;
mod channels;
mod chat_admin;
mod chat_search;
mod choosers;
mod communities;
mod compose;
mod conversation;
mod crop;
mod demo;
mod demo_calls;
mod demo_statuses;
mod forward;
mod group_info;
mod images;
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
mod quick_reply_settings;
mod scale;
mod screen_share;
mod sections;
mod select;
mod settings;
mod shared_media;
mod shell;
mod showcase;
mod sounds;
mod starred;
mod states;
mod statuses;
mod sticker_maker;
mod sticker_pack;
mod stickers;
mod storage;
mod suggest;
mod system;
mod system_notify;
mod theme;
mod themes;
mod tray;
mod updates;
mod uploads;
mod video;
mod video_note;
mod wallpaper;
mod widgets;

/// The identity the desktop entry, the macOS bundle and Windows share.
const APP_ID: &str = "io.github.cacacuil.chirpy";

use std::time::Instant;

use gpui::{App, AppContext as _, Bounds, WindowBounds, WindowOptions, px, size};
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
    chirpy_core::platform::memory::return_freed();
    let cli = match Cli::parse(&launch.arguments) {
        Ok(Parsed::Run(cli)) => cli,
        // The update helper of every release checks this exact answer.
        Ok(Parsed::Version) => {
            println!("chirpy {}", env!("CARGO_PKG_VERSION"));
            return;
        }
        Ok(Parsed::Help) => {
            println!("{USAGE}");
            return;
        }
        Err(message) => {
            eprintln!("{message}\n\n{USAGE}");
            std::process::exit(2);
        }
    };
    let Cli {
        verbose,
        demo,
        long,
        numbers,
        measure,
        frame_times,
        ..
    } = cli;
    let dirs = AppDirs::discover();
    let (wake_tx, wakes) = async_channel::unbounded();
    let waker = Waker::new(ChannelWake(wake_tx));
    let window_waker = waker.clone();
    // The core's file choosers (folders, pictures, saving) show in the window.
    let (chooser, chooser_answers) = choosers::channel();
    // One Chirpy per person: a second launch hands over what it was asked
    // (to show the window, or to open a chat) and exits. Demos and the
    // start-up measurement run beside a real one.
    let instance = if demo || measure {
        None
    } else {
        let request = cli.request();
        match instance::acquire(&dirs.runtime, &request, &window_waker) {
            // A control request only talks to a running copy; it never
            // starts Chirpy. Quitting when nothing runs is what was asked.
            Ok(guard) if request.is_control() => {
                drop(guard);
                if request == instance::Request::Quit {
                    return;
                }
                eprintln!("Chirpy is not running, so there are no themes to reload.");
                std::process::exit(1);
            }
            Ok(guard) => Some(guard),
            Err(handed) => {
                eprintln!("{}", handed.message);
                std::process::exit(handed.code);
            }
        }
    };
    // The log a bug report attaches: a file for a real run (replaced by the
    // next one, so only after the instance check), stderr for a demo.
    if let Err(error) = dirs.ensure() {
        startup_failure(
            &dirs,
            &format!("could not prepare Chirpy's folders: {error}"),
        );
    }
    let logging = ff_log::Logging::new("chirpy", env!("CARGO_PKG_VERSION"))
        .filter(log_filter(verbose))
        .panic_log(dirs.panic_log())
        .redact(redact_protocol);
    let _ = if instance.is_some() {
        logging.file(dirs.log_file())
    } else {
        logging
    }
    .init();
    // A setup from before several numbers moves into its number's folder,
    // which needs the keyring; when it cannot finish, the log says why and
    // nothing is opened beside it.
    if instance.is_some()
        && let Err(error) = dirs.adopt_single_account()
    {
        log::error!("could not move the linked account into its folder: {error}");
        startup_failure(
            &dirs,
            &format!("could not move the linked account into its folder: {error}"),
        );
    }
    // The name and icon volume mixers show for every sound Chirpy plays or
    // records; set before anything opens or lists a device.
    chirpy_core::audio::name_app();
    chirpy_core::util::prepare_phone_formats();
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
                dialogs: chirpy_core::dialogs::Dialogs::new(chooser),
            }),
            roster,
            Some(dirs.clone()),
        )
    };
    let manager = match AccountManager::new(clients, roster, saved) {
        Ok(manager) => manager,
        Err(error) => {
            log::error!("could not open the accounts: {error}");
            startup_failure(&dirs, &format!("could not open the accounts: {error}"));
        }
    };
    let prefs_file = prefs::Prefs::file(&dirs.config);
    let log_file = dirs.log_file();
    // A real run opens where the last one closed; a demo keeps its fixed size.
    let remembered = instance
        .is_some()
        .then(|| prefs::Prefs::load(&prefs_file).window)
        .flatten();
    // A link asked to be seen, so it overrides a hidden start; an update that
    // just installed shows its window too.
    let hidden = start_hidden(
        cli.start_hidden,
        cli.target.is_some(),
        demo || measure,
        launch.receipt.is_some(),
    );
    let target = cli.target;
    let failure_dirs = dirs.clone();

    gpui_platform::application()
        .with_assets(gpui_kit_assets::AllAssets)
        .run(move |cx: &mut App| {
            // A Cargo build has no application bundle to supply its Dock icon.
            // Only once GPUI is running: asking for the shared NSApplication
            // any earlier makes a plain one, so GPUI's own subclass is never
            // made and its first callback panics ("platform ivar is missing").
            #[cfg(target_os = "macos")]
            if let Err(error) =
                ff_dock::set_icon(include_bytes!("../../../packaging/macos/icon-1024.png"))
            {
                log::warn!("could not set the Dock icon: {error}");
            }
            gpui_component::init(cx);
            chooser_answers.serve(cx);
            cx.set_reduce_motion(motion::system_reduces_motion());
            shell::bind_keys(cx);
            palette::bind_keys(cx);
            // The Windows AppUserModelID and the name notifications carry;
            // the same id as the desktop entry and the macOS bundle.
            cx.set_app_identity(APP_ID, "Chirpy");
            if cfg!(target_os = "macos") {
                system::set_menus(chirpy_core::i18n::detect(), cx);
            }
            // One window: closing it quits (which stops the accounts) unless the
            // tray keeps Chirpy running (`Shell::close_window`).
            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();
            let displays: Vec<_> = cx
                .displays()
                .iter()
                .map(|display| prefs::Rect::of(display.bounds()))
                .collect();
            let window_bounds = match remembered.and_then(|saved| saved.placed(&displays)) {
                Some(saved) => saved.bounds(),
                None => {
                    WindowBounds::Windowed(Bounds::centered(None, size(px(1280.), px(800.)), cx))
                }
            };
            // The least window is the design's 720 by 480 points at the zoom
            // the window opens with, so a zoomed window cannot be dragged
            // narrower than the columns need. GPUI sets it only on opening;
            // a zoom changed later takes it at the next start.
            let zoom = scale::clamp(prefs::Prefs::load(&prefs_file).zoom);
            let (min_width, min_height) = (prefs::MIN_WIDTH * zoom, prefs::MIN_HEIGHT * zoom);
            let options = WindowOptions {
                window_bounds: Some(window_bounds),
                titlebar: Some(TitleBar::title_bar_options()),
                window_min_size: Some(size(px(min_width), px(min_height))),
                app_id: Some(APP_ID.into()),
                window_background: theme::window_background(),
                ..Default::default()
            };
            let opened = cx.open_window(options, move |window, cx| {
                let receipt = launch.receipt;
                let view = shell::open(
                    manager,
                    wakes,
                    window_waker,
                    prefs_file,
                    receipt.is_none(),
                    window,
                    cx,
                );
                if frame_times {
                    view.update(cx, |shell, _| shell.frames = Some(Default::default()));
                }
                view.update(cx, |shell, cx| {
                    shell.requests = requests;
                    shell.log_file = log_file;
                    shell.demo = demo;
                    shell.verbose = verbose;
                    if demo {
                        shell.video.player.silence();
                    }
                    shell.start_themes();
                    if demo {
                        shell.calls = crate::calls::Calls::new(false);
                    }
                    if !demo && !measure {
                        // The system's sleep and wake, the login item, and
                        // where the window was left.
                        shell.start_outside(window, cx);
                    }
                    // The first check, if the person turned it on.
                    shell.follow_updates(cx);
                });
                if let Some(error) = launch.error {
                    view.update(cx, |shell, cx| shell.toast(error, cx));
                }
                let shown = view.downgrade();
                window.on_next_frame(move |window, _| {
                    // The frame after the first starts once the first is
                    // presented, so this bounds the time to a visible window.
                    window.on_next_frame(move |_, cx| {
                        // An update the helper just installed is kept only
                        // once the new copy says it is up; the accounts
                        // start after that.
                        if let (Some(receipt), Some(shell)) = (receipt, shown.upgrade()) {
                            shell.update(cx, |shell, _| {
                                shell.start_after(move || {
                                    receipt.acknowledge().map_err(|error| format!("{error:#}"))
                                })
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
                if hidden {
                    // A start at login: the tray item, or the taskbar, brings
                    // the window forward when it is wanted.
                    if cfg!(target_os = "macos") {
                        cx.hide();
                    } else {
                        window.minimize_window();
                    }
                }
                cx.new(|cx| Root::new(view, window, cx))
            });
            // Without a window there is nothing to see and no way to quit:
            // say why and stop, rather than run on unseen.
            cx.spawn(async move |_| {
                if let Err(error) = opened.await {
                    log::error!("could not open the window: {error:#}");
                    startup_failure(
                        &failure_dirs,
                        &format!("could not open the window: {error:#}"),
                    );
                }
            })
            .detach();
        });
}

/// What Chirpy answers `--help`.
const USAGE: &str = "\
A small, native WhatsApp client.

Usage: chirpy [OPTIONS] [TARGET]
       chirpy reload-themes
       chirpy quit

Arguments:
  [TARGET]  A phone number, a wa.me or whatsapp:// link, or a group invite
            link: opens that chat (or the invite) for you to read and write

Commands:
  reload-themes  Reload palettes in an already-running Chirpy
  quit           Quit an already-running Chirpy, which closing its window
                 leaves in the tray

Options:
  -v, --verbose       Log more from the WhatsApp library
      --start-hidden  Start minimized, for a start at login
      --demo          Start with offline sample chats
  -h, --help          Print help
  -V, --version       Print version";

/// What the command line asked for.
#[derive(Debug, Default, PartialEq)]
struct Cli {
    /// Log more from the WhatsApp library.
    verbose: bool,
    /// Start without bringing a window forward, for a start at login.
    start_hidden: bool,
    /// Made-up numbers with no network.
    demo: bool,
    /// The demo with one chat of ten thousand messages.
    long: bool,
    /// How many of the demo's numbers to start with (docs/BENCHMARKS.md).
    numbers: usize,
    /// Print how long the first frame took, and quit.
    measure: bool,
    /// Print the gaps between frames on quit.
    frame_times: bool,
    /// The chat, invite or control request named.
    target: Option<instance::Request>,
}

/// A command line, read.
#[derive(Debug, PartialEq)]
enum Parsed {
    Run(Cli),
    Version,
    Help,
}

impl Cli {
    /// Reads the command line (its first entry is the program). `Err` is
    /// what to tell the person about an argument Chirpy does not know.
    fn parse(arguments: &[std::ffi::OsString]) -> Result<Parsed, String> {
        let mut cli = Cli {
            numbers: 3,
            ..Default::default()
        };
        let mut args = arguments
            .iter()
            .skip(1)
            .map(|argument| argument.to_string_lossy().into_owned());
        while let Some(argument) = args.next() {
            match argument.as_str() {
                "-V" | "--version" => return Ok(Parsed::Version),
                "-h" | "--help" => return Ok(Parsed::Help),
                "-v" | "--verbose" => cli.verbose = true,
                "--start-hidden" => cli.start_hidden = true,
                "--demo" => cli.demo = true,
                "--demo-long" => (cli.demo, cli.long) = (true, true),
                "--startup-time" => cli.measure = true,
                "--frame-times" => cli.frame_times = true,
                "--demo-numbers" => {
                    cli.numbers = args
                        .next()
                        .and_then(|count| count.parse().ok())
                        .ok_or("--demo-numbers takes how many numbers the demo starts with")?;
                }
                flag if flag.starts_with('-') && flag.len() > 1 => {
                    return Err(format!("Chirpy does not know the option {flag}"));
                }
                _ if cli.target.is_some() => {
                    return Err(format!(
                        "Chirpy takes one number or link, not also {argument}"
                    ));
                }
                _ => {
                    cli.target =
                        Some(instance::Request::from_argument(&argument).ok_or(format!(
                            "Chirpy cannot read a phone number or group invite link from {argument}"
                        ))?);
                }
            }
        }
        Ok(Parsed::Run(cli))
    }

    /// What this launch asks of a copy that is already running. A hidden
    /// start must not bring that copy's window forward.
    fn request(&self) -> instance::Request {
        match &self.target {
            Some(request) => request.clone(),
            None if self.start_hidden => instance::Request::Ping,
            None => instance::Request::Show,
        }
    }
}

/// Whether the window starts out of the way.
///
/// A link overrides a hidden start: the chat it named would otherwise open
/// where nobody is looking. A demo and an update that just installed show
/// their window too.
fn start_hidden(requested: bool, has_target: bool, demo: bool, receipt: bool) -> bool {
    requested && !has_target && !demo && !receipt
}

/// The text of the dialog shown when Chirpy cannot start, kept apart from
/// the dialog so it is tested on every platform. It is said in `locale`.
fn startup_failure_text(
    locale: chirpy_core::i18n::Locale,
    details: &str,
    log: &std::path::Path,
) -> String {
    use chirpy_core::i18n;
    let summary = i18n::gettext(locale, "Chirpy could not start.");
    // Filled in one pass: the error's own words and the log's path go in as
    // they are, even when they read like a placeholder of the text.
    i18n::fill(
        &i18n::gettext(
            locale,
            "{summary}\n\nDetails: {details}\n\nThe log may say more: {log}",
        ),
        &[
            ("summary", &summary),
            ("log", &log.display().to_string()),
            ("details", details),
        ],
    )
}

/// Says why Chirpy cannot start, then ends the process. A Windows release
/// has no console, so there it is a message box, the only thing that can be
/// shown before a window exists; elsewhere it goes to stderr.
fn startup_failure(dirs: &AppDirs, details: &str) -> ! {
    let text = startup_failure_text(chirpy_core::i18n::detect(), details, &dirs.log_file());
    eprintln!("{text}");
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            MB_ICONERROR, MB_OK, MB_SETFOREGROUND, MessageBoxW,
        };
        let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
        let (text, caption) = (wide(&text), wide("Chirpy"));
        // SAFETY: both strings are NUL-terminated and outlive the call.
        unsafe {
            MessageBoxW(
                std::ptr::null_mut(),
                text.as_ptr(),
                caption.as_ptr(),
                MB_OK | MB_ICONERROR | MB_SETFOREGROUND,
            );
        }
    }
    std::process::exit(1);
}

/// What the log keeps when `RUST_LOG` is unset. `chirpy` covers the window
/// and the engine (`chirpy_gpui`, `chirpy_core`). The WhatsApp library's
/// `Client` lines are kept only as the fixed categories `redact_protocol`
/// reduces them to; `--verbose` asks the library for more, redacted the same.
fn log_filter(verbose: bool) -> &'static str {
    if verbose {
        "info,chirpy=debug,whatsapp_rust=debug,wacore=debug"
    } else {
        // env_logger treats '/' as a message-regex separator, so it cannot
        // select the literal target Client/AppState here. Enable Client INFO;
        // the protocol redactor reduces every such line to a fixed category.
        // macOS lists its own system font twice, which GPUI warns about at
        // every start; only its errors are kept.
        "warn,chirpy=info,Client=info,gpui_platform_apple::text_system=error"
    }
}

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

#[cfg(test)]
mod cli_tests {
    use super::*;

    fn parse(arguments: &[&str]) -> Result<Parsed, String> {
        let arguments: Vec<std::ffi::OsString> = std::iter::once("chirpy")
            .chain(arguments.iter().copied())
            .map(Into::into)
            .collect();
        Cli::parse(&arguments)
    }

    fn run(arguments: &[&str]) -> Cli {
        match parse(arguments) {
            Ok(Parsed::Run(cli)) => cli,
            other => panic!("{arguments:?} gave {other:?}"),
        }
    }

    #[test]
    fn a_plain_launch_shows_the_window() {
        let cli = run(&[]);
        assert_eq!(cli.request(), instance::Request::Show);
        assert!(!cli.verbose && !cli.start_hidden && !cli.demo);
        assert_eq!(cli.numbers, 3);
    }

    #[test]
    fn version_and_help_answer_before_anything_else() {
        assert_eq!(parse(&["--version"]), Ok(Parsed::Version));
        assert_eq!(parse(&["-V"]), Ok(Parsed::Version));
        assert_eq!(parse(&["--help"]), Ok(Parsed::Help));
        // Even beside something that would otherwise start Chirpy.
        assert_eq!(parse(&["--verbose", "--version"]), Ok(Parsed::Version));
    }

    #[test]
    fn a_number_a_link_and_an_invite_are_targets() {
        assert!(matches!(
            run(&["+20 123 456 789"]).target,
            Some(instance::Request::Open(_))
        ));
        assert!(matches!(
            run(&["https://wa.me/20123456789?text=Hello"]).target,
            Some(instance::Request::Open(_))
        ));
        assert_eq!(
            run(&["https://chat.whatsapp.com/AbCdEf1234567890XyZ"]).target,
            Some(instance::Request::Invite("AbCdEf1234567890XyZ".into()))
        );
        assert!(parse(&["hello"]).unwrap_err().contains("hello"));
        assert!(parse(&["20123456789", "20123456780"]).is_err());
    }

    #[test]
    fn control_verbs_talk_to_the_running_copy() {
        assert_eq!(run(&["quit"]).request(), instance::Request::Quit);
        assert_eq!(
            run(&["reload-themes"]).request(),
            instance::Request::ReloadThemes
        );
    }

    #[test]
    fn a_start_at_login_asks_nothing_of_a_running_copy() {
        let cli = run(&[ff_autostart::START_HIDDEN]);
        assert!(cli.start_hidden);
        assert_eq!(cli.request(), instance::Request::Ping);
        // A link beside it is still handed over.
        let cli = run(&["--start-hidden", "20123456789"]);
        assert!(matches!(cli.request(), instance::Request::Open(_)));
    }

    #[test]
    fn a_link_an_update_or_a_demo_overrides_a_hidden_start() {
        assert!(start_hidden(true, false, false, false));
        assert!(!start_hidden(false, false, false, false));
        assert!(!start_hidden(true, true, false, false));
        assert!(!start_hidden(true, false, true, false));
        assert!(!start_hidden(true, false, false, true));
    }

    #[test]
    fn unknown_options_are_refused_and_demo_flags_are_read() {
        assert!(
            parse(&["--frobnicate"])
                .unwrap_err()
                .contains("--frobnicate")
        );
        let cli = run(&["--demo-long", "--demo-numbers", "1", "--frame-times", "-v"]);
        assert!(cli.demo && cli.long && cli.frame_times && cli.verbose);
        assert_eq!(cli.numbers, 1);
        assert!(parse(&["--demo-numbers"]).is_err());
        assert!(parse(&["--demo-numbers", "many"]).is_err());
    }
}

#[cfg(test)]
mod startup_failure_tests {
    use super::*;

    // English whatever the machine's language: no catalog stands between
    // the words and these assertions.
    const ENGLISH: chirpy_core::i18n::Locale = chirpy_core::i18n::Locale::English;

    #[test]
    fn a_failure_shows_its_details_and_the_log() {
        let log = std::path::Path::new("C:/chirpy/chirpy.log");
        let text = startup_failure_text(ENGLISH, "The directory is not writable", log);
        assert!(text.starts_with("Chirpy could not start."));
        assert!(text.contains("The directory is not writable"));
        assert!(text.contains(&log.display().to_string()));
    }

    /// The error's own words and the log's path are shown as they came, even
    /// when they read like a placeholder of the text around them.
    #[test]
    fn the_details_and_the_path_are_not_read_as_placeholders() {
        let text = startup_failure_text(
            ENGLISH,
            "could not read {log}",
            std::path::Path::new("chirpy.log"),
        );
        assert!(text.contains("Details: could not read {log}"));
        assert_eq!(text.matches("chirpy.log").count(), 1);
        let text = startup_failure_text(
            ENGLISH,
            "The directory is not writable",
            std::path::Path::new("C:/Users/{details}/chirpy.log"),
        );
        assert!(
            text.contains("The log may say more: C:/Users/{details}/chirpy.log"),
            "{text}"
        );
        assert_eq!(text.matches("The directory is not writable").count(), 1);
    }
}

#[cfg(test)]
mod log_filter_tests {
    use super::*;

    fn matches(filter: &str, level: log::Level, target: &str) -> bool {
        let logger = env_logger::Builder::new().parse_filters(filter).build();
        logger.matches(
            &log::Record::builder()
                .level(level)
                .target(target)
                .args(format_args!("fixture"))
                .build(),
        )
    }

    /// The window and the engine both log at INFO: the engine's lines (the
    /// link's state, the group-call gate) are what a bug report needs.
    #[test]
    fn the_default_log_keeps_the_window_and_the_engine() {
        let filter = log_filter(false);
        assert!(matches(filter, log::Level::Info, "chirpy_gpui::shell"));
        assert!(matches(
            filter,
            log::Level::Info,
            "chirpy_core::backend::worker"
        ));
        assert!(!matches(
            filter,
            log::Level::Debug,
            "chirpy_core::backend::worker"
        ));
        assert!(!matches(filter, log::Level::Info, "zbus::connection"));
        assert!(matches(filter, log::Level::Warn, "zbus::connection"));
        assert!(!matches(
            filter,
            log::Level::Warn,
            "gpui_platform_apple::text_system"
        ));
        assert!(matches(filter, log::Level::Warn, "gpui::text_system"));
    }

    #[test]
    fn default_log_records_protocol_recovery_lifecycle_and_redacts_other_client_info() {
        let filter = log_filter(false);
        assert!(matches(filter, log::Level::Info, "Client/AppState"));
        assert!(!matches(filter, log::Level::Info, "AppState"));
        // env_logger cannot select a literal target containing '/'. The
        // broader Client INFO target must remain inside the redaction boundary.
        assert!(matches(filter, log::Level::Info, "Client/Message"));
        let record = log::Record::builder()
            .level(log::Level::Info)
            .target("Client/Message")
            .module_path(Some("whatsapp_rust::client::message"))
            .args(format_args!("private"))
            .build();
        assert_eq!(
            redact_protocol(&record, "private 12345@s.whatsapp.net"),
            Some(std::borrow::Cow::Borrowed(
                "protocol diagnostic (private details omitted)"
            ))
        );
    }

    #[test]
    fn app_state_info_is_redacted_even_with_a_custom_log_target() {
        let record = log::Record::builder()
            .args(format_args!("private 12345@s.whatsapp.net"))
            .level(log::Level::Info)
            .target("Client/AppState")
            .module_path(Some("whatsapp_rust::client::app_state"))
            .build();
        assert_eq!(
            redact_protocol(
                &record,
                "Recovered the regular_low collection from the primary device: 12345@s.whatsapp.net"
            ),
            Some(std::borrow::Cow::Borrowed(
                "app-state regular_low recovery reply applied by library"
            ))
        );
    }

    #[test]
    fn verbose_asks_the_library_for_more() {
        let filter = log_filter(true);
        assert!(matches(filter, log::Level::Debug, "whatsapp_rust::client"));
        assert!(matches(
            filter,
            log::Level::Debug,
            "chirpy_core::backend::worker"
        ));
    }
}
