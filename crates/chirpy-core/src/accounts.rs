//! Every linked account of one process, behind one handle.
//!
//! [`AccountManager`] owns one client per account, keeps the roster of
//! accounts on disk (order, label, colour), feeds every event into the
//! [`Store`] tagged with its account, and routes commands. A command for a
//! chat always goes to the account that owns the chat
//! ([`AccountManager::send_in_chat`]); nothing here picks another sender.
//!
//! The client is a seam ([`WaClient`]): the real one is [`Backend`], which
//! runs whatsapp-rust on its own runtime, and tests put a mock in its place.
//! The seam sits at the `Command`/`Event` boundary the interface already
//! speaks, so an interface never reaches the protocol library itself.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::Instant;

use indexmap::IndexMap;
use serde::{Deserialize, Serialize};

use crate::backend::{Backend, Command, Event};
use crate::dialogs::Dialogs;
use crate::model::AccountId;
use crate::paths::{AccountDirs, AppDirs};
use crate::store::{ChatKey, Store};
use crate::wake::Waker;

/// One account's link to WhatsApp, as the manager drives it.
pub trait WaClient {
    /// Queues a command for the account.
    fn send(&self, command: Command);
    /// Takes every event the account has produced since the last call.
    fn poll(&mut self) -> Vec<Event>;
    /// Lets the account open its archive and link. Until then it only queues.
    fn start(&mut self);
    /// Stops the account and waits for it.
    fn stop(&mut self);
    /// Asks the account to stop, without waiting.
    fn request_stop(&mut self) {}
    /// Waits for an account asked to stop until `deadline`; false when it
    /// was still busy, and is left to end with the process.
    fn wait_until(&mut self, deadline: Instant) -> bool {
        let _ = deadline;
        self.stop();
        true
    }
}

impl<C: WaClient + ?Sized> WaClient for Box<C> {
    fn send(&self, command: Command) {
        (**self).send(command);
    }

    fn poll(&mut self) -> Vec<Event> {
        (**self).poll()
    }

    fn start(&mut self) {
        (**self).start();
    }

    fn stop(&mut self) {
        (**self).stop();
    }

    fn request_stop(&mut self) {
        (**self).request_stop();
    }

    fn wait_until(&mut self, deadline: Instant) -> bool {
        (**self).wait_until(deadline)
    }
}

/// The one real [`WaClient`]: whatsapp-rust on a runtime of its own.
pub type WhatsappRustClient = Backend;

impl WaClient for Backend {
    fn send(&self, command: Command) {
        Backend::send(self, command);
    }

    fn poll(&mut self) -> Vec<Event> {
        Backend::poll(self)
    }

    fn start(&mut self) {
        if let Some(permit) = self.take_startup() {
            let _ = permit.send(());
        }
    }

    fn stop(&mut self) {
        self.shutdown();
    }

    fn request_stop(&mut self) {
        self.request_shutdown();
    }

    fn wait_until(&mut self, deadline: Instant) -> bool {
        self.wait_for_shutdown(deadline)
    }
}

/// Makes the client of an account, and forgets an account's files once it
/// is removed.
pub trait ClientFactory {
    /// The client it makes.
    type Client: WaClient;
    /// Makes `account`'s client, not yet started.
    fn spawn(&mut self, account: &AccountId) -> std::io::Result<Self::Client>;
    /// Deletes what `account` left on disk; its client has stopped.
    fn forget(&mut self, account: &AccountId);
}

/// Makes [`Backend`]s under one set of application folders.
pub struct BackendFactory {
    /// Where accounts live.
    pub dirs: AppDirs,
    /// The interface's language, for the worker's own words.
    pub locale: crate::i18n::Locale,
    /// Wakes the interface when an account has events.
    pub waker: Waker,
    /// Shows the file choosers an account's work asks for.
    pub dialogs: Dialogs,
}

impl ClientFactory for BackendFactory {
    type Client = Backend;

    fn spawn(&mut self, account: &AccountId) -> std::io::Result<Backend> {
        let dirs = self.dirs.account(account);
        dirs.ensure()?;
        Ok(Backend::spawn(
            dirs,
            self.locale,
            self.waker.clone(),
            self.dialogs.clone(),
        ))
    }

    fn forget(&mut self, account: &AccountId) {
        if let Err(error) = delete_account_files(&self.dirs.account(account), true) {
            tracing::warn!("could not delete a removed account's files: {error}");
        }
    }
}

/// Deletes an account's folders, and then, with `forget_key`, the archive's
/// key in the keyring. The key goes only once the archive is gone, never
/// before: a key outliving its archive is harmless, the reverse loses it.
pub fn delete_account_files(dirs: &AccountDirs, forget_key: bool) -> std::io::Result<()> {
    let key = crate::archive::archive_key_identity(&dirs.archive_db()).ok();
    let state = std::fs::remove_dir_all(&dirs.state).err();
    let cache = std::fs::remove_dir_all(&dirs.cache)
        .err()
        .filter(|error| error.kind() != std::io::ErrorKind::NotFound);
    if forget_key
        && let Some(identity) = key
        && !dirs.archive_db().exists()
        && let Err(error) = crate::archive::forget_archive_key(&identity)
    {
        tracing::warn!("could not delete a removed account's archive key: {error:#}");
    }
    match state.or(cache) {
        Some(error) => Err(error),
        None => Ok(()),
    }
}

/// The colour that tells an account's chats apart in mixed lists.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Tint {
    /// Zinc, the neutral one.
    #[default]
    Zinc,
    /// Blue.
    Blue,
    /// Amber.
    Amber,
    /// Purple.
    Purple,
}

impl Tint {
    /// Every tint, in the order new accounts take them.
    pub const ALL: [Tint; 4] = [Tint::Zinc, Tint::Blue, Tint::Amber, Tint::Purple];
}

/// How the person tells one account from another.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Profile {
    /// The account's folder name.
    pub id: AccountId,
    /// The person's own name for it ("Work"); empty shows the account's
    /// own name or number.
    #[serde(default)]
    pub label: String,
    /// Its colour.
    #[serde(default)]
    pub tint: Tint,
    /// Whether its new messages notify.
    #[serde(default = "yes")]
    pub notifications: bool,
    /// Whether reading its chats sends read receipts.
    #[serde(default = "yes")]
    pub read_receipts: bool,
    /// Whether it is kept out of sight: out of the sidebar, the inbox, the
    /// counts and search, and silent. It stays linked and keeps syncing;
    /// Settings brings it back.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
}

fn yes() -> bool {
    true
}

impl Profile {
    /// A new account's profile: notifying and sending read receipts, as
    /// the phone does.
    pub fn new(id: AccountId, label: impl Into<String>, tint: Tint) -> Self {
        Self {
            id,
            label: label.into(),
            tint,
            notifications: true,
            read_receipts: true,
            hidden: false,
        }
    }
}

/// The accounts on this computer, in the person's order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Roster {
    /// The number the next account takes.
    pub next_id: u32,
    /// The accounts, in order.
    pub accounts: Vec<Profile>,
}

impl Default for Roster {
    fn default() -> Self {
        Self {
            next_id: 1,
            accounts: Vec::new(),
        }
    }
}

/// The egui app's roster file, read once when the roster has none of its
/// own.
#[derive(Deserialize)]
struct LegacyRoster {
    order: Vec<String>,
}

impl Roster {
    /// Where the roster lives under `dirs`.
    pub fn file(dirs: &AppDirs) -> PathBuf {
        dirs.config.join("roster.json")
    }

    /// Reads the roster under `dirs`. Without one, adopts the egui app's
    /// account order (`accounts.json`), so the same accounts open; with
    /// neither, it is empty.
    pub fn load(dirs: &AppDirs) -> std::io::Result<Self> {
        let mut roster = match std::fs::read_to_string(Self::file(dirs)) {
            Ok(text) => serde_json::from_str(&text).map_err(std::io::Error::other)?,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                Self::adopt(&dirs.accounts_file())?
            }
            Err(error) => return Err(error),
        };
        roster.sanitize();
        Ok(roster)
    }

    fn adopt(path: &Path) -> std::io::Result<Self> {
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(Self::default());
            }
            Err(error) => return Err(error),
        };
        let legacy: LegacyRoster = serde_json::from_str(&text).map_err(std::io::Error::other)?;
        let mut roster = Self::default();
        for id in legacy.order.iter().filter_map(|id| AccountId::parse(id)) {
            let tint = roster.next_tint();
            roster.accounts.push(Profile::new(id, String::new(), tint));
        }
        Ok(roster)
    }

    /// Writes the roster under `dirs`, replacing the file whole.
    pub fn save(&self, dirs: &AppDirs) -> std::io::Result<()> {
        let text = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        crate::platform::fs::write_atomic(&Self::file(dirs), text)
    }

    /// Drops ids that cannot be folder names and repeats, so a hand-edited
    /// file cannot point at an arbitrary path or give two accounts one
    /// archive, and keeps `next_id` past every id in use.
    pub fn sanitize(&mut self) {
        let mut seen = HashSet::new();
        self.accounts.retain(|profile| {
            AccountId::is_safe(profile.id.as_str()) && seen.insert(profile.id.clone())
        });
        let highest = self
            .accounts
            .iter()
            .filter_map(|profile| profile.id.as_str().parse::<u32>().ok())
            .max()
            .unwrap_or(0);
        self.next_id = self.next_id.max(highest + 1).max(1);
    }

    /// Adds an account at the end, labelled `label`, with the first tint
    /// no account has yet.
    pub fn allocate(&mut self, label: impl Into<String>) -> AccountId {
        let id = AccountId(self.next_id.to_string());
        self.next_id += 1;
        let tint = self.next_tint();
        self.accounts.push(Profile::new(id.clone(), label, tint));
        id
    }

    fn next_tint(&self) -> Tint {
        Tint::ALL
            .into_iter()
            .find(|tint| self.accounts.iter().all(|profile| profile.tint != *tint))
            .unwrap_or(Tint::ALL[self.accounts.len() % Tint::ALL.len()])
    }

    /// The accounts not hidden, in order: the ones the window lists.
    pub fn shown(&self) -> impl Iterator<Item = &Profile> {
        self.accounts.iter().filter(|profile| !profile.hidden)
    }

    /// An account's profile.
    pub fn profile(&self, id: &AccountId) -> Option<&Profile> {
        self.accounts.iter().find(|profile| &profile.id == id)
    }

    fn profile_mut(&mut self, id: &AccountId) -> Option<&mut Profile> {
        self.accounts.iter_mut().find(|profile| &profile.id == id)
    }

    /// The account ids, in order.
    pub fn order(&self) -> Vec<AccountId> {
        self.accounts
            .iter()
            .map(|profile| profile.id.clone())
            .collect()
    }
}

/// Every account's client, roster and chats.
pub struct AccountManager<F: ClientFactory> {
    factory: F,
    roster: Roster,
    dirs: Option<AppDirs>,
    clients: IndexMap<AccountId, F::Client>,
    store: Store,
    removing: HashSet<AccountId>,
    /// What every account's backend shares, replayed to accounts added later.
    shared: Shared,
}

/// Process-wide choices every account's backend follows.
#[derive(Default)]
struct Shared {
    download_folder: Option<PathBuf>,
    proxy: String,
    /// The interface's language, once the interface has said it.
    locale: Option<crate::i18n::Locale>,
    /// Whether archived chats stay archived, once the interface has said it.
    keep_chats_archived: Option<bool>,
}

impl<F: ClientFactory> AccountManager<F> {
    /// Makes a client for every account in `roster`, not yet started.
    /// With `dirs`, roster changes are saved there.
    pub fn new(factory: F, roster: Roster, dirs: Option<AppDirs>) -> std::io::Result<Self> {
        let mut manager = Self {
            factory,
            roster: Roster::default(),
            dirs,
            clients: IndexMap::new(),
            store: Store::new(),
            removing: HashSet::new(),
            shared: Shared::default(),
        };
        manager.roster.next_id = roster.next_id;
        for profile in roster.accounts {
            manager.open(profile)?;
        }
        Ok(manager)
    }

    fn open(&mut self, profile: Profile) -> std::io::Result<()> {
        let client = self.factory.spawn(&profile.id)?;
        self.store.add_account(profile.id.clone());
        self.store.set_hidden(&profile.id, profile.hidden);
        if let Some(folder) = &self.shared.download_folder {
            client.send(Command::SetDownloadFolder(Some(folder.clone())));
        }
        if !self.shared.proxy.is_empty() {
            client.send(Command::SetProxy(self.shared.proxy.clone()));
        }
        if let Some(locale) = self.shared.locale {
            client.send(Command::SetLocale(locale));
        }
        if let Some(keep) = self.shared.keep_chats_archived {
            client.send(Command::SetKeepChatsArchived(keep));
        }
        self.clients.insert(profile.id.clone(), client);
        self.roster.accounts.push(profile);
        Ok(())
    }

    /// Where every account's downloads go; `None` is each one's cache. Also
    /// the choice of accounts added later.
    pub fn set_download_folder(&mut self, folder: Option<PathBuf>) {
        for client in self.clients.values() {
            client.send(Command::SetDownloadFolder(folder.clone()));
        }
        self.shared.download_folder = folder;
    }

    /// The proxy every account's backend uses (a URL, or empty for the
    /// environment's), which reconnects them. Also the choice of accounts
    /// added later. The caller checks the value first
    /// ([`crate::proxy::Proxy::parse`]).
    pub fn set_proxy(&mut self, proxy: &str) {
        if self.shared.proxy == proxy {
            return;
        }
        for client in self.clients.values() {
            client.send(Command::SetProxy(proxy.to_owned()));
        }
        self.shared.proxy = proxy.to_owned();
    }

    /// Whether a new message leaves an archived chat archived, for every
    /// account whose phone has not said its own choice. Also the choice of
    /// accounts added later.
    pub fn set_keep_chats_archived(&mut self, keep: bool) {
        if self.shared.keep_chats_archived == Some(keep) {
            return;
        }
        for client in self.clients.values() {
            client.send(Command::SetKeepChatsArchived(keep));
        }
        self.shared.keep_chats_archived = Some(keep);
    }

    /// The interface's language, for every account's own words (what it
    /// says of a call, a group, a failed send). Also the choice of accounts
    /// added later.
    pub fn set_locale(&mut self, locale: crate::i18n::Locale) {
        if self.shared.locale == Some(locale) {
            return;
        }
        for client in self.clients.values() {
            client.send(Command::SetLocale(locale));
        }
        self.shared.locale = Some(locale);
    }

    /// Tells every account the machine woke from sleep, so each checks its
    /// link and reconnects one the sleep left dead.
    pub fn resumed(&self) {
        for client in self.clients.values() {
            client.send(Command::Resumed);
        }
    }

    /// Lets every account open its archive and link.
    pub fn start(&mut self) {
        for client in self.clients.values_mut() {
            client.start();
        }
    }

    /// Adds a new account, started at once, so the interface can show its
    /// pairing code. Answers its id.
    pub fn add(&mut self, label: impl Into<String>) -> std::io::Result<AccountId> {
        let mut roster = self.roster.clone();
        let id = roster.allocate(label);
        let profile = roster.profile(&id).cloned().expect("just allocated");
        self.roster.next_id = roster.next_id;
        self.open(profile)?;
        if let Some(client) = self.clients.get_mut(&id) {
            client.start();
        }
        self.save();
        Ok(id)
    }

    /// Unlinks `account` from its phone; it stays listed, waiting to be
    /// linked again.
    pub fn unlink(&mut self, account: &AccountId) {
        self.send(account, Command::Unlink);
    }

    /// Unlinks `account` and, once its client reports it is done
    /// ([`Event::AccountRemoved`] in [`poll`](Self::poll)), stops it and
    /// forgets it and its files.
    pub fn remove(&mut self, account: &AccountId) {
        if self.send(account, Command::RemoveAccount) {
            self.removing.insert(account.clone());
        }
    }

    /// Changes `account`'s profile (label, colour, switches) and saves the
    /// roster. Its id stays whatever `change` does to it.
    pub fn edit(&mut self, account: &AccountId, change: impl FnOnce(&mut Profile)) {
        if let Some(profile) = self.roster.profile_mut(account) {
            change(profile);
            profile.id = account.clone();
            let hidden = profile.hidden;
            self.store.set_hidden(account, hidden);
            self.save();
        }
    }

    /// Renames `account` in the roster.
    pub fn set_label(&mut self, account: &AccountId, label: impl Into<String>) {
        let label = label.into();
        self.edit(account, |profile| profile.label = label);
    }

    /// Hides `account` from sight, or shows it again.
    pub fn set_hidden(&mut self, account: &AccountId, hidden: bool) {
        self.edit(account, |profile| profile.hidden = hidden);
    }

    /// Recolours `account` in the roster.
    pub fn set_tint(&mut self, account: &AccountId, tint: Tint) {
        self.edit(account, |profile| profile.tint = tint);
    }

    /// Moves `account` one place up (`-1`) or down (`1`) in the order.
    pub fn shift(&mut self, account: &AccountId, by: isize) {
        let mut order = self.roster.order();
        let Some(from) = order.iter().position(|id| id == account) else {
            return;
        };
        let to = from.saturating_add_signed(by).min(order.len() - 1);
        let id = order.remove(from);
        order.insert(to, id);
        self.reorder(&order);
    }

    /// The size of `account`'s archive on disk, in bytes, when the manager
    /// knows where accounts live.
    pub fn archive_size(&self, account: &AccountId) -> Option<u64> {
        let dirs = self.dirs.as_ref()?.account(account);
        std::fs::metadata(dirs.archive_db())
            .ok()
            .map(|meta| meta.len())
    }

    /// Puts the accounts in `order`; ones it leaves out follow in their
    /// current order.
    pub fn reorder(&mut self, order: &[AccountId]) {
        let rank = |id: &AccountId| {
            order
                .iter()
                .position(|each| each == id)
                .unwrap_or(usize::MAX)
        };
        self.roster
            .accounts
            .sort_by_key(|profile| rank(&profile.id));
        self.clients.sort_by(|a, _, b, _| rank(a).cmp(&rank(b)));
        self.store.reorder(&self.roster.order());
        self.save();
    }

    /// Sends `command` to `account`; false when there is no such account.
    pub fn send(&self, account: &AccountId, command: Command) -> bool {
        match self.clients.get(account) {
            Some(client) => {
                client.send(command);
                true
            }
            None => false,
        }
    }

    /// Makes the chat `chat` of `account` exist before its first message: the
    /// account's archive files it, and the store lists it at once. Does
    /// nothing when the chat is already known; false when there is no such
    /// account. Sends nothing to anyone.
    pub fn ensure_chat(&mut self, account: &AccountId, chat: &str, name: &str) -> bool {
        let key = ChatKey::new(account.clone(), chat);
        if self.store.chat(&key).is_some() {
            return true;
        }
        let sent = self.send(
            account,
            Command::EnsureChat {
                chat: chat.into(),
                name: name.into(),
            },
        );
        if sent {
            let event =
                Event::ChatUpdated(Box::new(crate::model::Chat::new(chat.into(), name.into())));
            self.store.apply(account, &event);
        }
        sent
    }

    /// Sends `command`, which concerns the chat `key`, through the account
    /// that owns the chat. False when that account is gone: the command is
    /// then dropped, never sent from another account.
    pub fn send_in_chat(&self, key: &ChatKey, command: Command) -> bool {
        match self.store.reply_owner(key) {
            Some(owner) => self.send(owner, command),
            None => false,
        }
    }

    /// Sends `command`, which concerns the chat `key`, from `sender`: the
    /// person's explicit, visible choice of another number. Only a chat with
    /// one person, known by phone number, can be answered from another
    /// number: that number is not in the group, and a privacy id (`@lid`)
    /// means nothing to another account. Only a number listed here can send.
    /// False when refused; nothing is then sent from anywhere.
    pub fn send_from(&self, sender: &AccountId, key: &ChatKey, command: Command) -> bool {
        if sender == &key.account {
            return self.send_in_chat(key, command);
        }
        let one_person = self.store.chat(key).is_some_and(|chat| {
            chat.kind == crate::model::ChatKind::Direct && chat.id.ends_with("@s.whatsapp.net")
        });
        one_person && self.send(sender, command)
    }

    /// Takes every account's events, in account order, applies them to the
    /// store, and answers them tagged with their account. An account that
    /// finished being removed is stopped and forgotten here, after its
    /// events are answered.
    pub fn poll(&mut self) -> Vec<(AccountId, Event)> {
        let mut tagged = Vec::new();
        let mut finished = Vec::new();
        for (id, client) in &mut self.clients {
            for event in client.poll() {
                if matches!(event, Event::AccountRemoved) && self.removing.contains(id) {
                    finished.push(id.clone());
                }
                self.store.apply(id, &event);
                tagged.push((id.clone(), event));
            }
        }
        for id in finished {
            self.forget(&id);
        }
        tagged
    }

    fn forget(&mut self, account: &AccountId) {
        self.removing.remove(account);
        if let Some(mut client) = self.clients.shift_remove(account) {
            client.stop();
        }
        self.factory.forget(account);
        self.store.remove_account(account);
        self.roster
            .accounts
            .retain(|profile| &profile.id != account);
        self.save();
    }

    /// Stops every account and waits for each.
    pub fn shutdown(&mut self) {
        for client in self.clients.values_mut() {
            client.stop();
        }
    }

    /// Asks every account to stop at once, then waits for them until
    /// `deadline`: quitting must not hang on one account's archive work.
    /// Answers how many were still busy and are left to end with the
    /// process (SQLite rolls their unfinished writes back).
    pub fn quit(&mut self, deadline: Instant) -> usize {
        for client in self.clients.values_mut() {
            client.request_stop();
        }
        self.clients
            .values_mut()
            .filter_map(|client| (!client.wait_until(deadline)).then_some(()))
            .count()
    }

    /// The chats, link status and phone of every account.
    pub fn store(&self) -> &Store {
        &self.store
    }

    /// The accounts, in order, with their labels and colours.
    pub fn roster(&self) -> &Roster {
        &self.roster
    }

    /// The factory, for a test to look into.
    pub fn factory(&self) -> &F {
        &self.factory
    }

    fn save(&self) {
        if let Some(dirs) = &self.dirs
            && let Err(error) = self.roster.save(dirs)
        {
            tracing::warn!("could not save the account roster: {error}");
        }
    }
}

#[cfg(test)]
mod tests;
