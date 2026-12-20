//! The media each number downloaded to this computer, measured for
//! Settings, and the confirmed clearing of it. Clearing never touches the
//! archive: messages stay, and attachments download again when opened.

use std::collections::{HashMap, HashSet};

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, ClickEvent, Context, IntoElement, ParentElement, StatefulInteractiveElement as _,
    Styled, div,
};
use gpui_component::{h_flex, v_flex};

use chirpy_core::accounts::Profile;
use chirpy_core::backend::{Command, Event};
use chirpy_core::i18n;
use chirpy_core::model::{AccountId, StorageStats};

use crate::scale::px;
use crate::shell::{Overlay, Shell};
use crate::theme::{Tokens, size};
use crate::widgets::{Look, button, translated};

/// What Settings knows of every number's media cache.
#[derive(Default)]
pub(crate) struct Storage {
    /// The last measurement of each number that answered.
    stats: HashMap<AccountId, StorageStats>,
    /// Numbers whose cache is being emptied.
    clearing: HashSet<AccountId>,
    /// The number whose clearing waits for a second click.
    confirm: Option<AccountId>,
    /// Matches answers to the latest question; a late one is dropped.
    token: u64,
    /// The numbers were asked since Settings opened.
    asked: bool,
}

impl Shell {
    /// Asks every number to measure its cache once per visit to Settings.
    pub(crate) fn measure_storage(&mut self) {
        let showing = self.overlay == Some(Overlay::Settings);
        if !showing {
            self.storage.asked = false;
            self.storage.confirm = None;
            return;
        }
        if self.storage.asked {
            return;
        }
        self.storage.asked = true;
        self.storage.token += 1;
        let token = self.storage.token;
        for id in self.manager.roster().order() {
            self.manager.send(&id, Command::LoadStorageStats { token });
        }
    }

    /// Takes a measurement in, and after a clear lets go of the files that
    /// are gone so they download again instead of drawing as broken.
    pub(crate) fn follow_storage(&mut self, account: &AccountId, event: &Event) {
        let Event::StorageStats {
            stats,
            token,
            cleared,
        } = event
        else {
            return;
        };
        if *cleared {
            self.storage.clearing.remove(account);
            if let Some(thread) = self
                .thread
                .as_mut()
                .filter(|thread| &thread.key.account == account)
            {
                for message in &mut thread.messages {
                    forget_missing(&mut message.content);
                }
            }
            self.toasts
                .push(translated(self.locale, "Media cache cleared"));
        }
        // A failed measurement leaves the last numbers in place.
        if *token == self.storage.token
            && let Some(stats) = stats
        {
            self.storage.stats.insert(account.clone(), *stats);
        }
    }

    fn clear_media(&mut self, account: &AccountId, cx: &mut Context<Self>) {
        self.storage.confirm = None;
        self.storage.clearing.insert(account.clone());
        self.manager.send(
            account,
            Command::ClearMediaCache {
                token: self.storage.token,
            },
        );
        cx.notify();
    }

    /// One line per number: what its media takes, and the button that
    /// empties it once confirmed.
    pub(crate) fn storage_settings(&self, tokens: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let profiles = self.manager.roster().accounts.clone();
        v_flex()
            .gap(px(6.))
            .child(
                div()
                    .text_size(size::meta())
                    .text_color(tokens.muted_foreground)
                    .child(translated(
                        self.locale,
                        "Photos, videos, stickers and files each number downloaded to this computer. Clearing them keeps your messages; attachments download again when you open them.",
                    )),
            )
            .children(
                profiles
                    .iter()
                    .map(|profile| self.storage_row(profile, tokens, cx)),
            )
            .into_any_element()
    }

    fn storage_row(
        &self,
        profile: &Profile,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = profile.id.clone();
        let stats = self.storage.stats.get(&id).copied();
        let total = stats.map(StorageStats::bytes_total);
        let clearing = self.storage.clearing.contains(&id);
        let confirming = self.storage.confirm.as_ref() == Some(&id);
        let name = self.account_name(profile);
        // A reading that never arrived shows no size rather than zero.
        let used = match total {
            Some(bytes) => chirpy_core::util::bytes(bytes),
            None => translated(self.locale, "Measuring…").to_string(),
        };
        let row = h_flex()
            .gap(px(8.))
            .child(div().flex_1().min_w_0().truncate().child(name.clone()))
            .child(div().text_color(tokens.muted_foreground).child(used));
        let row = if confirming {
            let confirm = id.clone();
            row.child(
                button(
                    format!("storage-cancel-{id}"),
                    translated(self.locale, "Cancel"),
                    Look::Plain,
                    tokens,
                )
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.storage.confirm = None;
                    cx.notify();
                })),
            )
            .child(
                button(
                    format!("storage-clear-{id}"),
                    translated(self.locale, "Clear"),
                    Look::Danger,
                    tokens,
                )
                .on_click(
                    cx.listener(move |this, _: &ClickEvent, _, cx| this.clear_media(&confirm, cx)),
                ),
            )
        } else {
            let ask = id.clone();
            let usable = total.is_some_and(|bytes| bytes > 0) && !clearing;
            let clear = button(
                format!("storage-ask-{id}"),
                translated(self.locale, "Clear…"),
                Look::Plain,
                tokens,
            );
            // Nothing to clear, or a clear under way: shown, never pressed.
            row.child(if usable {
                clear
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.storage.confirm = Some(ask.clone());
                        cx.notify();
                    }))
                    .into_any_element()
            } else {
                div().opacity(0.5).child(clear).into_any_element()
            })
        };
        v_flex()
            .gap(px(4.))
            .child(row)
            .when(confirming, |column| {
                column.child(
                    div()
                        .text_size(size::meta())
                        .text_color(tokens.muted_foreground)
                        .child(i18n::fill(
                            &translated(
                                self.locale,
                                "Clear what {account} downloaded? Files in a download folder you chose are kept.",
                            ),
                            &[("account", &name)],
                        )),
                )
            })
            .into_any_element()
    }
}

/// Forgets the attachment files of `content` that are no longer on disk.
fn forget_missing(content: &mut chirpy_core::model::Content) {
    let gone: Vec<_> = content
        .media()
        .and_then(|media| media.path.clone())
        .filter(|path| !path.exists())
        .into_iter()
        .collect();
    for path in gone {
        if let Some(dir) = path.parent() {
            content.forget_files_in(dir);
        }
    }
}

/// The demo's cache: the files under `dir`, measured by kind.
pub(crate) fn measure(dir: &std::path::Path) -> StorageStats {
    let mut stats = StorageStats::default();
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        if let Ok(meta) = entry.metadata()
            && meta.is_file()
        {
            stats.add(&entry.path(), meta.len());
        }
    }
    stats
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_demo_cache_is_measured_by_kind() {
        let dir = std::env::temp_dir().join(format!("chirpy-storage-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.jpg"), [0; 10]).unwrap();
        std::fs::write(dir.join("b.ogg"), [0; 5]).unwrap();
        let stats = measure(&dir);
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!((stats.images, stats.image_bytes), (1, 10));
        assert_eq!((stats.other, stats.other_bytes), (1, 5));
        assert_eq!(stats.bytes_total(), 15);
    }
}
