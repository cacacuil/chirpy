//! Desktop notifications for new messages, through the system's own
//! notification centre (GPUI posts them on Linux, Windows and macOS).
//!
//! One rule decides whether a message notifies: it came from someone else
//! live (not history), its number notifies, its chat is not muted, and the
//! person is not already reading that chat in a focused window. The title
//! names the chat and, with more than one number linked, the number; with
//! message text hidden, or the app locked, or the chat locked, it names only
//! the number and says a message arrived. A click opens the chat at the
//! message.

use std::collections::HashMap;

use gpui::{App, Context, SharedString, SystemNotification, Window};

use chirpy_core::accounts::Profile;
use chirpy_core::backend::Event;
use chirpy_core::i18n::{self, Locale};
use chirpy_core::model::{AccountId, Message};
use chirpy_core::store::{ChatKey, Selection, Store};

use crate::prefs::OnNewMessage;

use crate::shell::Shell;
use crate::widgets::translated;

/// What a notification says, and the tag that brings its click back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Alert {
    pub tag: String,
    pub title: String,
    pub body: String,
}

/// What the window looks like when the message arrives.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Seen<'a> {
    /// The window has focus.
    pub focused: bool,
    /// The chat on screen.
    pub open: Option<&'a ChatKey>,
    /// The app lock is on.
    pub locked: bool,
    /// Notifications may show message text.
    pub content: bool,
    /// The number's name, when more than one number is linked.
    pub number: Option<&'a str>,
}

/// The notification `message` raises in `key`'s chat, if any.
pub(crate) fn alert(
    store: &Store,
    profile: &Profile,
    key: &ChatKey,
    message: &Message,
    seen: Seen<'_>,
    now: i64,
    locale: Locale,
) -> Option<Alert> {
    // A hidden number stays silent: a notification would show it.
    if message.from_me || !profile.notifications || profile.hidden {
        return None;
    }
    if seen.focused && seen.open == Some(key) {
        return None;
    }
    let chat = store.chat(key)?;
    if chat.muted(now) {
        return None;
    }
    let tag = tag_of(key, &message.id);
    if seen.locked || !seen.content || chat.locked {
        let title = seen
            .number
            .map_or_else(|| "Chirpy".to_owned(), str::to_owned);
        let body = translated(locale, "New message").to_string();
        return Some(Alert { tag, title, body });
    }
    let summary = message.content.summary_in(locale);
    let body = if chat.is_group() {
        let sender = store
            .person_name(
                &key.account,
                &message.sender,
                message.sender_name.as_deref(),
            )
            .unwrap_or_else(|| translated(locale, "Unknown").to_string());
        i18n::fill(
            &translated(locale, "{sender}: {summary}"),
            &[("sender", &sender), ("summary", &summary)],
        )
    } else {
        summary
    };
    let title = match seen.number {
        Some(number) => i18n::fill(
            &translated(locale, "{chat_name} · {account}"),
            &[("chat_name", &chat.name), ("account", number)],
        ),
        None => chat.name.clone(),
    };
    Some(Alert { tag, title, body })
}

const TAG_PREFIX: &str = "chirpy";
const TAG_SEPARATOR: char = '|';

/// A notification's tag: the account, chat and message it is about.
fn tag_of(key: &ChatKey, message: &str) -> String {
    format!(
        "{TAG_PREFIX}{TAG_SEPARATOR}{}{TAG_SEPARATOR}{}{TAG_SEPARATOR}{message}",
        key.account.as_str(),
        key.chat
    )
}

/// The chat and message a tag names, or `None` for a tag not ours.
pub(crate) fn read_tag(tag: &str) -> Option<(ChatKey, String)> {
    let mut parts = tag.splitn(4, TAG_SEPARATOR);
    let (Some(TAG_PREFIX), Some(account), Some(chat), Some(message)) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return None;
    };
    Some((
        ChatKey::new(AccountId::parse(account)?, chat.to_owned()),
        message.to_owned(),
    ))
}

/// The notifications on screen, by chat, so reading a chat takes them back.
#[derive(Default)]
pub(crate) struct Shown(HashMap<ChatKey, Vec<String>>);

impl Shown {
    fn add(&mut self, key: &ChatKey, tag: String) {
        self.0.entry(key.clone()).or_default().push(tag);
    }

    /// Takes back every notification of `key`'s chat.
    pub(crate) fn clear(&mut self, key: &ChatKey, cx: &App) {
        for tag in self.0.remove(key).unwrap_or_default() {
            crate::system_notify::dismiss(&tag, cx);
        }
    }

    /// Takes back every notification of `account`, as when it is unlinked.
    pub(crate) fn clear_account(&mut self, account: &AccountId, cx: &App) {
        let keys: Vec<ChatKey> = self
            .0
            .keys()
            .filter(|key| &key.account == account)
            .cloned()
            .collect();
        for key in keys {
            self.clear(&key, cx);
        }
    }
}

impl Shell {
    /// Notifies about a new message in `account`, as [`alert`] decides.
    pub(crate) fn follow_alerts(
        &mut self,
        account: &AccountId,
        event: &Event,
        cx: &mut Context<Self>,
    ) {
        let Event::Incoming {
            chat,
            message,
            notify: true,
        } = event
        else {
            return;
        };
        let key = ChatKey::new(account.clone(), chat.clone());
        // Showing that number's chats, when asked to, unless a chat is open.
        if self.prefs.on_new_message == OnNewMessage::SwitchToNumber
            && !message.from_me
            && self.thread.is_none()
            && matches!(&self.selection, Selection::Account { id, .. } if id != account)
        {
            self.select(
                Selection::Account {
                    id: account.clone(),
                    folder: chirpy_core::store::Folder::Chats,
                },
                cx,
            );
        }
        let roster = self.manager.roster();
        let Some(profile) = roster.profile(account) else {
            return;
        };
        let number = (roster.accounts.len() > 1).then(|| self.account_name(profile));
        let seen = Seen {
            focused: self.focused,
            open: self.open_key(),
            locked: self.lock.is_some(),
            content: self.prefs.notification_content,
            number: number.as_deref(),
        };
        let now = chirpy_core::util::now();
        let Some(alert) = alert(self.store(), profile, &key, message, seen, now, self.locale)
        else {
            return;
        };
        self.play_alert_sound(&key, message, seen.locked || !seen.content);
        self.shown.add(&key, alert.tag.clone());
        crate::system_notify::show(
            SystemNotification {
                tag: SharedString::from(alert.tag),
                title: SharedString::from(alert.title),
                body: SharedString::from(alert.body),
                actions: Vec::new(),
            },
            cx,
        );
    }

    /// Opens the chat a clicked notification named, at its message. While
    /// the app is locked it waits for the unlock.
    pub(crate) fn open_alert(&mut self, tag: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some((key, message)) = read_tag(tag) else {
            return;
        };
        window.activate_window();
        if let Some(lock) = &mut self.lock {
            lock.waiting = Some((key, message));
            cx.notify();
            return;
        }
        if self.store().chat(&key).is_some() {
            self.show_chat(key, Some(message), window, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chirpy_core::model::Chat;

    const PERSON: &str = "15550100001@s.whatsapp.net";

    fn message(from_me: bool) -> Message {
        let mut message = crate::demo::demo_message(PERSON, "m1", 100, "See you at seven", None);
        message.from_me = from_me;
        message
    }

    fn store(muted: bool, locked: bool) -> (Store, ChatKey, Profile) {
        let account = AccountId::first();
        let mut store = Store::new();
        store.add_account(account.clone());
        let mut chat = Chat::new(PERSON.into(), "Mara".into());
        chat.muted_until = muted.then_some(i64::MAX);
        chat.locked = locked;
        store.apply(&account, &Event::Chats(vec![chat]));
        let key = ChatKey::new(account.clone(), PERSON);
        let profile = Profile::new(account, "Work", Default::default());
        (store, key, profile)
    }

    fn seen(key: Option<&ChatKey>) -> Seen<'_> {
        Seen {
            focused: true,
            open: key,
            locked: false,
            content: true,
            number: Some("Work"),
        }
    }

    #[test]
    fn a_message_names_its_chat_and_number() {
        let (store, key, profile) = store(false, false);
        let alert = alert(
            &store,
            &profile,
            &key,
            &message(false),
            seen(None),
            0,
            Locale::English,
        )
        .unwrap();
        assert_eq!(alert.title, "Mara · Work");
        assert_eq!(alert.body, "See you at seven");
        assert_eq!(read_tag(&alert.tag), Some((key, "m1".to_owned())));
    }

    #[test]
    fn the_chat_being_read_muted_or_own_messages_stay_quiet() {
        let (store, key, mut profile) = store(false, false);
        let quiet = |store: &Store, profile: &Profile, message: Message, seen: Seen<'_>| {
            alert(store, profile, &key, &message, seen, 0, Locale::English).is_none()
        };
        assert!(quiet(&store, &profile, message(true), seen(None)));
        assert!(quiet(&store, &profile, message(false), seen(Some(&key))));
        let away = Seen {
            focused: false,
            ..seen(Some(&key))
        };
        assert!(!quiet(&store, &profile, message(false), away));
        profile.notifications = false;
        assert!(quiet(&store, &profile, message(false), seen(None)));
        // A hidden number is silent even with its notifications on.
        profile.notifications = true;
        profile.hidden = true;
        assert!(quiet(&store, &profile, message(false), seen(None)));
        let (muted, key, profile) = self::store(true, false);
        assert!(
            alert(
                &muted,
                &profile,
                &key,
                &message(false),
                seen(None),
                0,
                Locale::English
            )
            .is_none()
        );
    }

    #[test]
    fn hidden_text_locks_and_locked_chats_say_only_a_message_arrived() {
        let (store, key, profile) = store(false, false);
        for seen in [
            Seen {
                content: false,
                ..seen(None)
            },
            Seen {
                locked: true,
                ..seen(None)
            },
        ] {
            let alert = alert(
                &store,
                &profile,
                &key,
                &message(false),
                seen,
                0,
                Locale::English,
            )
            .unwrap();
            assert_eq!(
                (alert.title.as_str(), alert.body.as_str()),
                ("Work", "New message")
            );
        }
        let (locked, key, profile) = self::store(false, true);
        let alert = alert(
            &locked,
            &profile,
            &key,
            &message(false),
            seen(None),
            0,
            Locale::English,
        )
        .unwrap();
        assert!(!alert.title.contains("Mara") && !alert.body.contains("seven"));
    }

    #[test]
    fn tags_from_elsewhere_are_ignored() {
        assert_eq!(read_tag("other|1|chat|m"), None);
        assert_eq!(read_tag("chirpy|1|chat"), None);
    }
}
