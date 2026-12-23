//! A number's row in the sidebar, beyond a click: renamed in place (a
//! double click, or Rename in its right-click menu), hidden from sight, or
//! opened in Settings.
//!
//! A hidden number stays linked and keeps syncing, but leaves the sidebar,
//! the inbox, the counts, search and notifications until Settings shows it
//! again (`Profile::hidden`).

use gpui::{App, AppContext as _, ClickEvent, Context, Entity, Subscription, WeakEntity, Window};
use gpui_component::input::{InputEvent, InputState};
use gpui_component::menu::{PopupMenu, PopupMenuItem};

use chirpy_core::accounts::Profile;
use chirpy_core::model::AccountId;
use chirpy_core::store::Selection;

use crate::shell::{Overlay, Shell};
use crate::widgets::translated;

/// The longest label a number takes, as WhatsApp's own names.
const LABEL_LIMIT: usize = 25;

/// A number being renamed in the sidebar.
pub struct Renaming {
    pub(crate) account: AccountId,
    pub(crate) input: Entity<InputState>,
    _subscription: Subscription,
}

impl Shell {
    /// Opens `account`'s name for editing in its sidebar row.
    pub(crate) fn start_renaming(
        &mut self,
        account: &AccountId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(profile) = self.manager.roster().profile(account) else {
            return;
        };
        let label = profile.label.clone();
        let placeholder = self.whatsapp_name(account).unwrap_or_default();
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(label)
                .placeholder(placeholder)
        });
        let subscription = cx.subscribe_in(
            &input,
            window,
            |this, state, event: &InputEvent, window, cx| match event {
                InputEvent::Change => {
                    let value = state.read(cx).value();
                    if value.chars().count() > LABEL_LIMIT {
                        let cut: String = value.chars().take(LABEL_LIMIT).collect();
                        state.update(cx, |field, cx| field.set_value(cut, window, cx));
                    }
                }
                InputEvent::PressEnter { .. } | InputEvent::Blur => this.finish_renaming(true, cx),
                _ => {}
            },
        );
        // Focused once the click that asked for it is done, or the row it
        // landed on takes the focus back; the whole name is selected, so
        // typing replaces it.
        let field = input.clone();
        cx.defer_in(window, move |_, window, cx| {
            field.update(cx, |field, cx| {
                field.focus(window, cx);
                field.select_all(window, cx);
            });
        });
        self.renaming = Some(Renaming {
            account: account.clone(),
            input,
            _subscription: subscription,
        });
        cx.notify();
    }

    /// Ends the rename, keeping the typed label when `save`. An empty label
    /// names the number by its WhatsApp name again.
    pub(crate) fn finish_renaming(&mut self, save: bool, cx: &mut Context<Self>) {
        let Some(renaming) = self.renaming.take() else {
            return;
        };
        if save {
            let label = renaming.input.read(cx).value().trim().to_owned();
            self.manager.set_label(&renaming.account, label);
            // Settings' field shows the new label when it next opens.
            self.label_fields.clear();
        }
        cx.notify();
    }

    /// Hides `account` or shows it again. Hiding leaves whatever showed it,
    /// and takes the hidden numbers out of the sidebar again.
    pub(crate) fn set_account_hidden(
        &mut self,
        account: &AccountId,
        hidden: bool,
        cx: &mut Context<Self>,
    ) {
        self.manager.set_hidden(account, hidden);
        if !hidden {
            cx.notify();
            return;
        }
        self.hidden_shown = false;
        for account in self.hidden_numbers() {
            self.leave_number(&account, cx);
        }
        self.toast(
            translated(self.locale, "Number hidden. Settings shows it again."),
            cx,
        );
        cx.notify();
    }

    /// The numbers marked hidden.
    fn hidden_numbers(&self) -> Vec<AccountId> {
        let roster = self.manager.roster();
        let hidden = roster.accounts.iter().filter(|profile| profile.hidden);
        hidden.map(|profile| profile.id.clone()).collect()
    }

    /// The shortcut: lists the hidden numbers in the sidebar, where they
    /// open as any number does while staying hidden, or takes them out
    /// again and leaves whatever showed one. Nothing without hidden numbers.
    pub(crate) fn toggle_hidden_numbers(&mut self, cx: &mut Context<Self>) {
        let hidden = self.hidden_numbers();
        if hidden.is_empty() {
            return;
        }
        self.hidden_shown = !self.hidden_shown;
        if !self.hidden_shown {
            for account in &hidden {
                self.leave_number(account, cx);
            }
        }
        cx.notify();
    }

    /// Leaves whatever showed `account`: its folder, its labels, its chat,
    /// its rename field, the inbox's choice of it.
    fn leave_number(&mut self, account: &AccountId, cx: &mut Context<Self>) {
        if self
            .renaming
            .as_ref()
            .is_some_and(|r| &r.account == account)
        {
            self.renaming = None;
        }
        if self.inbox_number.as_ref() == Some(account) {
            self.inbox_number = None;
        }
        let showing = match &self.selection {
            Selection::Account { id, .. } => id == account,
            Selection::Label(label) => &label.account == account,
            Selection::Inbox | Selection::Mentions => false,
        };
        if showing {
            self.selection = Selection::Inbox;
            self.restart_rows();
        }
        if self
            .thread
            .as_ref()
            .is_some_and(|thread| &thread.key.account == account)
        {
            self.close_chat(cx);
        }
    }

    /// A number row's right-click menu.
    pub(crate) fn account_menu(
        &self,
        profile: &Profile,
        cx: &mut Context<Self>,
    ) -> impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static {
        let shell = cx.entity().downgrade();
        let account = profile.id.clone();
        let rename = translated(self.locale, "Rename");
        // A hidden number, listed by the shortcut, offers the way back.
        let hidden = profile.hidden;
        let hide = if hidden {
            translated(self.locale, "Show number")
        } else {
            translated(self.locale, "Hide number")
        };
        let settings = translated(self.locale, "Number settings");
        move |menu, _, _| {
            menu.item(PopupMenuItem::new(rename.clone()).on_click(on(
                &shell,
                &account,
                |shell, account, window, cx| shell.start_renaming(account, window, cx),
            )))
            .item(PopupMenuItem::new(settings.clone()).on_click(on(
                &shell,
                &account,
                |shell, account, _, cx| {
                    shell.settings_number = Some(account.clone());
                    shell.settings_page = crate::settings::Page::Profile;
                    shell.overlay = Some(Overlay::Settings);
                    cx.notify();
                },
            )))
            .separator()
            .item(PopupMenuItem::new(hide.clone()).on_click(on(
                &shell,
                &account,
                move |shell, account, _, cx| shell.set_account_hidden(account, !hidden, cx),
            )))
        }
    }
}

/// A menu item's click, run on the shell for `account`.
fn on(
    shell: &WeakEntity<Shell>,
    account: &AccountId,
    run: impl Fn(&mut Shell, &AccountId, &mut Window, &mut Context<Shell>) + 'static,
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    let shell = shell.clone();
    let account = account.clone();
    move |_, window, cx| {
        let _ = shell.update(cx, |shell, cx| run(shell, &account, window, cx));
    }
}
