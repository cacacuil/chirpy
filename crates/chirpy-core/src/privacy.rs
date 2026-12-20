//! WhatsApp account privacy: last seen, online, profile photo, About, groups,
//! read receipts, and calls. The values live on the phone, not in
//! `settings.json`; Chirpy reads them on connect and writes one category at a
//! time.
//!
//! "My contacts except…" is shown when the account holds it, but not offered:
//! the people it excludes are edited on the phone.

use std::borrow::Cow;
use std::collections::HashMap;

use whatsapp_rust::wacore::iq::privacy::{PrivacyCategory, PrivacySettingsResponse, PrivacyValue};

use crate::backend::Event;
use crate::i18n::{Locale, gettext, pgettext};
use crate::model::{ChatKind, Delivery};

/// Account privacy category shown in Settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PrivacyKind {
    /// Who can see when we were last online.
    LastSeen,
    /// Who can see that we are online now.
    Online,
    /// Who can see our profile photo.
    Profile,
    /// Who can see our About text.
    About,
    /// Who can add us to groups.
    GroupAdd,
    /// Whether read receipts are sent.
    ReadReceipts,
    /// Who can ring us.
    CallAdd,
}

impl PrivacyKind {
    /// Every category, in the phone's order.
    pub const ALL: [Self; 7] = [
        Self::LastSeen,
        Self::Online,
        Self::Profile,
        Self::About,
        Self::GroupAdd,
        Self::ReadReceipts,
        Self::CallAdd,
    ];

    /// The category's name for Settings.
    pub fn label(self, locale: Locale) -> Cow<'static, str> {
        match self {
            Self::LastSeen => pgettext(locale, "privacy", "Last seen"),
            Self::Online => pgettext(locale, "privacy", "Online"),
            Self::Profile => pgettext(locale, "privacy", "Profile photo"),
            Self::About => pgettext(locale, "privacy", "About"),
            Self::GroupAdd => pgettext(locale, "privacy", "Groups"),
            Self::ReadReceipts => pgettext(locale, "privacy", "Read receipts"),
            Self::CallAdd => pgettext(locale, "privacy", "Calls"),
        }
    }

    /// Extra explanation for Settings, empty when the label says enough.
    pub fn hint(self, locale: Locale) -> Cow<'static, str> {
        match self {
            // The label and the choices say the rest.
            Self::LastSeen | Self::Online | Self::Profile | Self::About | Self::CallAdd => {
                Cow::Borrowed("")
            }
            Self::GroupAdd => gettext(locale, "Who can add you to groups."),
            Self::ReadReceipts => {
                gettext(locale, "For your whole account. Groups always send them.")
            }
        }
    }

    /// The values offered in the picker, which are the ones the phone offers.
    /// The account can hold others (an Except list, or an older "Nobody" for
    /// groups); those are shown but not offered.
    pub fn choices(self) -> &'static [PrivacyChoice] {
        match self {
            Self::LastSeen | Self::Profile | Self::About => &[
                PrivacyChoice::Everyone,
                PrivacyChoice::Contacts,
                PrivacyChoice::Nobody,
            ],
            Self::GroupAdd => &[PrivacyChoice::Everyone, PrivacyChoice::Contacts],
            Self::Online => &[PrivacyChoice::Everyone, PrivacyChoice::SameAsLastSeen],
            Self::ReadReceipts => &[PrivacyChoice::Everyone, PrivacyChoice::Nobody],
            Self::CallAdd => &[PrivacyChoice::Everyone, PrivacyChoice::Known],
        }
    }

    /// A stable name for widget ids.
    pub fn wire_name(self) -> &'static str {
        match self {
            Self::LastSeen => "last",
            Self::Online => "online",
            Self::Profile => "profile",
            Self::About => "status",
            Self::GroupAdd => "groupadd",
            Self::ReadReceipts => "readreceipts",
            Self::CallAdd => "calladd",
        }
    }

    /// Converts the library's category, if it is one we show.
    pub fn from_wire(category: &PrivacyCategory) -> Option<Self> {
        match category {
            PrivacyCategory::Last => Some(Self::LastSeen),
            PrivacyCategory::Online => Some(Self::Online),
            PrivacyCategory::Profile => Some(Self::Profile),
            PrivacyCategory::Status => Some(Self::About),
            PrivacyCategory::GroupAdd => Some(Self::GroupAdd),
            PrivacyCategory::ReadReceipts => Some(Self::ReadReceipts),
            PrivacyCategory::CallAdd => Some(Self::CallAdd),
            PrivacyCategory::Messages
            | PrivacyCategory::DefenseMode
            | PrivacyCategory::Other(_) => None,
        }
    }

    /// Converts to the library's category.
    pub fn to_wire(self) -> PrivacyCategory {
        match self {
            Self::LastSeen => PrivacyCategory::Last,
            Self::Online => PrivacyCategory::Online,
            Self::Profile => PrivacyCategory::Profile,
            Self::About => PrivacyCategory::Status,
            Self::GroupAdd => PrivacyCategory::GroupAdd,
            Self::ReadReceipts => PrivacyCategory::ReadReceipts,
            Self::CallAdd => PrivacyCategory::CallAdd,
        }
    }
}

/// One account privacy value. Not every value is valid for every category.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PrivacyChoice {
    /// Anyone.
    Everyone,
    /// Only the account's contacts.
    Contacts,
    /// My contacts except a list the phone edits.
    Except,
    /// No one.
    Nobody,
    /// Follows the last seen setting.
    SameAsLastSeen,
    /// Calls: only known callers ring.
    Known,
}

impl PrivacyChoice {
    /// The choice's name for Settings.
    pub fn label(self, locale: Locale) -> Cow<'static, str> {
        match self {
            Self::Everyone => pgettext(locale, "privacy", "Everyone"),
            Self::Contacts => pgettext(locale, "privacy", "My contacts"),
            Self::Except => pgettext(locale, "privacy", "My contacts except…"),
            Self::Nobody => pgettext(locale, "privacy", "Nobody"),
            Self::SameAsLastSeen => pgettext(locale, "privacy", "Same as last seen"),
            Self::Known => pgettext(locale, "privacy", "Silence unknown callers"),
        }
    }

    /// Converts the library's value, if it is one we show.
    pub fn from_wire(value: &PrivacyValue) -> Option<Self> {
        match value {
            PrivacyValue::All => Some(Self::Everyone),
            PrivacyValue::Contacts => Some(Self::Contacts),
            PrivacyValue::ContactBlacklist => Some(Self::Except),
            PrivacyValue::None => Some(Self::Nobody),
            PrivacyValue::MatchLastSeen => Some(Self::SameAsLastSeen),
            PrivacyValue::Known => Some(Self::Known),
            PrivacyValue::Off | PrivacyValue::OnStandard | PrivacyValue::Other(_) => None,
        }
    }

    /// Converts to the library's value.
    pub fn to_wire(self) -> PrivacyValue {
        match self {
            Self::Everyone => PrivacyValue::All,
            Self::Contacts => PrivacyValue::Contacts,
            Self::Except => PrivacyValue::ContactBlacklist,
            Self::Nobody => PrivacyValue::None,
            Self::SameAsLastSeen => PrivacyValue::MatchLastSeen,
            Self::Known => PrivacyValue::Known,
        }
    }
}

/// The account's privacy as the phone last reported it, with the writes still
/// in flight applied on top.
#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    values: HashMap<PrivacyKind, PrivacyChoice>,
    /// The confirmed value behind each write in flight, restored if it fails.
    revert: HashMap<PrivacyKind, PrivacyChoice>,
    /// The last fetch failed; the values shown may be stale.
    pub fetch_failed: bool,
    /// A fetch has succeeded since linking.
    pub loaded: bool,
}

impl Snapshot {
    /// The value for a category, if known.
    pub fn get(&self, kind: PrivacyKind) -> Option<PrivacyChoice> {
        self.values.get(&kind).copied()
    }

    /// Whether a write for the category is still in flight.
    pub fn pending(&self, kind: PrivacyKind) -> bool {
        self.revert.contains_key(&kind)
    }

    /// Whether the rows can be edited: the phone's values are loaded and the
    /// last fetch did not fail.
    pub fn editable(&self) -> bool {
        self.loaded && !self.fetch_failed
    }

    /// Takes a fetched snapshot. A failed fetch keeps what was shown and
    /// marks it stale. A write still in flight keeps its value, and the
    /// fetched one becomes what a failure restores.
    pub fn apply_fetch(&mut self, values: Vec<(PrivacyKind, PrivacyChoice)>, failed: bool) {
        self.fetch_failed = failed;
        if failed {
            return;
        }
        let mut fresh: HashMap<_, _> = values.into_iter().collect();
        for (kind, confirmed) in &mut self.revert {
            if let Some(fetched) = fresh.get(kind) {
                *confirmed = *fetched;
            }
            if let Some(optimistic) = self.values.get(kind) {
                fresh.insert(*kind, *optimistic);
            }
        }
        self.values = fresh;
        self.loaded = true;
    }

    /// Shows `choice` at once and remembers what to restore. Returns false
    /// when nothing should be written: the category is unknown, already
    /// holds the value, or has a write in flight.
    pub fn begin_set(&mut self, kind: PrivacyKind, choice: PrivacyChoice) -> bool {
        let Some(current) = self.get(kind) else {
            return false;
        };
        if current == choice || self.pending(kind) || !kind.choices().contains(&choice) {
            return false;
        }
        self.revert.insert(kind, current);
        self.values.insert(kind, choice);
        true
    }

    /// The phone confirmed a write. Returns false for a confirmation nothing
    /// here was waiting for, such as one from before an unlink.
    pub fn finish_set(&mut self, kind: PrivacyKind) -> bool {
        self.revert.remove(&kind).is_some()
    }

    /// The phone refused a write: the confirmed value comes back.
    pub fn fail_set(&mut self, kind: PrivacyKind) {
        if let Some(confirmed) = self.revert.remove(&kind) {
            self.values.insert(kind, confirmed);
        }
    }

    /// Sample values for the demo Settings page.
    pub fn demo() -> Self {
        let mut snapshot = Self::default();
        snapshot.apply_fetch(
            vec![
                (PrivacyKind::LastSeen, PrivacyChoice::Except),
                (PrivacyKind::Online, PrivacyChoice::SameAsLastSeen),
                (PrivacyKind::Profile, PrivacyChoice::Contacts),
                (PrivacyKind::About, PrivacyChoice::Everyone),
                (PrivacyKind::GroupAdd, PrivacyChoice::Contacts),
                (PrivacyKind::ReadReceipts, PrivacyChoice::Everyone),
                (PrivacyKind::CallAdd, PrivacyChoice::Everyone),
            ],
            false,
        );
        snapshot
    }
}

/// One account's privacy as a window keeps it: the phone's values and
/// whether read receipts are off for the whole account.
#[derive(Clone, Debug, Default)]
pub struct AccountPrivacy {
    /// The phone's values, with writes in flight applied.
    pub snapshot: Snapshot,
    /// Read receipts are off for the account.
    pub receipts_off: bool,
}

impl AccountPrivacy {
    /// Takes in one of the account's events; answers whether it was a
    /// privacy event.
    pub fn apply(&mut self, event: &Event) -> bool {
        apply_event(&mut self.snapshot, &mut self.receipts_off, event)
    }
}

/// Applies a privacy event to a window's snapshot and its read-receipts
/// flag; answers whether the event was one. The account's value wins over
/// the local switch: it is what the phone and the other linked devices
/// enforce.
pub fn apply_event(snapshot: &mut Snapshot, receipts_off: &mut bool, event: &Event) -> bool {
    match event {
        Event::ReceiptsPrivacy { disabled } => *receipts_off = *disabled,
        Event::AccountPrivacy { values, failed } => {
            snapshot.apply_fetch(values.clone(), *failed);
            if let Some(choice) = snapshot.get(PrivacyKind::ReadReceipts) {
                *receipts_off = choice != PrivacyChoice::Everyone;
            }
        }
        // A confirmation nothing waits for belongs to an account that has
        // since been unlinked.
        Event::AccountPrivacySaved { kind } => {
            if snapshot.finish_set(*kind) && *kind == PrivacyKind::ReadReceipts {
                *receipts_off = snapshot.get(*kind) != Some(PrivacyChoice::Everyone);
            }
        }
        Event::AccountPrivacyFailed { kind } => snapshot.fail_set(*kind),
        _ => return false,
    }
    true
}

/// A DM read receipt is not visible in WhatsApp when our account has read
/// receipts off. The archived status stays intact; this is what to show.
pub fn display_delivery(
    status: Delivery,
    from_me: bool,
    chat_kind: ChatKind,
    account_receipts_off: bool,
) -> Delivery {
    if account_receipts_off && chat_kind == ChatKind::Direct && from_me && status == Delivery::Read
    {
        Delivery::Delivered
    } else {
        status
    }
}

/// The categories and values the phone reported that Chirpy shows. A value
/// the library does not consider valid for its category is left out.
pub fn values_from_response(
    settings: &PrivacySettingsResponse,
) -> Vec<(PrivacyKind, PrivacyChoice)> {
    settings
        .settings
        .iter()
        .filter(|setting| setting.category.is_valid_value(&setting.value))
        .filter_map(|setting| {
            Some((
                PrivacyKind::from_wire(&setting.category)?,
                PrivacyChoice::from_wire(&setting.value)?,
            ))
        })
        .collect()
}

/// The wire form of a write, for a value the picker offers.
pub fn wire_set(
    kind: PrivacyKind,
    choice: PrivacyChoice,
) -> Option<(PrivacyCategory, PrivacyValue)> {
    if !kind.choices().contains(&choice) {
        return None;
    }
    let value = choice.to_wire();
    let category = kind.to_wire();
    category.is_valid_value(&value).then_some((category, value))
}

#[cfg(test)]
mod tests {
    use super::*;
    use whatsapp_rust::wacore::iq::privacy::PrivacySetting;

    const ALL_CHOICES: [PrivacyChoice; 6] = [
        PrivacyChoice::Everyone,
        PrivacyChoice::Contacts,
        PrivacyChoice::Except,
        PrivacyChoice::Nobody,
        PrivacyChoice::SameAsLastSeen,
        PrivacyChoice::Known,
    ];

    #[test]
    fn read_ticks_hide_in_direct_chats_while_receipts_are_off() {
        use Delivery::*;
        let show = |status, from_me, kind, off| display_delivery(status, from_me, kind, off);
        assert_eq!(show(Read, true, ChatKind::Direct, true), Delivered);
        assert_eq!(show(Read, true, ChatKind::Direct, false), Read);
        assert_eq!(show(Read, true, ChatKind::Group, true), Read);
        assert_eq!(show(Played, true, ChatKind::Direct, true), Played);
        assert_eq!(show(Read, false, ChatKind::Direct, true), Read);
    }

    #[test]
    fn privacy_events_move_the_snapshot_and_the_receipts_flag_together() {
        let mut privacy = AccountPrivacy::default();
        assert!(!privacy.apply(&Event::Error("x".into())));
        let fetched = |choice| Event::AccountPrivacy {
            values: vec![(PrivacyKind::ReadReceipts, choice)],
            failed: false,
        };
        privacy.apply(&fetched(PrivacyChoice::Nobody));
        assert!(privacy.receipts_off, "the account's value wins");
        assert!(
            privacy
                .snapshot
                .begin_set(PrivacyKind::ReadReceipts, PrivacyChoice::Everyone)
        );
        privacy.apply(&Event::AccountPrivacySaved {
            kind: PrivacyKind::ReadReceipts,
        });
        assert!(!privacy.receipts_off);
        privacy.apply(&Event::ReceiptsPrivacy { disabled: true });
        assert!(privacy.receipts_off);
    }

    #[test]
    fn only_offered_values_are_written() {
        for kind in PrivacyKind::ALL {
            for choice in ALL_CHOICES {
                assert_eq!(
                    wire_set(kind, choice).is_some(),
                    kind.choices().contains(&choice),
                    "{kind:?} {choice:?}"
                );
            }
        }
        // An Except list is edited on the phone, never written from here.
        for kind in PrivacyKind::ALL {
            assert!(wire_set(kind, PrivacyChoice::Except).is_none());
        }
        assert!(wire_set(PrivacyKind::GroupAdd, PrivacyChoice::Nobody).is_none());
        assert!(wire_set(PrivacyKind::Online, PrivacyChoice::Nobody).is_none());
        assert!(wire_set(PrivacyKind::ReadReceipts, PrivacyChoice::Contacts).is_none());
    }

    #[test]
    fn every_offered_value_is_one_the_library_accepts() {
        for kind in PrivacyKind::ALL {
            for choice in kind.choices() {
                assert!(
                    kind.to_wire().is_valid_value(&choice.to_wire()),
                    "{kind:?} {choice:?}"
                );
            }
        }
    }

    #[test]
    fn fetch_maps_phone_categories_and_skips_the_rest() {
        let setting = |category, value| PrivacySetting { category, value };
        let settings = PrivacySettingsResponse {
            settings: vec![
                setting(PrivacyCategory::Last, PrivacyValue::ContactBlacklist),
                setting(PrivacyCategory::Online, PrivacyValue::MatchLastSeen),
                setting(PrivacyCategory::ReadReceipts, PrivacyValue::None),
                setting(PrivacyCategory::GroupAdd, PrivacyValue::None),
                setting(PrivacyCategory::DefenseMode, PrivacyValue::Off),
                setting(PrivacyCategory::Messages, PrivacyValue::Contacts),
                // Not a value this category takes.
                setting(PrivacyCategory::Online, PrivacyValue::None),
            ],
        };
        assert_eq!(
            values_from_response(&settings),
            vec![
                (PrivacyKind::LastSeen, PrivacyChoice::Except),
                (PrivacyKind::Online, PrivacyChoice::SameAsLastSeen),
                (PrivacyKind::ReadReceipts, PrivacyChoice::Nobody),
                (PrivacyKind::GroupAdd, PrivacyChoice::Nobody),
            ]
        );
    }

    #[test]
    fn a_failed_write_restores_the_confirmed_value() {
        let mut snapshot = Snapshot::demo();
        assert!(snapshot.begin_set(PrivacyKind::Profile, PrivacyChoice::Nobody));
        assert_eq!(
            snapshot.get(PrivacyKind::Profile),
            Some(PrivacyChoice::Nobody)
        );
        assert!(
            !snapshot.begin_set(PrivacyKind::Profile, PrivacyChoice::Everyone),
            "a second write waits for the first"
        );
        snapshot.fail_set(PrivacyKind::Profile);
        assert_eq!(
            snapshot.get(PrivacyKind::Profile),
            Some(PrivacyChoice::Contacts)
        );
        assert!(!snapshot.pending(PrivacyKind::Profile));
    }

    #[test]
    fn a_fetch_during_a_write_keeps_it_pending() {
        let mut snapshot = Snapshot::demo();
        assert!(snapshot.begin_set(PrivacyKind::Profile, PrivacyChoice::Nobody));
        snapshot.apply_fetch(
            vec![
                (PrivacyKind::Profile, PrivacyChoice::Everyone),
                (PrivacyKind::About, PrivacyChoice::Nobody),
            ],
            false,
        );
        assert!(snapshot.pending(PrivacyKind::Profile));
        assert_eq!(
            snapshot.get(PrivacyKind::Profile),
            Some(PrivacyChoice::Nobody)
        );
        assert_eq!(
            snapshot.get(PrivacyKind::About),
            Some(PrivacyChoice::Nobody)
        );
        // A refusal now restores what the fetch reported.
        snapshot.fail_set(PrivacyKind::Profile);
        assert_eq!(
            snapshot.get(PrivacyKind::Profile),
            Some(PrivacyChoice::Everyone)
        );
    }

    #[test]
    fn a_failed_fetch_keeps_the_values_but_stops_editing() {
        let mut snapshot = Snapshot::demo();
        assert!(snapshot.editable());
        snapshot.apply_fetch(Vec::new(), true);
        assert!(!snapshot.editable());
        assert_eq!(
            snapshot.get(PrivacyKind::Profile),
            Some(PrivacyChoice::Contacts)
        );
        snapshot.apply_fetch(vec![(PrivacyKind::Profile, PrivacyChoice::Nobody)], false);
        assert!(snapshot.editable());
        assert_eq!(
            snapshot.get(PrivacyKind::LastSeen),
            None,
            "the fetch is whole"
        );
    }

    #[test]
    fn nothing_is_written_for_an_unknown_or_unchanged_category() {
        let mut snapshot = Snapshot::default();
        assert!(!snapshot.begin_set(PrivacyKind::Profile, PrivacyChoice::Nobody));
        let mut snapshot = Snapshot::demo();
        assert!(!snapshot.begin_set(PrivacyKind::Profile, PrivacyChoice::Contacts));
        assert!(
            !snapshot.finish_set(PrivacyKind::Profile),
            "nothing was waiting"
        );
    }
}
