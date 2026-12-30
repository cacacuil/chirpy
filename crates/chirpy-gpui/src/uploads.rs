//! The files going out: a strip above the composer for each one sent from
//! the open chat, with how much has gone, how long the rest should take, and
//! a button that stops it.

use gpui::{
    AnyElement, ClickEvent, Context, FontWeight, InteractiveElement as _, IntoElement as _,
    ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled as _, div, relative,
};
use gpui_component::{h_flex, v_flex};
use gpui_kit_assets::IconName;

use chirpy_core::backend::Event;
use chirpy_core::i18n;
use chirpy_core::model::{AccountId, Upload};
use chirpy_core::store::ChatKey;

use crate::scale::px;
use crate::shell::Shell;
use crate::theme::{Tokens, size};
use crate::widgets::{Reachable as _, icon_of, translated};

/// The uploads after `event`. Only the first report, at 0, opens a strip:
/// later ones belong to an upload the reader already cancelled.
fn follow(uploads: &mut Vec<(AccountId, Upload)>, account: &AccountId, event: &Event) {
    match event {
        Event::UploadProgress {
            id,
            gate,
            chat,
            name,
            percent,
            seconds_left,
        } => {
            let known = uploads
                .iter_mut()
                .find(|(owner, upload)| owner == account && upload.id == *id);
            match known {
                Some((_, upload)) => {
                    upload.percent = *percent;
                    upload.seconds_left = *seconds_left;
                }
                None if *percent == 0 => uploads.push((
                    account.clone(),
                    Upload {
                        id: *id,
                        gate: gate.clone(),
                        chat: chat.clone(),
                        name: name.clone(),
                        percent: 0,
                        seconds_left: *seconds_left,
                    },
                )),
                None => {}
            }
        }
        Event::UploadEnded { id } => {
            uploads.retain(|(owner, upload)| owner != account || upload.id != *id)
        }
        _ => {}
    }
}

/// Stops the upload `id` of `account`. Too late once the worker has
/// committed the send: then the strip stays until its message has gone,
/// rather than leaving ahead of a message that still goes out.
fn cancel(uploads: &mut Vec<(AccountId, Upload)>, account: &AccountId, id: u64) {
    uploads.retain(|(owner, upload)| owner != account || upload.id != id || !upload.gate.cancel());
}

impl Shell {
    pub(crate) fn follow_uploads(&mut self, account: &AccountId, event: &Event) {
        follow(&mut self.uploads, account, event);
    }

    /// The strips of the files going out from `key`, if any.
    pub(crate) fn upload_strips(
        &self,
        key: &ChatKey,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let mut strips = v_flex().gap(px(6.));
        let mut any = false;
        for (account, upload) in &self.uploads {
            if account != &key.account || upload.chat != key.chat {
                continue;
            }
            any = true;
            let name = if upload.name.is_empty() {
                translated(self.locale, "Photo").to_string()
            } else {
                upload.name.clone()
            };
            let label = i18n::fill(
                &translated(self.locale, "Sending {name}"),
                &[("name", &name)],
            );
            let stop = i18n::fill(
                &translated(self.locale, "Cancel sending {name}"),
                &[("name", &name)],
            );
            let amount = match upload.seconds_left {
                Some(seconds) => format!(
                    "{}% · {}",
                    upload.percent,
                    i18n::fill(
                        &translated(self.locale, "{time} left"),
                        &[("time", &chirpy_core::util::duration(seconds))],
                    )
                ),
                None => format!("{}%", upload.percent),
            };
            let (owner, id) = (account.clone(), upload.id);
            strips = strips.child(
                v_flex()
                    .gap(px(4.))
                    .px(px(10.))
                    .py(px(6.))
                    .rounded(px(6.))
                    .bg(tokens.muted)
                    .text_size(size::meta())
                    .child(
                        h_flex()
                            .gap(px(8.))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(label),
                            )
                            .child(div().text_color(tokens.muted_foreground).child(amount))
                            .child(
                                div()
                                    .id(SharedString::from(format!("upload-stop-{id}")))
                                    .p(px(2.))
                                    .rounded(px(4.))
                                    .reachable(tokens)
                                    .cursor_pointer()
                                    .hover(|s| s.bg(tokens.border))
                                    .tooltip(move |window, cx| {
                                        gpui_component::tooltip::Tooltip::new(stop.clone())
                                            .build(window, cx)
                                    })
                                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                        cancel(&mut this.uploads, &owner, id);
                                        cx.notify();
                                    }))
                                    .child(icon_of(IconName::X, tokens.muted_foreground)),
                            ),
                    )
                    // Before it is prepared nothing has gone: an empty track.
                    .child(
                        div().h(px(3.)).rounded(px(2.)).bg(tokens.border).child(
                            div()
                                .h_full()
                                .rounded(px(2.))
                                .bg(tokens.accent)
                                .w(relative(f32::from(upload.percent.min(100)) / 100.)),
                        ),
                    ),
            );
        }
        any.then(|| strips.into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chirpy_core::model::UploadGate;

    fn report(id: u64, gate: &UploadGate, percent: u8) -> Event {
        Event::UploadProgress {
            id,
            gate: gate.clone(),
            chat: "chat".to_owned(),
            name: "plan.pdf".to_owned(),
            percent,
            seconds_left: None,
        }
    }

    #[test]
    fn a_strip_opens_at_zero_follows_the_upload_and_leaves_when_it_ends() {
        let (one, two) = (AccountId::from("1"), AccountId::from("2"));
        let gate = UploadGate::default();
        let mut uploads = Vec::new();
        follow(&mut uploads, &one, &report(7, &gate, 0));
        follow(&mut uploads, &one, &report(7, &gate, 40));
        assert_eq!(uploads.len(), 1);
        assert_eq!(uploads[0].1.percent, 40);
        // Another number's upload of the same id is its own.
        follow(&mut uploads, &two, &Event::UploadEnded { id: 7 });
        assert_eq!(uploads.len(), 1);
        follow(&mut uploads, &one, &Event::UploadEnded { id: 7 });
        assert!(uploads.is_empty());
    }

    #[test]
    fn a_cancelled_upload_leaves_at_once_and_does_not_come_back() {
        let account = AccountId::first();
        let gate = UploadGate::default();
        let mut uploads = Vec::new();
        follow(&mut uploads, &account, &report(7, &gate, 0));
        cancel(&mut uploads, &account, 7);
        assert!(uploads.is_empty(), "the strip leaves at once");
        assert!(gate.is_cancelled(), "the worker will not send it");
        follow(&mut uploads, &account, &report(7, &gate, 30));
        assert!(uploads.is_empty(), "a late report opens nothing");
    }

    #[test]
    fn an_upload_already_committed_keeps_its_strip() {
        let account = AccountId::first();
        let gate = UploadGate::default();
        let mut uploads = Vec::new();
        follow(&mut uploads, &account, &report(7, &gate, 0));
        assert!(gate.commit());
        cancel(&mut uploads, &account, 7);
        assert_eq!(uploads.len(), 1, "the message still goes out");
    }
}
