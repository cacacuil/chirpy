//! Profile pictures: what each number's backend has downloaded to its cache.
//!
//! A picture is asked for once, the first time a view draws a person or
//! group (`FetchAvatar`), and arrives as `Event::Avatar` with the path of the
//! cached file, or none when the person has no picture. Views draw initials
//! until then and whenever there is none. A picture WhatsApp changed comes
//! under the file name of the one it replaces, so the asset the window kept
//! for that name is dropped when it lands.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use chirpy_core::accounts::{AccountManager, ClientFactory};
use chirpy_core::backend::{Command, Event};
use chirpy_core::model::AccountId;

/// How long a picture is trusted before opening its chat asks again.
const REVALIDATE: Duration = Duration::from_secs(15 * 60);

/// Which picture, of whom, on which number.
type Key = (AccountId, String, bool);

/// The profile pictures every number knows.
#[derive(Default)]
pub struct Avatars {
    known: HashMap<Key, Option<PathBuf>>,
    /// Asked for, not yet answered. Drawing only reads, so it is shared.
    asked: RefCell<HashSet<Key>>,
    revalidated: HashMap<Key, Instant>,
}

impl Avatars {
    /// `id`'s picture on `account`: the file when it is known, asking for it
    /// the first time. `full` is the info panel's larger one.
    pub fn get<F: ClientFactory>(
        &self,
        manager: &AccountManager<F>,
        account: &AccountId,
        id: &str,
        full: bool,
    ) -> Option<PathBuf> {
        let key = (account.clone(), id.to_owned(), full);
        if let Some(known) = self.known.get(&key) {
            return known.clone();
        }
        if !id.is_empty() && self.asked.borrow_mut().insert(key) {
            manager.send(
                account,
                Command::FetchAvatar {
                    id: id.to_owned(),
                    full,
                    force: false,
                },
            );
        }
        None
    }

    /// Asks WhatsApp again for a picture the cache has kept for a while, so
    /// one changed on the phone shows without waiting; opening the chat again
    /// within a quarter of an hour does not ask again.
    pub fn revalidate<F: ClientFactory>(
        &mut self,
        manager: &AccountManager<F>,
        account: &AccountId,
        id: &str,
        full: bool,
        now: Instant,
    ) {
        let key = (account.clone(), id.to_owned(), full);
        let age = self
            .known
            .get(&key)
            .and_then(Option::as_ref)
            .and_then(|path| path.metadata().ok())
            .and_then(|metadata| metadata.modified().ok())
            .and_then(|modified| modified.elapsed().ok());
        if age.is_some_and(|age| age < REVALIDATE)
            || self
                .revalidated
                .get(&key)
                .is_some_and(|last| now.duration_since(*last) < REVALIDATE)
        {
            return;
        }
        self.revalidated.insert(key.clone(), now);
        self.asked.borrow_mut().insert(key);
        manager.send(
            account,
            Command::FetchAvatar {
                id: id.to_owned(),
                full,
                force: true,
            },
        );
    }

    /// Takes in an answer; the path it replaces when the file name stays the
    /// same, so the window forgets what it drew from it.
    pub fn apply(&mut self, account: &AccountId, event: &Event) -> Vec<PathBuf> {
        let Event::Avatar { id, full, path } = event else {
            return Vec::new();
        };
        let key = (account.clone(), id.clone(), *full);
        self.asked.get_mut().remove(&key);
        let previous = self.known.insert(key, path.clone()).flatten();
        previous.into_iter().chain(path.clone()).collect()
    }

    /// Forgets a removed number's pictures.
    pub fn forget(&mut self, account: &AccountId) {
        self.known.retain(|(each, ..), _| each != account);
        self.asked.get_mut().retain(|(each, ..)| each != account);
        self.revalidated.retain(|(each, ..), _| each != account);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_is_kept_and_the_replaced_file_named() {
        let account = AccountId::first();
        let mut avatars = Avatars::default();
        let event = |path: Option<&str>| Event::Avatar {
            id: "a@s.whatsapp.net".into(),
            full: false,
            path: path.map(PathBuf::from),
        };
        assert!(avatars.apply(&account, &event(Some("/c/a.jpg"))).len() == 1);
        let dropped = avatars.apply(&account, &event(Some("/c/a.jpg")));
        assert_eq!(dropped.len(), 2, "old and new, which share a name");
        let key = (account.clone(), "a@s.whatsapp.net".to_owned(), false);
        assert_eq!(avatars.known[&key], Some(PathBuf::from("/c/a.jpg")));
        avatars.forget(&account);
        assert!(avatars.known.is_empty());
    }
}
