//! One running Chirpy per user, through fastframe-instance.
//!
//! The first launch holds the slot in the per-user runtime directory (the
//! same slot and wire names every Chirpy has used, so an older copy and this
//! one never run side by side on one archive) and queues what later launches ask: to show the
//! window, or to open the chat a number or link names. A request only ever
//! shows a chat to the person; nothing it carries is sent.

use std::path::Path;
use std::sync::{Arc, Mutex};

use gpui::{Context, Window};

use chirpy_core::model::AccountId;
use chirpy_core::store::{ChatKey, Selection};
use chirpy_core::target::Request as Chat;

use crate::shell::Shell;

/// Wire identity: every request and reply starts with `chirpy:`.
const NAME: &str = "chirpy";
/// What the running copy answers a request it takes.
const OK: &str = "ok";

/// What a launch asks of the running copy.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Request {
    /// Brings the window forward.
    Show,
    /// Opens the chat a number or link named, with its optional text.
    Open(Chat),
    /// Shows the group a group invite link leads to, with a Join button.
    Invite(String),
    /// Reads the palette files again (Omarchy's hook asks for it). Shows
    /// nothing and does not bring the window forward.
    ReloadThemes,
    /// Quits the running copy, which closing its window leaves in the tray.
    Quit,
    /// A start at login: asks nothing of a copy that is already running, so
    /// a hidden start never brings a window forward.
    Ping,
}

impl Request {
    /// The wire form of the request.
    fn verb(&self) -> String {
        match self {
            Self::Show => "show".to_owned(),
            Self::Open(chat) => chat.verb(),
            Self::Invite(code) => format!("invite {code}"),
            Self::ReloadThemes => "reload-themes".to_owned(),
            Self::Quit => "quit".to_owned(),
            Self::Ping => "ping".to_owned(),
        }
    }

    /// Whether the request only talks to a running copy: it never starts
    /// Chirpy, and never shows a window.
    pub(crate) fn is_control(&self) -> bool {
        matches!(self, Self::ReloadThemes | Self::Quit)
    }

    /// What a command-line argument asks for: a group invite link, or a
    /// phone number or chat link.
    pub(crate) fn from_argument(argument: &str) -> Option<Self> {
        match argument {
            "reload-themes" => return Some(Self::ReloadThemes),
            "quit" => return Some(Self::Quit),
            _ => {}
        }
        match chirpy_core::target::parse(argument) {
            Some(chat) => Some(Self::Open(chat)),
            None => chirpy_core::safety::group_invite_code(argument).map(Self::Invite),
        }
    }

    /// Reads a request from another launch; one this copy does not know is
    /// declined. `ping` is answered and changes nothing.
    fn parse(verb: &str) -> Option<Option<Self>> {
        if let Some(code) = verb.strip_prefix("invite ") {
            // Only a well-formed code is taken: the verb came off a socket.
            return chirpy_core::safety::group_invite_code(&format!(
                "https://chat.whatsapp.com/{code}"
            ))
            .filter(|checked| checked == code)
            .map(|code| Some(Self::Invite(code)));
        }
        if let Some(chat) = verb.strip_prefix("open ") {
            return Chat::from_verb(chat).map(|chat| Some(Self::Open(chat)));
        }
        match verb {
            "show" => Some(Some(Self::Show)),
            "reload-themes" => Some(Some(Self::ReloadThemes)),
            "quit" => Some(Some(Self::Quit)),
            "ping" => Some(None),
            _ => None,
        }
    }
}

/// Requests queued by later launches, for the window to take.
pub(crate) type Queue = Arc<Mutex<Vec<Request>>>;

/// Marks this process as the running copy until it exits.
pub(crate) struct Guard {
    pub(crate) requests: Queue,
    _claim: fastframe_instance::Guard,
}

/// What became of a launch that found Chirpy already running: the line for
/// the person and the exit code.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Handed {
    pub(crate) message: String,
    pub(crate) code: i32,
}

/// Becomes the running copy, or hands `request` to the one already running
/// and answers what to tell the person (the process then exits).
pub(crate) fn acquire(
    runtime: &Path,
    request: &Request,
    waker: &chirpy_core::Waker,
) -> Result<Guard, Handed> {
    let slot = fastframe_instance::Slot::at(runtime, NAME);
    let requests = Queue::default();
    let (queue, wake) = (Arc::clone(&requests), waker.clone());
    match slot.claim(&request.verb(), move |verb| {
        let parsed = Request::parse(verb)?;
        if let Some(request) = parsed {
            queue
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .push(request);
            wake.wake();
        }
        Some(OK.to_owned())
    }) {
        fastframe_instance::Claim::First(claim) => Ok(Guard {
            requests,
            _claim: claim,
        }),
        fastframe_instance::Claim::Running(_) => Err(Handed {
            message: match request {
                Request::Show => "Chirpy is already running; asked it to show its window",
                Request::Open(_) => "Chirpy is already running; asked it to open the chat",
                Request::Invite(_) => {
                    "Chirpy is already running; asked it to show the group invite"
                }
                Request::ReloadThemes => {
                    "Chirpy is already running; asked it to read its themes again"
                }
                Request::Quit => "Asked the running Chirpy to quit",
                Request::Ping => "Chirpy is already running",
            }
            .to_owned(),
            code: 0,
        }),
        // A copy too old for a control request is left as it is.
        fastframe_instance::Claim::Declined if request.is_control() => Err(Handed {
            message: match request {
                Request::Quit => {
                    "The running Chirpy is too old to quit from the command line; \
                     use Quit in its tray menu."
                }
                _ => "The running Chirpy is too old to reload themes from the command line.",
            }
            .to_owned(),
            code: 1,
        }),
        // A copy that does not know the request still holds the archive, so
        // it is at most brought forward.
        fastframe_instance::Claim::Declined => {
            let _ = slot.send("show");
            Err(Handed {
                message: "Chirpy is already running, but that copy cannot open the link; \
                          asked it to show its window instead"
                    .to_owned(),
                code: 0,
            })
        }
        _ => Err(Handed {
            message: "Chirpy is already running but did not answer".to_owned(),
            code: i32::from(request.is_control()),
        }),
    }
}

impl Shell {
    /// Does what later launches asked.
    pub(crate) fn follow_instance(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(queue) = &self.requests else {
            return;
        };
        let requests = std::mem::take(&mut *queue.lock().unwrap_or_else(|p| p.into_inner()));
        for request in requests {
            if !request.is_control() {
                window.activate_window();
            }
            self.follow_request(request, window, cx);
        }
    }

    /// Does what one launch asked.
    pub(crate) fn follow_request(
        &mut self,
        request: Request,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match request {
            Request::Show | Request::Ping => {}
            Request::Quit => cx.quit(),
            Request::Open(chat) => self.open_link(chat, window, cx),
            Request::Invite(code) => self.start_invite(code, window, cx),
            Request::ReloadThemes => self.reload_themes(),
        }
    }

    /// Opens the chat a link named, as the person's own click would. Behind
    /// the app lock it waits for the unlock.
    pub(crate) fn open_link(&mut self, link: Chat, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(lock) = &mut self.lock {
            lock.link = Some(link);
            cx.notify();
            return;
        }
        let Some(key) = self.link_chat(&link) else {
            return;
        };
        let store = self.manager.store();
        // A locked chat opens only from its own folder.
        if store.chat(&key).is_some_and(|chat| chat.locked) {
            return;
        }
        let account = key.account.clone();
        let name = link.display_name();
        self.manager.ensure_chat(&account, &key.chat, &name);
        self.show_chat(key.clone(), None, window, cx);
        // The text is a start, only where nothing is written yet.
        if let (Some(text), Some(thread)) = (link.text, &self.thread)
            && thread.key == key
        {
            thread.composer.update(cx, |composer, cx| {
                if composer.value().trim().is_empty() {
                    composer.set_value(text, window, cx);
                }
            });
        }
    }

    /// The chat `link` opens: on the number that has it, else on the number
    /// on screen, else the first.
    fn link_chat(&self, link: &Chat) -> Option<ChatKey> {
        let store = self.manager.store();
        let account = store
            .accounts()
            .map(|(id, _)| id)
            .find(|id| {
                store
                    .chat(&ChatKey::new((*id).clone(), link.chat.clone()))
                    .is_some()
            })
            .cloned()
            .or_else(|| self.number_on_screen())
            .or_else(|| store.accounts().next().map(|(id, _)| id.clone()))?;
        Some(ChatKey::new(account, link.chat.clone()))
    }

    /// The number the window is showing, when it shows one.
    pub(crate) fn number_on_screen(&self) -> Option<AccountId> {
        self.open_key()
            .map(|key| key.account.clone())
            .or_else(|| match &self.selection {
                Selection::Account { id, .. } => Some(id.clone()),
                _ => None,
            })
            .or_else(|| self.inbox_number.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_our_own_verbs_are_understood() {
        assert_eq!(Request::parse("show"), Some(Some(Request::Show)));
        assert_eq!(Request::parse("ping"), Some(None));
        assert_eq!(
            Request::parse("reload-themes"),
            Some(Some(Request::ReloadThemes))
        );
        assert_eq!(
            Request::from_argument("reload-themes"),
            Some(Request::ReloadThemes)
        );
        assert_eq!(Request::ReloadThemes.verb(), "reload-themes");
        // Quitting is asked of the running copy; a start at login asks nothing.
        assert_eq!(Request::parse("quit"), Some(Some(Request::Quit)));
        assert_eq!(Request::from_argument("quit"), Some(Request::Quit));
        assert_eq!(Request::Quit.verb(), "quit");
        assert_eq!(Request::Ping.verb(), "ping");
        assert!(Request::Quit.is_control() && Request::ReloadThemes.is_control());
        assert!(!Request::Show.is_control() && !Request::Ping.is_control());
        let chat = Chat {
            chat: "20123456789@s.whatsapp.net".into(),
            text: Some("Hello there".into()),
        };
        assert_eq!(
            Request::parse(&Request::Open(chat.clone()).verb()),
            Some(Some(Request::Open(chat)))
        );
        // A chat this copy would not have opened is declined.
        assert_eq!(Request::parse("open 20123456789@lid"), None);
        // A group invite is shown, never joined by itself; a code that is not
        // one is declined.
        assert_eq!(
            Request::parse("invite AbCdEf1234567890XyZ"),
            Some(Some(Request::Invite("AbCdEf1234567890XyZ".into())))
        );
        assert_eq!(Request::parse("invite ../etc/passwd"), None);
        assert_eq!(Request::parse("invite "), None);
        assert_eq!(
            Request::from_argument("https://chat.whatsapp.com/AbCdEf1234567890XyZ"),
            Some(Request::Invite("AbCdEf1234567890XyZ".into()))
        );
        assert_eq!(Request::from_argument("hello"), None);
        assert_eq!(Request::parse("GET / HTTP/1.1"), None);
        assert_eq!(Request::parse(""), None);
    }

    #[test]
    fn a_second_launch_hands_its_request_to_the_first() {
        let home = tempfile::tempdir().unwrap();
        let waker = chirpy_core::Waker::default();
        let first = acquire(home.path(), &Request::Show, &waker).ok().unwrap();
        let chat = Chat {
            chat: "20123456789@s.whatsapp.net".into(),
            text: None,
        };
        let second = acquire(home.path(), &Request::Open(chat.clone()), &waker);
        let handed = second.err().unwrap();
        assert!(handed.message.contains("open the chat"));
        assert_eq!(handed.code, 0);
        // A start at login leaves the running copy alone.
        let hidden = acquire(home.path(), &Request::Ping, &waker).err().unwrap();
        assert_eq!(hidden.message, "Chirpy is already running");
        let quit = acquire(home.path(), &Request::Quit, &waker).err().unwrap();
        assert_eq!(quit.code, 0);
        let queued = first.requests.lock().unwrap().clone();
        assert_eq!(queued, vec![Request::Open(chat), Request::Quit]);
    }
}
