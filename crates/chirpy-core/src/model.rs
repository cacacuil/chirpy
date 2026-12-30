//! UI models for chats, messages, and view actions.
//!
//! The backend translates protocol types into these models, keeping protobufs
//! out of views and giving the archive a stable shape.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use serde::{Deserialize, Serialize};

/// Initial and incremental message-page size.
pub const PAGE: usize = 60;

/// What names a staged attachment. It is handed out when the attachment is
/// staged and never changes afterwards, so work that finishes later can say
/// which attachment it belongs to instead of which place in the strip it sat
/// in when the work started.
pub type AttachmentId = u64;

/// A display-name mention selected in the composer and captured with a send.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ComposerMention {
    /// The mentioned person's chat id.
    pub id: String,
    /// The name the composer showed for them.
    pub name: String,
}

/// Whether this file can be decoded and sent as a WhatsApp view-once photo.
pub fn is_view_once_photo_file(path: &Path) -> bool {
    mime_guess2::from_path(path)
        .first_raw()
        .is_some_and(|mime| matches!(mime, "image/jpeg" | "image/png" | "image/webp"))
}

/// The sound a new-message notification makes.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotificationSound {
    /// Pidgin's message sound, the default for new messages.
    #[default]
    #[serde(alias = "chime")]
    Receive,
    /// Pidgin's alert sound, the default for mentions and replies to us.
    #[serde(alias = "ripple")]
    Alert,
    /// Whatever the operating system plays for notifications.
    System,
    /// No sound.
    None,
    /// An audio file Chirpy plays itself.
    Custom(std::path::PathBuf),
}

/// Chat JID string: `<phone>@s.whatsapp.net`, `<id>@g.us`, or `<id>@lid`.
pub type ChatId = String;

/// Live activity another participant is performing in a chat.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChatActivity {
    /// The participant is typing a message.
    Typing,
    /// The participant is recording a voice message.
    RecordingAudio,
}

/// Stable folder name for a linked WhatsApp account on this computer.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct AccountId(pub String);

impl AccountId {
    /// The folder name as a string slice.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The id of the first account, used when a single-account layout is migrated.
    pub fn first() -> Self {
        Self("1".into())
    }

    /// Folder name allocated by the roster: one or more digits, no leading
    /// zero, so it cannot be an absolute path or climb out of `accounts/`.
    pub fn is_safe(value: &str) -> bool {
        let mut chars = value.chars();
        let Some(first) = chars.next() else {
            return false;
        };
        first.is_ascii_digit() && first != '0' && chars.all(|character| character.is_ascii_digit())
    }

    /// Wraps `value` as an account id when it is a safe folder name, otherwise `None`.
    pub fn parse(value: &str) -> Option<Self> {
        Self::is_safe(value).then(|| Self(value.to_owned()))
    }
}

impl std::fmt::Display for AccountId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl From<&str> for AccountId {
    fn from(value: &str) -> Self {
        Self(value.to_owned())
    }
}

/// A composer quote, optionally from a different chat (a private group reply).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReplyTarget {
    /// The id of the quoted message.
    pub id: String,
    /// The chat the quoted message lives in, or `None` for the same chat as the reply.
    pub chat: Option<ChatId>,
}

impl ReplyTarget {
    /// Returns the explicit group source, or the destination for an ordinary same-chat reply.
    pub fn source_chat<'a>(&'a self, destination: &'a str) -> &'a str {
        self.chat.as_deref().unwrap_or(destination)
    }
}

impl From<String> for ReplyTarget {
    /// Wraps a same-chat message id without inventing a cross-chat source.
    fn from(id: String) -> Self {
        Self { id, chat: None }
    }
}

impl From<&str> for ReplyTarget {
    /// Wraps a same-chat message id without inventing a cross-chat source.
    fn from(id: &str) -> Self {
        id.to_owned().into()
    }
}

impl std::ops::Deref for ReplyTarget {
    type Target = str;

    /// Exposes the message id for existing transcript lookup helpers.
    fn deref(&self) -> &str {
        &self.id
    }
}

/// The kind of conversation a chat is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ChatKind {
    /// A one-to-one chat with a single person.
    Direct,
    /// A group chat with several participants.
    Group,
    /// Read-only newsletter or broadcast list.
    Broadcast,
}

impl ChatKind {
    /// Works out the kind from a chat id's server part (`g.us`, `newsletter`, `broadcast`).
    pub fn from_id(id: &str) -> Self {
        match id.rsplit('@').next() {
            Some("g.us") => Self::Group,
            Some("newsletter") | Some("broadcast") => Self::Broadcast,
            _ => Self::Direct,
        }
    }
}

/// A channel a link leads to, as WhatsApp describes it before it is
/// followed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChannelPreview {
    /// The channel's id (`…@newsletter`).
    pub id: ChatId,
    /// The channel's name.
    pub name: String,
    /// What the channel says about itself, if anything.
    pub description: Option<String>,
    /// How many people follow it.
    pub followers: u64,
    /// WhatsApp's verified badge.
    pub verified: bool,
}

/// A quick reply: text saved under a short word, synced with the phone
/// through WhatsApp's `quick_reply` app state. Typing `/` and the word in the
/// composer offers it; picking it only writes the text, which the person
/// still reads and sends.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuickReply {
    /// WhatsApp's id for it, the app-state index key.
    pub id: String,
    /// The word typed after `/`, without the slash.
    pub shortcut: String,
    /// The text it writes.
    pub message: String,
}

impl QuickReply {
    /// The shortcut as stored: no leading slash, no spaces around it.
    pub fn clean_shortcut(typed: &str) -> String {
        typed.trim().trim_start_matches('/').trim().to_owned()
    }

    /// The `/word` being typed at `cursor` (a byte offset): a slash at the
    /// start of the text or after a space, then no space up to the cursor.
    /// Returns where the slash is and the word after it.
    pub fn active_query(text: &str, cursor: usize) -> Option<(usize, &str)> {
        let before = text.get(..cursor)?;
        let slash = before.rfind('/')?;
        let word = &before[slash + 1..];
        let starts_word = before[..slash]
            .chars()
            .next_back()
            .is_none_or(char::is_whitespace);
        (starts_word && !word.contains(char::is_whitespace)).then_some((slash, word))
    }

    /// Replies whose shortcut starts with `query`, any case, shortest first.
    pub fn matching<'a>(replies: &'a [QuickReply], query: &str) -> Vec<&'a QuickReply> {
        let query = query.to_lowercase();
        let mut found: Vec<&QuickReply> = replies
            .iter()
            .filter(|reply| reply.shortcut.to_lowercase().starts_with(&query))
            .collect();
        found.sort_by(|a, b| {
            (a.shortcut.len(), a.shortcut.to_lowercase())
                .cmp(&(b.shortcut.len(), b.shortcut.to_lowercase()))
        });
        found
    }
}

/// A chat label: a name and a colour. It is the phone's WhatsApp Business
/// label (a list, on a personal account), synced both ways; one made here
/// has a `label-` id until the phone has it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Label {
    /// Unique id of the label.
    pub id: String,
    /// The label's display name.
    pub name: String,
    /// `#rrggbb`, lower case.
    pub color_hex: String,
    /// When the label was created, in Unix time.
    pub created_at: i64,
}

/// A subgroup linked to a WhatsApp Community.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommunitySubgroup {
    /// The subgroup's chat id.
    pub id: ChatId,
    /// The subgroup's name.
    pub name: String,
    /// How many people are in the subgroup, when known.
    pub participant_count: Option<u32>,
    /// Whether this is the community's default Announcements group.
    pub is_default_sub_group: bool,
    /// Whether this is the community's General chat subgroup.
    pub is_general_chat: bool,
    /// Whether this subgroup is hidden from non-members.
    pub is_hidden_group: bool,
}

/// A WhatsApp Community parent group and its linked subgroups.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommunityInfo {
    /// The community's chat id.
    pub id: ChatId,
    /// The community's name.
    pub name: String,
    /// The community's description, when it has one.
    pub description: Option<String>,
    /// How many people are in the community, when known.
    pub participant_count: Option<u32>,
    /// The subgroups linked to this community.
    pub subgroups: Vec<CommunitySubgroup>,
}

impl CommunityInfo {
    /// Returns the community's default Announcements subgroup, when present.
    pub fn announcements(&self) -> Option<&CommunitySubgroup> {
        self.subgroups.iter().find(|sg| sg.is_default_sub_group)
    }

    /// The community of `list` that `chat` belongs to, if any.
    pub fn of_chat<'a>(list: &'a [CommunityInfo], chat: &Chat) -> Option<&'a CommunityInfo> {
        if !chat.is_group() {
            return None;
        }
        if let Some(parent) = chat.parent_group_jid.as_deref()
            && let Some(community) = list.iter().find(|community| community.id == parent)
        {
            return Some(community);
        }
        list.iter()
            .find(|community| community.subgroups.iter().any(|sg| sg.id == chat.id))
    }

    /// Whether `chat` is the default Announcements subgroup of a community
    /// in `list`.
    pub fn is_announcements(list: &[CommunityInfo], chat: &Chat) -> bool {
        chat.is_group()
            && (chat.is_default_sub_group
                || list.iter().any(|community| {
                    community
                        .subgroups
                        .iter()
                        .any(|sg| sg.id == chat.id && sg.is_default_sub_group)
                }))
    }
}

/// Chat-list filter chosen from the chips under the search field.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ChatFilter {
    /// Every chat except channels.
    #[default]
    All,
    /// Chats with unread messages.
    Unread,
    /// One-to-one chats: neither groups nor broadcasts.
    Private,
    /// Chats marked as a favorite, here or on the phone.
    Favorites,
    /// Group chats.
    Groups,
    /// Followed channels (newsletters), kept out of the other filters as in
    /// the official apps.
    Channels,
}

/// The chat list's filter as settings keep it: a chip or a label. `None` is
/// the All chip.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ListFilter {
    /// One of the filter chips.
    Chip(ChatFilter),
    /// A local label, by its id.
    Label(String),
}

impl ListFilter {
    const LABEL: &'static str = "label:";

    /// The text stored for this filter; `None` for showing every chat.
    pub fn key(chip: ChatFilter, label: Option<&str>) -> Option<String> {
        if let Some(label) = label {
            return Some(format!("{}{label}", Self::LABEL));
        }
        let key = match chip {
            ChatFilter::All => return None,
            ChatFilter::Unread => "unread",
            ChatFilter::Private => "private",
            ChatFilter::Favorites => "favorites",
            ChatFilter::Groups => "groups",
            ChatFilter::Channels => "channels",
        };
        Some(key.to_owned())
    }

    /// Reads a stored filter. Anything unknown, as a later version may
    /// write, shows every chat.
    pub fn parse(key: &str) -> Option<Self> {
        if let Some(label) = key.strip_prefix(Self::LABEL) {
            return (!label.is_empty()).then(|| Self::Label(label.to_owned()));
        }
        let chip = match key {
            "unread" => ChatFilter::Unread,
            "private" => ChatFilter::Private,
            "favorites" => ChatFilter::Favorites,
            "groups" => ChatFilter::Groups,
            "channels" => ChatFilter::Channels,
            _ => return None,
        };
        Some(Self::Chip(chip))
    }
}

impl ChatFilter {
    /// Every chip, in the order they are shown.
    pub const EVERY: [Self; 6] = [
        Self::All,
        Self::Unread,
        Self::Private,
        Self::Favorites,
        Self::Groups,
        Self::Channels,
    ];

    /// The chip's translated name.
    pub fn label(self, locale: crate::i18n::Locale) -> std::borrow::Cow<'static, str> {
        use crate::i18n::gettext;
        match self {
            Self::All => gettext(locale, "All"),
            Self::Unread => gettext(locale, "Unread"),
            Self::Private => gettext(locale, "Private"),
            Self::Favorites => gettext(locale, "Favorites"),
            Self::Groups => gettext(locale, "Groups"),
            Self::Channels => gettext(locale, "Channels"),
        }
    }

    /// Whether `chat` belongs under this chip.
    pub fn matches(self, chat: &Chat) -> bool {
        match self {
            Self::All => !chat.is_channel(),
            Self::Unread => chat.looks_unread() && !chat.is_channel(),
            Self::Private => chat.kind == ChatKind::Direct,
            Self::Favorites => chat.favorite && !chat.is_channel(),
            Self::Groups => chat.kind == ChatKind::Group,
            Self::Channels => chat.is_channel(),
        }
    }
}

/// Call-history filter chosen from the chips under the Calls page's search
/// field.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CallFilter {
    /// Every call.
    #[default]
    All,
    /// Calls to us that nobody took, group calls included.
    Missed,
}

impl CallFilter {
    /// Every call filter, in the order they are shown.
    pub const EVERY: [Self; 2] = [Self::All, Self::Missed];

    /// The chip's translated name.
    pub fn label(self, locale: crate::i18n::Locale) -> std::borrow::Cow<'static, str> {
        use crate::i18n::gettext;
        match self {
            Self::All => gettext(locale, "All"),
            Self::Missed => gettext(locale, "Missed"),
        }
    }

    /// The text settings keep for this filter; `None` for every call.
    pub fn key(self) -> Option<String> {
        match self {
            Self::All => None,
            Self::Missed => Some("missed".to_owned()),
        }
    }

    /// Reads a stored filter. Anything unknown, as a later version may
    /// write, shows every call.
    pub fn parse(key: Option<&str>) -> Self {
        match key {
            Some("missed") => Self::Missed,
            _ => Self::All,
        }
    }
}

/// A conversation as the chat list and header know it.
#[derive(Clone, Debug, PartialEq)]
pub struct Chat {
    /// The chat's canonical id.
    pub id: ChatId,
    /// Best known address-book, push, or phone-number name.
    pub name: String,
    /// Distinguishes an actual subject "Group" from older cached placeholders.
    pub group_subject_known: bool,
    /// Whether this is a direct chat, a group, or a broadcast.
    pub kind: ChatKind,
    /// Latest-message Unix timestamp used for ordering.
    pub last_activity: i64,
    /// Number of unread messages.
    pub unread: u32,
    /// Marked unread here or on another device: the empty unread dot, with no
    /// pending count. Synced with the phone.
    pub marked_unread: bool,
    /// Whether the chat is archived.
    pub archived: bool,
    /// Whether the chat is pinned to the top of the list.
    pub pinned: bool,
    /// Pin time in Unix milliseconds; zero for older archives with no ordering.
    pub pinned_at: i64,
    /// Mute end as Unix seconds; `Some(0)` means indefinite.
    pub muted_until: Option<i64>,
    /// Latest message shown in the chat list.
    pub last: Option<LastMessage>,
    /// Whether the chat is one of the favorites, which sync with the phone.
    /// It is not a WhatsApp pin.
    pub favorite: bool,
    /// Place in the phone's favorites list, which orders the Favorites chip.
    pub favorite_position: u32,
    /// Canonical group-member ids, empty until loaded.
    pub participants: Vec<String>,
    /// Group description: `None` until metadata is fetched, `Some("")`
    /// when fetched without a description, otherwise the original text.
    pub group_description: Option<String>,
    /// Whether this is an announcement group where we cannot post.
    pub read_only: bool,
    /// Whether we confirmed leaving this group or channel. Kept apart from
    /// `read_only`, which an announcement group also carries and which a later
    /// metadata refresh rewrites.
    pub left: bool,
    /// Whether only admins may change the group's name and photo (WhatsApp's
    /// "Edit group settings"); `None` until the group's metadata has said.
    pub info_locked: Option<bool>,
    /// Whether we are an admin of this group, as its metadata last said.
    pub admin: bool,
    /// Who may do what in the group, and who its admins are; `None` until
    /// the group's metadata has said.
    pub group_settings: Option<GroupSettings>,
    /// Hidden while WhatsApp chat lock is enabled on the phone.
    pub locked: bool,
    /// Disappearing-message duration in seconds. `Some(0)` is the timer
    /// WhatsApp turned off, which is not the same as never having heard about
    /// it: `None` means nobody has said.
    pub ephemeral_expiration: Option<u32>,
    /// Labels worn by this chat, in creation order. Local to this computer.
    pub labels: Vec<String>,
    /// This chat's own notification sound; `None` follows Settings.
    pub notification_sound: Option<NotificationSound>,
    /// The oldest unread message that mentions us (or everyone), which the
    /// chat list marks with "@" and opening the chat shows.
    pub unread_mention: Option<String>,
    /// This chat's own voice message speed; `None` follows Settings.
    pub voice_speed: Option<f32>,
    /// Parent WhatsApp Community JID when this group belongs to a community.
    pub parent_group_jid: Option<ChatId>,
    /// Whether this JID is a WhatsApp Community parent shell itself.
    pub is_parent_group: bool,
    /// Whether this group is a community's default Announcements channel.
    pub is_default_sub_group: bool,
}

/// A group's permissions and admins, as its metadata says. Kept in the
/// archive with the chat; a change made here lands once WhatsApp accepts it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct GroupSettings {
    /// Only admins may send messages (WhatsApp's announcement mode).
    pub announce: bool,
    /// Every member may add people, not only admins.
    pub members_add: bool,
    /// Admins approve people who join through the link.
    pub approval: bool,
    /// Every member may see and share the invite link, not only admins.
    pub members_share_link: bool,
    /// The admins under canonical chat ids, the creator included.
    pub admins: Vec<String>,
    /// The creator (WhatsApp's super admin), under canonical chat ids.
    pub super_admins: Vec<String>,
}

/// The message shown as a chat's preview in the chat list.
#[derive(Clone, Debug, PartialEq)]
pub struct LastMessage {
    /// Whether we sent the message.
    pub from_me: bool,
    /// Id of the sender.
    pub sender: String,
    /// Group-message sender.
    pub sender_name: Option<String>,
    /// One-line preview text of the message.
    pub summary: String,
    /// The whole message behind `summary`, every line of it: the chat row
    /// shows it in a tooltip when the one-line preview cannot.
    pub full: String,
    /// Whether `summary` and `full` start with a content label such as
    /// "Photo" rather than the message's own text.
    pub labelled: bool,
    /// Delivery state of the message, which matters when we sent it.
    pub status: Delivery,
}

impl LastMessage {
    /// `full` with its content label in `locale`.
    pub fn full_in(&self, locale: crate::i18n::Locale) -> std::borrow::Cow<'_, str> {
        self.localized(locale, &self.full)
    }

    fn localized<'a>(
        &self,
        locale: crate::i18n::Locale,
        text: &'a str,
    ) -> std::borrow::Cow<'a, str> {
        if self.labelled {
            localized_summary(locale, text)
        } else {
            std::borrow::Cow::Borrowed(text)
        }
    }
}

impl Chat {
    /// Creates an empty chat with the given id and name, its kind taken from the id.
    pub fn new(id: ChatId, name: String) -> Self {
        let kind = ChatKind::from_id(&id);
        Self {
            id,
            name,
            group_subject_known: false,
            kind,
            last_activity: 0,
            unread: 0,
            marked_unread: false,
            archived: false,
            pinned: false,
            pinned_at: 0,
            muted_until: None,
            last: None,
            favorite: false,
            favorite_position: 0,
            participants: Vec::new(),
            group_description: None,
            read_only: false,
            left: false,
            info_locked: None,
            admin: false,
            group_settings: None,
            locked: false,
            ephemeral_expiration: None,
            labels: Vec::new(),
            notification_sound: None,
            unread_mention: None,
            voice_speed: None,
            parent_group_jid: None,
            is_parent_group: false,
            is_default_sub_group: false,
        }
    }

    /// Newsletter publishing permissions are not supported by this client.
    pub fn can_send(&self) -> bool {
        // A channel takes posts from its owner and admins only.
        if self.is_channel() {
            return self.admin && !self.left;
        }
        !self.read_only && !self.left && !self.is_parent_group && self.kind != ChatKind::Broadcast
    }

    /// A followed WhatsApp channel (newsletter).
    pub fn is_channel(&self) -> bool {
        self.id.ends_with("@newsletter")
    }

    /// Whether this chat is a group.
    pub fn is_group(&self) -> bool {
        self.kind == ChatKind::Group
    }

    /// Never held a message: history sync files such a conversation for
    /// many contacts, and the phone lists none of them.
    pub fn never_messaged(&self) -> bool {
        self.last.is_none() && self.last_activity == 0
    }

    /// Counted unread, or marked unread with nothing pending.
    pub fn looks_unread(&self) -> bool {
        self.unread > 0 || self.marked_unread
    }

    /// Whether Leave is offered. `ours` holds every id we may be listed
    /// under (phone number and privacy id). An empty group member list, or no
    /// known id of ours, means the membership is not known yet, so the group
    /// still offers it. A channel stays leaveable until leaving marks it.
    pub fn can_leave(&self, ours: &[&str]) -> bool {
        // A chat we already left has nothing to leave, even when the phone
        // never told us who was in it. `read_only` cannot say this on its own:
        // an announcement group we are still in carries it too.
        if self.left {
            return false;
        }
        if self.is_channel() {
            return !self.read_only;
        }
        if !self.is_group() {
            return false;
        }
        ours.is_empty() || self.participants.is_empty() || self.lists_any(ours)
    }

    /// Whether we may change the group's name and photo: any member while the
    /// group's info is open to everyone, only admins once it is locked. Until
    /// the metadata says which, nothing is offered, and a group we left is
    /// not ours to edit.
    pub fn can_edit_info(&self) -> bool {
        self.is_group() && !self.left && (self.admin || self.info_locked == Some(false))
    }

    /// Whether we may add people to the group: admins always, other members
    /// only while the group lets every member add (WhatsApp's "Add other
    /// members"). Nothing is offered until the metadata says.
    pub fn can_add_members(&self) -> bool {
        self.is_group()
            && !self.left
            && (self.admin
                || self
                    .group_settings
                    .as_ref()
                    .is_some_and(|settings| settings.members_add))
    }

    /// Whether the group's invite link is shown: to admins, and to every
    /// member while the group lets members share it.
    pub fn can_share_invite_link(&self) -> bool {
        self.is_group()
            && !self.left
            && (self.admin
                || self
                    .group_settings
                    .as_ref()
                    .is_some_and(|settings| settings.members_share_link))
    }

    /// Whether we run the group: its permissions, resetting its link, and
    /// what its members may be made. Only admins do.
    pub fn can_manage_group(&self) -> bool {
        self.is_group() && !self.left && self.admin
    }

    /// Whether `member` is one of the group's admins, as its metadata said.
    pub fn is_group_admin(&self, member: &str) -> bool {
        self.group_settings
            .as_ref()
            .is_some_and(|settings| settings.admins.iter().any(|id| id == member))
    }

    /// Whether `member` created the group, whom nobody can dismiss or remove.
    pub fn is_group_creator(&self, member: &str) -> bool {
        self.group_settings
            .as_ref()
            .is_some_and(|settings| settings.super_admins.iter().any(|id| id == member))
    }

    /// Whether we may mention everyone. A group of at most
    /// [`crate::mentions::OPEN_LIMIT`] people allows any member who can post.
    /// A larger group allows only admins. An empty member list means the
    /// phone has not said who is in, so nothing is offered yet.
    pub fn can_mention_everyone(&self) -> bool {
        self.is_group()
            && self.can_send()
            && !self.participants.is_empty()
            && (self.participants.len() <= crate::mentions::OPEN_LIMIT || self.admin)
    }

    /// Whether the member list names any of `ours`.
    pub fn lists_any(&self, ours: &[&str]) -> bool {
        self.participants
            .iter()
            .any(|id| ours.contains(&id.as_str()))
    }

    /// Whether the chat is muted at `now` (Unix seconds).
    pub fn muted(&self, now: i64) -> bool {
        matches!(self.muted_until, Some(0)) || self.muted_until.is_some_and(|until| until > now)
    }

    /// The chat's disappearing-message duration, and only while the timer is
    /// on. A timer WhatsApp turned off is a fact about the chat, not a timer,
    /// so it reads as none here.
    pub fn disappearing_timer(&self) -> Option<u32> {
        self.ephemeral_expiration.filter(|seconds| *seconds > 0)
    }

    /// Direct-chat phone number as digits.
    pub fn phone(&self) -> Option<&str> {
        phone_of(&self.id)
    }
}

/// Whether a name is only a phone number, grouped or as WhatsApp masks it
/// (`+55∙∙∙∙∙∙∙∙12`) for someone not in the contacts: no saved name.
pub fn is_number_only(name: &str) -> bool {
    name.chars().any(|c| c.is_ascii_digit())
        && name
            .chars()
            .all(|c| c.is_ascii_digit() || matches!(c, '+' | ' ' | '(' | ')' | '-' | '\u{2219}'))
}

/// Whether `id` is an AI bot's chat (Meta AI, or an agent such as Muse).
pub fn is_bot(id: &str) -> bool {
    id.rsplit_once('@')
        .is_some_and(|(_, server)| server == "bot")
}

/// Extracts digits from a `<phone>@s.whatsapp.net` id.
pub fn phone_of(id: &str) -> Option<&str> {
    let (user, server) = id.split_once('@')?;
    (server == "s.whatsapp.net" && user.chars().all(|c| c.is_ascii_digit())).then_some(user)
}

/// Outgoing-message delivery state.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Delivery {
    /// Incoming message without outgoing receipts.
    #[default]
    None,
    /// Sent to the backend but not acknowledged by the server.
    Pending,
    /// The server acknowledged the message.
    Sent,
    /// The message reached the recipient's device.
    Delivered,
    /// The recipient read the message.
    Read,
    /// The recipient played the voice or audio message.
    Played,
    /// The message could not be sent.
    Failed,
}

impl Delivery {
    /// Whether an outgoing message is still pending.
    pub fn in_flight(self) -> bool {
        matches!(self, Delivery::Pending)
    }
}

/// A single message in a chat, as the archive and views hold it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Message {
    /// WhatsApp message id, unique within a chat.
    pub id: String,
    /// The chat the message belongs to.
    pub chat: ChatId,
    /// Sender JID, including our own for outgoing messages.
    pub sender: String,
    /// Group sender's push name at receipt time.
    pub sender_name: Option<String>,
    /// Whether we sent the message.
    pub from_me: bool,
    /// Unix seconds.
    pub timestamp: i64,
    /// The phone's order within a history conversation, used to break timestamp
    /// ties. Live messages and older archives may not have one.
    #[serde(default)]
    pub history_order: Option<i64>,
    /// What the message holds: text, media, a poll, a call, and so on.
    pub content: Content,
    /// Delivery state of the message.
    pub status: Delivery,
    /// First delivered-receipt Unix timestamp for outgoing messages.
    #[serde(default)]
    pub delivered_at: Option<i64>,
    /// First read or played receipt Unix timestamp.
    #[serde(default)]
    pub read_at: Option<i64>,
    /// The message this one replies to, if any.
    pub quoted: Option<Quoted>,
    /// Reactions left on the message.
    pub reactions: Vec<Reaction>,
    /// Whether the message was edited after sending.
    pub edited: bool,
    /// Mentions in the text or caption.
    #[serde(default)]
    pub mentions: Vec<MentionRef>,
    /// Forwarded from another chat.
    #[serde(default)]
    pub forwarded: bool,
    /// JPEG preview sent with an attachment or link.
    #[serde(default)]
    pub thumbnail: Option<Vec<u8>>,
}

/// Raw WhatsApp mention token and its canonical id.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MentionRef {
    /// The mention's raw token as it appears in the text.
    pub user: String,
    /// The mentioned person's canonical chat id.
    pub id: String,
}

/// Link metadata attached by WhatsApp.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LinkPreview {
    /// The linked address.
    pub url: String,
    /// The page title, when WhatsApp attached one.
    pub title: Option<String>,
    /// A short description of the page, when WhatsApp attached one.
    pub description: Option<String>,
}

/// A link preview made here for an outgoing message, with its picture as JPEG.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ComposedPreview {
    /// The link preview text.
    pub preview: LinkPreview,
    /// JPEG bytes of the preview's picture, when there is one.
    pub thumbnail: Option<Vec<u8>>,
}

impl Message {
    /// Whether WhatsApp also holds this row under an id it can be named by. A
    /// send still pending or failed here may never have reached it, and a
    /// disappearing-timer notice is filed under an id it never issued. Neither
    /// may be named in a message range sent to the phone.
    pub fn known_to_phone(&self) -> bool {
        !timer_notice_id(&self.id)
            && !(self.from_me && matches!(self.status, Delivery::Pending | Delivery::Failed))
    }

    /// Returns a valid individual sender only for an incoming, non-revoked group message.
    pub fn private_reply_recipient(&self) -> Option<&str> {
        (!self.from_me
            && ChatKind::from_id(&self.chat) == ChatKind::Group
            && !matches!(self.content, Content::Revoked)
            && self.sender.split_once('@').is_some_and(|(user, server)| {
                !user.is_empty() && matches!(server, "s.whatsapp.net" | "lid")
            }))
        .then_some(self.sender.as_str())
    }
    /// One-line summary used in chat rows and quotes.
    pub fn summary(&self) -> String {
        self.content.summary()
    }

    /// [`Self::summary`] with its content label in `locale`.
    pub fn summary_in(&self, locale: crate::i18n::Locale) -> String {
        self.content.summary_in(locale)
    }

    /// The line of this message that contains `query`, for a search result's
    /// preview. The archive matches the whole text, so a hit on a later line
    /// would otherwise show a first line the query is nowhere in.
    pub fn text_matching(&self, query: &str) -> Option<String> {
        self.content.text_matching(query)
    }
}

/// A web link in a chat's messages, for the info panel's Links tab.
#[derive(Clone, Debug, PartialEq)]
pub struct ChatLink {
    /// The message it was written in.
    pub message: String,
    /// When the message was sent, in Unix seconds.
    pub timestamp: i64,
    /// The linked address.
    pub url: String,
    /// The preview's title, when WhatsApp attached one for this address.
    pub title: Option<String>,
}

/// How many pictures and videos, documents, and links the info panel lists
/// for a chat, each. The worker asks the archive for one more, so a full
/// list can be told apart from a cut one.
pub const MEDIA_LIST_LIMIT: usize = 500;

/// What the info panel lists for one chat: its pictures and videos, its
/// documents, and the web links in its text, each newest first.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChatMedia {
    /// The chat the lists belong to.
    pub chat: ChatId,
    /// Pictures and videos, newest first.
    pub media: Vec<Message>,
    /// Documents, newest first.
    pub docs: Vec<Message>,
    /// Web links found in text messages, newest first.
    pub links: Vec<ChatLink>,
    /// Whether the archive held more than each list carries.
    pub media_truncated: bool,
    /// Whether the archive held more documents than the list carries.
    pub docs_truncated: bool,
    /// Whether the archive held more links than the list carries.
    pub links_truncated: bool,
}

impl ChatMedia {
    /// Files `rows` under their tabs, newest first, each list cut at
    /// `limit`. Stickers, audio, deleted and phone-only messages, and text
    /// without a web link are left out.
    pub fn collect(chat: ChatId, mut rows: Vec<Message>, limit: usize) -> Self {
        rows.sort_by_key(|row| std::cmp::Reverse(row.timestamp));
        let mut media = Self {
            chat,
            ..Self::default()
        };
        for row in rows {
            match &row.content {
                Content::Image { .. } | Content::Video { .. } => media.media.push(row),
                Content::Document { .. } => media.docs.push(row),
                Content::Text { .. } => {
                    for (url, title) in row.content.web_links() {
                        media.links.push(ChatLink {
                            message: row.id.clone(),
                            timestamp: row.timestamp,
                            url,
                            title,
                        });
                    }
                }
                _ => {}
            }
        }
        media.media_truncated = media.media.len() > limit;
        media.docs_truncated = media.docs.len() > limit;
        media.links_truncated = media.links.len() > limit;
        media.media.truncate(limit);
        media.docs.truncate(limit);
        media.links.truncate(limit);
        media
    }

    /// Whether any list was cut.
    pub fn truncated(&self) -> bool {
        self.media_truncated || self.docs_truncated || self.links_truncated
    }
}

/// The message a reply quotes, kept as a short snapshot.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Quoted {
    /// Source chat for a cross-chat quote, absent for ordinary replies.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chat: Option<ChatId>,
    /// The id of the quoted message.
    pub id: String,
    /// The quoted message's sender id.
    pub sender: String,
    /// The quoted sender's push name, when known.
    pub sender_name: Option<String>,
    /// One-line summary of the quoted content.
    pub summary: String,
    /// Whether `summary` starts with a content label such as "Photo" rather
    /// than quoting text. `None` for quotes archived before it was kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub labelled: Option<bool>,
    /// Mentions in quoted text.
    #[serde(default)]
    pub mentions: Vec<MentionRef>,
}

impl Quoted {
    /// `summary` with its content label in `locale`. A quote archived before
    /// `labelled` was kept translates a label it starts with.
    pub fn summary_in(&self, locale: crate::i18n::Locale) -> std::borrow::Cow<'_, str> {
        if self.labelled == Some(false) {
            std::borrow::Cow::Borrowed(&self.summary)
        } else {
            localized_summary(locale, &self.summary)
        }
    }
}

/// One person's reaction to a message.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Reaction {
    /// Id of the person who reacted.
    pub sender: String,
    /// Whether we reacted.
    pub from_me: bool,
    /// The reaction emoji.
    pub emoji: String,
}

/// What a message holds.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Content {
    /// Plain text, optionally with a link preview.
    Text {
        /// The message text.
        text: String,
        /// Link preview attached to the text, if any.
        #[serde(default)]
        preview: Option<LinkPreview>,
    },
    /// Readable text plus presentation metadata. Raw protocol data stays in the worker.
    Interactive {
        /// The message text.
        text: String,
        /// Card of images and buttons shown with the text, if any.
        #[serde(default)]
        card: Option<Box<InteractiveCard>>,
    },
    /// A photo.
    Image {
        /// The photo's caption, if any.
        caption: Option<String>,
        /// Where the photo is stored and how to fetch it.
        media: Media,
        /// The short clip of a motion photo.
        #[serde(default)]
        motion: Option<Motion>,
    },
    /// A video or GIF.
    Video {
        /// The video's caption, if any.
        caption: Option<String>,
        /// Where the video is stored and how to fetch it.
        media: Media,
        /// Length of the video in seconds, when known.
        seconds: Option<u32>,
        /// Whether this is a GIF (a looping video without sound).
        gif: bool,
        /// A round video message, which WhatsApp calls PTV.
        #[serde(default)]
        note: bool,
    },
    /// An audio file or voice message.
    Audio {
        /// Where the audio is stored and how to fetch it.
        media: Media,
        /// Length of the audio in seconds, when known.
        seconds: Option<u32>,
        /// Whether this is a recorded voice message rather than an audio file.
        voice_note: bool,
        /// Sender-provided 64-bar voice waveform.
        #[serde(default)]
        waveform: Vec<u8>,
    },
    /// A document or other file.
    Document {
        /// Where the file is stored and how to fetch it.
        media: Media,
        /// The file's name.
        file_name: String,
        /// The document's caption, if any.
        caption: Option<String>,
        /// Number of pages, when the sender reported it.
        pages: Option<u32>,
    },
    /// A sticker.
    Sticker {
        /// Where the sticker is stored and how to fetch it.
        media: Media,
        /// Whether the sticker is animated.
        animated: bool,
        /// The sound of an audio sticker. Its download keys stay in the
        /// raw message.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        audio: Option<Motion>,
    },
    /// A WhatsApp sticker pack shared in a chat. Its stickers download when
    /// someone opens it.
    #[serde(rename = "sticker_pack")]
    StickerPack {
        /// The pack's name.
        name: String,
        /// The pack's publisher.
        publisher: String,
        /// How many stickers the pack holds.
        count: u32,
        /// The caption sent with the pack, if any.
        caption: Option<String>,
    },
    /// A fixed location pin.
    Location {
        /// Latitude in degrees.
        latitude: f64,
        /// Longitude in degrees.
        longitude: f64,
        /// The place's name, if any.
        name: Option<String>,
        /// The place's street address, if any.
        address: Option<String>,
    },
    /// A live location that updates in place as the sender moves. The map
    /// preview rides in `Message.thumbnail`; the shared `(chat, id)` upsert
    /// keeps one bubble per session.
    LiveLocation {
        /// Latitude of the latest position, in degrees.
        latitude: f64,
        /// Longitude of the latest position, in degrees.
        longitude: f64,
        /// Position accuracy reported by the sender, in metres.
        #[serde(default)]
        accuracy_m: Option<u32>,
        /// Speed in metres per second.
        #[serde(default)]
        speed_mps: Option<f32>,
        /// Heading, degrees clockwise from magnetic north.
        #[serde(default)]
        heading_deg: Option<u32>,
        /// Monotonic ordering guard against out-of-order updates.
        #[serde(default)]
        sequence: i64,
        /// Whether the sender has stopped sharing.
        #[serde(default)]
        ended: bool,
        /// Unix seconds of the latest position, or 0 before any update. The
        /// message keeps its start time so updates do not reorder the chat.
        #[serde(default)]
        updated: i64,
        /// Whether the sender's phone has posted positions this device cannot
        /// read. WhatsApp keeps live locations off linked devices, so the
        /// card holds the last position it was given and says where the
        /// newer ones are.
        #[serde(default)]
        newer_on_phone: bool,
    },
    /// A shared contact card.
    Contact {
        /// The name shown for the contact.
        display_name: String,
        /// The contact's vCard text.
        vcard: String,
    },
    /// A poll.
    Poll {
        /// The poll's question.
        question: String,
        /// The poll's answer options, in order.
        options: Vec<String>,
        /// Votes and selection state of the poll.
        #[serde(default)]
        state: PollState,
    },
    /// "This message was deleted."
    Revoked,
    /// A disappearing-message timer change, drawn as a centred system row
    /// rather than a bubble. The message's `from_me` and `sender` say who
    /// changed it.
    #[serde(rename = "disappearing_timer")]
    DisappearingTimer {
        /// The new duration in seconds; `0` means the timer was turned off.
        seconds: u32,
    },
    /// Unsupported content with a user-facing description.
    Unsupported {
        /// Short description of what is unsupported.
        what: String,
    },
    /// A message WhatsApp only delivers to the phone, such as view-once
    /// media. Linked devices receive a placeholder that never fills in.
    PhoneOnly {
        /// Whether it is a view-once message.
        view_once: bool,
        /// A live location, which WhatsApp shows only on the phone.
        #[serde(default)]
        live_location: bool,
        /// What a view-once message holds, when it arrived as media this
        /// device may not open rather than as a bare placeholder.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        once: Option<OnceMedia>,
    },
    /// A call in this chat, where it falls among the messages, as WhatsApp
    /// shows it. `from_me` on the message says who placed it. Entries Chirpy
    /// writes itself carry an id that starts with [`CALL_ENTRY_PREFIX`] and are
    /// never sent anywhere.
    Call {
        /// Whether the call was a video call.
        video: bool,
        /// What became of the call.
        status: CallStatus,
        /// Seconds the call was up; zero when it never was.
        #[serde(default)]
        duration: u64,
        /// A group call.
        #[serde(default)]
        group: bool,
        /// How many people were on the call, this account counted once. `None`
        /// for a one-to-one call, and for a group call whose record does not
        /// name who took part (one filed before this was kept, or a missed-call
        /// notice that carries no roster). Only the number is kept, never who:
        /// no name, number, or id of anyone on the call is stored.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        participants: Option<u32>,
    },
}

/// The id prefix of the call entries Chirpy files from call records: the
/// calls it handled and the phone's call log. They are local, so no receipt,
/// reaction or deletion is ever sent for them.
pub const CALL_ENTRY_PREFIX: &str = "chirpy-call-";

/// The chat id the entries of calls joined through a call link are filed
/// under. No chat has it: such a call belongs to none, so its entries show on
/// the Calls page alone, never in the chat list.
pub const CALL_LINK_CHAT: &str = "chirpy-call-link";

/// The id prefix of the disappearing-timer notices Chirpy files from live
/// setting changes. They are local system rows, never sent anywhere.
pub const TIMER_NOTICE_PREFIX: &str = "chirpy-timer-";

/// Whether `id` is one Chirpy made up for a row of its own, which no server
/// ever issued: a call entry, or a disappearing-timer notice. Nothing sent to
/// WhatsApp may name such an id.
pub fn local_message_id(id: &str) -> bool {
    id.starts_with(CALL_ENTRY_PREFIX) || timer_notice_id(id)
}

/// Whether `id` names a disappearing-timer notice.
pub fn timer_notice_id(id: &str) -> bool {
    id.starts_with(TIMER_NOTICE_PREFIX)
}

/// How far apart, in seconds, two entries for one call may be: the phone's
/// call-log message and the call's record are stamped by different clocks.
pub const CALL_ENTRY_WINDOW: i64 = 120;

/// What became of a call.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CallStatus {
    /// The two sides talked, so the call's length is real.
    Answered,
    /// Another of this account's devices took it.
    AnsweredElsewhere,
    /// An incoming call nobody picked up.
    Missed,
    /// Refused, by either side.
    Declined,
    /// Another of this account's devices refused it.
    DeclinedElsewhere,
    /// The other phone was on another call.
    Busy,
    /// It never came up, for no reason above.
    Failed,
    /// Outgoing, and nobody answered.
    NoAnswer,
    /// The line went while the call was up.
    ConnectionLost,
}

impl CallStatus {
    /// Whether the call is one to notice: missed, refused, or never up.
    pub fn is_bad(self) -> bool {
        !matches!(self, Self::Answered | Self::AnsweredElsewhere)
    }
}

/// The kind of media a view-once message holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OnceMedia {
    /// A view-once photo.
    Photo,
    /// A view-once video.
    Video,
    /// A view-once voice message.
    Voice,
    /// A view-once audio file.
    Audio,
}

impl OnceMedia {
    /// The kind of view-once media `content` would be, if it is media that
    /// can be sent to be viewed once.
    pub fn of(content: &Content) -> Option<Self> {
        match content {
            Content::Image { .. } => Some(Self::Photo),
            Content::Video { .. } => Some(Self::Video),
            Content::Audio {
                voice_note: true, ..
            } => Some(Self::Voice),
            Content::Audio { .. } => Some(Self::Audio),
            _ => None,
        }
    }
}

/// Presentation data for an interactive message: body, buttons and images.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct InteractiveCard {
    /// Message text without the action labels, which have their own rows.
    pub body: String,
    /// Buttons shown under the body, each a link or a local action.
    pub buttons: Vec<InteractiveButton>,
    /// The card's image, when it has one.
    pub image: Option<Media>,
    /// Unrenderable attachments, forms, or missing message text.
    pub needs_phone: bool,
    /// Independent carousel cards, in wire order. No protocol ids or keys.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub carousel: Vec<InteractiveCard>,
    /// JPEG bytes of a preview picture, when there is one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thumbnail: Option<Vec<u8>>,
}

/// A button on an interactive message.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct InteractiveButton {
    /// The button's visible label.
    pub label: String,
    /// Validated HTTP(S) target, also retained for older archived cards.
    pub url: Option<String>,
    /// Non-link action. Protocol option ids stay in the worker.
    #[serde(default)]
    pub action: InteractiveAction,
}

/// What pressing an interactive button does.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum InteractiveAction {
    /// The button does nothing here (it needs the phone).
    #[default]
    Unavailable,
    /// Sends a quick reply.
    Reply,
    /// Copies the given text to the clipboard.
    Copy(String),
    /// Opens a single-choice list of options to pick from.
    Select(Vec<InteractiveOption>),
}

/// One choice in a single-select list.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct InteractiveOption {
    /// The section the choice is listed under.
    pub section: String,
    /// The choice's title.
    pub title: String,
    /// A longer description of the choice.
    pub description: String,
}

/// Poll information safe to send to the interface; encryption keys stay in the worker.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PollState {
    /// How many options a voter may pick at most.
    pub selectable: usize,
    /// Votes per option, in the order of the options.
    pub counts: Vec<usize>,
    /// Indices of the options we picked.
    pub selected: Vec<usize>,
    /// How many people have voted.
    pub voters: usize,
    /// Whether we hold what is needed to vote.
    pub can_vote: bool,
    /// Whether the poll's vote snapshot from phone history is complete.
    pub history_complete: bool,
    /// Whether phone history should be requested for this poll's votes.
    pub refresh_needed: bool,
    /// Whether a history request for this poll's votes is in flight.
    pub refreshing: bool,
    /// Whether the last history request for this poll's votes has not been answered.
    pub refresh_failed: bool,
    /// Latest decrypted votes only. Derived on load, never stored in content JSON.
    #[serde(skip)]
    pub votes: Vec<PollVoter>,
    /// Hidden-name polls show counts only, never who voted. Derived from the
    /// creation protobuf on load, never stored in content JSON.
    #[serde(skip)]
    pub hide_voter_names: bool,
}

/// One person's latest vote in a poll.
#[derive(Clone, Debug, PartialEq)]
pub struct PollVoter {
    /// The voter's canonical id.
    pub id: String,
    /// The voter's name.
    pub name: String,
    /// Whether the voter is us.
    pub from_me: bool,
    /// When the vote was cast, in Unix seconds.
    pub timestamp: i64,
    /// Indices of the options chosen.
    pub choices: Vec<usize>,
}

/// A poll being composed, before it is sent.
#[derive(Clone, Debug, PartialEq)]
pub struct PollDraft {
    /// The question text.
    pub question: String,
    /// The answer texts, in order.
    pub options: Vec<String>,
    /// Whether voters may pick more than one answer.
    pub multiple: bool,
}

impl Default for PollDraft {
    fn default() -> Self {
        Self {
            question: String::new(),
            options: vec![String::new(); 2],
            multiple: true,
        }
    }
}

/// Why a poll draft is not ready to be sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PollRefusal {
    /// The question is empty or too long.
    Question,
    /// There are not enough answers, or one is empty or too long.
    Answers,
    /// Two answers are the same.
    SameAnswers,
}

impl PollRefusal {
    /// The refusal in `locale`. Literal calls, so xgettext extracts each.
    pub fn said(self, locale: crate::i18n::Locale) -> std::borrow::Cow<'static, str> {
        match self {
            Self::Question => {
                crate::i18n::gettext(locale, "Enter a question of up to 255 characters.")
            }
            Self::Answers => {
                crate::i18n::gettext(locale, "Add 2–12 answers, each with 1–100 characters.")
            }
            Self::SameAnswers => crate::i18n::gettext(locale, "Each answer must be different."),
        }
    }

    /// The refusal whose text, as the worker sends it back, is `written`.
    pub fn of_text(
        locale: crate::i18n::Locale,
        written: &str,
    ) -> Option<std::borrow::Cow<'static, str>> {
        [Self::Question, Self::Answers, Self::SameAnswers]
            .into_iter()
            .find(|refusal| refusal.to_string() == written)
            .map(|refusal| refusal.said(locale))
    }
}

impl std::fmt::Display for PollRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Question => "Enter a question of up to 255 characters.",
            Self::Answers => "Add 2–12 answers, each with 1–100 characters.",
            Self::SameAnswers => "Each answer must be different.",
        })
    }
}

impl PollDraft {
    /// Trims the draft and checks it against WhatsApp's limits, or says why it is not ready.
    pub fn validated(&self) -> Result<Self, PollRefusal> {
        let question = self.question.trim().to_owned();
        let options: Vec<String> = self
            .options
            .iter()
            .map(|option| option.trim().to_owned())
            .collect();
        if question.is_empty() || question.chars().count() > 255 {
            return Err(PollRefusal::Question);
        }
        if !(2..=12).contains(&options.len())
            || options
                .iter()
                .any(|option| option.is_empty() || option.chars().count() > 100)
        {
            return Err(PollRefusal::Answers);
        }
        let mut unique = std::collections::HashSet::new();
        if options.iter().any(|option| !unique.insert(option)) {
            return Err(PollRefusal::SameAnswers);
        }
        Ok(Self {
            question,
            options,
            multiple: self.multiple,
        })
    }

    /// How many answers a voter may pick: all of them when `multiple`, otherwise one.
    pub fn selectable(&self) -> usize {
        if self.multiple { self.options.len() } else { 1 }
    }
}

/// The longest group name WhatsApp accepts, in characters.
pub const GROUP_NAME_LIMIT: usize = whatsapp_rust::wacore::iq::groups::GROUP_SUBJECT_MAX_LENGTH;
/// The longest group description WhatsApp takes.
pub const GROUP_DESCRIPTION_LIMIT: usize =
    whatsapp_rust::wacore::iq::groups::GROUP_DESCRIPTION_MAX_LENGTH;

/// WhatsApp's longest live location share, in seconds.
pub const LIVE_LOCATION_LIMIT: i64 = 8 * 60 * 60;

/// One photo or playable clip of a chat, as the archive lists them for the
/// full-window viewer's album (`Command::LoadChatMedia`): what it is, when it
/// arrived, and what a strip or grid needs to draw it before the file itself
/// is loaded. Any view that lists a chat's photos and clips reads these.
#[derive(Clone, Debug)]
pub struct MediaItem {
    /// The id of the message the item comes from.
    pub id: String,
    /// For an interactive message's picture, which one: `None` for the
    /// message's own attachment or a card's header image, and the carousel
    /// card's index otherwise, as `Action::Download` counts them.
    pub card: Option<usize>,
    /// When the message was sent, in Unix seconds.
    pub timestamp: i64,
    /// Whether the item is a video rather than a photo.
    pub video: bool,
    /// `None` until the attachment is downloaded.
    pub path: Option<std::path::PathBuf>,
    /// The stored thumbnail, drawn instead of decoding the file.
    pub thumbnail: Option<Vec<u8>>,
    /// The message's sender, carried so the viewer's header can name them
    /// even when the message is no longer loaded in memory.
    pub sender: String,
    /// Group sender's push name at receipt time, if any.
    pub sender_name: Option<String>,
}

impl MediaItem {
    /// The album items one message holds, in the order it shows them: a photo
    /// or a playable clip, or an interactive message's card images.
    ///
    /// `exists` is asked once per recorded path: an attachment that was deleted
    /// or moved is reported as missing, so the item offers Download again
    /// instead of drawing a dead frame. A downloaded file the viewer cannot
    /// decode (a bmp, a tif) is not an item: the bubble sends it to the system
    /// viewer. A card image is an item only once it is downloaded, as the card
    /// downloads its own pictures.
    pub fn of_content(
        id: &str,
        timestamp: i64,
        content: &Content,
        thumbnail: Option<&[u8]>,
        exists: impl Fn(&Path) -> bool,
        sender: &str,
        sender_name: Option<&str>,
    ) -> Vec<MediaItem> {
        let item = |card, video, path, thumbnail: Option<&[u8]>| MediaItem {
            id: id.to_owned(),
            card,
            timestamp,
            video,
            path,
            thumbnail: thumbnail.map(<[u8]>::to_vec),
            sender: sender.to_owned(),
            sender_name: sender_name.map(str::to_owned),
        };
        if let Some(kind) = content.gallery_kind() {
            let path = content
                .media()
                .and_then(|media| media.path.clone())
                .filter(|path| exists(path));
            if path
                .as_ref()
                .is_some_and(|path| gallery_kind_for_path(path).is_none())
            {
                return Vec::new();
            }
            return vec![item(None, kind == GalleryKind::Video, path, thumbnail)];
        }
        let Content::Interactive {
            card: Some(card), ..
        } = content
        else {
            return Vec::new();
        };
        std::iter::once((None, &**card))
            .chain(
                card.carousel
                    .iter()
                    .enumerate()
                    .map(|(index, entry)| (Some(index), entry)),
            )
            .filter_map(|(index, entry)| {
                let path = entry.image.as_ref()?.path.clone().filter(|path| {
                    gallery_kind_for_path(path) == Some(GalleryKind::Photo) && exists(path)
                })?;
                // Each card keeps its own preview; the header image may only
                // have the message's.
                let preview = entry
                    .thumbnail
                    .as_deref()
                    .or(thumbnail.filter(|_| index.is_none()));
                Some(item(index, false, Some(path), preview))
            })
            .collect()
    }

    /// The album items of a message already in memory, checking its files.
    pub fn of_message(message: &Message) -> Vec<MediaItem> {
        Self::of_content(
            &message.id,
            message.timestamp,
            &message.content,
            message.thumbnail.as_deref(),
            Path::is_file,
            &message.sender,
            message.sender_name.as_deref(),
        )
    }
}

/// A photo or a playable video, as the in-app viewer album counts them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GalleryKind {
    /// A still picture.
    Photo,
    /// A playable video.
    Video,
}

impl Content {
    /// Whether a live location sent at `sent` has stopped by `now`: its
    /// sender ended it, or it has outlived the longest share.
    pub fn live_location_over(&self, sent: i64, now: i64) -> bool {
        match self {
            Self::LiveLocation { ended, .. } => *ended || now - sent > LIVE_LOCATION_LIMIT,
            _ => false,
        }
    }

    /// Plain text content with no link preview.
    pub fn text(text: impl Into<String>) -> Self {
        Self::Text {
            text: text.into(),
            preview: None,
        }
    }

    /// The first line of the text the archive search looks at that contains
    /// `query`, trimmed, or `None` when no line has it. Case and accents do
    /// not matter, as in the archive's search.
    pub fn text_matching(&self, query: &str) -> Option<String> {
        let needle = crate::util::search_key(query.trim());
        if needle.is_empty() {
            return None;
        }
        self.searchable_fields()
            .into_iter()
            .flat_map(str::lines)
            .find(|line| crate::util::search_key(line).contains(&needle))
            .map(|line| line.trim().to_owned())
    }

    /// The text fields the archive search matches (its `SEARCHED_TEXT`), so
    /// a preview is built from the same set.
    fn searchable_fields(&self) -> Vec<&str> {
        match self {
            Self::Text { text, .. } | Self::Interactive { text, .. } => vec![text],
            Self::Image { caption, .. } | Self::Video { caption, .. } => {
                caption.as_deref().into_iter().collect()
            }
            Self::Document {
                file_name, caption, ..
            } => std::iter::once(file_name.as_str())
                .chain(caption.as_deref())
                .collect(),
            Self::StickerPack { name, caption, .. } => std::iter::once(name.as_str())
                .chain(caption.as_deref())
                .collect(),
            Self::Poll { question, .. } => vec![question],
            Self::Contact { display_name, .. } => vec![display_name],
            Self::Location { name, .. } => name.as_deref().into_iter().collect(),
            _ => Vec::new(),
        }
    }

    /// The whole message as [`Self::summary`] would label it: every line of
    /// a text or a photo or video caption. Other content has nothing more
    /// to say than its summary.
    pub fn full_summary(&self) -> String {
        let captioned = |label: &str, caption: &Option<String>| match caption.as_deref() {
            Some(caption) if !caption.trim().is_empty() => format!("{label}: {caption}"),
            _ => label.to_owned(),
        };
        match self {
            Self::Text { text, .. } | Self::Interactive { text, .. } => text.clone(),
            Self::Image { caption, .. } => captioned("Photo", caption),
            Self::Video {
                caption, gif, note, ..
            } => captioned(video_label(*gif, *note), caption),
            _ => self.summary(),
        }
    }

    /// The web addresses in a text message: the preview's, with its title,
    /// then the others written in the text, each once.
    pub fn web_links(&self) -> Vec<(String, Option<String>)> {
        let Self::Text { text, preview } = self else {
            return Vec::new();
        };
        // The preview's address was normalised when it was archived; the
        // ones found in the text are normalised the same way, so an address
        // typed without its scheme is not listed beside its preview.
        let normalise =
            |url: &str| crate::safety::preview_url(url).unwrap_or_else(|| url.to_owned());
        let mut links: Vec<(String, Option<String>)> = Vec::new();
        if let Some(preview) = preview {
            let title = preview
                .title
                .clone()
                .filter(|title| !title.trim().is_empty());
            links.push((normalise(&preview.url), title));
        }
        for url in crate::text_markup::links(text) {
            let url = normalise(&url);
            if !links.iter().any(|(known, _)| *known == url) {
                links.push((url, None));
            }
        }
        links
    }

    /// Whether the info panel lists this message: a picture, a video, a
    /// document, or text with a web link.
    pub fn listable(&self) -> bool {
        match self {
            Self::Image { .. } | Self::Video { .. } | Self::Document { .. } => true,
            Self::Text { .. } => !self.web_links().is_empty(),
            _ => false,
        }
    }

    /// Whether [`Self::summary`] starts with a content label such as "Photo"
    /// rather than the message's own text.
    pub fn labelled(&self) -> bool {
        !matches!(self, Self::Text { .. } | Self::Interactive { .. })
    }

    /// [`Self::summary`] with its content label in `locale`.
    pub fn summary_in(&self, locale: crate::i18n::Locale) -> String {
        // The duration after the label is a phrase of its own, so the whole
        // line is built in the reader's language rather than only its label.
        if let Self::DisappearingTimer { seconds } = self {
            return disappearing_summary(locale, *seconds);
        }
        if let Self::Unsupported { what } = self {
            let summary = format!("Unsupported message ({})", unsupported_kind(locale, what));
            return localized_summary(locale, &summary).into_owned();
        }
        let summary = self.summary();
        if self.labelled() {
            localized_summary(locale, &summary).into_owned()
        } else {
            summary
        }
    }

    /// [`Self::full_summary`] with its content label in `locale`.
    pub fn full_summary_in(&self, locale: crate::i18n::Locale) -> String {
        if matches!(
            self,
            Self::DisappearingTimer { .. } | Self::Unsupported { .. }
        ) {
            return self.summary_in(locale);
        }
        let summary = self.full_summary();
        if self.labelled() {
            localized_summary(locale, &summary).into_owned()
        } else {
            summary
        }
    }

    /// One-line summary of the content, with an English content label such as "Photo".
    pub fn summary(&self) -> String {
        match self {
            Self::Text { text, .. } | Self::Interactive { text, .. } => {
                text.lines().next().unwrap_or_default().to_owned()
            }
            Self::Image { caption, .. } => with_caption("Photo", caption),
            Self::Video {
                caption, gif, note, ..
            } => with_caption(video_label(*gif, *note), caption),
            Self::Audio {
                voice_note,
                seconds,
                ..
            } => {
                let label = if *voice_note {
                    "Voice message"
                } else {
                    "Audio"
                };
                match seconds {
                    Some(seconds) => format!("{label} ({})", crate::util::duration(*seconds)),
                    None => label.to_owned(),
                }
            }
            Self::Document { file_name, .. } => format!("Document: {file_name}"),
            Self::Sticker { .. } => "Sticker".to_owned(),
            Self::StickerPack { name, .. } => format!("Sticker pack: {name}"),
            Self::Location { name, .. } => match name {
                Some(name) => format!("Location: {name}"),
                None => "Location".to_owned(),
            },
            Self::LiveLocation { ended, .. } => {
                if *ended {
                    "Live location ended".to_owned()
                } else {
                    "Live location".to_owned()
                }
            }
            Self::Contact { display_name, .. } => format!("Contact: {display_name}"),
            Self::Poll { question, .. } => format!("Poll: {question}"),
            Self::DisappearingTimer { seconds } => {
                crate::util::disappearing_line(crate::i18n::Locale::English, Some(*seconds))
                    .unwrap_or_else(|| "Disappearing messages changed".to_owned())
            }
            Self::Revoked => "This message was deleted".to_owned(),
            Self::Unsupported { what } => format!("Unsupported message ({what})"),
            Self::PhoneOnly {
                live_location: true,
                ..
            } => "Live location".to_owned(),
            Self::PhoneOnly {
                once: Some(kind), ..
            } => match kind {
                OnceMedia::Photo => "View once photo",
                OnceMedia::Video => "View once video",
                OnceMedia::Voice => "View once voice message",
                OnceMedia::Audio => "View once audio",
            }
            .to_owned(),
            Self::PhoneOnly {
                view_once: true, ..
            } => "View once message".to_owned(),
            Self::PhoneOnly { .. } => "Message on your phone".to_owned(),
            Self::Call {
                video,
                status,
                duration,
                ..
            } => {
                let label = match (status, video) {
                    (CallStatus::Missed, false) => "Missed voice call",
                    (CallStatus::Missed, true) => "Missed video call",
                    (_, false) => "Voice call",
                    (_, true) => "Video call",
                };
                if *status == CallStatus::Answered && *duration > 0 {
                    format!(
                        "{label} ({})",
                        // Summaries are English, as every other one is.
                        crate::util::call_length(crate::i18n::Locale::English, *duration)
                    )
                } else {
                    label.to_owned()
                }
            }
        }
    }

    /// Whether this stands in for a message this device could not open.
    pub fn is_placeholder(&self) -> bool {
        matches!(self, Self::Unsupported { .. } | Self::PhoneOnly { .. })
    }

    /// Whether this can be selected and forwarded: not a deletion, a
    /// notice, a call, a poll, a business card or anything only the phone
    /// shows.
    pub fn can_forward(&self) -> bool {
        !matches!(
            self,
            Self::Revoked
                | Self::PhoneOnly { .. }
                | Self::Unsupported { .. }
                | Self::Poll { .. }
                | Self::Interactive { .. }
                | Self::Call { .. }
                | Self::DisappearingTimer { .. }
        )
    }

    /// The attachment of this content, if it has one (including a card's image).
    pub fn media(&self) -> Option<&Media> {
        match self {
            Self::Image { media, .. }
            | Self::Video { media, .. }
            | Self::Audio { media, .. }
            | Self::Document { media, .. }
            | Self::Sticker { media, .. } => Some(media),
            Self::Interactive {
                card: Some(card), ..
            } => card.image.as_ref(),
            _ => None,
        }
    }

    /// The mutable attachment of the message itself, or of carousel card `card_index`.
    pub fn media_at_mut(&mut self, card_index: Option<usize>) -> Option<&mut Media> {
        match card_index {
            None => self.media_mut(),
            Some(index) => match self {
                Self::Interactive {
                    card: Some(card), ..
                } => card.carousel.get_mut(index)?.image.as_mut(),
                _ => None,
            },
        }
    }

    /// Where this message keeps `path`: `Some(None)` for its own attachment,
    /// `Some(Some(index))` for a carousel card's picture.
    pub fn place_of_file(&self, path: &std::path::Path) -> Option<Option<usize>> {
        let holds = |media: &Media| media.path.as_deref() == Some(path);
        if self.media().is_some_and(holds) {
            return Some(None);
        }
        let Self::Interactive {
            card: Some(card), ..
        } = self
        else {
            return None;
        };
        card.carousel
            .iter()
            .position(|item| item.image.as_ref().is_some_and(holds))
            .map(Some)
    }

    /// Whether this message belongs in the viewer album, and as what.
    ///
    /// A GIF is not a video here: it plays inline as an animation, so it is
    /// left out.
    pub fn gallery_kind(&self) -> Option<GalleryKind> {
        match self {
            Self::Image { .. } => Some(GalleryKind::Photo),
            Self::Video { gif: false, .. } => Some(GalleryKind::Video),
            _ => None,
        }
    }

    /// An audio sticker's sound, when this is one.
    pub fn sticker_audio(&self) -> Option<&Motion> {
        match self {
            Self::Sticker { audio, .. } => audio.as_ref(),
            _ => None,
        }
    }

    /// Keeps the sound file `old`, another copy of this audio sticker,
    /// downloaded where this copy has none.
    fn keep_sticker_audio(&mut self, old: &Content) {
        if let (
            Self::Sticker {
                audio: Some(new), ..
            },
            Some(old),
        ) = (&mut *self, old.sticker_audio())
            && new.path.is_none()
        {
            new.path = old.path.clone();
        }
    }

    /// Carries downloaded file paths over from `old` when rederiving content
    /// from the raw protobuf: the main attachment, a motion photo's clip, an
    /// audio sticker's sound and each carousel card's image.
    pub fn keep_local_paths(&mut self, old: &Content) {
        self.keep_sticker_audio(old);
        if let (Some(new), Some(old)) = (self.media_mut(), old.media()) {
            new.path = old.path.clone();
        }
        if let (
            Self::Image { motion: new, .. },
            Self::Image {
                motion: Some(old), ..
            },
        ) = (&mut *self, old)
        {
            *new = Some(old.clone());
        }
        if let (
            Self::Interactive {
                card: Some(new), ..
            },
            Self::Interactive {
                card: Some(old), ..
            },
        ) = (self, old)
        {
            for (new, old) in new.carousel.iter_mut().zip(&old.carousel) {
                if let (Some(new), Some(old)) = (&mut new.image, &old.image) {
                    new.path = old.path.clone();
                }
            }
        }
    }

    /// Takes the files that `other`, another copy of the same message,
    /// downloaded where this copy has none: the attachment, a motion photo's
    /// clip, and each carousel card's image. A file this copy has stays.
    pub fn fill_local_paths(&mut self, other: &Content) {
        self.keep_sticker_audio(other);
        if let (Some(new), Some(old)) = (self.media_mut(), other.media())
            && new.path.is_none()
        {
            new.path = old.path.clone();
        }
        if let (
            Self::Image { motion: new, .. },
            Self::Image {
                motion: Some(old), ..
            },
        ) = (&mut *self, other)
            && new
                .as_ref()
                .is_none_or(|new| new.path.is_none() && old.path.is_some())
        {
            *new = Some(old.clone());
        }
        if let (
            Self::Interactive {
                card: Some(new), ..
            },
            Self::Interactive {
                card: Some(old), ..
            },
        ) = (self, other)
        {
            for (new, old) in new.carousel.iter_mut().zip(&old.carousel) {
                if let (Some(new), Some(old)) = (&mut new.image, &old.image)
                    && new.path.is_none()
                {
                    new.path = old.path.clone();
                }
            }
        }
    }

    /// Forgets every downloaded file of this message kept under `dir`, so
    /// it downloads again: the attachment, a motion photo's clip, and each
    /// carousel card's picture. Files elsewhere, such as a chosen download
    /// folder, are kept.
    pub fn forget_files_in(&mut self, dir: &std::path::Path) {
        let forget = |path: &mut Option<PathBuf>, state: &mut MediaState| {
            if path.as_deref().is_some_and(|path| path.starts_with(dir)) {
                *path = None;
                *state = MediaState::Idle;
            }
        };
        if let Some(media) = self.media_mut() {
            forget(&mut media.path, &mut media.state);
        }
        match self {
            Self::Image {
                motion: Some(motion),
                ..
            }
            | Self::Sticker {
                audio: Some(motion),
                ..
            } => forget(&mut motion.path, &mut motion.state),
            Self::Interactive {
                card: Some(card), ..
            } => {
                for item in &mut card.carousel {
                    if let Some(media) = item.image.as_mut() {
                        forget(&mut media.path, &mut media.state);
                    }
                }
            }
            _ => {}
        }
    }

    /// Mutable access to the content's own attachment, if it has one.
    pub fn media_mut(&mut self) -> Option<&mut Media> {
        match self {
            Self::Image { media, .. }
            | Self::Video { media, .. }
            | Self::Audio { media, .. }
            | Self::Document { media, .. }
            | Self::Sticker { media, .. } => Some(media),
            Self::Interactive {
                card: Some(card), ..
            } => card.image.as_mut(),
            _ => None,
        }
    }
}

/// The viewer kind of a file on disk, from its name alone.
pub fn gallery_kind_for_path(path: &Path) -> Option<GalleryKind> {
    gallery_file(&path.file_name()?.to_string_lossy())
}

/// The viewer kind of a file, from its name. A GIF is an inline animation, not
/// a clip, so it is left out, and a photo is only a format the image crate is
/// built to draw (`jpeg`, `png`, `webp`): a `bmp` or a `tif` opens the viewer
/// and fails to decode, where the system viewer draws it.
fn gallery_file(file_name: &str) -> Option<GalleryKind> {
    let ext = Path::new(file_name)
        .extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| ext.to_ascii_lowercase())?;
    match ext.as_str() {
        "jpg" | "jpeg" | "png" | "webp" => Some(GalleryKind::Photo),
        "mp4" | "m4v" | "mov" | "webm" | "mkv" | "3gp" | "3gpp" => Some(GalleryKind::Video),
        _ => None,
    }
}

/// What a video is called in previews.
fn video_label(gif: bool, note: bool) -> &'static str {
    if gif {
        "GIF"
    } else if note {
        "Video message"
    } else {
        "Video"
    }
}

/// The labels a summary of content other than text starts with. Summaries
/// are made in English where the archive and the worker build them, and
/// [`localized_summary`] translates the label when one is shown.
const SUMMARY_LABELS: [&str; 26] = [
    "Photo",
    "Video",
    "GIF",
    "Video message",
    "Voice message",
    "Audio",
    "Document",
    "Sticker",
    "Sticker pack",
    "Location",
    "Live location",
    "Live location ended",
    "Contact",
    "Poll",
    "This message was deleted",
    "Unsupported message",
    "View once photo",
    "View once video",
    "View once voice message",
    "View once audio",
    "View once message",
    "Message on your phone",
    "Missed voice call",
    "Missed video call",
    "Voice call",
    "Video call",
];

/// A summary label in `locale`. Literal calls, so xgettext extracts each.
fn summary_label(
    locale: crate::i18n::Locale,
    label: &'static str,
) -> std::borrow::Cow<'static, str> {
    use crate::i18n::gettext;
    match label {
        "Photo" => gettext(locale, "Photo"),
        "Video" => gettext(locale, "Video"),
        "GIF" => gettext(locale, "GIF"),
        "Video message" => gettext(locale, "Video message"),
        "Voice message" => gettext(locale, "Voice message"),
        "Audio" => gettext(locale, "Audio"),
        "Document" => gettext(locale, "Document"),
        "Sticker" => gettext(locale, "Sticker"),
        "Sticker pack" => gettext(locale, "Sticker pack"),
        "Location" => gettext(locale, "Location"),
        "Live location" => gettext(locale, "Live location"),
        "Live location ended" => gettext(locale, "Live location ended"),
        "Contact" => gettext(locale, "Contact"),
        "Poll" => gettext(locale, "Poll"),
        "This message was deleted" => gettext(locale, "This message was deleted"),
        "Unsupported message" => gettext(locale, "Unsupported message"),
        "View once photo" => gettext(locale, "View once photo"),
        "View once video" => gettext(locale, "View once video"),
        "View once voice message" => gettext(locale, "View once voice message"),
        "View once audio" => gettext(locale, "View once audio"),
        "View once message" => gettext(locale, "View once message"),
        "Message on your phone" => gettext(locale, "Message on your phone"),
        "Missed voice call" => gettext(locale, "Missed voice call"),
        "Missed video call" => gettext(locale, "Missed video call"),
        "Voice call" => gettext(locale, "Voice call"),
        "Video call" => gettext(locale, "Video call"),
        _ => std::borrow::Cow::Borrowed(label),
    }
}

/// A timer change's line in `locale`, as the chat list and a notification
/// show it: "Disappearing messages: 7 days", both parts translated.
fn disappearing_summary(locale: crate::i18n::Locale, seconds: u32) -> String {
    // A known duration always reads, so the label alone is only a fallback.
    crate::util::disappearing_line(locale, Some(seconds))
        .unwrap_or_else(|| crate::i18n::gettext(locale, "Disappearing messages").into_owned())
}

/// What stands in for a message this device could not open, said in `locale`.
/// The worker files the kind as a word, or a placeholder as its whole
/// sentence; a word a later build files is shown as it is.
pub fn unsupported_kind(locale: crate::i18n::Locale, what: &str) -> std::borrow::Cow<'_, str> {
    match what {
        "group invite" => crate::i18n::pgettext(locale, "unsupported message", "group invite"),
        "event" => crate::i18n::pgettext(locale, "unsupported message", "event"),
        "product" => crate::i18n::pgettext(locale, "unsupported message", "product"),
        "payment" => crate::i18n::pgettext(locale, "unsupported message", "payment"),
        "call" => crate::i18n::pgettext(locale, "unsupported message", "call"),
        "message" => crate::i18n::pgettext(locale, "unsupported message", "message"),
        "Waiting for this message. Open WhatsApp on your phone" => crate::i18n::gettext(
            locale,
            "Waiting for this message. Open WhatsApp on your phone",
        ),
        "edited message" => crate::i18n::gettext(locale, "edited message"),
        other => std::borrow::Cow::Borrowed(other),
    }
}

/// `summary` with the content label it starts with, such as "Photo" or
/// "Voice message", in `locale`. What follows the label (a caption, a file
/// name, a length) stays as it is, except the kind of an unsupported message,
/// which is said in the language too. A summary of text must not come here: a
/// message that reads "Location: home" is the sender's words.
pub fn localized_summary(locale: crate::i18n::Locale, summary: &str) -> std::borrow::Cow<'_, str> {
    // The longest label that fits, so "Video message" is not read as "Video".
    let label = SUMMARY_LABELS
        .into_iter()
        .filter(|label| {
            summary.strip_prefix(label).is_some_and(|rest| {
                rest.is_empty() || rest.starts_with(": ") || rest.starts_with(" (")
            })
        })
        .max_by_key(|label| label.len());
    let Some(label) = label else {
        return std::borrow::Cow::Borrowed(summary);
    };
    let rest = &summary[label.len()..];
    let translated = summary_label(locale, label);
    // The kind of an unsupported message is the worker's word, as its label
    // is, so a stored preview or quote says it in the language too.
    let kind = (label == "Unsupported message")
        .then(|| {
            rest.strip_prefix(" (")
                .and_then(|kind| kind.strip_suffix(')'))
        })
        .flatten()
        .map(|kind| (kind, unsupported_kind(locale, kind)));
    if translated == label && kind.as_ref().is_none_or(|(kind, said)| said == kind) {
        return std::borrow::Cow::Borrowed(summary);
    }
    let rest = match kind {
        Some((_, said)) => format!(" ({said})"),
        None => rest.to_owned(),
    };
    std::borrow::Cow::Owned(format!("{translated}{rest}"))
}

/// `label: caption` with the caption whole, for a row that wraps it.
fn with_caption(label: &str, caption: &Option<String>) -> String {
    match caption
        .as_deref()
        .and_then(|caption| caption.lines().next())
    {
        Some(caption) if !caption.is_empty() => format!("{label}: {caption}"),
        _ => label.to_owned(),
    }
}

/// Maximum size of an attachment downloaded without the reader asking.
pub const ATTACHMENT_DOWNLOAD_LIMIT: u64 = 64 * 1024 * 1024;

/// Attachment metadata, download state, and optional local file. Download keys
/// remain in the archive's raw message.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Media {
    /// The attachment's MIME type.
    pub mime: String,
    /// The declared size in bytes, zero when unknown.
    pub size: u64,
    /// Width in pixels, when known.
    pub width: Option<u32>,
    /// Height in pixels, when known.
    pub height: Option<u32>,
    /// Parent message id when WhatsApp sent this picture or video as an album.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub album: Option<String>,
    /// Decrypted downloaded file.
    #[serde(default)]
    pub path: Option<PathBuf>,
    /// Non-persisted download state.
    #[serde(skip)]
    pub state: MediaState,
}

impl Media {
    /// Whether the attachment's declared size may download automatically.
    ///
    /// A missing size is represented as zero and is allowed here. The worker
    /// still enforces the limit while streaming an automatic download.
    pub fn is_within_download_limit(&self) -> bool {
        self.size <= ATTACHMENT_DOWNLOAD_LIMIT
    }
}

/// A second file a message plays on request: a motion photo's clip or an
/// audio sticker's sound. Its download keys stay in the archive.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Motion {
    /// Decrypted downloaded file.
    #[serde(default)]
    pub path: Option<PathBuf>,
    /// Non-persisted download state.
    #[serde(skip)]
    pub state: MediaState,
}

/// Counts and sizes of the files in an account's media cache, for the
/// storage rows in Settings. The kind comes from each file's extension.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StorageStats {
    /// Number of cached images.
    pub images: u64,
    /// Total size of the cached images in bytes.
    pub image_bytes: u64,
    /// Number of cached videos (animated GIFs included).
    pub videos: u64,
    /// Total size of the cached videos in bytes.
    pub video_bytes: u64,
    /// Number of cached stickers.
    pub stickers: u64,
    /// Total size of the cached stickers in bytes.
    pub sticker_bytes: u64,
    /// Number of cached files of any other kind.
    pub other: u64,
    /// Total size of the other cached files in bytes.
    pub other_bytes: u64,
}

impl StorageStats {
    /// Counts one cached file of `bytes` under the kind its name says.
    /// Animated GIFs arrive as MP4 videos, so they count with the videos.
    pub fn add(&mut self, path: &std::path::Path, bytes: u64) {
        let extension = path
            .extension()
            .and_then(|extension| extension.to_str())
            .map(str::to_ascii_lowercase)
            .unwrap_or_default();
        let (count, total) = match extension.as_str() {
            "jpg" | "jpeg" | "png" | "heic" | "heif" | "bmp" | "tif" | "tiff" => {
                (&mut self.images, &mut self.image_bytes)
            }
            "mp4" | "m4v" | "mov" | "3gp" | "3gpp" | "webm" | "mkv" | "gif" => {
                (&mut self.videos, &mut self.video_bytes)
            }
            "webp" => (&mut self.stickers, &mut self.sticker_bytes),
            _ => (&mut self.other, &mut self.other_bytes),
        };
        *count += 1;
        *total = total.saturating_add(bytes);
    }

    /// Every cached byte counted.
    pub fn bytes_total(self) -> u64 {
        self.image_bytes
            .saturating_add(self.video_bytes)
            .saturating_add(self.sticker_bytes)
            .saturating_add(self.other_bytes)
    }

    /// Every cached file counted.
    pub fn files_total(self) -> u64 {
        self.images + self.videos + self.stickers + self.other
    }

    /// Filled width for `bytes` out of `total` on a track of `track` pixels.
    /// Empty when there is nothing to measure, so an empty cache draws no
    /// bar instead of dividing by zero.
    pub fn bar_width(bytes: u64, total: u64, track: f32) -> f32 {
        if total == 0 || track <= 0.0 {
            0.0
        } else {
            track * (bytes as f32 / total as f32)
        }
    }
}

/// Where an attachment's download stands.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum MediaState {
    /// Nothing is being downloaded.
    #[default]
    Idle,
    /// The attachment is downloading.
    Downloading,
    /// The last download failed, with the reason.
    Failed(String),
}

/// The one ordering point between the reader's cancel and the worker's send.
///
/// The window cancels here directly rather than through a command, which
/// would wait in the same queue as the message it is meant to stop. Exactly
/// one side wins: a cancel means the message is never sent, and a commitment
/// means it is, so the strip never leaves ahead of a message that still goes.
#[derive(Clone, Debug, Default)]
pub struct UploadGate(std::sync::Arc<std::sync::atomic::AtomicU8>);

impl UploadGate {
    const OPEN: u8 = 0;
    const CANCELLED: u8 = 1;
    const COMMITTED: u8 = 2;

    fn settle(&self, outcome: u8) -> bool {
        use std::sync::atomic::Ordering::{AcqRel, Acquire};
        self.0
            .compare_exchange(Self::OPEN, outcome, AcqRel, Acquire)
            .is_ok()
    }

    /// Cancels the send, unless it was already committed. Returns whether it
    /// is cancelled.
    pub fn cancel(&self) -> bool {
        self.settle(Self::CANCELLED) || self.is_cancelled()
    }

    /// Commits to the send, unless it was already cancelled. Returns whether
    /// it may go out.
    pub fn commit(&self) -> bool {
        self.settle(Self::COMMITTED) || !self.is_cancelled()
    }

    /// Whether the send was cancelled.
    pub fn is_cancelled(&self) -> bool {
        self.0.load(std::sync::atomic::Ordering::Acquire) == Self::CANCELLED
    }
}

/// A file going out, for the strip above its chat's composer. An empty name
/// is a pasted picture.
#[derive(Clone, Debug)]
pub struct Upload {
    /// The upload's unique id.
    pub id: u64,
    /// The gate that settles whether the send is cancelled or goes out.
    pub gate: UploadGate,
    /// The chat the file is going to.
    pub chat: ChatId,
    /// The file's name, empty for a pasted picture.
    pub name: String,
    /// How much of the upload is done, from 0 to 100.
    pub percent: u8,
    /// Roughly how long the rest takes, once the pace is known.
    pub seconds_left: Option<u32>,
}

/// Decoded straight-alpha RGBA image bytes ready for the clipboard.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecodedImage {
    /// Width in pixels.
    pub width: usize,
    /// Height in pixels.
    pub height: usize,
    /// The pixel data as RGBA bytes, row by row.
    pub bytes: Vec<u8>,
}

impl DecodedImage {
    /// Reads and decodes a picture file. Slow: never on the interface thread.
    pub fn read(path: &std::path::Path) -> Result<Self, String> {
        let picture = image::open(path)
            .map_err(|error| error.to_string())?
            .to_rgba8();
        let (width, height) = picture.dimensions();
        Ok(Self {
            width: width as usize,
            height: height as usize,
            bytes: picture.into_raw(),
        })
    }
}

/// Contact names from app-state sync and message push names.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Contact {
    /// The contact's chat id.
    pub id: String,
    /// The name saved in the phone's address book, if any.
    pub full_name: Option<String>,
    /// The first name saved with `full_name`, which WhatsApp shows where
    /// space is short, as in a group's member line. It may hold several
    /// words; only a contact saved with a separate first name has one.
    pub first_name: Option<String>,
    /// The name the person chose for themselves in WhatsApp, if known.
    pub push_name: Option<String>,
    /// Whether the phone's address book has this person saved. A chat's
    /// name or a push name alone does not make a saved contact, so a
    /// status audience built from saved contacts reads this.
    pub saved: bool,
}

impl Contact {
    /// The best name to show: the saved name, else the push name.
    pub fn display_name(&self) -> Option<&str> {
        self.full_name
            .as_deref()
            .filter(|name| !name.is_empty())
            .or(self.push_name.as_deref().filter(|name| !name.is_empty()))
    }

    /// The saved first name, when the address-book entry has one.
    pub fn first_name(&self) -> Option<&str> {
        self.full_name.as_deref().filter(|name| !name.is_empty())?;
        self.first_name
            .as_deref()
            .map(str::trim)
            .filter(|name| !name.is_empty())
    }

    /// WhatsApp display name: address-book name or `~`-prefixed push name.
    pub fn label(&self) -> Option<String> {
        if let Some(name) = self.full_name.as_deref().filter(|name| !name.is_empty()) {
            return Some(name.to_owned());
        }
        self.push_name
            .as_deref()
            .filter(|name| !name.is_empty())
            .map(|name| format!("~{name}"))
    }
}

/// A top-level page of the window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Page {
    /// The chat list and the open conversation.
    Chats,
    /// Every call of the account, newest first.
    Calls,
    /// The account's status ("story") updates, newest first.
    Updates,
    /// WhatsApp Communities and their linked subgroups.
    Communities,
    /// The settings page.
    Settings,
    /// The chat wallpaper page.
    Wallpaper,
}

/// One status update in the account's status feed. Statuses live for 24
/// hours after they are posted; the worker prunes the ones past that.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StatusUpdate {
    /// The protocol message id of the post.
    pub id: String,
    /// Who posted it: a contact, or us for our own posts.
    pub sender: ChatId,
    /// The poster's display name when the post carried one.
    pub sender_name: Option<String>,
    /// Unix seconds the post was made.
    pub timestamp: i64,
    /// Whether we posted it, from this device or another of ours.
    pub from_me: bool,
    /// The post itself: text or a picture, with a caption for the picture.
    pub content: Content,
    /// A text status's background, as 0xAARRGGBB, when it carried one.
    pub background: Option<u32>,
    /// Whether this device has already shown the post.
    pub viewed: bool,
    /// Whether the post's picture could not be downloaded; the viewer offers
    /// a retry while the post is live.
    #[serde(default)]
    pub download_failed: bool,
}

impl StatusUpdate {
    /// The poster's name to show, falling back to the id's number.
    pub fn display_name(&self) -> String {
        self.sender_name
            .as_deref()
            .filter(|name| !name.is_empty())
            .map(|name| name.to_owned())
            .unwrap_or_else(|| {
                self.sender
                    .split('@')
                    .next()
                    .unwrap_or(&self.sender)
                    .to_owned()
            })
    }

    /// Whether the post is still within its 24-hour life at `now` (unix secs).
    pub fn is_live(&self, now: i64) -> bool {
        now - self.timestamp < STATUS_LIFE_SECS
    }
}

/// How long a status update stays in the feed, in seconds.
pub const STATUS_LIFE_SECS: i64 = 24 * 60 * 60;

/// Which side of a call this account was on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CallDirection {
    /// A call we received.
    Incoming,
    /// A call we placed.
    Outgoing,
}

/// The tabs of the picker above the composer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickerTab {
    /// The emoji tab.
    Emoji,
    /// The GIF search tab.
    Gifs,
    /// The stickers tab.
    Stickers,
}

/// How the chat list is drawn. Hiding it can also just collapse it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SidebarDisplayMode {
    /// The full list: names, previews, timestamps.
    #[default]
    Expanded,
    /// Avatars and unread badges only, in a narrow column.
    CollapsedIconsOnly,
}

/// Which list the sticker tab shows.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum StickerShelf {
    /// Stickers we sent, and the phone's recent list.
    #[default]
    Recent,
    /// Stickers marked as favorites.
    Favorites,
    /// Stickers others sent us, newest first.
    Received,
    /// One pack, by its folder.
    Pack(PathBuf),
    /// Importing packs, starting one, or making a sticker.
    Add,
}

/// A square region of a picture, in its pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StickerCrop {
    /// Distance of the square's left edge from the picture's left edge, in pixels.
    pub x: u32,
    /// Distance of the square's top edge from the picture's top edge, in pixels.
    pub y: u32,
    /// Side length of the square, in pixels.
    pub side: u32,
}

impl StickerCrop {
    /// The largest square in the middle of the picture.
    pub fn centered(width: u32, height: u32) -> Self {
        let side = width.min(height).max(1);
        Self {
            x: width.saturating_sub(side) / 2,
            y: height.saturating_sub(side) / 2,
            side,
        }
    }

    /// The same square kept inside a picture of this size.
    pub fn clamped(self, width: u32, height: u32) -> Self {
        let side = self.side.clamp(1, width.min(height).max(1));
        Self {
            x: self.x.min(width.saturating_sub(side)),
            y: self.y.min(height.saturating_sub(side)),
            side,
        }
    }

    /// The square moved by whole pixels, staying inside the picture.
    pub fn moved(self, dx: i64, dy: i64, width: u32, height: u32) -> Self {
        let shift = |at: u32, by: i64| (i64::from(at) + by).max(0) as u32;
        Self {
            x: shift(self.x, dx),
            y: shift(self.y, dy),
            ..self
        }
        .clamped(width, height)
    }

    /// The square resized around its center, staying inside the picture.
    pub fn resized(self, side: u32, width: u32, height: u32) -> Self {
        let center = |at: u32| i64::from(at) + i64::from(self.side) / 2;
        let half = i64::from(side) / 2;
        Self {
            x: (center(self.x) - half).max(0) as u32,
            y: (center(self.y) - half).max(0) as u32,
            side,
        }
        .clamped(width, height)
    }
}

/// Which part of a crop is being dragged. The edges move one side, a corner
/// moves two, and `Inside` moves the whole region.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CropEdge {
    /// The inside of the region, which moves all of it.
    Inside,
    /// The left edge.
    Left,
    /// The right edge.
    Right,
    /// The top edge.
    Top,
    /// The bottom edge.
    Bottom,
    /// The top left corner.
    TopLeft,
    /// The top right corner.
    TopRight,
    /// The bottom left corner.
    BottomLeft,
    /// The bottom right corner.
    BottomRight,
}

impl CropEdge {
    /// Whether this part drags the region's left side.
    fn moves_left(self) -> bool {
        matches!(self, Self::Left | Self::TopLeft | Self::BottomLeft)
    }

    /// Whether this part drags the region's right side.
    fn moves_right(self) -> bool {
        matches!(self, Self::Right | Self::TopRight | Self::BottomRight)
    }

    /// Whether this part drags the region's top side.
    fn moves_top(self) -> bool {
        matches!(self, Self::Top | Self::TopLeft | Self::TopRight)
    }

    /// Whether this part drags the region's bottom side.
    fn moves_bottom(self) -> bool {
        matches!(self, Self::Bottom | Self::BottomLeft | Self::BottomRight)
    }
}

/// The smallest crop side, so a drag cannot close the region to nothing.
pub const CROP_MIN_SIDE: u32 = 16;

/// A region of a picture to keep, in its pixels, as the picture is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PictureCrop {
    /// Distance of the region's left edge from the picture's left edge, in pixels.
    pub x: u32,
    /// Distance of the region's top edge from the picture's top edge, in pixels.
    pub y: u32,
    /// Width of the region, in pixels.
    pub width: u32,
    /// Height of the region, in pixels.
    pub height: u32,
}

impl PictureCrop {
    /// The whole picture.
    pub fn full(width: u32, height: u32) -> Self {
        Self {
            x: 0,
            y: 0,
            width: width.max(1),
            height: height.max(1),
        }
    }

    /// The same region kept inside a picture of this size.
    pub fn clamped(self, width: u32, height: u32) -> Self {
        let (width, height) = (width.max(1), height.max(1));
        let crop_width = self.width.clamp(1, width);
        let crop_height = self.height.clamp(1, height);
        Self {
            x: self.x.min(width - crop_width),
            y: self.y.min(height - crop_height),
            width: crop_width,
            height: crop_height,
        }
    }

    /// The region after one edge or corner is dragged by whole pixels.
    pub fn drag(self, edge: CropEdge, dx: i64, dy: i64, width: u32, height: u32) -> Self {
        let (width, height) = (i64::from(width.max(1)), i64::from(height.max(1)));
        let (mut left, mut top) = (i64::from(self.x), i64::from(self.y));
        let (mut right, mut bottom) = (left + i64::from(self.width), top + i64::from(self.height));
        if edge == CropEdge::Inside {
            return self.moved(dx, dy, width as u32, height as u32);
        }
        if edge.moves_left() {
            left += dx;
        }
        if edge.moves_right() {
            right += dx;
        }
        if edge.moves_top() {
            top += dy;
        }
        if edge.moves_bottom() {
            bottom += dy;
        }
        left = left.clamp(0, width);
        right = right.clamp(0, width);
        top = top.clamp(0, height);
        bottom = bottom.clamp(0, height);
        // A moving edge gives way to the fixed one, so the region keeps a
        // usable size without the picture's own edge being pushed out.
        let least = i64::from(CROP_MIN_SIDE).min(width).min(height);
        if edge.moves_left() {
            left = left.min(right - least).max(0);
        }
        if edge.moves_right() {
            right = right.max(left + least).min(width);
        }
        if edge.moves_top() {
            top = top.min(bottom - least).max(0);
        }
        if edge.moves_bottom() {
            bottom = bottom.max(top + least).min(height);
        }
        Self {
            x: left as u32,
            y: top as u32,
            width: (right - left).max(1) as u32,
            height: (bottom - top).max(1) as u32,
        }
    }

    /// The region moved by whole pixels, staying inside the picture.
    pub fn moved(self, dx: i64, dy: i64, width: u32, height: u32) -> Self {
        let shift = |at: u32, by: i64| (i64::from(at) + by).max(0) as u32;
        Self {
            x: shift(self.x, dx),
            y: shift(self.y, dy),
            ..self
        }
        .clamped(width, height)
    }

    /// The same content after the picture is turned a quarter clockwise. The
    /// picture's former height becomes its width.
    pub fn turned_clockwise(self, old_height: u32) -> Self {
        Self {
            x: old_height.saturating_sub(self.y + self.height),
            y: self.x,
            width: self.height,
            height: self.width,
        }
    }

    /// The same content after the picture is turned a quarter anticlockwise.
    pub fn turned_counter_clockwise(self, old_width: u32) -> Self {
        Self {
            x: self.y,
            y: old_width.saturating_sub(self.x + self.width),
            width: self.height,
            height: self.width,
        }
    }
}

/// Where a picture being edited comes from: a staged file, or a picture that
/// was pasted and only lives in memory.
#[derive(Clone, Debug, PartialEq)]
pub enum PictureSource {
    /// A file on disk.
    File(PathBuf),
    /// Straight RGBA rows, as the clipboard gives them.
    Pasted(Arc<Vec<u8>>),
}

/// A staged picture on its way to being cropped and sent.
#[derive(Clone, Debug, PartialEq)]
pub struct PictureEdit {
    /// The staged attachment it replaces, named rather than numbered, so that
    /// removing another attachment cannot point it at a different picture.
    pub target: AttachmentId,
    /// Where the picture comes from.
    pub source: PictureSource,
    /// The source picture's own size, before any turn.
    pub width: u32,
    /// Height in pixels of the source picture, before any turn.
    pub height: u32,
    /// The region of the picture to keep.
    pub crop: PictureCrop,
    /// Quarter turns clockwise already applied to the source.
    pub turns: u8,
    /// What was drawn, written or stuck on the picture, oldest first.
    pub marks: Vec<PictureMark>,
}

impl PictureEdit {
    /// A whole, unturned picture from a staged attachment.
    pub fn new(target: AttachmentId, source: PictureSource, width: u32, height: u32) -> Self {
        Self {
            target,
            source,
            width: width.max(1),
            height: height.max(1),
            crop: PictureCrop::full(width, height),
            turns: 0,
            marks: Vec::new(),
        }
    }

    /// The source turned to the side the crop is measured in.
    pub fn displayed_size(&self) -> (u32, u32) {
        if self.turns.is_multiple_of(2) {
            (self.width, self.height)
        } else {
            (self.height, self.width)
        }
    }

    /// Turns the picture, carrying the selection round with it.
    pub fn turned(self, clockwise: bool) -> Self {
        let (width, height) = self.displayed_size();
        let crop = if clockwise {
            self.crop.turned_clockwise(height)
        } else {
            self.crop.turned_counter_clockwise(width)
        };
        let marks = self
            .marks
            .into_iter()
            .map(|mark| mark.turned(clockwise, width, height))
            .collect();
        Self {
            turns: if clockwise {
                (self.turns + 1) % 4
            } else {
                (self.turns + 3) % 4
            },
            crop,
            marks,
            ..self
        }
    }

    /// The whole picture again, the way it started: no turn and nothing
    /// cropped away. This is what the editor's Reset does, so it has to undo
    /// the turn as well as the region. What was drawn stays, turned back
    /// with the picture; Undo is what takes marks away.
    pub fn reset(self) -> Self {
        let mut edit = self;
        while edit.turns != 0 {
            edit = edit.turned(false);
        }
        Self {
            crop: PictureCrop::full(edit.width, edit.height),
            ..edit
        }
    }
}

/// A colour drawn or written on a picture, as red, green and blue.
pub type MarkColor = [u8; 3];

/// Something put on a picture before it is sent. Its places are in the
/// picture's pixels as the editor shows it (turned, before the crop), so a
/// crop made afterwards keeps it where it was drawn.
#[derive(Clone, Debug, PartialEq)]
pub enum PictureMark {
    /// A line drawn by hand, through its points in order.
    Stroke {
        /// The line's colour.
        color: MarkColor,
        /// How thick the line is, in pixels.
        width: f32,
        /// The points the line passes through.
        points: Vec<(f32, f32)>,
    },
    /// A line of text or an emoji, standing upright and centred on a point.
    Text {
        /// What it says.
        text: String,
        /// The text's colour; an emoji keeps its own. On a box, the box's
        /// colour, and the text takes whichever of black or white reads on it.
        color: MarkColor,
        /// The font size, in pixels.
        size: f32,
        /// Where its middle is.
        at: (f32, f32),
        /// Written on a rounded box of its colour.
        boxed: bool,
    },
    /// A sticker from the collection, standing upright in a square.
    Sticker {
        /// The sticker's file.
        path: PathBuf,
        /// The square's side, in pixels.
        side: f32,
        /// Where its middle is.
        at: (f32, f32),
    },
}

impl PictureMark {
    /// The same mark after the picture, `width` by `height` as shown, is
    /// turned a quarter. Text and stickers move with the picture but stay
    /// upright.
    pub fn turned(mut self, clockwise: bool, width: u32, height: u32) -> Self {
        let (width, height) = (width as f32, height as f32);
        let turn = |(x, y): (f32, f32)| {
            if clockwise {
                (height - y, x)
            } else {
                (y, width - x)
            }
        };
        match &mut self {
            Self::Stroke { points, .. } => {
                points.iter_mut().for_each(|point| *point = turn(*point))
            }
            Self::Text { at, .. } | Self::Sticker { at, .. } => *at = turn(*at),
        }
        self
    }

    /// Roughly the box a text or sticker covers, as left, top, right and
    /// bottom, for picking it up; a stroke is never picked up.
    pub fn reach(&self) -> Option<(f32, f32, f32, f32)> {
        let (half_wide, half_high, at) = match self {
            Self::Stroke { .. } => return None,
            Self::Text { text, size, at, .. } => {
                let wide = text
                    .chars()
                    .map(|letter| if letter.is_ascii() { 0.6 } else { 1.1 })
                    .sum::<f32>()
                    .max(1.)
                    * size;
                (wide / 2., size * 0.65, at)
            }
            Self::Sticker { side, at, .. } => (side / 2., side / 2., at),
        };
        Some((
            at.0 - half_wide,
            at.1 - half_high,
            at.0 + half_wide,
            at.1 + half_high,
        ))
    }

    /// The text or sticker moved by this much; a stroke stays where it is.
    pub fn moved(mut self, dx: f32, dy: f32) -> Self {
        if let Self::Text { at, .. } | Self::Sticker { at, .. } = &mut self {
            *at = (at.0 + dx, at.1 + dy);
        }
        self
    }
}

/// Black or white, whichever reads better on `color`.
pub fn contrast([red, green, blue]: MarkColor) -> MarkColor {
    let light = 0.299 * f32::from(red) + 0.587 * f32::from(green) + 0.114 * f32::from(blue);
    if light > 150. {
        [0, 0, 0]
    } else {
        [255, 255, 255]
    }
}

/// Where a staged picture came from before it was cropped. Keeping it means
/// cropping the same picture again opens on the original with its crop, so a
/// second pass does not stack another lossy generation on the first.
#[derive(Clone, Debug, PartialEq)]
pub struct PictureOrigin {
    /// Where the original picture came from.
    pub source: PictureSource,
    /// Width in pixels of the original picture, before any turn.
    pub width: u32,
    /// Height in pixels of the original picture, before any turn.
    pub height: u32,
    /// The crop last applied to the picture.
    pub crop: PictureCrop,
    /// Quarter turns clockwise last applied to the picture.
    pub turns: u8,
    /// What was last drawn or written on it.
    pub marks: Vec<PictureMark>,
}

/// A picture on its way to becoming a sticker.
#[derive(Clone, Debug, PartialEq)]
pub struct StickerDraft {
    /// The picture or video file the sticker is made from.
    pub source: PathBuf,
    /// A still to draw in the file's place when it is a video.
    pub preview: Option<PathBuf>,
    /// Width in pixels of the source picture.
    pub width: u32,
    /// Height in pixels of the source picture.
    pub height: u32,
    /// The picture has see-through pixels.
    pub transparent: bool,
    /// The square region of the picture that becomes the sticker.
    pub crop: StickerCrop,
    /// Keep see-through pixels instead of filling them with white.
    pub keep_transparent: bool,
    /// Emojis typed for search, WhatsApp's suggestions, or both.
    pub emojis: String,
}

/// Sticker pack stored as a folder of WebP files, imported or made here.
#[derive(Clone, Debug, PartialEq)]
pub struct StickerPack {
    /// The pack's name.
    pub name: String,
    /// The folder holding the pack's files.
    pub dir: PathBuf,
    /// The WebP files of the pack's stickers.
    pub stickers: Vec<PathBuf>,
    /// Put together in Chirpy, so stickers can be filed into it.
    pub local: bool,
}

/// What a WhatsApp Business account says about itself on its profile.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BusinessProfile {
    /// The business's own description.
    pub description: String,
    /// Its categories, by name ("Restaurant").
    pub categories: Vec<String>,
    /// Its street address.
    pub address: Option<String>,
    /// Its email address.
    pub email: Option<String>,
    /// Its websites, at most two.
    pub websites: Vec<String>,
    /// When it is open, a day at a time; a day it is closed is not listed.
    pub hours: Vec<BusinessDay>,
    /// The time zone its hours are kept in (an IANA name), when it says.
    pub timezone: Option<String>,
}

impl BusinessProfile {
    /// Where the business's day stands at `at` (Unix seconds), by its own
    /// clock (the reader's when it names no zone), or `None` when it lists
    /// no hours.
    pub fn open_now(&self, at: i64) -> Option<OpenNow> {
        if self.hours.is_empty() {
            return None;
        }
        let (day, minute) = self.clock_at(at)?;
        Some(open_at(&self.hours, day, minute))
    }

    /// The day (0 for Monday) and minute past midnight at `at` by the
    /// business's clock, the reader's when it names no zone.
    pub fn clock_at(&self, at: i64) -> Option<(u8, u32)> {
        let zone = self
            .timezone
            .as_deref()
            .and_then(|name| jiff::tz::TimeZone::get(name).ok())
            .unwrap_or_else(jiff::tz::TimeZone::system);
        let time = jiff::Timestamp::from_second(at)
            .ok()?
            .to_zoned_datetime(zone);
        let day = time.weekday().to_monday_zero_offset() as u8;
        Some((day, time.hour() as u32 * 60 + time.minute() as u32))
    }
}

/// Where a business's day stands, for the line its hours fold into.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpenNow {
    /// Open all day today.
    AllDay,
    /// Today by appointment only.
    ByAppointment,
    /// Open now, until this minute of the day.
    OpenUntil(u32),
    /// Closed now, opening at this minute later today.
    OpensAt(u32),
    /// Closed for the rest of today.
    ClosedToday,
}

/// Where `day` (0 for Monday) stands at `minute` past midnight. A range
/// that ends before it starts runs past midnight.
pub fn open_at(hours: &[BusinessDay], day: u8, minute: u32) -> OpenNow {
    let today: Vec<DayHours> = hours
        .iter()
        .filter(|open| open.day == day)
        .map(|open| open.hours)
        .collect();
    if today.contains(&DayHours::AllDay) {
        return OpenNow::AllDay;
    }
    let mut opens: Option<u32> = None;
    for hours in &today {
        if let DayHours::Open { from, until } = *hours {
            let open = if until > from {
                (from..until).contains(&minute)
            } else {
                minute >= from
            };
            if open {
                return OpenNow::OpenUntil(until);
            }
            if from > minute {
                opens = Some(opens.map_or(from, |earlier| earlier.min(from)));
            }
        }
    }
    if today.contains(&DayHours::ByAppointment) {
        return OpenNow::ByAppointment;
    }
    opens.map_or(OpenNow::ClosedToday, OpenNow::OpensAt)
}

/// One day's opening hours on a business profile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BusinessDay {
    /// The day, 0 for Monday through 6 for Sunday.
    pub day: u8,
    /// How it is open that day.
    pub hours: DayHours,
}

/// How a business is open on a day.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DayHours {
    /// Open all day.
    AllDay,
    /// By appointment only.
    ByAppointment,
    /// Open from one minute past local midnight until another.
    Open {
        /// Minutes past midnight it opens.
        from: u32,
        /// Minutes past midnight it closes.
        until: u32,
    },
}

/// A minute of the day as a 24-hour clock reads it ("09:30").
pub fn clock(minutes: u32) -> String {
    format!("{:02}:{:02}", (minutes / 60) % 24, minutes % 60)
}

/// What we write to our own business profile: every field replaces what is
/// there, and an empty one clears it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BusinessProfileEdit {
    /// The description.
    pub description: String,
    /// The street address.
    pub address: String,
    /// The email address.
    pub email: String,
    /// The websites, at most two; empty ones are dropped.
    pub websites: Vec<String>,
}

/// One product in a business's catalog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Product {
    /// WhatsApp's id for it.
    pub id: String,
    /// Its name.
    pub name: String,
    /// What it says about itself.
    pub description: Option<String>,
    /// Its price, ready to show ("IDR 15,000").
    pub price: Option<String>,
    /// Its first picture, downloaded small, when it has one.
    pub image: Option<PathBuf>,
    /// A link to it on the business's own site.
    pub url: Option<String>,
    /// Kept in the catalog but not shown to customers.
    pub hidden: bool,
    /// Out of stock.
    pub out_of_stock: bool,
}

/// A price kept, as WhatsApp keeps it, in thousandths of the currency's
/// unit, written with its currency: whole when it is whole, else with two
/// decimals, and thousands grouped by commas.
pub fn price(amount_1000: i64, currency: Option<&str>) -> String {
    let negative = amount_1000 < 0;
    let amount = amount_1000.unsigned_abs();
    let (whole, cents) = (amount / 1000, (amount % 1000 + 5) / 10);
    let (whole, cents) = if cents == 100 {
        (whole + 1, 0)
    } else {
        (whole, cents)
    };
    let digits = whole.to_string();
    let mut grouped = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index) % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    let number = if amount.is_multiple_of(1000) {
        grouped
    } else {
        format!("{grouped}.{cents:02}")
    };
    let sign = if negative { "-" } else { "" };
    match currency.map(str::trim).filter(|code| !code.is_empty()) {
        Some(code) => format!("{code} {sign}{number}"),
        None => format!("{sign}{number}"),
    }
}

/// A catalog read that failed: what to tell the person, and the library's
/// own words for it. Those name the step that failed or a code, never the
/// account or its catalog, so the window shows them as they are.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CatalogFailure {
    /// What it means for the person.
    pub failure: BusinessFailure,
    /// The library's wording, when the library answered.
    pub detail: Option<String>,
}

impl From<BusinessFailure> for CatalogFailure {
    fn from(failure: BusinessFailure) -> Self {
        Self {
            failure,
            detail: None,
        }
    }
}

/// Why a business request came back without an answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BusinessFailure {
    /// The number is not connected.
    Offline,
    /// The number is not a WhatsApp Business account.
    NotBusiness,
    /// WhatsApp did not answer.
    Failed,
    /// WhatsApp answered and refused.
    Refused,
    /// WhatsApp wants the account recovered on the phone first.
    Recovery,
    /// Meta's catalog service could not be reached.
    Unreachable,
}

impl StickerPack {
    /// Whether the pack holds the sticker with this content hash, which
    /// names each file of a local pack.
    pub fn holds(&self, hash: &str) -> bool {
        self.stickers
            .iter()
            .any(|path| path.file_stem().is_some_and(|stem| stem == hash))
    }
}

/// Markup offered for selected composer text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ComposerFormat {
    /// Bold text.
    Bold,
    /// Italic text.
    Italic,
    /// Struck-through text.
    Strikethrough,
    /// Monospaced text.
    Monospace,
}

impl ComposerFormat {
    /// The markup character that wraps text in this format.
    pub fn marker(self) -> &'static str {
        match self {
            Self::Bold => "*",
            Self::Italic => "_",
            Self::Strikethrough => "~",
            Self::Monospace => "```",
        }
    }
}

/// GIF search failure.
#[derive(Clone, Debug, PartialEq)]
pub struct GifError {
    /// The error text.
    pub message: String,
    /// GIPHY rejected the API key.
    pub bad_key: bool,
}

/// One page from GIPHY, with an offset based on all returned API entries.
#[derive(Clone, Debug, PartialEq)]
pub struct GifPage {
    /// The GIFs on this page.
    pub gifs: Vec<Gif>,
    /// Offset to request the next page from, or `None` when there are no more.
    pub next_offset: Option<usize>,
}

/// A GIF found through GIPHY.
#[derive(Clone, Debug, PartialEq)]
pub struct Gif {
    /// GIPHY's id for the GIF.
    pub id: String,
    /// Downloaded still-frame path.
    pub still: Option<PathBuf>,
    /// Downloaded animated thumbnail shown while the tile is visible.
    pub animated: Option<PathBuf>,
    /// URL and file extension of the animated thumbnail, downloaded when the
    /// tile first shows.
    pub animated_source: Option<(String, String)>,
    /// URL of the GIF's MP4 rendition, which is what gets sent.
    pub mp4: String,
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
}

/// The tab open in the info panel's media view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaTab {
    /// Pictures and videos.
    Media,
    /// Documents.
    Docs,
    /// Web links.
    Links,
}

/// What the info panel shows: the chat's overview, or its media view on one
/// of the tabs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InfoView {
    /// The chat's overview.
    Overview,
    /// The media view on the given tab.
    Media(MediaTab),
    /// A group's permissions, for its admins.
    Permissions,
    /// Every member of a group, with a search over them.
    Members,
}

/// The info panel beside the conversation. It can show a member of the open
/// group, so its chat is not always the open one.
#[derive(Clone, Debug, PartialEq)]
pub struct InfoPanel {
    /// The chat the panel shows.
    pub chat: ChatId,
    /// Which view of that chat the panel is on.
    pub view: InfoView,
}

/// A modal dialog open over the window.
#[derive(Clone, Debug, PartialEq)]
pub enum Dialog {
    /// The keyboard shortcuts list.
    Shortcuts,
    /// The About dialog.
    About,
    /// Confirms unlinking this device from the phone.
    ConfirmUnlink,
    /// Confirms removing the given account from this computer.
    ConfirmRemoveAccount(AccountId),
    /// Confirms emptying one account's media cache.
    ConfirmClearMediaCache(AccountId),
    /// Phone number used for pairing-code linking.
    PairWithPhone,
    /// Contacts and the self-chat shortcut.
    NewChat,
    /// Manually entered number for messaging or saving a contact.
    NewContact,
    /// Asks for the code that opens the locked chats.
    UnlockLockedChats,
    /// Confirms locking the given chat.
    ConfirmLockChat(ChatId),
    /// The list of blocked contacts.
    BlockedContacts,
    /// Confirms blocking or unblocking a contact.
    ConfirmBlock {
        /// The contact's chat id.
        chat: ChatId,
        /// Whether the action is to block (true) or to unblock (false).
        blocked: bool,
        /// Whether the dialog was opened from the blocked-contacts list.
        from_list: bool,
    },
    /// Manages the local labels.
    Labels,
    /// Confirms deleting a chat, which cannot be undone.
    ConfirmDeleteChat(ChatId),
    /// Confirms clearing a chat's messages, which cannot be undone.
    ConfirmClearChat(ChatId),
    /// Chooses how to export a chat.
    ExportChat {
        /// The chat to export.
        chat: ChatId,
        /// Whether to include the chat's downloaded media in the export.
        include_media: bool,
    },
    /// Leaves a group or channel, optionally archiving the chat.
    ConfirmLeaveGroup(ChatId),
    /// Confirms deleting one message. The archive is the only copy, so a
    /// local delete cannot be undone either.
    ConfirmDeleteMessage {
        /// The chat the message is in.
        chat: ChatId,
        /// The message's id.
        message: String,
        /// Revokes for everyone instead of deleting only this copy.
        for_everyone: bool,
    },
    /// Confirms removing an imported sticker pack from disk.
    ConfirmRemoveStickerPack {
        /// The pack's name.
        name: String,
        /// The pack's folder.
        dir: PathBuf,
    },
    /// Confirms deleting the complete selection, captured when the menu opens.
    ConfirmDeleteSelection {
        /// The chat the messages are in.
        chat: ChatId,
        /// The ids of the selected messages.
        messages: Vec<String>,
        /// Whether to revoke the messages for everyone instead of deleting only this copy.
        for_everyone: bool,
    },
    /// Chooses a destination for an archived message.
    Forward {
        /// The chat the messages are in.
        chat: ChatId,
        /// Message ids, in the order they appear in the chat.
        messages: Vec<String>,
    },
    /// Composes a poll to send to the given chat.
    CreatePoll(ChatId),
    /// Picks the spot to send, from coordinates or a map link.
    SendLocation(ChatId),
    /// Shows who voted for what in a poll.
    PollResults {
        /// The chat the poll is in.
        chat: ChatId,
        /// The poll message's id.
        message: String,
    },
    /// Shows the options of an interactive list message and lets the reader pick one.
    InteractiveList {
        /// The chat the message is in.
        chat: ChatId,
        /// The message's id.
        message: String,
        /// Index of the button that opened the list.
        button: usize,
    },
    /// Previews a group invite link before joining.
    JoinGroup,
    /// Confirms setting aside an archive whose key is gone.
    ConfirmStartOver,
    /// The stickers of a pack shared in a chat, with a button to add it.
    StickerPack,
    /// Crops a picture into a sticker.
    StickerMaker,
    /// Who has received and read one of our messages.
    MessageInfo {
        /// The chat the message is in.
        chat: ChatId,
        /// The message's id.
        message: String,
    },
    /// Picks people to add to a group, with New group's check boxes.
    AddGroupMembers(ChatId),
    /// Confirms revoking a group's invite link for a new one.
    ConfirmResetInviteLink(ChatId),
    /// Confirms removing someone from a group.
    ConfirmRemoveMember {
        /// The group the member is in.
        chat: ChatId,
        /// The member to remove.
        member: ChatId,
    },
    /// Asks before joining a call link, whose text or button may say
    /// something else, since joining turns on the microphone (and the
    /// camera for a video link).
    ConfirmJoinCallLink {
        /// The call link's token.
        token: String,
        /// Whether the link is for a video call.
        video: bool,
    },
}

/// One recipient's receipts for one of our group messages.
#[derive(Clone, Debug, PartialEq)]
pub struct Recipient {
    /// The recipient's chat id.
    pub id: String,
    /// Named in the audience saved when the message was sent.
    pub expected: bool,
    /// When the message reached the recipient's device, in Unix seconds.
    pub delivered_at: Option<i64>,
    /// When the recipient read the message, in Unix seconds.
    pub read_at: Option<i64>,
    /// When the recipient played the message, in Unix seconds.
    pub played_at: Option<i64>,
}

/// Per-recipient receipts for one of our group messages, as far as they are
/// known. Receipts are only kept from when Chirpy began recording them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MessageReceipts {
    /// The chat the message is in.
    pub chat: ChatId,
    /// The message's id.
    pub message: String,
    /// Receipts per recipient.
    pub recipients: Vec<Recipient>,
}

impl MessageReceipts {
    /// Whether the message's audience was saved, so that members without a
    /// receipt are known to be waiting rather than simply unrecorded.
    pub fn audience_known(&self) -> bool {
        self.recipients.iter().any(|recipient| recipient.expected)
    }

    /// Recipients who played a voice or video note, most recent first.
    pub fn played(&self) -> Vec<&Recipient> {
        self.newest_first(|recipient| recipient.played_at)
    }

    /// Recipients who read the message without playing it, most recent first.
    pub fn read(&self) -> Vec<&Recipient> {
        self.newest_first(|recipient| recipient.read_at.filter(|_| recipient.played_at.is_none()))
    }

    /// Recipients whose device has the message but who have not read it yet.
    pub fn delivered(&self) -> Vec<&Recipient> {
        self.newest_first(|recipient| {
            recipient
                .delivered_at
                .filter(|_| recipient.read_at.is_none() && recipient.played_at.is_none())
        })
    }

    /// Audience members with no receipt at all.
    pub fn remaining(&self) -> usize {
        self.recipients
            .iter()
            .filter(|recipient| {
                recipient.expected
                    && recipient.delivered_at.is_none()
                    && recipient.read_at.is_none()
                    && recipient.played_at.is_none()
            })
            .count()
    }

    fn newest_first(&self, at: impl Fn(&Recipient) -> Option<i64>) -> Vec<&Recipient> {
        let mut rows: Vec<_> = self
            .recipients
            .iter()
            .filter_map(|recipient| Some((at(recipient)?, recipient)))
            .collect();
        rows.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.id.cmp(&b.1.id)));
        rows.into_iter().map(|(_, recipient)| recipient).collect()
    }
}

/// A group invite link being previewed or joined.
#[derive(Clone, Debug, PartialEq)]
pub struct GroupInvite {
    /// The invite link's code.
    pub code: String,
    /// Where the preview or join stands.
    pub state: InviteState,
}

/// How far a group invite preview or join has got.
#[derive(Clone, Debug, PartialEq)]
pub enum InviteState {
    /// The invite is being looked up.
    Loading,
    /// The group's details are shown and it can be joined.
    Ready(InviteInfo),
    /// The group is being joined.
    Joining(InviteInfo),
    /// Looking up or joining failed, with the reason.
    Failed(String),
}

/// What an invite link says about its group, without joining it.
#[derive(Clone, Debug, PartialEq)]
pub struct InviteInfo {
    /// The group's chat id.
    pub id: ChatId,
    /// The group's name.
    pub subject: String,
    /// The group's description, if it has one.
    pub description: Option<String>,
    /// How many members the group has.
    pub members: usize,
    /// Admins approve new members before they join.
    pub approval: bool,
}

/// The kind of a toast.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ToastKind {
    /// A plain notice that fades by itself.
    Info,
    /// An error that stays until dismissed.
    Error,
}

/// Info toasts fade after a few seconds; errors stay until dismissed so they
/// can be read to the end and copied.
#[derive(Clone, Debug)]
pub struct Toast {
    /// The text shown.
    pub message: String,
    /// Whether this is a notice or an error.
    pub kind: ToastKind,
    /// When the toast was created.
    pub created: Instant,
}

/// A scroll request for the open chat's message list, from the keyboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scroll {
    /// About one screen toward older messages.
    PageUp,
    /// About one screen toward newer messages.
    PageDown,
    /// The top of the loaded history.
    Top,
    /// The newest message, eased. `Action::ScrollToBottom` (Ctrl+End) jumps
    /// there at once.
    Bottom,
}

/// How many chats a message may be forwarded to at once, as on WhatsApp.
pub const FORWARD_LIMIT: usize = 5;

/// The forwarding limit for messages: one chat when any of them was
/// forwarded many times, [`FORWARD_LIMIT`] otherwise.
pub fn forward_limit(frequently_forwarded: bool) -> usize {
    if frequently_forwarded {
        1
    } else {
        FORWARD_LIMIT
    }
}

/// Actions queued by views and applied after drawing.
#[cfg(test)]
mod storage_tests {
    use super::StorageStats;

    #[test]
    fn cached_files_are_counted_by_kind() {
        let mut stats = StorageStats::default();
        for (name, bytes) in [
            ("a.jpg", 10),
            ("b.PNG", 5),
            ("c.mp4", 100),
            ("d.webp", 3),
            ("e.pdf", 7),
            ("f", 1),
        ] {
            stats.add(std::path::Path::new(name), bytes);
        }
        assert_eq!((stats.images, stats.image_bytes), (2, 15));
        assert_eq!((stats.videos, stats.video_bytes), (1, 100));
        assert_eq!((stats.stickers, stats.sticker_bytes), (1, 3));
        assert_eq!((stats.other, stats.other_bytes), (2, 8));
        assert_eq!(stats.bytes_total(), 126);
        assert_eq!(stats.files_total(), 6);
    }

    /// An empty cache draws no bar instead of dividing by zero.
    #[test]
    fn a_storage_bar_is_empty_when_there_is_nothing_to_measure() {
        assert_eq!(StorageStats::bar_width(0, 0, 100.0), 0.0);
        assert_eq!(StorageStats::bar_width(50, 0, 100.0), 0.0);
        assert_eq!(StorageStats::bar_width(50, 100, 200.0), 100.0);
    }

    #[test]
    fn forgetting_the_cache_keeps_files_kept_elsewhere() {
        let media = |path: &str| super::Media {
            mime: "image/jpeg".into(),
            size: 1,
            width: None,
            height: None,
            album: None,
            path: Some(path.into()),
            state: super::MediaState::Idle,
        };
        let mut cached = super::Content::Image {
            caption: None,
            media: media("/cache/media/a.jpg"),
            motion: None,
        };
        let mut kept = super::Content::Image {
            caption: None,
            media: media("/home/me/Downloads/b.jpg"),
            motion: None,
        };
        for content in [&mut cached, &mut kept] {
            content.forget_files_in(std::path::Path::new("/cache/media"));
        }
        assert_eq!(cached.media().unwrap().path, None);
        assert!(kept.media().unwrap().path.is_some());
    }
}

#[cfg(test)]
mod tests {
    /// Checks compatibility with older archived quotes that omitted a source chat.
    #[test]
    fn archived_quotes_without_a_source_chat_remain_readable() {
        let old = r#"{"id":"original","sender":"sender@lid","sender_name":null,"summary":"Fixture","mentions":[]}"#;
        let mut quote: super::Quoted = serde_json::from_str(old).unwrap();
        assert_eq!(quote.chat, None);
        quote.chat = Some("fixture@g.us".into());
        let stored = serde_json::to_string(&quote).unwrap();
        assert_eq!(
            serde_json::from_str::<super::Quoted>(&stored).unwrap(),
            quote
        );
    }

    use super::StickerCrop;

    #[test]
    fn a_pack_holds_a_sticker_by_its_content_hash() {
        let pack = super::StickerPack {
            name: "Mine".into(),
            dir: "packs/mine".into(),
            stickers: vec!["packs/mine/abc123.webp".into()],
            local: true,
        };
        assert!(pack.holds("abc123"));
        assert!(!pack.holds("abc"));
    }

    #[test]
    fn a_group_finds_its_community_by_parent_or_by_listing() {
        use super::{Chat, ChatKind, CommunityInfo, CommunitySubgroup};
        let subgroup = |id: &str, news| CommunitySubgroup {
            id: id.into(),
            name: id.into(),
            is_default_sub_group: news,
            ..CommunitySubgroup::default()
        };
        let list = vec![CommunityInfo {
            id: "c@g.us".into(),
            name: "Riverside".into(),
            subgroups: vec![subgroup("news@g.us", true), subgroup("books@g.us", false)],
            ..CommunityInfo::default()
        }];
        let group = |id: &str| {
            let mut chat = Chat::new(id.into(), id.into());
            chat.kind = ChatKind::Group;
            chat
        };
        let mut by_parent = group("other@g.us");
        by_parent.parent_group_jid = Some("c@g.us".into());
        assert!(CommunityInfo::of_chat(&list, &by_parent).is_some());
        assert!(CommunityInfo::of_chat(&list, &group("books@g.us")).is_some());
        assert!(CommunityInfo::of_chat(&list, &group("stranger@g.us")).is_none());
        assert!(CommunityInfo::is_announcements(&list, &group("news@g.us")));
        assert!(!CommunityInfo::is_announcements(
            &list,
            &group("books@g.us")
        ));
        let mut person = Chat::new("1@s.whatsapp.net".into(), "P".into());
        person.parent_group_jid = Some("c@g.us".into());
        assert!(CommunityInfo::of_chat(&list, &person).is_none());
    }

    #[test]
    fn a_preview_comes_from_the_line_the_query_matched() {
        let text = super::Content::Text {
            text: "first line\nsecond line with Zebra\nthird".into(),
            preview: None,
        };
        assert_eq!(
            text.text_matching("zebra").as_deref(),
            Some("second line with Zebra"),
            "the matching line, not the first one"
        );
        assert_eq!(
            text.text_matching("First").as_deref(),
            Some("first line"),
            "case does not matter"
        );
        assert_eq!(text.text_matching("nowhere"), None);
        assert_eq!(
            super::Content::text("Oi\nVocê vem?")
                .text_matching("voce")
                .as_deref(),
            Some("Você vem?"),
            "accents do not matter either"
        );
        assert_eq!(
            text.text_matching("  "),
            None,
            "an empty query matches nothing"
        );
        // A caption is searched too, and previewed the same way.
        let photo = super::Content::Image {
            motion: None,
            caption: Some("a photo of a Zebra".into()),
            media: media(),
        };
        assert_eq!(
            photo.text_matching("zebra").as_deref(),
            Some("a photo of a Zebra")
        );
        // So is a file name, with no text of its own to show.
        let file = super::Content::Document {
            media: media(),
            file_name: "Zebra report.pdf".into(),
            caption: None,
            pages: None,
        };
        assert_eq!(
            file.text_matching("zebra").as_deref(),
            Some("Zebra report.pdf")
        );
    }

    #[test]
    fn only_a_channel_we_run_takes_posts() {
        let mut channel = super::Chat::new("1@newsletter".into(), "News".into());
        channel.kind = super::ChatKind::Broadcast;
        assert!(!channel.can_send(), "a follower reads only");
        channel.admin = true;
        assert!(channel.can_send(), "its owner or an admin posts");
        channel.left = true;
        assert!(!channel.can_send(), "not after leaving it");
    }

    #[test]
    fn a_left_chat_stops_offering_leave_even_without_members() {
        let me = "me@s.whatsapp.net";
        let mut chat = super::Chat::new("1-2@g.us".into(), "Rust".into());
        // An empty member list means the phone never told us who is in, which
        // is exactly when the old check kept offering Leave after a leave.
        assert!(chat.can_leave(&[me]));
        chat.left = true;
        assert!(!chat.can_leave(&[me]), "we already left");
        assert!(!chat.can_send(), "and we cannot post in it");
        // Being a member again clears it, so a rejoin is leaveable once more.
        chat.left = false;
        chat.participants = vec![me.into()];
        assert!(chat.can_leave(&[me]));
    }

    #[test]
    fn group_info_is_editable_when_open_or_by_admins() {
        let mut chat = super::Chat::new("1-2@g.us".into(), "Rust".into());
        assert!(!chat.can_edit_info(), "unknown until the metadata says");
        chat.info_locked = Some(false);
        assert!(chat.can_edit_info(), "an open group lets every member edit");
        chat.info_locked = Some(true);
        assert!(!chat.can_edit_info(), "a locked group is for admins");
        chat.admin = true;
        assert!(chat.can_edit_info(), "which we are");
        chat.left = true;
        assert!(!chat.can_edit_info(), "a group we left is not ours to edit");

        let mut direct = super::Chat::new("1@s.whatsapp.net".into(), "Ada".into());
        direct.info_locked = Some(false);
        direct.admin = true;
        assert!(!direct.can_edit_info(), "only groups have group info");
    }

    #[test]
    fn mentioning_everyone_is_open_to_small_groups_and_admins() {
        let mut chat = super::Chat::new("1-2@g.us".into(), "Rust".into());
        assert!(
            !chat.can_mention_everyone(),
            "an unknown member list offers nothing"
        );
        chat.participants = vec!["1@s.whatsapp.net".into()];
        assert!(chat.can_mention_everyone());
        chat.participants = (0..32).map(|n| format!("{n}@s.whatsapp.net")).collect();
        assert!(
            chat.can_mention_everyone(),
            "32 people still count as small"
        );
        chat.participants.push("32@s.whatsapp.net".into());
        assert!(!chat.can_mention_everyone(), "a larger group is for admins");
        chat.admin = true;
        assert!(chat.can_mention_everyone());
        chat.read_only = true;
        assert!(!chat.can_mention_everyone(), "a chat we cannot post in");
        chat.read_only = false;
        chat.left = true;
        assert!(!chat.can_mention_everyone());

        let mut direct = super::Chat::new("1@s.whatsapp.net".into(), "Ada".into());
        direct.participants = vec!["1@s.whatsapp.net".into()];
        direct.admin = true;
        assert!(!direct.can_mention_everyone());
    }

    #[test]
    fn looks_unread_covers_counts_and_the_empty_dot() {
        let mut chat = Chat::new("1@s.whatsapp.net".into(), "A".into());
        assert!(!chat.looks_unread());
        chat.marked_unread = true;
        assert!(chat.looks_unread());
        chat.marked_unread = false;
        chat.unread = 2;
        assert!(chat.looks_unread());
    }

    #[test]
    fn a_sticker_crop_stays_square_and_inside_the_picture() {
        let crop = StickerCrop::centered(800, 600);
        assert_eq!(
            crop,
            StickerCrop {
                x: 100,
                y: 0,
                side: 600
            }
        );
        // Dragging past an edge stops at it.
        assert_eq!(
            crop.moved(-500, 40, 800, 600),
            StickerCrop {
                x: 0,
                y: 0,
                side: 600
            }
        );
        // Shrinking keeps the center; growing past the picture stops at it.
        let small = crop.resized(200, 800, 600);
        assert_eq!(
            small,
            StickerCrop {
                x: 300,
                y: 200,
                side: 200
            }
        );
        assert_eq!(
            small.moved(1000, 1000, 800, 600),
            StickerCrop {
                x: 600,
                y: 400,
                side: 200
            }
        );
        assert_eq!(small.resized(5000, 800, 600).side, 600);
        assert_eq!(StickerCrop::centered(0, 0).side, 1);
    }

    use super::{CropEdge, PictureCrop, PictureEdit, PictureMark, PictureSource};

    #[test]
    fn marks_turn_with_the_picture_and_come_back_on_reset() {
        let mut edit = PictureEdit::new(0, PictureSource::File("a.png".into()), 400, 200);
        edit.marks = vec![
            PictureMark::Stroke {
                color: [255, 0, 0],
                width: 4.,
                points: vec![(10., 20.), (30., 40.)],
            },
            PictureMark::Text {
                text: "hi".into(),
                color: [255, 255, 255],
                size: 20.,
                at: (100., 50.),
                boxed: true,
            },
            PictureMark::Sticker {
                path: "s.webp".into(),
                side: 40.,
                at: (300., 150.),
            },
        ];
        let start = edit.marks.clone();
        // A quarter clockwise: the top-left corner goes to the top right.
        let turned = edit.clone().turned(true);
        assert_eq!(turned.displayed_size(), (200, 400));
        let PictureMark::Stroke { points, .. } = &turned.marks[0] else {
            panic!("a stroke");
        };
        assert_eq!(points[0], (180., 10.));
        let PictureMark::Text { at, .. } = &turned.marks[1] else {
            panic!("a text");
        };
        assert_eq!(*at, (150., 100.));
        let PictureMark::Sticker { at, .. } = &turned.marks[2] else {
            panic!("a sticker");
        };
        assert_eq!(*at, (50., 300.));
        // Turning back, or four times round, puts every mark where it was.
        assert_eq!(turned.clone().turned(false).marks, start);
        let round = (0..4).fold(edit.clone(), |edit, _| edit.turned(true));
        assert_eq!(round.marks, start);
        // Reset undoes the turn and the crop but keeps what was drawn.
        let reset = turned.turned(true).reset();
        assert_eq!((reset.turns, reset.marks), (0, start));
    }

    #[test]
    fn a_text_mark_is_picked_up_inside_its_box_and_moves() {
        let mark = PictureMark::Text {
            text: "ab".into(),
            color: [0, 0, 0],
            size: 10.,
            at: (50., 50.),
            boxed: false,
        };
        let (left, top, right, bottom) = mark.reach().expect("a box");
        assert!(left < 50. && right > 50. && top < 50. && bottom > 50.);
        assert_eq!(
            mark.moved(5., -5.),
            PictureMark::Text {
                text: "ab".into(),
                color: [0, 0, 0],
                size: 10.,
                at: (55., 45.),
                boxed: false,
            }
        );
        let sticker = PictureMark::Sticker {
            path: "s.webp".into(),
            side: 20.,
            at: (50., 50.),
        };
        assert_eq!(sticker.reach(), Some((40., 40., 60., 60.)));
        assert_eq!(sticker.moved(1., 2.).reach(), Some((41., 42., 61., 62.)));
        let stroke = PictureMark::Stroke {
            color: [0, 0, 0],
            width: 1.,
            points: vec![(1., 1.)],
        };
        assert_eq!(stroke.reach(), None);
    }

    #[test]
    fn a_business_day_says_whether_it_is_open_and_until_when() {
        let open = |day, from, until| BusinessDay {
            day,
            hours: DayHours::Open { from, until },
        };
        // Monday 08:00 to 12:00 and 13:00 to 17:30; Tuesday by appointment;
        // Wednesday all day; Friday from 20:00 past midnight to 02:00.
        let week = [
            open(0, 480, 720),
            open(0, 780, 1050),
            BusinessDay {
                day: 1,
                hours: DayHours::ByAppointment,
            },
            BusinessDay {
                day: 2,
                hours: DayHours::AllDay,
            },
            open(4, 1200, 120),
        ];
        assert_eq!(open_at(&week, 0, 420), OpenNow::OpensAt(480));
        assert_eq!(open_at(&week, 0, 600), OpenNow::OpenUntil(720));
        assert_eq!(open_at(&week, 0, 750), OpenNow::OpensAt(780));
        assert_eq!(open_at(&week, 0, 1100), OpenNow::ClosedToday);
        assert_eq!(open_at(&week, 1, 600), OpenNow::ByAppointment);
        assert_eq!(open_at(&week, 2, 10), OpenNow::AllDay);
        assert_eq!(open_at(&week, 3, 600), OpenNow::ClosedToday);
        assert_eq!(open_at(&week, 4, 1300), OpenNow::OpenUntil(120));
        let profile = BusinessProfile {
            hours: week.to_vec(),
            timezone: Some("UTC".into()),
            ..BusinessProfile::default()
        };
        // 2026-12-21 was a Monday; 10:00 UTC.
        let monday_ten = 1_797_847_200;
        assert_eq!(profile.open_now(monday_ten), Some(OpenNow::OpenUntil(720)));
        assert_eq!(BusinessProfile::default().open_now(monday_ten), None);
    }

    #[test]
    fn prices_are_written_from_thousandths() {
        use super::price;
        assert_eq!(price(15_000_000, Some("IDR")), "IDR 15,000");
        assert_eq!(price(1_990, Some("USD")), "USD 1.99");
        assert_eq!(price(1_999_999, Some("EUR")), "EUR 2,000.00");
        assert_eq!(price(-2_500, None), "-2.50");
        assert_eq!(price(123_456_789_000, Some(" ")), "123,456,789");
        assert_eq!(super::clock(9 * 60 + 5), "09:05");
    }

    #[test]
    fn a_box_takes_black_or_white_text_whichever_reads() {
        assert_eq!(super::contrast([255, 255, 255]), [0, 0, 0]);
        assert_eq!(super::contrast([251, 188, 4]), [0, 0, 0]);
        assert_eq!(super::contrast([0, 0, 0]), [255, 255, 255]);
        assert_eq!(super::contrast([66, 133, 244]), [255, 255, 255]);
    }

    #[test]
    fn a_crop_keeps_its_size_and_stays_inside_the_picture() {
        let full = PictureCrop::full(800, 600);
        assert_eq!((full.x, full.y, full.width, full.height), (0, 0, 800, 600));
        // A region larger than the picture shrinks to it and starts at the corner.
        let huge = PictureCrop {
            x: 900,
            y: 900,
            width: 4000,
            height: 4000,
        };
        assert_eq!(huge.clamped(800, 600), PictureCrop::full(800, 600));
        // A region hanging off an edge slides back, keeping its size.
        let off = PictureCrop {
            x: 700,
            y: 500,
            width: 400,
            height: 300,
        };
        assert_eq!(
            off.clamped(800, 600),
            PictureCrop {
                x: 400,
                y: 300,
                width: 400,
                height: 300
            }
        );
    }

    #[test]
    fn dragging_an_edge_moves_that_side_only() {
        let full = PictureCrop::full(800, 600);
        assert_eq!(
            full.drag(CropEdge::Left, 100, 0, 800, 600),
            PictureCrop {
                x: 100,
                y: 0,
                width: 700,
                height: 600
            }
        );
        assert_eq!(
            full.drag(CropEdge::TopLeft, 100, 50, 800, 600),
            PictureCrop {
                x: 100,
                y: 50,
                width: 700,
                height: 550
            }
        );
        // Dragging a side past the picture's edge stops at it.
        assert_eq!(full.drag(CropEdge::Left, -100, 0, 800, 600), full);
        // Dragging it past the far side leaves the smallest region.
        assert_eq!(
            full.drag(CropEdge::Left, 1000, 0, 800, 600),
            PictureCrop {
                x: 800 - CROP_MIN_SIDE,
                y: 0,
                width: CROP_MIN_SIDE,
                height: 600
            }
        );
        assert_eq!(
            full.drag(CropEdge::BottomRight, -1000, -1000, 800, 600),
            PictureCrop {
                x: 0,
                y: 0,
                width: CROP_MIN_SIDE,
                height: CROP_MIN_SIDE
            }
        );
    }

    #[test]
    fn dragging_inside_moves_the_region_without_resizing_it() {
        let crop = PictureCrop {
            x: 100,
            y: 100,
            width: 200,
            height: 200,
        };
        assert_eq!(
            crop.drag(CropEdge::Inside, 50, 25, 800, 600),
            PictureCrop {
                x: 150,
                y: 125,
                width: 200,
                height: 200
            }
        );
        assert_eq!(
            crop.drag(CropEdge::Inside, 1000, 1000, 800, 600),
            PictureCrop {
                x: 600,
                y: 400,
                width: 200,
                height: 200
            }
        );
        // A region filling the picture cannot go anywhere.
        assert_eq!(
            PictureCrop::full(800, 600).drag(CropEdge::Inside, 40, 40, 800, 600),
            PictureCrop::full(800, 600)
        );
    }

    #[test]
    fn turning_carries_the_selection_round_with_the_picture() {
        let crop = PictureCrop {
            x: 10,
            y: 5,
            width: 20,
            height: 10,
        };
        // Clockwise, the picture's former height becomes its width.
        let clockwise = crop.turned_clockwise(50);
        assert_eq!(
            clockwise,
            PictureCrop {
                x: 35,
                y: 10,
                width: 10,
                height: 20
            }
        );
        assert!(clockwise.x + clockwise.width <= 50);
        assert!(clockwise.y + clockwise.height <= 100);
        let counter = crop.turned_counter_clockwise(100);
        assert_eq!(
            counter,
            PictureCrop {
                x: 5,
                y: 70,
                width: 10,
                height: 20
            }
        );
        assert!(counter.x + counter.width <= 50);
        assert!(counter.y + counter.height <= 100);
        // Turning back the other way restores the region. The picture is
        // 50 across once it has been turned clockwise.
        assert_eq!(clockwise.turned_counter_clockwise(50), crop);
    }

    #[test]
    fn an_edit_turns_the_picture_underneath_the_crop() {
        let edit = PictureEdit::new(0, PictureSource::File(PathBuf::from("photo.jpg")), 800, 600);
        assert_eq!(edit.displayed_size(), (800, 600));
        let turned = edit.clone().turned(true);
        assert_eq!(turned.turns, 1);
        assert_eq!(turned.displayed_size(), (600, 800));
        assert_eq!(turned.crop, PictureCrop::full(600, 800));
        // Four quarter turns come back to where it started.
        let round = turned.clone().turned(true).turned(true).turned(true);
        assert_eq!(round.turns, 0);
        assert_eq!(round.displayed_size(), (800, 600));
        assert_eq!(round.crop, PictureCrop::full(800, 600));
        // Turning anticlockwise is the same as turning clockwise three times.
        let left = edit.clone().turned(false);
        assert_eq!(left.turns, 3);
        assert_eq!(left.displayed_size(), (600, 800));
    }

    #[test]
    fn resetting_puts_the_picture_back_the_way_it_started() {
        let edit = PictureEdit::new(0, PictureSource::File(PathBuf::from("photo.jpg")), 800, 600)
            .turned(true)
            .reset();
        assert_eq!(edit.turns, 0, "the turn goes back too");
        assert_eq!(edit.displayed_size(), (800, 600));
        assert_eq!(edit.crop, PictureCrop::full(800, 600));
    }

    use super::*;

    #[test]
    fn list_filters_survive_their_stored_form() {
        for chip in ChatFilter::EVERY {
            let key = ListFilter::key(chip, None);
            let read = key.as_deref().and_then(ListFilter::parse);
            match chip {
                ChatFilter::All => assert_eq!(read, None),
                _ => assert_eq!(read, Some(ListFilter::Chip(chip))),
            }
        }
        let key = ListFilter::key(ChatFilter::All, Some("label-7")).unwrap();
        assert_eq!(
            ListFilter::parse(&key),
            Some(ListFilter::Label("label-7".into()))
        );
        assert_eq!(ListFilter::parse("something-newer"), None);
        assert_eq!(ListFilter::parse("label:"), None);
    }

    #[test]
    fn call_filters_survive_their_stored_form() {
        for chip in CallFilter::EVERY {
            assert_eq!(CallFilter::parse(chip.key().as_deref()), chip);
        }
        assert_eq!(CallFilter::All.key(), None);
        assert_eq!(CallFilter::parse(Some("something-newer")), CallFilter::All);
    }

    #[test]
    fn message_receipts_sort_each_recipient_into_one_list() {
        let recipient = |id: &str, expected, delivered, read, played| Recipient {
            id: id.into(),
            expected,
            delivered_at: delivered,
            read_at: read,
            played_at: played,
        };
        let receipts = MessageReceipts {
            chat: "g@g.us".into(),
            message: "m".into(),
            recipients: vec![
                recipient("a", true, Some(10), Some(20), None),
                recipient("b", true, Some(11), Some(30), None),
                recipient("c", true, Some(12), None, None),
                recipient("d", true, None, None, None),
                recipient("e", true, Some(13), Some(14), Some(15)),
                // Joined after the send, or answered under an unsaved alias.
                recipient("f", false, Some(16), None, None),
            ],
        };
        let ids = |rows: Vec<&Recipient>| rows.iter().map(|row| row.id.clone()).collect::<Vec<_>>();
        assert!(receipts.audience_known());
        assert_eq!(ids(receipts.played()), ["e"]);
        assert_eq!(ids(receipts.read()), ["b", "a"]);
        assert_eq!(ids(receipts.delivered()), ["f", "c"]);
        assert_eq!(receipts.remaining(), 1);
        let unknown = MessageReceipts {
            recipients: vec![recipient("a", false, Some(1), None, None)],
            ..Default::default()
        };
        assert!(!unknown.audience_known());
        assert_eq!(unknown.remaining(), 0);
    }

    /// Checks that content rederivation retains each downloaded interactive image path.
    #[test]
    fn rederived_interactive_content_keeps_every_downloaded_image() {
        let image = |path: Option<&str>| Media {
            mime: "image/jpeg".into(),
            size: 1,
            width: None,
            height: None,
            album: None,
            path: path.map(PathBuf::from),
            state: MediaState::Idle,
        };
        let content = |main: Option<&str>, cards: [Option<&str>; 2]| Content::Interactive {
            text: String::new(),
            card: Some(Box::new(InteractiveCard {
                image: Some(image(main)),
                carousel: cards
                    .map(|path| InteractiveCard {
                        image: Some(image(path)),
                        ..Default::default()
                    })
                    .into(),
                ..Default::default()
            })),
        };
        let old = content(Some("/main.jpg"), [None, Some("/second.jpg")]);
        let mut new = content(None, [None, None]);
        new.keep_local_paths(&old);
        assert_eq!(new, old);

        let sticker = |path: Option<&str>, sound: Option<&str>| Content::Sticker {
            media: image(path),
            animated: false,
            audio: Some(Motion {
                path: sound.map(PathBuf::from),
                state: MediaState::Idle,
            }),
        };
        let old = sticker(Some("/sticker.webp"), Some("/sound.ogg"));
        let mut new = sticker(None, None);
        new.keep_local_paths(&old);
        assert_eq!(new, old);
        let mut cached = sticker(Some("/sticker.webp"), None);
        cached.forget_files_in(std::path::Path::new("/"));
        assert_eq!(cached, sticker(None, None));
    }

    #[test]
    fn polls_validate_trimmed_questions_and_distinct_bounded_answers() {
        let mut draft = PollDraft {
            question: " Lunch? ".into(),
            options: vec![" Pizza ".into(), "Pasta".into()],
            multiple: false,
        };
        let valid = draft.validated().unwrap();
        assert_eq!(valid.question, "Lunch?");
        assert_eq!(valid.options, ["Pizza", "Pasta"]);
        assert_eq!(valid.selectable(), 1);
        draft.options[1] = "Pizza".into();
        assert!(draft.validated().is_err());
        draft.options[1].clear();
        assert!(draft.validated().is_err());
        draft.options = (0..13).map(|i| format!("Answer {i}")).collect();
        assert!(draft.validated().is_err());
        draft.options.pop();
        draft.multiple = true;
        assert_eq!(draft.validated().unwrap().selectable(), 12);
        draft.question = "🍕".repeat(256);
        assert!(draft.validated().is_err());
    }

    /// Each reason a draft is refused is said in the interface's language as
    /// its own message, and is named again from the text the worker sends
    /// back. The expectations are the language's own lookups, so they hold
    /// once a catalog translates the reasons.
    #[test]
    fn poll_refusals_are_said_in_the_interface_language() {
        use crate::i18n::Locale;
        let draft = |question: &str, options: &[&str]| PollDraft {
            question: question.into(),
            options: options.iter().map(|option| option.to_string()).collect(),
            multiple: false,
        };
        for (draft, refusal, written) in [
            (
                draft("", &["Here", "There"]),
                PollRefusal::Question,
                "Enter a question of up to 255 characters.",
            ),
            (
                draft("Where?", &["Here"]),
                PollRefusal::Answers,
                "Add 2–12 answers, each with 1–100 characters.",
            ),
            (
                draft("Where?", &["", "There"]),
                PollRefusal::Answers,
                "Add 2–12 answers, each with 1–100 characters.",
            ),
            (
                draft("Where?", &["Here", "Here"]),
                PollRefusal::SameAnswers,
                "Each answer must be different.",
            ),
        ] {
            assert_eq!(draft.validated().unwrap_err(), refusal);
            // The worker sends the English text back.
            assert_eq!(refusal.to_string(), written);
            let said = crate::i18n::gettext(Locale::Spanish, written);
            assert_eq!(refusal.said(Locale::Spanish), said, "{refusal:?}");
            assert_eq!(
                PollRefusal::of_text(Locale::Spanish, written).as_deref(),
                Some(said.as_ref())
            );
        }
        assert_eq!(
            PollRefusal::of_text(Locale::Spanish, "WhatsApp's words"),
            None
        );
    }

    /// Builds synthetic attachment metadata for media-state and album regression tests.
    fn media() -> Media {
        Media {
            mime: "image/jpeg".into(),
            size: 1,
            width: None,
            height: None,
            album: None,
            path: None,
            state: MediaState::Idle,
        }
    }

    /// The album holds photos and playable clips: an image, and a video that
    /// is not a GIF, which plays inline as an animation instead. A file the
    /// sender attached is a document, not an album item, whatever its name.
    #[test]
    fn the_album_holds_photos_and_playable_clips() {
        use super::{Content, GalleryKind};
        let picture = Content::Image {
            caption: None,
            media: media(),
            motion: None,
        };
        assert_eq!(picture.gallery_kind(), Some(GalleryKind::Photo));
        let clip = |gif: bool| Content::Video {
            caption: None,
            media: media(),
            seconds: None,
            gif,
            note: false,
        };
        assert_eq!(clip(false).gallery_kind(), Some(GalleryKind::Video));
        assert_eq!(clip(true).gallery_kind(), None, "a GIF plays inline");
        let file = Content::Document {
            media: media(),
            file_name: "holiday.jpg".into(),
            caption: None,
            pages: None,
        };
        assert_eq!(file.gallery_kind(), None);
    }

    #[test]
    fn attachment_download_limit_includes_the_boundary() {
        let mut item = media();
        item.size = ATTACHMENT_DOWNLOAD_LIMIT;
        assert!(item.is_within_download_limit());
        item.size += 1;
        assert!(!item.is_within_download_limit());
    }

    #[test]
    fn kinds_come_from_the_server_part() {
        assert_eq!(ChatKind::from_id("1@s.whatsapp.net"), ChatKind::Direct);
        assert_eq!(ChatKind::from_id("1@lid"), ChatKind::Direct);
        assert_eq!(ChatKind::from_id("1-2@g.us"), ChatKind::Group);
        assert_eq!(ChatKind::from_id("1@newsletter"), ChatKind::Broadcast);
    }

    #[test]
    fn a_group_can_be_left_until_we_are_no_longer_a_member() {
        let me = "me@s.whatsapp.net";
        let mut chat = Chat::new("1-2@g.us".into(), "Rust".into());
        assert!(
            chat.can_leave(&[me]),
            "unknown membership still offers leave"
        );
        chat.participants = vec![me.into(), "other@s.whatsapp.net".into()];
        assert!(chat.can_leave(&[me]));
        chat.participants.retain(|id| id != me);
        assert!(!chat.can_leave(&[me]));
        // Before the worker knows our own pair, the list may name our privacy id.
        chat.participants.push("98765@lid".into());
        assert!(chat.can_leave(&[me, "98765@lid"]));
        assert!(!chat.can_leave(&[me]));
        assert!(!Chat::new("1@s.whatsapp.net".into(), "Ada".into()).can_leave(&[me]));
        assert!(!Chat::new("1@broadcast".into(), "List".into()).can_leave(&[me]));
    }

    #[test]
    fn a_channel_can_be_left_until_it_is_read_only() {
        let me = "me@s.whatsapp.net";
        let mut chat = Chat::new("1@newsletter".into(), "News".into());
        assert!(chat.is_channel());
        assert!(chat.can_leave(&[me]));
        chat.read_only = true;
        assert!(!chat.can_leave(&[me]));
    }

    #[test]
    fn a_broadcast_list_is_not_a_channel() {
        assert!(!Chat::new("1@broadcast".into(), "List".into()).is_channel());
        assert!(Chat::new("1@newsletter".into(), "News".into()).is_channel());
    }

    #[test]
    fn a_slash_word_offers_quick_replies_and_a_path_does_not() {
        assert_eq!(QuickReply::active_query("/ho", 3), Some((0, "ho")));
        assert_eq!(QuickReply::active_query("hi /", 4), Some((3, "")));
        assert_eq!(QuickReply::active_query("a/b", 3), None);
        assert_eq!(QuickReply::active_query("/ho there", 9), None);
        assert_eq!(QuickReply::active_query("plain", 5), None);
        let replies = [
            QuickReply {
                id: "1".into(),
                shortcut: "hours".into(),
                message: "9 to 5".into(),
            },
            QuickReply {
                id: "2".into(),
                shortcut: "Hi".into(),
                message: "Hello!".into(),
            },
            QuickReply {
                id: "3".into(),
                shortcut: "thanks".into(),
                message: "Thank you".into(),
            },
        ];
        let found: Vec<&str> = QuickReply::matching(&replies, "h")
            .into_iter()
            .map(|reply| reply.shortcut.as_str())
            .collect();
        assert_eq!(found, ["Hi", "hours"]);
        assert_eq!(QuickReply::clean_shortcut(" /hours "), "hours");
    }

    #[test]
    fn summaries_read_like_whatsapp() {
        assert_eq!(Content::text("hi\nthere").summary(), "hi");
        assert_eq!(
            Content::Image {
                motion: None,
                caption: Some("look".into()),
                media: media()
            }
            .summary(),
            "Photo: look"
        );
        assert_eq!(
            Content::Image {
                motion: None,
                caption: None,
                media: media()
            }
            .summary(),
            "Photo"
        );
        assert_eq!(
            Content::Audio {
                media: media(),
                seconds: Some(65),
                voice_note: true,
                waveform: Vec::new()
            }
            .summary(),
            "Voice message (1:05)"
        );
    }

    #[test]
    fn summaries_show_their_label_in_the_interface_language() {
        use crate::i18n::Locale;
        let photo = Content::Image {
            motion: None,
            caption: Some("look".into()),
            media: media(),
        };
        assert_eq!(photo.summary_in(Locale::Spanish), "Foto: look");
        assert_eq!(photo.summary_in(Locale::English), "Photo: look");
        let voice = Content::Audio {
            media: media(),
            seconds: Some(65),
            voice_note: true,
            waveform: Vec::new(),
        };
        assert_eq!(voice.summary_in(Locale::Spanish), "Mensaje de voz (1:05)");
        // The longest label wins: a video message is not a "Video".
        assert_eq!(
            localized_summary(Locale::Spanish, "Video message (0:12)"),
            "Videomensaje (0:12)"
        );
        // Only a whole label followed by its caption or length is one.
        assert_eq!(
            localized_summary(Locale::Spanish, "Photographs"),
            "Photographs"
        );
        // Text is the sender's words, even when it reads like a label.
        let text = Content::text("Location: home");
        assert_eq!(text.summary_in(Locale::Spanish), "Location: home");
        assert_eq!(text.full_summary_in(Locale::Spanish), "Location: home");
    }

    /// Each kind the worker files for a message this device could not open is
    /// asked for as its own message, so a catalog can say it, and a summary
    /// says the kind with its label. A word a later build files is shown as
    /// it is.
    #[test]
    fn unsupported_kinds_are_asked_for_in_the_interface_language() {
        use crate::i18n::Locale;
        for what in [
            "group invite",
            "event",
            "product",
            "payment",
            "call",
            "message",
        ] {
            assert_eq!(
                unsupported_kind(Locale::Spanish, what),
                crate::i18n::pgettext(Locale::Spanish, "unsupported message", what),
                "{what}"
            );
        }
        for sentence in [
            "Waiting for this message. Open WhatsApp on your phone",
            "edited message",
        ] {
            assert_eq!(
                unsupported_kind(Locale::Spanish, sentence),
                crate::i18n::gettext(Locale::Spanish, sentence),
                "{sentence}"
            );
        }
        let later = "a later build's word";
        assert_eq!(unsupported_kind(Locale::Spanish, later), later);
        let placeholder = Content::Unsupported {
            what: "group invite".into(),
        };
        let said = format!(
            "{} ({})",
            crate::i18n::gettext(Locale::Spanish, "Unsupported message"),
            unsupported_kind(Locale::Spanish, "group invite")
        );
        assert_eq!(placeholder.summary_in(Locale::Spanish), said);
    }

    /// A stored preview or quote of an unsupported message says the kind in
    /// the interface's language too, as the message does; a kind of a later
    /// build and a text that only reads like the label stay as they are.
    #[test]
    fn a_stored_unsupported_summary_says_its_kind_in_the_interface_language() {
        use crate::i18n::Locale;
        let label = crate::i18n::gettext(Locale::Spanish, "Unsupported message");
        assert_eq!(
            localized_summary(Locale::Spanish, "Unsupported message (group invite)"),
            format!(
                "{label} ({})",
                unsupported_kind(Locale::Spanish, "group invite")
            )
        );
        assert_eq!(
            localized_summary(
                Locale::Spanish,
                "Unsupported message (Waiting for this message. Open WhatsApp on your phone)"
            ),
            format!(
                "{label} ({})",
                unsupported_kind(
                    Locale::Spanish,
                    "Waiting for this message. Open WhatsApp on your phone"
                )
            )
        );
        assert_eq!(
            localized_summary(
                Locale::Spanish,
                "Unsupported message (a later build's word)"
            ),
            format!("{label} (a later build's word)")
        );
        assert_eq!(
            localized_summary(Locale::Spanish, "Unsupported message"),
            label
        );
        // A text message that reads like the label is the sender's words.
        let words = LastMessage {
            from_me: false,
            sender: "1@s.whatsapp.net".into(),
            sender_name: None,
            summary: "Unsupported message: please call".into(),
            full: "Unsupported message: please call".into(),
            labelled: false,
            status: Delivery::Sent,
        };
        assert_eq!(
            words.full_in(Locale::Spanish),
            "Unsupported message: please call"
        );
    }

    #[test]
    fn stored_summaries_translate_only_their_labels() {
        use crate::i18n::Locale;
        let quote = |labelled| Quoted {
            chat: None,
            id: "quoted".into(),
            sender: "ada@s.whatsapp.net".into(),
            sender_name: None,
            summary: "Photo: look".into(),
            labelled,
            mentions: Vec::new(),
        };
        assert_eq!(quote(Some(true)).summary_in(Locale::Spanish), "Foto: look");
        assert_eq!(
            quote(Some(false)).summary_in(Locale::Spanish),
            "Photo: look"
        );
        // A quote archived before `labelled` was kept still translates.
        assert_eq!(quote(None).summary_in(Locale::Spanish), "Foto: look");
        let last = |labelled| LastMessage {
            from_me: false,
            sender: String::new(),
            sender_name: None,
            summary: "Photo: look".into(),
            full: "Photo: look\nagain".into(),
            labelled,
            status: Delivery::Read,
        };
        assert_eq!(last(true).full_in(Locale::Spanish), "Foto: look\nagain");
        assert_eq!(last(false).full_in(Locale::Spanish), "Photo: look\nagain");
    }

    /// Every label has its own literal `gettext` call, so xgettext extracts
    /// it and a translation reaches the screen.
    #[test]
    fn every_summary_label_is_translated() {
        use crate::i18n::Locale;
        // Russian spells every label but GIF in its own script.
        for label in SUMMARY_LABELS.into_iter().filter(|label| *label != "GIF") {
            assert_ne!(summary_label(Locale::Russian, label), label);
        }
    }

    #[test]
    fn full_summaries_keep_every_line_behind_the_summary_label() {
        assert_eq!(Content::text("hi\nthere").full_summary(), "hi\nthere");
        assert_eq!(
            Content::Image {
                motion: None,
                caption: Some("look\nat this".into()),
                media: media()
            }
            .full_summary(),
            "Photo: look\nat this"
        );
        let voice = Content::Audio {
            media: media(),
            seconds: Some(65),
            voice_note: true,
            waveform: Vec::new(),
        };
        assert_eq!(voice.full_summary(), voice.summary());
    }

    #[test]
    fn phones_only_come_from_phone_ids() {
        assert_eq!(
            phone_of("393331234567@s.whatsapp.net"),
            Some("393331234567")
        );
        assert_eq!(phone_of("12345@lid"), None);
        assert_eq!(phone_of("1-2@g.us"), None);
    }

    #[test]
    fn labels_mark_names_people_chose_themselves() {
        let saved = Contact {
            id: "1".into(),
            full_name: Some("Ada".into()),
            first_name: None,
            push_name: Some("ada l".into()),
            saved: true,
        };
        assert_eq!(saved.label().as_deref(), Some("Ada"));
        let stranger = Contact {
            id: "2".into(),
            full_name: None,
            first_name: None,
            push_name: Some("Bob".into()),
            saved: false,
        };
        assert_eq!(stranger.label().as_deref(), Some("~Bob"));
        assert_eq!(Contact::default().label(), None);
    }

    #[test]
    fn old_text_content_still_parses() {
        let old: Content = serde_json::from_str(r#"{"kind":"text","text":"hi"}"#).expect("parses");
        assert_eq!(old, Content::text("hi"));
    }

    #[test]
    fn content_survives_json() {
        let content = Content::Document {
            media: media(),
            file_name: "a.pdf".into(),
            caption: None,
            pages: Some(3),
        };
        let json = serde_json::to_string(&content).expect("serializes");
        let back: Content = serde_json::from_str(&json).expect("parses");
        assert_eq!(back, content);
    }

    #[test]
    fn live_location_content_survives_json() {
        let content = Content::LiveLocation {
            latitude: 51.5,
            longitude: -0.12,
            accuracy_m: Some(10),
            speed_mps: Some(1.1),
            heading_deg: Some(45),
            sequence: 7,
            ended: true,
            updated: 1_700_000_000,
            newer_on_phone: true,
        };
        let json = serde_json::to_string(&content).expect("serializes");
        let back: Content = serde_json::from_str(&json).expect("parses");
        assert_eq!(back, content);
        // Optional fields default when absent, so a sparse payload still parses.
        let sparse: Content =
            serde_json::from_str(r#"{"kind":"livelocation","latitude":1.0,"longitude":2.0}"#)
                .expect("parses sparse");
        assert_eq!(
            sparse,
            Content::LiveLocation {
                latitude: 1.0,
                longitude: 2.0,
                accuracy_m: None,
                speed_mps: None,
                heading_deg: None,
                sequence: 0,
                ended: false,
                updated: 0,
                newer_on_phone: false,
            }
        );
    }

    #[test]
    fn live_location_is_over_when_ended_or_older_than_the_longest_share() {
        let live = |ended| Content::LiveLocation {
            latitude: 0.0,
            longitude: 0.0,
            accuracy_m: None,
            speed_mps: None,
            heading_deg: None,
            sequence: 1,
            ended,
            updated: 0,
            newer_on_phone: false,
        };
        assert!(!live(false).live_location_over(1_000, 1_000 + LIVE_LOCATION_LIMIT));
        assert!(live(false).live_location_over(1_000, 1_001 + LIVE_LOCATION_LIMIT));
        assert!(live(true).live_location_over(1_000, 1_000));
        assert!(!Content::text("hi").live_location_over(0, i64::MAX));
    }

    fn row(id: &str, timestamp: i64, content: Content) -> Message {
        Message {
            id: id.into(),
            chat: "1@s.whatsapp.net".into(),
            sender: "1@s.whatsapp.net".into(),
            sender_name: None,
            from_me: false,
            timestamp,
            content,
            status: Delivery::None,
            delivered_at: None,
            read_at: None,
            quoted: None,
            reactions: Vec::new(),
            history_order: None,
            edited: false,
            mentions: Vec::new(),
            forwarded: false,
            thumbnail: None,
        }
    }

    #[test]
    fn chat_media_files_pictures_documents_and_links_newest_first() {
        let video = |seconds| Content::Video {
            caption: None,
            media: media(),
            seconds,
            gif: false,
            note: false,
        };
        let document = |name: &str| Content::Document {
            media: media(),
            file_name: name.into(),
            caption: None,
            pages: None,
        };
        let rows = vec![
            row(
                "old-photo",
                10,
                Content::Image {
                    motion: None,
                    caption: None,
                    media: media(),
                },
            ),
            row(
                "sticker",
                11,
                Content::Sticker {
                    media: media(),
                    animated: false,
                    audio: None,
                },
            ),
            row(
                "voice",
                12,
                Content::Audio {
                    media: media(),
                    seconds: None,
                    voice_note: true,
                    waveform: Vec::new(),
                },
            ),
            row("deleted", 13, Content::Revoked),
            row(
                "view-once",
                14,
                Content::PhoneOnly {
                    view_once: true,
                    live_location: false,
                    once: None,
                },
            ),
            row("plain", 15, Content::text("no link here")),
            row("notes", 16, document("Notes.pdf")),
            row(
                "bare",
                17,
                Content::text("read engine.rocks and https://a.b/c"),
            ),
            row("clip", 18, video(Some(5))),
            row(
                "preview",
                19,
                Content::Text {
                    // Typed without the scheme, previewed with it: one link.
                    text: "see spotifast.rocks".into(),
                    preview: Some(LinkPreview {
                        url: "https://spotifast.rocks/".into(),
                        title: Some("Spotifast".into()),
                        description: None,
                    }),
                },
            ),
            row(
                "new-photo",
                20,
                Content::Image {
                    motion: None,
                    caption: None,
                    media: media(),
                },
            ),
        ];
        let listed = ChatMedia::collect("1@s.whatsapp.net".into(), rows, 10);
        let ids = |rows: &[Message]| rows.iter().map(|row| row.id.clone()).collect::<Vec<_>>();
        assert_eq!(ids(&listed.media), ["new-photo", "clip", "old-photo"]);
        assert_eq!(ids(&listed.docs), ["notes"]);
        assert_eq!(
            listed
                .links
                .iter()
                .map(|link| (
                    link.message.as_str(),
                    link.url.as_str(),
                    link.title.as_deref()
                ))
                .collect::<Vec<_>>(),
            [
                ("preview", "https://spotifast.rocks/", Some("Spotifast")),
                ("bare", "https://engine.rocks/", None),
                ("bare", "https://a.b/c", None),
            ]
        );
        assert!(!listed.media_truncated && !listed.docs_truncated && !listed.links_truncated);
        // Each list is cut at the limit, and the panel is told.
        let rows = (0..4)
            .map(|index| {
                row(
                    &format!("photo-{index}"),
                    index,
                    Content::Image {
                        motion: None,
                        caption: None,
                        media: media(),
                    },
                )
            })
            .collect();
        let cut = ChatMedia::collect("1@s.whatsapp.net".into(), rows, 3);
        assert_eq!(ids(&cut.media), ["photo-3", "photo-2", "photo-1"]);
        assert!(cut.media_truncated, "the pictures were cut");
        assert!(
            !cut.docs_truncated && !cut.links_truncated,
            "the others were not"
        );
    }

    #[test]
    fn links_are_capped_per_address_and_each_list_reports_its_own_cut() {
        let rows = (0..300)
            .map(|index| {
                row(
                    &format!("linked-{index}"),
                    index,
                    Content::text(format!("https://a.b/{index} and https://c.d/{index}")),
                )
            })
            .collect();
        let listed = ChatMedia::collect("1@s.whatsapp.net".into(), rows, MEDIA_LIST_LIMIT);
        assert_eq!(listed.links.len(), MEDIA_LIST_LIMIT, "cut to what is shown");
        assert!(listed.links_truncated, "600 addresses do not fit");
        assert!(!listed.media_truncated && !listed.docs_truncated);
    }
}
