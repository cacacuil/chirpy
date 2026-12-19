//! Made-up accounts for `--demo`: what the design's expanded sidebar shows,
//! with no network, keyring or archive. Every name and number is invented;
//! the numbers are in the 555-01xx range set aside for fiction.
//!
//! An account added in the demo walks the linking flow: a made-up QR, a
//! made-up pairing code once one is asked for, and a link
//! [`DEMO_LINK_DELAY`] after that, as if the code were typed on a phone.

use std::cell::{Cell, RefCell};
use std::time::{Duration, Instant};

use chirpy_core::Waker;
use chirpy_core::accounts::{ClientFactory, Profile, Roster, Tint, WaClient};
use chirpy_core::backend::{Command, Event, LinkStatus};
use chirpy_core::model::{AccountId, Chat, Delivery, Label, LastMessage};

/// How long after its pairing code a demo account links (at once in tests).
pub const DEMO_LINK_DELAY: Duration = if cfg!(test) {
    Duration::ZERO
} else {
    Duration::from_secs(6)
};

/// A client that answers with a fixed account; a new one links when asked.
pub struct DemoClient {
    account: AccountId,
    now: i64,
    waker: Waker,
    pending: RefCell<Vec<Event>>,
    script: Vec<Event>,
    links_at: Cell<Option<Instant>>,
}

impl WaClient for DemoClient {
    fn send(&self, command: Command) {
        let mut pending = self.pending.borrow_mut();
        match command {
            Command::PairWithPhone(phone) => {
                pending.push(Event::Link(LinkStatus::Unlinked {
                    qr: Some(demo_qr(&self.account)),
                    pair_code: Some("CHRP-D3M0".into()),
                    pairing_phone: Some(phone),
                }));
                self.links_at.set(Some(Instant::now() + DEMO_LINK_DELAY));
            }
            Command::Unlink => pending.push(Event::Link(LinkStatus::LoggedOut)),
            Command::RemoveAccount => pending.push(Event::AccountRemoved),
            _ => return,
        }
        // As the real backend does: every event wakes the window.
        self.waker.wake();
    }

    fn poll(&mut self) -> Vec<Event> {
        // The link comes on a poll of its own, after the code was shown.
        let due = self.links_at.get().is_some_and(|at| Instant::now() >= at);
        if due && self.pending.get_mut().is_empty() {
            self.links_at.set(None);
            let number = format!(
                "1555010{:04}",
                self.account.as_str().parse::<u32>().unwrap_or(0)
            );
            let pending = self.pending.get_mut();
            pending.push(Event::Link(LinkStatus::Connected));
            pending.push(Event::Me {
                id: format!("{number}@s.whatsapp.net"),
                lid: None,
                name: None,
                about: None,
            });
            pending.push(Event::PhoneSeen { at: self.now });
        }
        std::mem::take(self.pending.get_mut())
    }

    fn start(&mut self) {
        self.pending.get_mut().append(&mut self.script);
    }

    fn stop(&mut self) {}
}

/// Makes [`DemoClient`]s for the demo roster.
pub struct DemoFactory {
    /// Unix seconds the demo's times are counted back from.
    pub now: i64,
    /// Wakes the window when a client has events.
    pub waker: Waker,
}

impl ClientFactory for DemoFactory {
    type Client = DemoClient;

    fn spawn(&mut self, account: &AccountId) -> std::io::Result<DemoClient> {
        Ok(DemoClient {
            account: account.clone(),
            now: self.now,
            waker: self.waker.clone(),
            pending: RefCell::new(Vec::new()),
            script: script(account.as_str(), self.now),
            links_at: Cell::new(None),
        })
    }

    fn forget(&mut self, _account: &AccountId) {}
}

/// The demo's three accounts.
pub fn roster() -> Roster {
    let profile = |id: &str, label: &str, tint| Profile::new(AccountId(id.into()), label, tint);
    Roster {
        next_id: 4,
        accounts: vec![
            profile("1", "Personal", Tint::Zinc),
            profile("2", "Work", Tint::Blue),
            profile("3", "Shop", Tint::Amber),
        ],
    }
}

const MINUTE: i64 = 60;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;

struct Row {
    id: &'static str,
    name: &'static str,
    ago: i64,
    text: &'static str,
    unread: u32,
}

fn chat(now: i64, row: &Row) -> Chat {
    let mut chat = Chat::new(row.id.into(), row.name.into());
    chat.last_activity = now - row.ago;
    chat.unread = row.unread;
    chat.last = Some(LastMessage {
        from_me: row.unread == 0,
        sender: String::new(),
        sender_name: None,
        summary: row.text.into(),
        full: row.text.into(),
        labelled: false,
        status: if row.unread == 0 {
            Delivery::Read
        } else {
            Delivery::None
        },
    });
    chat
}

fn label(id: &str, name: &str, color: &str) -> Label {
    Label {
        id: id.into(),
        name: name.into(),
        color_hex: color.into(),
        created_at: 0,
    }
}

/// A made-up pairing payload, shaped like WhatsApp's.
fn demo_qr(account: &AccountId) -> String {
    format!(
        "2@chirpy-demo-{},bm90LWEta2V5,bm90LWFuLWlkZW50aXR5,bm90LWFkdg==",
        account.as_str()
    )
}

fn script(account: &str, now: i64) -> Vec<Event> {
    if !matches!(account, "1" | "2" | "3") {
        return vec![Event::Link(LinkStatus::Unlinked {
            qr: Some(demo_qr(&AccountId(account.into()))),
            pair_code: None,
            pairing_phone: None,
        })];
    }
    let (number, name, rows, labels, phone_ago, link): (_, _, Vec<Row>, Vec<Label>, i64, _) =
        match account {
            "1" => (
                "15550100001",
                "Alex Rivera",
                vec![
                    Row {
                        id: "15550100011@s.whatsapp.net",
                        name: "Mara Okafor",
                        ago: 2 * MINUTE,
                        text: "See you at seven?",
                        unread: 2,
                    },
                    Row {
                        id: "120363000000000001@g.us",
                        name: "Climbing crew",
                        ago: 40 * MINUTE,
                        text: "Jonas: the wall opens at 6",
                        unread: 5,
                    },
                    Row {
                        id: "15550100012@s.whatsapp.net",
                        name: "Dad",
                        ago: 3 * HOUR,
                        text: "Call me when you land",
                        unread: 0,
                    },
                    Row {
                        id: "15550100013@s.whatsapp.net",
                        name: "Priya Nair",
                        ago: DAY + 2 * HOUR,
                        text: "Thanks for the book!",
                        unread: 0,
                    },
                ],
                vec![label("1", "Family", "#22c55e")],
                2 * MINUTE,
                LinkStatus::Connected,
            ),
            "2" => (
                "15550100002",
                "Alex Rivera (Work)",
                vec![
                    Row {
                        id: "120363000000000002@g.us",
                        name: "Design team",
                        ago: 5 * MINUTE,
                        text: "Kai: @Alex can you review the sidebar?",
                        unread: 3,
                    },
                    Row {
                        id: "15550100021@s.whatsapp.net",
                        name: "Sam Lee",
                        ago: 55 * MINUTE,
                        text: "Pushed the fix",
                        unread: 0,
                    },
                    Row {
                        id: "15550100022@s.whatsapp.net",
                        name: "Noor Haddad",
                        ago: 2 * DAY,
                        text: "Invoice attached",
                        unread: 1,
                    },
                ],
                vec![
                    label("1", "Clients", "#3b82f6"),
                    label("2", "Urgent", "#ef4444"),
                ],
                9 * DAY,
                LinkStatus::Disconnected {
                    reason: "network".into(),
                },
            ),
            _ => (
                "15550100003",
                "Corner Shop",
                vec![
                    Row {
                        id: "15550100031@s.whatsapp.net",
                        name: "Lena Fischer",
                        ago: 20 * MINUTE,
                        text: "Is the blue one in stock?",
                        unread: 1,
                    },
                    Row {
                        id: "15550100032@s.whatsapp.net",
                        name: "Tomás Ruiz",
                        ago: 6 * HOUR,
                        text: "Order received, thank you",
                        unread: 0,
                    },
                ],
                vec![label("1", "Orders", "#f59e0b")],
                30 * MINUTE,
                LinkStatus::Connected,
            ),
        };
    let mut chats: Vec<Chat> = rows.iter().map(|row| chat(now, row)).collect();
    match account {
        "1" => chats[2].pinned = true,
        "2" => {
            chats[0].unread_mention = Some("demo-mention".into());
            chats[0].labels = vec!["2".into()];
            chats[2].labels = vec!["1".into()];
        }
        _ => chats[0].labels = vec!["1".into()],
    }
    if account == "1" {
        chats[1].labels = vec!["1".into()];
        chats[3].archived = true;
    }
    vec![
        Event::Link(link),
        Event::Me {
            id: format!("{number}@s.whatsapp.net"),
            lid: None,
            name: Some(name.into()),
            about: None,
        },
        Event::Labels(labels),
        Event::Chats(chats),
        Event::PhoneSeen {
            at: now - phone_ago,
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use chirpy_core::AccountManager;
    use chirpy_core::store::{PhoneAway, Selection};

    #[test]
    fn a_new_demo_account_links_after_its_pairing_code() {
        let mut manager = AccountManager::new(
            DemoFactory {
                now: 1,
                waker: Waker::default(),
            },
            roster(),
            None,
        )
        .unwrap();
        manager.start();
        let added = manager.add("").unwrap();
        manager.poll();
        let link = |manager: &AccountManager<DemoFactory>| {
            manager.store().account(&added).unwrap().link.clone()
        };
        assert!(matches!(
            link(&manager),
            LinkStatus::Unlinked {
                qr: Some(_),
                pair_code: None,
                ..
            }
        ));
        manager.send(&added, Command::PairWithPhone("15550100099".into()));
        manager.poll();
        assert!(matches!(
            link(&manager),
            LinkStatus::Unlinked {
                pair_code: Some(_),
                ..
            }
        ));
        manager.poll();
        assert_eq!(link(&manager), LinkStatus::Connected);
        manager.remove(&added);
        manager.poll();
        assert!(manager.roster().profile(&added).is_none());
    }

    #[test]
    fn the_demo_fills_three_accounts_with_unread_chats_and_a_mention() {
        let now = 1_800_000_000;
        let mut manager = AccountManager::new(
            DemoFactory {
                now,
                waker: Waker::default(),
            },
            roster(),
            None,
        )
        .unwrap();
        manager.start();
        manager.poll();
        let store = manager.store();
        assert_eq!(store.accounts().count(), 3);
        assert_eq!(store.chats(&Selection::Inbox).len(), 8);
        assert_eq!(store.unread_everywhere(), 5);
        assert_eq!(store.mentions_everywhere(), 1);
        assert_eq!(
            store.phone_away(&AccountId("2".into()), now),
            PhoneAway::Days(9)
        );
    }
}
