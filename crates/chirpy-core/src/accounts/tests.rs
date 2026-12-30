//! Two mock accounts through the manager and the store: no network, no
//! keyring, no window. Every number and name here is made up.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use super::*;
use crate::backend::LinkStatus;
use crate::model::Chat;
use crate::store::{Folder, InboxTab, PhoneAway, Selection};

#[derive(Default)]
struct Line {
    sent: Vec<Command>,
    pending: Vec<Event>,
    started: bool,
    stopped: bool,
}

struct Mock(Rc<RefCell<Line>>);

impl WaClient for Mock {
    fn send(&self, command: Command) {
        self.0.borrow_mut().sent.push(command);
    }

    fn poll(&mut self) -> Vec<Event> {
        std::mem::take(&mut self.0.borrow_mut().pending)
    }

    fn start(&mut self) {
        self.0.borrow_mut().started = true;
    }

    fn stop(&mut self) {
        self.0.borrow_mut().stopped = true;
    }
}

#[derive(Default)]
struct Mocks {
    lines: HashMap<AccountId, Rc<RefCell<Line>>>,
    forgotten: Vec<AccountId>,
}

impl ClientFactory for Mocks {
    type Client = Mock;

    fn spawn(&mut self, account: &AccountId) -> std::io::Result<Mock> {
        let line = Rc::new(RefCell::new(Line::default()));
        self.lines.insert(account.clone(), line.clone());
        Ok(Mock(line))
    }

    fn forget(&mut self, account: &AccountId) {
        self.forgotten.push(account.clone());
    }
}

fn id(value: &str) -> AccountId {
    AccountId(value.into())
}

fn line(manager: &AccountManager<Mocks>, account: &str) -> Rc<RefCell<Line>> {
    manager.factory().lines[&id(account)].clone()
}

fn deliver(manager: &AccountManager<Mocks>, account: &str, event: Event) {
    line(manager, account).borrow_mut().pending.push(event);
}

fn chat(id: &str, activity: i64) -> Chat {
    let mut chat = Chat::new(id.into(), format!("Chat {id}"));
    chat.last_activity = activity;
    chat
}

/// Two accounts, "Personal" (1) and "Work" (2), started, with chats.
fn two_accounts() -> AccountManager<Mocks> {
    let mut roster = Roster::default();
    roster.allocate("Personal");
    roster.allocate("Work");
    let mut manager = AccountManager::new(Mocks::default(), roster, None).unwrap();
    manager.start();

    let mut shared = chat("100@s.whatsapp.net", 50);
    shared.unread = 2;
    let mut pinned_old = chat("101@s.whatsapp.net", 10);
    pinned_old.pinned = true;
    pinned_old.pinned_at = 5;
    let mut archived = chat("102@s.whatsapp.net", 90);
    archived.archived = true;
    archived.unread = 1;
    let mut locked = chat("103@s.whatsapp.net", 95);
    locked.locked = true;
    locked.unread = 4;
    deliver(
        &manager,
        "1",
        Event::Chats(vec![shared, pinned_old, archived, locked]),
    );

    // The same contact is also a chat in Work: two chats, one per account.
    let mut also_shared = chat("100@s.whatsapp.net", 70);
    also_shared.marked_unread = true;
    let mut group = chat("200-1@g.us", 60);
    group.unread = 3;
    group.unread_mention = Some("m1".into());
    group.labels = vec!["7".into()];
    let tie = chat("201@s.whatsapp.net", 50);
    deliver(&manager, "2", Event::Chats(vec![also_shared, group, tie]));
    manager.poll();
    manager
}

#[test]
fn every_event_is_tagged_with_its_account() {
    let mut manager = two_accounts();
    deliver(&manager, "2", Event::Link(LinkStatus::Connected));
    deliver(&manager, "1", Event::Link(LinkStatus::Connecting));
    let events = manager.poll();
    let tags: Vec<(&str, bool)> = events
        .iter()
        .map(|(account, event)| {
            (
                account.as_str(),
                matches!(event, Event::Link(LinkStatus::Connected)),
            )
        })
        .collect();
    // Account order, whatever order they arrived in.
    assert_eq!(tags, [("1", false), ("2", true)]);
    let store = manager.store();
    assert_eq!(
        store.account(&id("1")).unwrap().link,
        LinkStatus::Connecting
    );
    assert_eq!(store.account(&id("2")).unwrap().link, LinkStatus::Connected);
    assert!(line(&manager, "1").borrow().started);
    assert!(line(&manager, "2").borrow().started);
}

#[test]
fn the_inbox_mixes_accounts_by_latest_activity() {
    let manager = two_accounts();
    let inbox = manager.store().chats(&Selection::Inbox);
    let listed: Vec<(&str, &str)> = inbox
        .iter()
        .map(|key| (key.account.as_str(), key.chat.as_str()))
        .collect();
    assert_eq!(
        listed,
        [
            ("2", "100@s.whatsapp.net"),
            ("2", "200-1@g.us"),
            // A tie at 50 goes to the earlier account.
            ("1", "100@s.whatsapp.net"),
            ("2", "201@s.whatsapp.net"),
            ("1", "101@s.whatsapp.net"),
        ],
        "archived and locked chats stay out of the inbox"
    );
}

#[test]
fn reordering_accounts_reorders_ties_and_the_roster() {
    let mut manager = two_accounts();
    manager.reorder(&[id("2"), id("1")]);
    let inbox = manager.store().chats(&Selection::Inbox);
    assert_eq!(inbox[2], ChatKey::new(id("2"), "201@s.whatsapp.net"));
    assert_eq!(inbox[3], ChatKey::new(id("1"), "100@s.whatsapp.net"));
    assert_eq!(manager.roster().order(), [id("2"), id("1")]);
}

#[test]
fn an_account_folder_puts_pins_first() {
    let manager = two_accounts();
    let personal = manager.store().chats(&Selection::Account {
        id: id("1"),
        folder: Folder::Chats,
    });
    assert_eq!(
        personal,
        [
            ChatKey::new(id("1"), "101@s.whatsapp.net"),
            ChatKey::new(id("1"), "100@s.whatsapp.net"),
        ]
    );
    let archived = manager.store().chats(&Selection::Account {
        id: id("1"),
        folder: Folder::Archived,
    });
    assert_eq!(archived, [ChatKey::new(id("1"), "102@s.whatsapp.net")]);
    let groups = manager.store().chats(&Selection::Account {
        id: id("2"),
        folder: Folder::Groups,
    });
    assert_eq!(groups, [ChatKey::new(id("2"), "200-1@g.us")]);
    // The locked chat is listed in its own folder and nowhere else.
    let locked = manager.store().chats(&Selection::Account {
        id: id("1"),
        folder: Folder::Locked,
    });
    assert_eq!(locked, [ChatKey::new(id("1"), "103@s.whatsapp.net")]);
    assert!(!personal.contains(&locked[0]) && !archived.contains(&locked[0]));
}

#[test]
fn unread_and_mentions_are_counted_per_account_and_everywhere() {
    let manager = two_accounts();
    let store = manager.store();
    // Personal: the shared chat and the archived one; the locked chat never.
    assert_eq!(store.unread_chats(&id("1")), 2);
    // Work: one marked unread, one group with unread messages.
    assert_eq!(store.unread_chats(&id("2")), 2);
    assert_eq!(store.unread_everywhere(), 4);
    assert_eq!(store.mentions_everywhere(), 1);
    assert_eq!(
        store.chats(&Selection::Mentions),
        [ChatKey::new(id("2"), "200-1@g.us")]
    );
    let label = crate::store::LabelKey {
        account: id("2"),
        id: "7".into(),
    };
    assert_eq!(
        store.chats(&Selection::Label(label)),
        [ChatKey::new(id("2"), "200-1@g.us")]
    );
}

#[test]
fn a_chat_update_moves_it_and_a_removal_drops_it() {
    let mut manager = two_accounts();
    let mut newer = chat("101@s.whatsapp.net", 500);
    newer.unread = 1;
    deliver(&manager, "1", Event::ChatUpdated(Box::new(newer)));
    deliver(
        &manager,
        "2",
        Event::ChatRemoved {
            chat: "201@s.whatsapp.net".into(),
        },
    );
    manager.poll();
    let inbox = manager.store().chats(&Selection::Inbox);
    assert_eq!(inbox[0], ChatKey::new(id("1"), "101@s.whatsapp.net"));
    assert!(!inbox.contains(&ChatKey::new(id("2"), "201@s.whatsapp.net")));
    assert_eq!(manager.store().unread_chats(&id("1")), 3);
}

#[test]
fn a_reply_goes_out_from_the_account_that_owns_the_chat() {
    let manager = two_accounts();
    // The same contact in both accounts: each reply stays in its own.
    for owner in ["1", "2"] {
        let key = ChatKey::new(id(owner), "100@s.whatsapp.net");
        assert_eq!(manager.store().reply_owner(&key), Some(&id(owner)));
        assert!(manager.send_in_chat(
            &key,
            Command::SendText {
                chat: key.chat.clone(),
                text: "synthetic".into(),
                quoting: None,
                mentions: Vec::new(),
                preview: None,
            },
        ));
    }
    for owner in ["1", "2"] {
        let line = line(&manager, owner);
        let sent = &line.borrow().sent;
        assert_eq!(sent.len(), 1, "account {owner}");
        assert!(matches!(sent[0], Command::SendText { .. }));
    }
    // A chat whose account is gone is sent from nowhere.
    let orphan = ChatKey::new(id("9"), "100@s.whatsapp.net");
    assert_eq!(manager.store().reply_owner(&orphan), None);
    assert!(!manager.send_in_chat(&orphan, Command::Reconnect));
}

#[test]
fn the_phone_away_warning_counts_whole_days() {
    let mut manager = two_accounts();
    let now = 1_800_000_000;
    let day = 86_400;
    deliver(&manager, "1", Event::PhoneSeen { at: now - 3 * day });
    deliver(&manager, "2", Event::PhoneSeen { at: now - 10 * day });
    // An older report never moves the time back.
    deliver(&manager, "2", Event::PhoneSeen { at: now - 20 * day });
    manager.poll();
    let store = manager.store();
    assert_eq!(store.phone_away(&id("1"), now), PhoneAway::Fine);
    assert_eq!(store.phone_away(&id("2"), now), PhoneAway::Days(10));
    assert_eq!(store.phone_away(&id("9"), now), PhoneAway::Fine);
}

#[test]
fn adding_labels_tints_and_starts_an_account() {
    let mut manager = two_accounts();
    let added = manager.add("Shop").unwrap();
    assert_eq!(added, id("3"));
    let profile = manager.roster().profile(&added).unwrap();
    assert_eq!(profile.label, "Shop");
    assert_eq!(profile.tint, Tint::Amber);
    assert!(line(&manager, "3").borrow().started);
    manager.set_label(&added, "Store");
    manager.set_tint(&added, Tint::Purple);
    let profile = manager.roster().profile(&added).unwrap();
    assert_eq!(
        (profile.label.as_str(), profile.tint),
        ("Store", Tint::Purple)
    );
}

#[test]
fn removing_waits_for_the_account_then_forgets_it() {
    let mut manager = two_accounts();
    manager.remove(&id("2"));
    assert!(matches!(
        line(&manager, "2").borrow().sent[..],
        [Command::RemoveAccount]
    ));
    // Still listed until it reports it is done.
    manager.poll();
    assert_eq!(manager.roster().order(), [id("1"), id("2")]);

    let work = line(&manager, "2");
    deliver(&manager, "2", Event::AccountRemoved);
    let events = manager.poll();
    assert!(matches!(events[..], [(_, Event::AccountRemoved)]));
    assert!(work.borrow().stopped);
    assert_eq!(manager.factory().forgotten, [id("2")]);
    assert_eq!(manager.roster().order(), [id("1")]);
    assert!(manager.store().account(&id("2")).is_none());
    assert!(
        manager
            .store()
            .chats(&Selection::Inbox)
            .iter()
            .all(|key| key.account == id("1"))
    );
}

#[test]
fn unlinking_keeps_the_account() {
    let mut manager = two_accounts();
    manager.unlink(&id("1"));
    assert!(matches!(
        line(&manager, "1").borrow().sent[..],
        [Command::Unlink]
    ));
    manager.poll();
    assert_eq!(manager.roster().order(), [id("1"), id("2")]);
}

#[test]
fn the_roster_round_trips_and_adopts_the_egui_order() {
    let root = tempfile::tempdir().unwrap();
    let dirs = AppDirs::under(root.path());
    assert_eq!(Roster::load(&dirs).unwrap(), Roster::default());

    std::fs::create_dir_all(&dirs.config).unwrap();
    std::fs::write(
        dirs.accounts_file(),
        r#"{"next_id":5,"active":"3","order":["3","1","../x","3"]}"#,
    )
    .unwrap();
    let adopted = Roster::load(&dirs).unwrap();
    assert_eq!(adopted.order(), [id("3"), id("1")]);
    assert_eq!(adopted.next_id, 4);
    assert_eq!(adopted.accounts[1].tint, Tint::Blue);

    let mut manager = AccountManager::new(Mocks::default(), adopted, Some(dirs.clone())).unwrap();
    manager.add("New").unwrap();
    let saved = Roster::load(&dirs).unwrap();
    assert_eq!(saved.order(), [id("3"), id("1"), id("4")]);
    assert_eq!(saved.profile(&id("4")).unwrap().label, "New");
}

#[test]
fn switches_default_on_shift_moves_one_place_and_survive_a_restart() {
    let root = tempfile::tempdir().unwrap();
    let dirs = AppDirs::under(root.path());
    // A roster written before the switches existed reads them as on.
    std::fs::create_dir_all(&dirs.config).unwrap();
    std::fs::write(
        Roster::file(&dirs),
        r#"{"next_id":3,"accounts":[{"id":"1","label":"A","tint":"zinc"},{"id":"2"}]}"#,
    )
    .unwrap();
    let roster = Roster::load(&dirs).unwrap();
    assert!(
        roster
            .accounts
            .iter()
            .all(|p| p.notifications && p.read_receipts)
    );

    let mut manager = AccountManager::new(Mocks::default(), roster, Some(dirs.clone())).unwrap();
    manager.edit(&id("2"), |profile| {
        profile.notifications = false;
        profile.read_receipts = false;
        profile.id = id("9");
    });
    manager.shift(&id("2"), -1);
    manager.shift(&id("2"), -1);
    assert_eq!(manager.roster().order(), [id("2"), id("1")]);
    manager.shift(&id("2"), 5);
    assert_eq!(manager.roster().order(), [id("1"), id("2")]);

    let saved = Roster::load(&dirs).unwrap();
    let work = saved
        .profile(&id("2"))
        .expect("an edit cannot change the id");
    assert!(!work.notifications && !work.read_receipts);
    assert_eq!(saved.order(), [id("1"), id("2")]);
    assert_eq!(manager.archive_size(&id("1")), None);
}

#[test]
fn quitting_asks_every_account_before_waiting_for_any() {
    let mut manager = two_accounts();
    let busy = manager.quit(Instant::now());
    assert_eq!(busy, 0);
    assert!(line(&manager, "1").borrow().stopped);
    assert!(line(&manager, "2").borrow().stopped);
}

#[test]
fn another_number_answers_a_person_only_when_asked() {
    let manager = two_accounts();
    let person = ChatKey::new(id("1"), "100@s.whatsapp.net");
    let text = |chat: &str| Command::MarkUnread(chat.into());
    // From the owner, as send_in_chat would.
    assert!(manager.send_from(&id("1"), &person, text("100@s.whatsapp.net")));
    // From Work, chosen by the person.
    assert!(manager.send_from(&id("2"), &person, text("100@s.whatsapp.net")));
    assert_eq!(line(&manager, "1").borrow().sent.len(), 1);
    assert_eq!(line(&manager, "2").borrow().sent.len(), 1);

    // A group is never answered from a number that may not be in it.
    let group = ChatKey::new(id("2"), "200-1@g.us");
    assert!(!manager.send_from(&id("1"), &group, text("200-1@g.us")));
    // Nor from a number that is not listed.
    assert!(!manager.send_from(&id("9"), &person, text("100@s.whatsapp.net")));
    assert_eq!(line(&manager, "1").borrow().sent.len(), 1);
}

#[test]
fn inbox_tabs_filter_by_state_and_number() {
    let manager = two_accounts();
    let store = manager.store();
    let keys = |tab, number: Option<&str>, open: Option<&ChatKey>| -> Vec<(String, String)> {
        let number = number.map(id);
        store
            .inbox(tab, number.as_ref(), open)
            .into_iter()
            .map(|key| (key.account.as_str().to_owned(), key.chat.to_string()))
            .collect()
    };
    let pair = |a: &str, c: &str| (a.to_owned(), c.to_owned());
    assert_eq!(
        keys(InboxTab::Unread, None, None),
        [
            pair("2", "100@s.whatsapp.net"),
            pair("2", "200-1@g.us"),
            pair("1", "100@s.whatsapp.net"),
        ]
    );
    assert_eq!(
        keys(InboxTab::Mentions, None, None),
        [pair("2", "200-1@g.us")]
    );
    assert_eq!(
        keys(InboxTab::All, Some("1"), None),
        [
            pair("1", "100@s.whatsapp.net"),
            pair("1", "101@s.whatsapp.net")
        ]
    );
    // A read chat that is open stays in the unread and mentions tabs.
    assert_eq!(
        keys(
            InboxTab::Mentions,
            Some("1"),
            Some(&ChatKey::new(id("1"), "100@s.whatsapp.net"))
        ),
        [pair("1", "100@s.whatsapp.net")]
    );
    let open = ChatKey::new(id("1"), "101@s.whatsapp.net");
    assert_eq!(
        keys(InboxTab::Unread, Some("1"), Some(&open)),
        [
            pair("1", "100@s.whatsapp.net"),
            pair("1", "101@s.whatsapp.net")
        ]
    );
}

/// Every unread chat in the inbox is reached by stepping to the next unread
/// one, from anywhere, in either direction.
#[test]
fn the_next_unread_chat_wraps_both_ways() {
    let manager = two_accounts();
    let store = manager.store();
    let inbox = store.inbox(InboxTab::All, None, None);
    let unread: Vec<ChatKey> = inbox
        .iter()
        .filter(|key| store.chat(key).is_some_and(crate::store::is_unread))
        .cloned()
        .collect();
    assert_eq!(unread.len(), 3);
    for forward in [true, false] {
        let mut seen = Vec::new();
        let mut at: Option<ChatKey> = None;
        for _ in 0..unread.len() {
            at = store.next_unread(&inbox, at.as_ref(), forward);
            seen.push(at.clone().expect("an unread chat"));
        }
        let mut sorted = seen.clone();
        sorted.sort_by_key(|key| inbox.iter().position(|k| k == key));
        sorted.dedup();
        assert_eq!(sorted, unread, "forward {forward}: every unread chat once");
    }
    // From the last unread chat going down, it wraps to the first.
    let last = unread.last().unwrap();
    assert_eq!(
        store.next_unread(&inbox, Some(last), true).as_ref(),
        unread.first()
    );
    assert_eq!(
        store
            .next_unread(&inbox, Some(unread.first().unwrap()), false)
            .as_ref(),
        Some(last)
    );
    assert_eq!(store.next_unread(&[], None, true), None);
}

#[test]
fn recency_follows_local_days() {
    use crate::store::{Recency, recency};
    let now = 1_766_000_000;
    assert_eq!(recency(now, now), Recency::Today);
    assert_eq!(recency(now - 2 * 86_400, now), Recency::Earlier);
    let yesterday = crate::util::day_key(now - 86_400).unwrap();
    let (start, _) = crate::util::day_bounds(yesterday).unwrap();
    assert_eq!(recency(start, now), Recency::Yesterday);
    assert_eq!(recency(start - 1, now), Recency::Earlier);
}

/// The badge counts unread chats across numbers, leaving out archived, muted
/// and locked ones, as the phone's own count does.
#[test]
fn the_badge_counts_unread_chats_that_are_not_set_aside() {
    let manager = two_accounts();
    let base = manager.store().badge_count(0);
    // The fixture's unread archived chat is in the list's count, not here.
    assert_eq!(base + 1, manager.store().unread_everywhere());
    let account = manager.store().accounts().next().unwrap().0.clone();
    let mut store = manager.store().clone();
    for (index, set_aside) in [
        |chat: &mut Chat| chat.archived = true,
        |chat: &mut Chat| chat.muted_until = Some(i64::MAX),
        |chat: &mut Chat| chat.locked = true,
    ]
    .into_iter()
    .enumerate()
    {
        let mut extra = chat(&format!("90{index}@s.whatsapp.net"), 5);
        extra.unread = 1;
        let mut aside = extra.clone();
        aside.id = format!("80{index}@s.whatsapp.net");
        set_aside(&mut aside);
        store.apply(&account, &Event::ChatUpdated(Box::new(extra)));
        store.apply(&account, &Event::ChatUpdated(Box::new(aside)));
        assert_eq!(store.badge_count(0), base + index + 1);
    }
}

#[test]
fn a_new_chat_is_filed_and_listed_once() {
    let mut manager = two_accounts();
    let number = "15550100999@s.whatsapp.net";
    let key = ChatKey::new(id("2"), number);
    assert!(manager.store().chat(&key).is_none());
    assert!(manager.ensure_chat(&id("2"), number, "+1 555 0100 999"));
    assert!(manager.store().chat(&key).is_some());
    // A second ask changes nothing and sends nothing more.
    assert!(manager.ensure_chat(&id("2"), number, "+1 555 0100 999"));
    let line = line(&manager, "2");
    let sent = line.borrow();
    let ensured = sent
        .sent
        .iter()
        .filter(|command| matches!(command, Command::EnsureChat { .. }))
        .count();
    assert_eq!(ensured, 1);
    assert!(!manager.ensure_chat(&id("9"), number, "x"));
}

#[test]
fn a_wake_from_sleep_reaches_every_account() {
    let manager = two_accounts();
    manager.resumed();
    for account in ["1", "2"] {
        let line = line(&manager, account);
        let resumed = line
            .borrow()
            .sent
            .iter()
            .filter(|command| matches!(command, Command::Resumed))
            .count();
        assert_eq!(resumed, 1, "account {account}");
    }
}

#[test]
fn the_download_folder_and_proxy_reach_every_account_including_later_ones() {
    const PROXY: &str = "socks5h://127.0.0.1:9050";
    let mut manager = two_accounts();
    let folder = std::path::PathBuf::from("/downloads");
    manager.set_download_folder(Some(folder.clone()));
    manager.set_proxy(PROXY);
    // The same proxy again changes nothing, so nothing reconnects.
    manager.set_proxy(PROXY);
    // How many times each was sent to `account`.
    let counts = |manager: &AccountManager<Mocks>, account: &str| {
        let line = line(manager, account);
        let line = line.borrow();
        let proxies = line
            .sent
            .iter()
            .filter(|command| matches!(command, Command::SetProxy(proxy) if proxy == PROXY))
            .count();
        let folders = line
            .sent
            .iter()
            .filter(|command| {
                matches!(command, Command::SetDownloadFolder(Some(path)) if *path == folder)
            })
            .count();
        (proxies, folders)
    };
    assert_eq!(counts(&manager, "1"), (1, 1));
    assert_eq!(counts(&manager, "2"), (1, 1));
    let added = manager.add("New").unwrap();
    assert_eq!(counts(&manager, added.as_str()), (1, 1));
}

#[test]
fn keeping_chats_archived_reaches_every_account_including_later_ones() {
    let mut manager = two_accounts();
    manager.set_keep_chats_archived(false);
    // Saying it again changes nothing, so nothing is sent twice.
    manager.set_keep_chats_archived(false);
    let told = |manager: &AccountManager<Mocks>, account: &str| {
        line(manager, account)
            .borrow()
            .sent
            .iter()
            .filter(|command| matches!(command, Command::SetKeepChatsArchived(false)))
            .count()
    };
    assert_eq!(told(&manager, "1"), 1);
    assert_eq!(told(&manager, "2"), 1);
    let added = manager.add("New").unwrap();
    assert_eq!(told(&manager, added.as_str()), 1);
}

#[test]
fn the_interface_language_reaches_every_account_including_later_ones() {
    use crate::i18n::Locale;
    let mut manager = two_accounts();
    manager.set_locale(Locale::Dutch);
    // Saying it again changes nothing, so nothing is sent twice.
    manager.set_locale(Locale::Dutch);
    let told = |manager: &AccountManager<Mocks>, account: &str| {
        let line = line(manager, account);
        let line = line.borrow();
        line.sent
            .iter()
            .filter(|command| matches!(command, Command::SetLocale(Locale::Dutch)))
            .count()
    };
    assert_eq!(told(&manager, "1"), 1);
    assert_eq!(told(&manager, "2"), 1);
    let added = manager.add("New").unwrap();
    assert_eq!(told(&manager, added.as_str()), 1);
    manager.set_locale(Locale::German);
    assert_eq!(told(&manager, "1"), 1);
}

#[test]
fn a_hidden_account_leaves_the_inbox_and_counts_but_keeps_its_folder() {
    let mut manager = two_accounts();
    manager.set_hidden(&id("2"), true);
    let store = manager.store();
    assert!(store.is_hidden(&id("2")));
    assert_eq!(
        manager
            .roster()
            .shown()
            .map(|p| p.id.clone())
            .collect::<Vec<_>>(),
        [id("1")]
    );
    // Only Personal's chats and counts remain in the shared views.
    assert!(
        store
            .chats(&Selection::Inbox)
            .iter()
            .all(|key| key.account == id("1"))
    );
    assert_eq!(store.unread_everywhere(), 2);
    assert_eq!(store.mentions_everywhere(), 0);
    assert!(store.chats(&Selection::Mentions).is_empty());
    assert_eq!(
        store.badge_count(0),
        store.unread_chats(&id("1")) - 1,
        "the archived chat stays off the badge"
    );
    // Its own folder still answers, for Settings and a chat link.
    assert_eq!(store.unread_chats(&id("2")), 2);

    manager.set_hidden(&id("2"), false);
    assert_eq!(manager.store().unread_everywhere(), 4);
}

#[test]
fn hidden_survives_a_restart_and_older_rosters_read_it_as_shown() {
    let root = tempfile::tempdir().unwrap();
    let dirs = AppDirs::under(root.path());
    std::fs::create_dir_all(&dirs.config).unwrap();
    std::fs::write(
        Roster::file(&dirs),
        r#"{"next_id":3,"accounts":[{"id":"1"},{"id":"2"}]}"#,
    )
    .unwrap();
    let roster = Roster::load(&dirs).unwrap();
    assert!(roster.accounts.iter().all(|p| !p.hidden));

    let mut manager = AccountManager::new(Mocks::default(), roster, Some(dirs.clone())).unwrap();
    manager.set_hidden(&id("1"), true);
    let saved = Roster::load(&dirs).unwrap();
    assert!(saved.profile(&id("1")).unwrap().hidden);
    // A shown number writes no flag, so older builds read the file as it was.
    let text = std::fs::read_to_string(Roster::file(&dirs)).unwrap();
    assert_eq!(text.matches("hidden").count(), 1);

    let reopened = AccountManager::new(Mocks::default(), saved, None).unwrap();
    assert!(reopened.store().is_hidden(&id("1")));
    assert!(!reopened.store().is_hidden(&id("2")));
}
