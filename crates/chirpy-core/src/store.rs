//! One view of every linked account's chats, for any interface.
//!
//! The store is fed the tagged events of every account
//! ([`Store::apply`]) and answers the questions a chat list asks: one
//! account's folder, the unified inbox across accounts, the chats that
//! mention us, a label's chats, unread counts, each account's link status
//! and when its phone was last heard from. It holds no messages: those stay
//! in each account's archive.
//!
//! A chat is always known by its account and its id together ([`ChatKey`]):
//! the same contact can be a chat in two accounts, and a reply goes out
//! through the account that owns the chat ([`Store::reply_owner`]), never
//! another.

use std::collections::{HashMap, HashSet};

use indexmap::IndexMap;

use crate::backend::{Event, LinkStatus};
use crate::model::{AccountId, Chat, ChatId, ChatKind, Contact, Label};

/// WhatsApp unlinks a companion when the phone has been away this long.
pub const PHONE_UNLINK_DAYS: i64 = 14;

/// From how many days away the phone is worth a warning.
pub const PHONE_WARNING_DAYS: i64 = 7;

/// A chat in one account.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ChatKey {
    /// The account the chat belongs to, and the one replies go out from.
    pub account: AccountId,
    /// The chat's id inside that account.
    pub chat: ChatId,
}

impl ChatKey {
    /// The chat `chat` of `account`.
    pub fn new(account: AccountId, chat: impl Into<ChatId>) -> Self {
        Self {
            account,
            chat: chat.into(),
        }
    }
}

/// A WhatsApp label in one account (labels are per account).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct LabelKey {
    /// The account the label belongs to.
    pub account: AccountId,
    /// The label's id in that account.
    pub id: String,
}

/// The folders of one account's chat list.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Folder {
    /// Every chat that is neither archived nor locked.
    Chats,
    /// The groups among them.
    Groups,
    /// Archived chats.
    Archived,
    /// Favourite chats (WhatsApp's Favorites).
    Starred,
    /// Locked chats, which no other list shows. The window lists them only
    /// once the person has given their code.
    Locked,
}

/// What a chat list shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Selection {
    /// Every account's chats, newest activity first.
    Inbox,
    /// Every account's chats with an unread mention of us.
    Mentions,
    /// One account's folder.
    Account {
        /// The account.
        id: AccountId,
        /// Which of its folders.
        folder: Folder,
    },
    /// The chats carrying one label.
    Label(LabelKey),
}

/// Which of the inbox's chats a tab shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum InboxTab {
    /// Chats with unread messages or marked unread.
    Unread,
    /// Chats with an unread mention of us.
    Mentions,
    /// Every chat in the inbox.
    #[default]
    All,
}

/// Which of the inbox's day groups a time falls in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Recency {
    /// The local calendar day of `now`.
    Today,
    /// The local day before it.
    Yesterday,
    /// Any day before that (or a time that has no local day).
    Earlier,
}

/// The day group of `unix_seconds` as seen at `now`, by local calendar day.
pub fn recency(unix_seconds: i64, now: i64) -> Recency {
    let (Some(day), Some(today)) = (
        crate::util::day_key(unix_seconds),
        crate::util::day_key(now),
    ) else {
        return Recency::Earlier;
    };
    if day >= today {
        Recency::Today
    } else if today.yesterday().is_ok_and(|yesterday| day == yesterday) {
        Recency::Yesterday
    } else {
        Recency::Earlier
    }
}

/// What the store knows of one account.
#[derive(Clone, Debug)]
pub struct AccountState {
    /// The link to the phone.
    pub link: LinkStatus,
    /// Our own id, once linked.
    pub me: Option<String>,
    /// Our privacy id (`@lid`), when known.
    pub me_lid: Option<String>,
    /// Our profile name, when WhatsApp has told us.
    pub name: Option<String>,
    /// Our About text.
    pub about: Option<String>,
    /// When the phone was last heard from, in Unix seconds.
    pub phone_seen: Option<i64>,
    /// The account's chats by id.
    pub chats: HashMap<ChatId, Chat>,
    /// The account's labels, in the phone's order.
    pub labels: Vec<Label>,
    /// The account's quick replies, by shortcut.
    pub quick_replies: Vec<crate::model::QuickReply>,
    /// The people the account knows, by id.
    pub contacts: HashMap<String, Contact>,
}

impl Default for AccountState {
    fn default() -> Self {
        Self {
            link: LinkStatus::Starting,
            me: None,
            me_lid: None,
            name: None,
            about: None,
            phone_seen: None,
            chats: HashMap::new(),
            labels: Vec::new(),
            quick_replies: Vec::new(),
            contacts: HashMap::new(),
        }
    }
}

/// How long the phone has been away, for the unlink warning.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PhoneAway {
    /// Heard from within [`PHONE_WARNING_DAYS`], or never yet.
    Fine,
    /// Away this many whole days, at least [`PHONE_WARNING_DAYS`]; WhatsApp
    /// unlinks at [`PHONE_UNLINK_DAYS`].
    Days(i64),
}

/// Every account's chats, link status and phone, in the accounts' order.
#[derive(Clone, Debug, Default)]
pub struct Store {
    accounts: IndexMap<AccountId, AccountState>,
    /// Accounts kept out of sight: their chats leave the inbox, mentions
    /// and counts.
    hidden: HashSet<AccountId>,
}

impl Store {
    /// An empty store.
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds `account` at the end, or leaves it where it is.
    pub fn add_account(&mut self, account: AccountId) {
        self.accounts.entry(account).or_default();
    }

    /// Forgets `account` and its chats.
    pub fn remove_account(&mut self, account: &AccountId) {
        self.accounts.shift_remove(account);
        self.hidden.remove(account);
    }

    /// Keeps `account` out of the inbox, mentions and counts, or lets it
    /// back in.
    pub fn set_hidden(&mut self, account: &AccountId, hidden: bool) {
        if hidden {
            self.hidden.insert(account.clone());
        } else {
            self.hidden.remove(account);
        }
    }

    /// Whether `account` is kept out of sight.
    pub fn is_hidden(&self, account: &AccountId) -> bool {
        self.hidden.contains(account)
    }

    /// Puts the accounts in `order`; accounts it leaves out keep their
    /// relative order after the ones it names.
    pub fn reorder(&mut self, order: &[AccountId]) {
        let rank = |id: &AccountId| {
            order
                .iter()
                .position(|each| each == id)
                .unwrap_or(usize::MAX)
        };
        self.accounts.sort_by(|a, _, b, _| rank(a).cmp(&rank(b)));
    }

    /// The accounts, in order.
    pub fn accounts(&self) -> impl Iterator<Item = (&AccountId, &AccountState)> {
        self.accounts.iter()
    }

    /// What the store knows of `account`.
    pub fn account(&self, account: &AccountId) -> Option<&AccountState> {
        self.accounts.get(account)
    }

    /// Applies one of `account`'s events; answers whether a chat list or an
    /// account's status may have changed. Events of an account the store
    /// does not hold are ignored.
    pub fn apply(&mut self, account: &AccountId, event: &Event) -> bool {
        let Some(state) = self.accounts.get_mut(account) else {
            return false;
        };
        match event {
            Event::Link(link) => state.link = link.clone(),
            Event::Me {
                id,
                lid,
                name,
                about,
            } => {
                state.me = Some(id.clone());
                state.me_lid = lid.clone();
                state.name = name.clone();
                state.about = about.clone();
            }
            Event::Chats(chats) => {
                state.chats = chats
                    .iter()
                    .map(|chat| (chat.id.clone(), chat.clone()))
                    .collect();
            }
            Event::ChatUpdated(chat) => {
                state.chats.insert(chat.id.clone(), (**chat).clone());
            }
            Event::ChatRemoved { chat } => {
                state.chats.remove(chat);
            }
            Event::Labels(labels) => state.labels = labels.clone(),
            Event::QuickReplies(replies) => state.quick_replies = replies.clone(),
            Event::Contacts(contacts) => {
                for contact in contacts {
                    state.contacts.insert(contact.id.clone(), contact.clone());
                }
            }
            Event::PhoneSeen { at } => {
                state.phone_seen = Some(state.phone_seen.map_or(*at, |seen| seen.max(*at)));
            }
            _ => return false,
        }
        true
    }

    /// What one account calls a person: the name saved with the contact,
    /// else their profile name (or `hint`, the one a message carried) with
    /// WhatsApp's tilde, else a chat's name that is more than digits, else
    /// the number. `None` only for an id that carries no number either.
    pub fn person_name(&self, account: &AccountId, id: &str, hint: Option<&str>) -> Option<String> {
        let state = self.accounts.get(account)?;
        let present = |name: Option<&str>| name.filter(|name| !name.is_empty()).map(str::to_owned);
        let contact = state.contacts.get(id);
        let saved = present(contact.and_then(|contact| contact.full_name.as_deref()));
        let called = present(contact.and_then(|contact| contact.push_name.as_deref()))
            .or_else(|| present(hint));
        if let Some(name) = saved.or_else(|| called.map(|name| format!("~{name}"))) {
            return Some(name);
        }
        let phone = crate::model::phone_of(id);
        if let Some(chat) = state.chats.get(id)
            && !chat.name.is_empty()
            && !crate::model::is_number_only(&chat.name)
        {
            return Some(chat.name.clone());
        }
        phone.map(crate::util::phone)
    }

    /// A chat, by key.
    pub fn chat(&self, key: &ChatKey) -> Option<&Chat> {
        self.accounts.get(&key.account)?.chats.get(&key.chat)
    }

    /// The account a reply in `key` must go out from: the chat's own, while
    /// it is still linked here. `None` when the account is gone.
    pub fn reply_owner(&self, key: &ChatKey) -> Option<&AccountId> {
        self.accounts.get_key_value(&key.account).map(|(id, _)| id)
    }

    /// The chats `selection` shows, in the order a list shows them.
    ///
    /// One account's folder puts pinned chats first (latest pin first), then
    /// the rest by latest activity, as the phone does. The inbox, mentions
    /// and labels mix accounts and order by latest activity alone, newest
    /// first; ties go to the earlier account, then the chat id, so the order
    /// is stable. Locked chats are listed only in their own folder.
    pub fn chats(&self, selection: &Selection) -> Vec<ChatKey> {
        let found: Vec<(&AccountId, &Chat)> = match selection {
            Selection::Inbox => self.every(|chat| !chat.archived),
            Selection::Mentions => self.every(|chat| chat.unread_mention.is_some()),
            Selection::Label(label) => self
                .accounts
                .get_key_value(&label.account)
                .into_iter()
                .flat_map(|(id, state)| state.chats.values().map(move |chat| (id, chat)))
                .filter(|(_, chat)| {
                    !chat.locked && !chat.is_parent_group && chat.labels.contains(&label.id)
                })
                .collect(),
            Selection::Account { id, folder } => self
                .accounts
                .get_key_value(id)
                .into_iter()
                .flat_map(|(id, state)| state.chats.values().map(move |chat| (id, chat)))
                .filter(|(_, chat)| in_folder(chat, *folder))
                .collect(),
        };
        self.ordered(found, matches!(selection, Selection::Account { .. }))
    }

    /// `found` as a list shows it: pins first when `pinned_first`, then by
    /// latest activity, ties to the earlier account, then the chat id.
    fn ordered(&self, mut found: Vec<(&AccountId, &Chat)>, pinned_first: bool) -> Vec<ChatKey> {
        let position = |id: &AccountId| self.accounts.get_index_of(id).unwrap_or(usize::MAX);
        found.sort_by(|(a_id, a), (b_id, b)| {
            let pins = if pinned_first {
                (b.pinned, b.pinned_at).cmp(&(a.pinned, a.pinned_at))
            } else {
                std::cmp::Ordering::Equal
            };
            pins.then(b.last_activity.cmp(&a.last_activity))
                .then(position(a_id).cmp(&position(b_id)))
                .then(a.id.cmp(&b.id))
        });
        found
            .into_iter()
            .map(|(account, chat)| ChatKey::new(account.clone(), chat.id.clone()))
            .collect()
    }

    /// The inbox under `tab`, from every account or only `number`, newest
    /// first. The unread and mentions tabs keep `open` listed once it is
    /// read, so opening a chat does not pull it out from under the reader.
    /// Mentions, like [`Selection::Mentions`], include archived chats.
    pub fn inbox(
        &self,
        tab: InboxTab,
        number: Option<&AccountId>,
        open: Option<&ChatKey>,
    ) -> Vec<ChatKey> {
        let is_open = |account: &AccountId, chat: &Chat| {
            open.is_some_and(|open| &open.account == account && open.chat == chat.id)
        };
        let found = self
            .every(|_| true)
            .into_iter()
            .filter(|(account, _)| number.is_none_or(|number| *account == number))
            .filter(|(account, chat)| match tab {
                InboxTab::All => !chat.archived,
                InboxTab::Unread => !chat.archived && (is_unread(chat) || is_open(account, chat)),
                InboxTab::Mentions => chat.unread_mention.is_some() || is_open(account, chat),
            })
            .collect();
        self.ordered(found, false)
    }

    /// The next unread chat in `keys` after `from` (or from the start),
    /// going down when `forward` and up otherwise, wrapping around. `from`
    /// itself is never the answer.
    pub fn next_unread(
        &self,
        keys: &[ChatKey],
        from: Option<&ChatKey>,
        forward: bool,
    ) -> Option<ChatKey> {
        let count = keys.len();
        let start = from.and_then(|from| keys.iter().position(|key| key == from));
        let step = |offset: usize| match (start, forward) {
            (Some(at), true) => (at + offset) % count,
            (Some(at), false) => (at + count - offset % count) % count,
            (None, true) => offset - 1,
            (None, false) => count - offset,
        };
        (1..=count)
            .map(step)
            .map(|index| &keys[index])
            .find(|key| Some(*key) != from && self.chat(key).is_some_and(is_unread))
            .cloned()
    }

    fn every(&self, keep: impl Fn(&Chat) -> bool) -> Vec<(&AccountId, &Chat)> {
        self.accounts
            .iter()
            .filter(|(id, _)| !self.is_hidden(id))
            .flat_map(|(id, state)| state.chats.values().map(move |chat| (id, chat)))
            .filter(|(_, chat)| !chat.locked && !chat.is_parent_group && keep(chat))
            .collect()
    }

    /// How many of `account`'s visible chats are unread.
    pub fn unread_chats(&self, account: &AccountId) -> usize {
        self.accounts.get(account).map_or(0, |state| {
            state
                .chats
                .values()
                .filter(|chat| !chat.locked && !chat.is_parent_group && is_unread(chat))
                .count()
        })
    }

    /// How many visible chats are unread across every shown account.
    pub fn unread_everywhere(&self) -> usize {
        self.accounts
            .keys()
            .filter(|id| !self.is_hidden(id))
            .map(|id| self.unread_chats(id))
            .sum()
    }

    /// The count on the Dock, launcher and tray: unread chats that are
    /// neither archived, muted nor locked, across every shown account. WhatsApp
    /// counts chats here, not the messages inside them.
    pub fn badge_count(&self, now: i64) -> usize {
        self.every(|chat| !chat.archived && !chat.muted(now) && is_unread(chat))
            .len()
    }

    /// How many visible chats hold an unread mention of us, everywhere.
    pub fn mentions_everywhere(&self) -> usize {
        self.every(|chat| chat.unread_mention.is_some()).len()
    }

    /// How long `account`'s phone has been away at `now` (Unix seconds).
    pub fn phone_away(&self, account: &AccountId, now: i64) -> PhoneAway {
        let Some(seen) = self
            .accounts
            .get(account)
            .and_then(|state| state.phone_seen)
        else {
            return PhoneAway::Fine;
        };
        let days = (now - seen).max(0) / 86_400;
        if days >= PHONE_WARNING_DAYS {
            PhoneAway::Days(days)
        } else {
            PhoneAway::Fine
        }
    }
}

/// Whether a chat counts as unread: unread messages, or marked unread.
pub fn is_unread(chat: &Chat) -> bool {
    chat.unread > 0 || chat.marked_unread
}

fn in_folder(chat: &Chat, folder: Folder) -> bool {
    // A community's parent shell is not a conversation: the Communities
    // page lists it.
    if chat.is_parent_group {
        return false;
    }
    if chat.locked {
        return folder == Folder::Locked;
    }
    match folder {
        Folder::Chats => !chat.archived,
        Folder::Groups => !chat.archived && chat.kind == ChatKind::Group,
        Folder::Archived => chat.archived,
        Folder::Starred => chat.favorite,
        Folder::Locked => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn our_identity_keeps_the_profile_name_and_about() {
        let account = AccountId::from("1");
        let mut store = Store::new();
        store.add_account(account.clone());
        let me = |name: Option<&str>, about: Option<&str>| Event::Me {
            id: "15550100001@s.whatsapp.net".into(),
            lid: None,
            name: name.map(str::to_owned),
            about: about.map(str::to_owned),
        };
        store.apply(&account, &me(Some("Alex"), Some("Busy")));
        let state = store.account(&account).unwrap();
        assert_eq!(state.name.as_deref(), Some("Alex"));
        assert_eq!(state.about.as_deref(), Some("Busy"));
        store.apply(&account, &me(Some("Alex"), None));
        assert_eq!(store.account(&account).unwrap().about, None);
    }

    #[test]
    fn a_person_is_named_as_the_account_knows_them() {
        let account = AccountId::from("1");
        let mut store = Store::new();
        store.add_account(account.clone());
        let saved = "15550100011@s.whatsapp.net";
        let pushed = "15550100012@s.whatsapp.net";
        let unknown = "15550100013@s.whatsapp.net";
        store.apply(
            &account,
            &Event::Contacts(vec![
                Contact {
                    id: saved.into(),
                    full_name: Some("Mara Okafor".into()),
                    push_name: Some("mara".into()),
                    saved: true,
                    ..Contact::default()
                },
                Contact {
                    id: pushed.into(),
                    push_name: Some("Kai".into()),
                    ..Contact::default()
                },
            ]),
        );
        let name = |id: &str, hint| store.person_name(&account, id, hint);
        assert_eq!(name(saved, None).as_deref(), Some("Mara Okafor"));
        assert_eq!(name(pushed, None).as_deref(), Some("~Kai"));
        assert_eq!(name(unknown, Some("Rosa")).as_deref(), Some("~Rosa"));
        assert_eq!(name(unknown, None), Some(crate::util::phone("15550100013")));
        assert_eq!(store.person_name(&AccountId::from("9"), saved, None), None);
    }

    #[test]
    fn a_community_parent_shell_is_listed_nowhere() {
        let account = AccountId::from("1");
        let mut store = Store::new();
        store.add_account(account.clone());
        let mut parent = Chat::new("120363000000000900@g.us".into(), "Riverside".into());
        parent.kind = ChatKind::Group;
        parent.is_parent_group = true;
        parent.unread = 3;
        let mut group = Chat::new("120363000000000901@g.us".into(), "News".into());
        group.kind = ChatKind::Group;
        store.apply(&account, &Event::Chats(vec![parent, group]));
        let listed = |selection| store.chats(&selection);
        let folder = |folder| Selection::Account {
            id: account.clone(),
            folder,
        };
        for selection in [
            Selection::Inbox,
            folder(Folder::Chats),
            folder(Folder::Groups),
        ] {
            let keys = listed(selection);
            assert_eq!(keys.len(), 1);
            assert_eq!(keys[0].chat, "120363000000000901@g.us");
        }
        assert_eq!(store.unread_chats(&account), 0);
        assert!(store.inbox(InboxTab::Unread, None, None).is_empty());
    }
}
