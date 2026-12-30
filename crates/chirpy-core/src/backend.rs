//! Channel bridge between the UI and asynchronous runtime.
//!
//! A dedicated tokio runtime owns the WhatsApp connection, archive, and media
//! work. Commands and events cross channels, and events wake the UI.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use tokio::sync::mpsc;

use crate::model::{
    Chat, ChatActivity, ChatId, Contact, Content, Gif, GifError, GifPage, Message, PollDraft,
    StatusUpdate, StickerPack, StorageStats,
};
use crate::paths::AccountDirs;

pub mod picture_edit;

// Re-exported so the picker can detect pasted Signal pack links.
mod read_sync;
pub mod sticker_import;
mod sticker_maker;
pub mod sticker_store;
mod worker;
pub use worker::{PINNED_CHATS, PLUS_PINNED_CHATS, archive_key_lost, host_owned_presence};

/// Result of a deletion request, without protocol errors crossing the bridge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MessageRemovalOutcome {
    /// WhatsApp accepted the removal.
    Accepted,
    /// The library cannot establish whether the write was accepted.
    Uncertain,
}

/// Phone-link state.
#[derive(Clone, Debug, PartialEq)]
pub enum LinkStatus {
    /// The backend is starting and has not tried to connect yet.
    Starting,
    /// Waiting for QR scanning or pairing-code acceptance.
    Unlinked {
        /// The QR code payload to scan, once available.
        qr: Option<String>,
        /// The pairing code to enter on the phone, once available.
        pair_code: Option<String>,
        /// The phone number the pairing code was requested for.
        pairing_phone: Option<String>,
    },
    /// A connection to WhatsApp is being opened.
    Connecting,
    /// The device is linked and connected.
    Connected,
    /// Connection dropped and automatic reconnection is active.
    Disconnected {
        /// Why the connection dropped.
        reason: String,
    },
    /// Device unlinked by the phone.
    LoggedOut,
    /// Linking or connecting failed, with a description of why.
    Failed(String),
}

impl LinkStatus {
    /// Whether the link is established.
    pub fn is_connected(&self) -> bool {
        matches!(self, Self::Connected)
    }

    /// Stable, non-sensitive description suitable for the desktop log.
    pub fn log_label(&self) -> &'static str {
        match self {
            Self::Starting => "starting",
            Self::Unlinked { .. } => "unlinked",
            Self::Connecting => "connecting",
            Self::Connected => "connected",
            Self::Disconnected { .. } => "disconnected",
            Self::LoggedOut => "logged out",
            Self::Failed(_) => "failed",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::LinkStatus;

    /// Quitting stops waiting for a runtime still busy at the deadline,
    /// and waits for one that ends in time.
    #[test]
    fn quitting_waits_for_the_runtime_only_until_the_deadline() {
        use std::time::{Duration, Instant};
        let (release, held) = std::sync::mpsc::channel::<()>();
        let (mut busy, _) = super::Backend::detached();
        busy.thread = Some(std::thread::spawn(move || {
            let _ = held.recv();
        }));
        assert!(!busy.wait_for_shutdown(Instant::now() + Duration::from_millis(50)));
        release.send(()).unwrap();

        let (mut done, _) = super::Backend::detached();
        done.thread = Some(std::thread::spawn(|| {}));
        assert!(done.wait_for_shutdown(Instant::now() + Duration::from_secs(60)));
        let (mut never_started, _) = super::Backend::detached();
        assert!(never_started.wait_for_shutdown(Instant::now()));
    }

    #[test]
    fn backend_waits_for_window_acknowledgement_before_touching_storage() {
        let directory = tempfile::tempdir().unwrap();
        let dirs = crate::paths::AppDirs::under(directory.path());
        let mut backend = super::Backend::spawn(
            dirs.as_account(),
            crate::i18n::Locale::default(),
            super::Waker::default(),
            Default::default(),
        );
        assert!(!dirs.session_db().exists());
        assert!(!dirs.archive_db().exists());
        // Closing before a first frame must cancel startup without connecting
        // or hanging while joining the waiting worker.
        backend.shutdown();
        assert!(!dirs.session_db().exists());
        assert!(!dirs.archive_db().exists());
    }

    #[test]
    fn link_logs_redact_pairing_credentials() {
        let qr = "qr-payload-that-links-an-account";
        let code = "12345678";
        let phone = "573001234567";
        let status = LinkStatus::Unlinked {
            qr: Some(qr.into()),
            pair_code: Some(code.into()),
            pairing_phone: Some(phone.into()),
        };

        // The previous Debug formatting leaked every field into chirpy.log.
        let previous = format!("link: {status:?}");
        assert!(previous.contains(qr));
        assert!(previous.contains(code));
        assert!(previous.contains(phone));

        let current = format!("link: {}", status.log_label());
        assert_eq!(current, "link: unlinked");
        assert!(!current.contains(qr));
        assert!(!current.contains(code));
        assert!(!current.contains(phone));
    }
}

/// Oldest loaded message timestamp and id used as a page boundary.
pub type PageKey = (i64, String);

#[derive(Clone, Debug)]
/// The poll as WhatsApp created it, kept so votes can be decrypted later.
pub struct CreatedPoll {
    /// The poll message's id.
    pub id: String,
    /// The poll's encryption secret.
    pub secret: Vec<u8>,
    /// The id of the poll's creator.
    pub creator: String,
    /// The ids of the people the poll was sent to.
    pub recipients: Vec<String>,
}

/// An attachment's place in its chat's line of sends.
#[derive(Debug)]
pub struct SendTurn {
    /// Resolved once the attachment has gone out or failed, so the next one
    /// may follow it.
    pub done: tokio::sync::oneshot::Sender<()>,
    /// The linked session it was staged in: after a sign-out it is dropped,
    /// never archived or sent from the account linked next.
    pub generation: u64,
    /// Settles this attachment's send against the reader's cancel.
    pub gate: crate::model::UploadGate,
}

#[derive(Debug)]
/// A request from the interface to the runtime, or an internal message the worker sends itself.
pub enum Command {
    /// Asks WhatsApp for the account's blocklist, answered by [`Event::Blocklist`].
    FetchBlocklist,
    /// Blocks or unblocks `chat` on WhatsApp.
    SetBlocked {
        /// The chat concerned.
        chat: ChatId,
        /// Whether the chat is blocked.
        blocked: bool,
    },
    /// Internal replies from the library, bound to the requesting session.
    BlocklistFetched {
        /// Orders attempts, so a late answer cannot override a newer one.
        generation: u64,
        /// The outcome: the value, or a description of the failure.
        result: Result<Vec<ChatId>, ()>,
    },
    /// Internal: WhatsApp's answer to a block or unblock request.
    BlockedSet {
        /// Orders attempts, so a late answer cannot override a newer one.
        generation: u64,
        /// The chat concerned.
        chat: ChatId,
        /// Whether the chat is blocked.
        blocked: bool,
        /// The outcome: the value, or a description of the failure.
        result: Result<(), ()>,
    },
    /// Asks for a poll's latest votes to be recovered from the phone's history.
    RefreshPoll {
        /// The chat concerned.
        chat: ChatId,
        /// The id of the message concerned.
        message: String,
    },
    /// Internal: the phone-history request for a poll's votes could not be sent.
    PollHistoryFailed {
        /// The chat concerned.
        chat: ChatId,
        /// The id of the message concerned.
        message: String,
        /// When the request was made.
        requested: std::time::Instant,
    },
    /// Sends a new poll built from `draft` to `chat`.
    CreatePoll {
        /// The chat concerned.
        chat: ChatId,
        /// The poll as the reader composed it.
        draft: PollDraft,
    },
    /// Internal: the result of sending a new poll.
    PollCreated {
        /// The chat concerned.
        chat: ChatId,
        /// The poll as the reader composed it.
        draft: PollDraft,
        /// The outcome: the value, or a description of the failure.
        result: Result<CreatedPoll, String>,
    },
    /// Casts the vote for the given option indices on a poll, or withdraws it when empty.
    VotePoll {
        /// The chat concerned.
        chat: ChatId,
        /// The id of the message concerned.
        message: String,
        /// The selected option indices.
        choices: Vec<usize>,
    },
    /// Internal: the result of sending a poll vote.
    PollVoted {
        /// The chat concerned.
        chat: ChatId,
        /// The id of the message concerned.
        message: String,
        /// The selected option indices.
        choices: Vec<usize>,
        /// When it happened, as a Unix timestamp.
        at: i64,
        /// The outcome: the value, or a description of the failure.
        result: Result<String, String>,
    },
    /// Internal: a poll vote was decrypted, or could not be.
    PollDecoded {
        /// The decrypted vote.
        vote: crate::archive::PollVote,
        /// The selected option indices.
        choices: Option<Vec<usize>>,
    },
    /// Sends a text message to `chat`.
    SendText {
        /// The chat concerned.
        chat: ChatId,
        /// The text.
        text: String,
        /// The message being replied to, if any.
        quoting: Option<crate::model::ReplyTarget>,
        /// The ids of the people mentioned.
        mentions: Vec<String>,
        /// A preview built here for the first link in `text`.
        preview: Option<crate::model::ComposedPreview>,
    },
    /// Reads the page behind a link in the composer; answered by
    /// [`Event::LinkPreview`]. A newer request replaces an unfinished one.
    FetchLinkPreview {
        /// The link's address.
        url: String,
    },
    /// Sends a location to `chat`.
    SendLocation {
        /// The chat concerned.
        chat: ChatId,
        /// The latitude in degrees.
        latitude: f64,
        /// The longitude in degrees.
        longitude: f64,
        /// The message being replied to, if any.
        quoting: Option<crate::model::ReplyTarget>,
    },
    /// Answers a quick-reply button or list choice on an interactive message.
    ReplyInteractive {
        /// The chat concerned.
        chat: ChatId,
        /// The id of the message concerned.
        message: String,
        /// The index of the visible button.
        button: usize,
        /// The index of the visible list choice, if any.
        choice: Option<usize>,
    },
    /// Forwards archived messages to each chat in `to_chats`, oldest first.
    /// The whole batch is refused when it names more chats than
    /// [`forward_limit`](crate::model::forward_limit) allows for these messages.
    Forward {
        /// The chat the messages come from.
        from_chat: ChatId,
        /// The ids of the messages to forward.
        messages: Vec<String>,
        /// The chats to forward to.
        to_chats: Vec<ChatId>,
    },
    /// Asks how many chats these messages may be forwarded to at once,
    /// answered with [`Event::ForwardLimit`].
    ForwardLimit {
        /// The chat the messages come from.
        from_chat: ChatId,
        /// The ids of the messages concerned.
        messages: Vec<String>,
    },
    /// Updates our typing state in a chat.
    Composing {
        /// The chat concerned.
        chat: ChatId,
        /// Whether we are typing.
        composing: bool,
    },
    /// Sets whether chat exports are currently permitted.
    SetChatExportAllowed(bool),
    /// Starts exporting a chat to a file chosen by the reader.
    ExportChat {
        /// Identifies the request, so a late answer can be told apart.
        request: u64,
        /// The chat concerned.
        chat: ChatId,
        /// Whether attachments are included.
        include_media: bool,
    },
    /// Cancels the chat export in progress, if any.
    CancelChatExport,
    /// Internal: the destination the reader picked for a chat export.
    ChatExportTarget {
        /// Identifies the request, so a late answer can be told apart.
        request: u64,
        /// Whether attachments are included.
        include_media: bool,
        /// The file the reader picked, or `None` when they cancelled.
        target: Option<PathBuf>,
    },
    /// Internal: how much of a chat export has been written.
    ChatExportProgress {
        /// Identifies the request, so a late answer can be told apart.
        request: u64,
        /// How many items were exported.
        counts: crate::archive::chat_export::Counts,
    },
    /// Internal: a chat export finished, failed or was cancelled.
    ChatExportFinished {
        /// Identifies the request, so a late answer can be told apart.
        request: u64,
        /// The outcome: the value, or a description of the failure.
        result: Result<Option<(PathBuf, crate::archive::chat_export::Counts)>, String>,
    },
    /// Stores the open chat's unsent text, so it survives a restart.
    SaveDraft {
        /// The chat concerned.
        chat: ChatId,
        /// The text.
        text: String,
    },
    /// Marks a visible chat read and optionally sends receipts.
    MarkRead {
        /// The chat concerned.
        chat: ChatId,
        /// Whether to send receipts to WhatsApp.
        receipts: bool,
    },
    /// Marks a chat with nothing pending as unread, here and on the phone.
    MarkUnread(ChatId),
    /// Follows one of our group messages' receipts while "Message info" is
    /// open, or stops following with `None`.
    WatchReceipts(Option<(ChatId, String)>),
    /// Result of a private read-state update to the other linked devices.
    ReadSyncFinished {
        /// The chat concerned.
        chat: ChatId,
        /// Unix timestamp the change applies up to.
        through: i64,
        /// Whether it succeeded.
        success: bool,
    },
    /// Result of an unread mark sent to the other linked devices, keyed by
    /// when the mark was made.
    UnreadSyncFinished {
        /// The chat concerned.
        chat: ChatId,
        /// When the unread mark was made.
        marked_at: i64,
        /// Whether it succeeded.
        success: bool,
    },
    /// Loads archived chat messages before an optional boundary.
    LoadChat {
        /// The chat concerned.
        chat: ChatId,
        /// Only messages before this boundary are loaded.
        before: Option<PageKey>,
    },
    /// Asks for one chat's active pins, for the line under its header.
    LoadPins(ChatId),
    /// Requests messages before the archive's earliest message. `explicit`
    /// marks a request the reader made by scrolling to the top: only those
    /// report a phone that did not answer, since automatic requests (short
    /// or empty chats) are often legitimately left unanswered.
    FetchOlder {
        /// The chat concerned.
        chat: ChatId,
        /// Whether the reader scrolled to the top to ask for it.
        explicit: bool,
    },
    /// Requests phone history immediately before an archived message to repair
    /// gaps or ordering inside an already loaded conversation.
    ReloadHistory {
        /// The chat concerned.
        chat: ChatId,
        /// The id of the message concerned.
        message: String,
    },
    /// Whether the background may fetch older history, and the chat the reader
    /// has open, so it is asked for its older messages first.
    SetHistoryPrefetch {
        /// Whether background prefetching is on.
        on: bool,
        /// The chat the reader has open, if any.
        focused: Option<ChatId>,
    },
    /// A page of the chat's photos and playable videos, answered by
    /// `Event::ChatMedia`. `None` asks for the newest page; `around` centres it
    /// on one message, so a viewer opened on a photo older than the newest
    /// page still has an album to step through. Any view that lists a chat's
    /// photos and clips (the viewer's album, a chat's media panel) asks this
    /// way and tells its answer apart by `chat` and `around`.
    LoadChatMedia {
        /// The chat concerned.
        chat: ChatId,
        /// The message the page is centred on, or `None` for the newest page.
        around: Option<String>,
    },
    /// Downloads a message's attachment.
    Download {
        /// Asked for by the reader: no size limit, a deadline that grows
        /// with the file.
        manual: bool,
        /// The carousel card the attachment belongs to, or `None` for the message itself.
        card: Option<usize>,
        /// The chat concerned.
        chat: ChatId,
        /// The id of the message concerned.
        message: String,
    },
    /// Downloads a motion photo's clip.
    DownloadMotion {
        /// The chat concerned.
        chat: ChatId,
        /// The id of the message concerned.
        message: String,
    },
    /// Fetches the larger picture of a link's preview, which WhatsApp keeps
    /// on its servers beside the small one inside the message. Answered by
    /// [`Event::LinkPicture`], from the cache when it is already there.
    DownloadLinkPicture {
        /// The chat concerned.
        chat: ChatId,
        /// The id of the message concerned.
        message: String,
    },
    /// Requests a profile picture; `full` selects the info-dialog size.
    /// `force` asks WhatsApp even when the cached copy is still fresh.
    FetchAvatar {
        /// The contact or chat whose picture is wanted.
        id: String,
        /// Whether this is the full-size picture rather than the small one.
        full: bool,
        /// Asks WhatsApp even when the cached copy is fresh.
        force: bool,
    },
    /// Loads archived messages from `id` through the current page.
    LoadUntil {
        /// The chat concerned.
        chat: ChatId,
        /// The message to load back to.
        id: String,
        /// Only messages before this boundary are loaded.
        before: PageKey,
    },
    /// Searches visible archived message text.
    SearchMessages {
        /// The search text.
        query: String,
    },
    /// Searches one chat, optionally inside a Unix-second day range.
    SearchChatMessages {
        /// The chat concerned.
        chat: ChatId,
        /// The search text.
        query: String,
        /// The start of the range, as a Unix timestamp, if any.
        from: Option<i64>,
        /// The end of the range, as a Unix timestamp, if any.
        until: Option<i64>,
    },
    /// Stars or unstars one archived message.
    SetStar {
        /// The chat concerned.
        chat: ChatId,
        /// The id of the message concerned.
        message: String,
        /// Whether the message is starred.
        starred: bool,
    },
    /// Asks for the starred messages.
    LoadStarred,
    /// Result of a star or unstar request.
    Starred {
        /// The chat concerned.
        chat: ChatId,
        /// The id of the message concerned.
        message: String,
        /// Whether the message is starred.
        starred: bool,
        /// Which attempt this answer belongs to. A later click or a phone
        /// update wins, and this answer is ignored.
        generation: u64,
        /// The account that asked. A request that outlives its account must
        /// not write the next one, whose generations start over.
        session: u64,
        /// The outcome: the value, or a description of the failure.
        result: Result<(), String>,
    },
    /// Lists one chat's pictures, videos, documents and links for the info
    /// panel. `request` comes back with the answer, so a late answer to an
    /// earlier request is told apart from the one being waited for.
    ListChatShared {
        /// The chat concerned.
        chat: ChatId,
        /// Identifies the request, so a late answer can be told apart.
        request: u64,
    },
    /// Creates an archive chat before its first message is sent.
    EnsureChat {
        /// The chat concerned.
        chat: ChatId,
        /// The chat's name.
        name: String,
    },
    /// Internal: the id a phone-history request went out under, which the
    /// phone's answer names. `serial` is the worker's number for the request.
    OlderSent {
        /// The chat concerned.
        chat: ChatId,
        /// The worker's number for the request.
        serial: u64,
        /// Identifies the request, so a late answer can be told apart.
        request: String,
    },
    /// Internal result for a failed phone-history request.
    OlderFailed {
        /// The chat concerned.
        chat: ChatId,
        /// The worker's number for the request.
        serial: u64,
        /// A description of the failure.
        error: String,
    },
    /// Internal group-metadata failure.
    GroupInfoFailed {
        /// The chat concerned.
        chat: ChatId,
        /// The metadata request operation this answer belongs to.
        request_generation: u64,
        /// Whether the server refusal is permanent.
        permanent: bool,
    },
    /// Edits the text of one of our sent messages.
    EditText {
        /// The chat concerned.
        chat: ChatId,
        /// The message id.
        id: String,
        /// The text.
        text: String,
        /// The ids of the people mentioned.
        mentions: Vec<String>,
    },
    /// Internal: the id an edit sent from here went out under.
    EditSent {
        /// The chat concerned.
        chat: ChatId,
        /// The message id.
        id: String,
        /// The id the edit went out under.
        edit: String,
        /// The linked session this belongs to, so a stale completion is dropped.
        session: u64,
    },
    /// Internal: WhatsApp's answer to an edit sent from here. The archive
    /// takes the new text only once WhatsApp accepts it.
    EditSettled {
        /// The chat concerned.
        chat: ChatId,
        /// The message id.
        id: String,
        /// Orders edits sent from here, so a late answer to an older one
        /// cannot replace a newer one.
        generation: u64,
        /// The new content and mentions once WhatsApp accepts the edit, or why it did not.
        accepted: Result<(crate::model::Content, Vec<crate::model::MentionRef>), String>,
    },
    /// Deletes one of our sent messages for everyone in the chat.
    Revoke {
        /// The chat concerned.
        chat: ChatId,
        /// The message id.
        id: String,
    },
    /// Internal: WhatsApp accepted our revoke of `id`, so its cached `files`
    /// and original protobuf may go.
    RevokeAccepted {
        /// The chat concerned.
        chat: ChatId,
        /// The message id.
        id: String,
        /// The cached files to remove.
        files: Vec<std::path::PathBuf>,
    },
    /// Internal: WhatsApp refused our revoke of `id`; `restore` is the
    /// content (and edited flag) it showed before.
    RevokeFailed {
        /// The chat concerned.
        chat: ChatId,
        /// The message id.
        id: String,
        /// The content and edited flag to put back, if any.
        restore: Option<(crate::model::Content, bool)>,
        /// A description of the failure.
        error: String,
    },
    /// Deletes a message for us only, synced to our other devices.
    DeleteLocal {
        /// The chat concerned.
        chat: ChatId,
        /// The message id.
        id: String,
    },
    /// Completion of the account's deletion sync, before removing our copy.
    MessageDeletedForMe {
        /// Orders attempts, so a late answer cannot override a newer one.
        generation: u64,
        /// The chat concerned.
        chat: ChatId,
        /// The message id.
        id: String,
        /// How WhatsApp answered the deletion.
        outcome: MessageRemovalOutcome,
    },
    /// Selects files with the desktop picker for the composer. `documents`
    /// stages them to go as documents, pictures included.
    PickFiles {
        /// The chat concerned.
        chat: ChatId,
        /// Whether the files go as documents.
        documents: bool,
    },
    /// Sends files with the caption on the first.
    SendFiles {
        /// The chat concerned.
        chat: ChatId,
        /// The files' paths.
        paths: Vec<PathBuf>,
        /// Sends every file as a document with its original bytes, instead
        /// of turning pictures, videos and audio into media messages.
        documents: bool,
        /// Sends the one supported photo as a WhatsApp view-once message.
        view_once: bool,
        /// The caption sent with it, if any.
        caption: Option<String>,
        /// The ids of the people mentioned.
        mentions: Vec<String>,
        /// The message the first file replies to.
        quoting: Option<crate::model::ReplyTarget>,
    },
    /// Sends a clipboard image as straight-alpha RGBA.
    SendImage {
        /// The chat concerned.
        chat: ChatId,
        /// The width in pixels.
        width: u32,
        /// The height in pixels.
        height: u32,
        /// Straight-alpha RGBA pixels.
        rgba: Vec<u8>,
        /// Sends this pasted picture as a WhatsApp view-once message.
        view_once: bool,
        /// The caption sent with it, if any.
        caption: Option<String>,
        /// The ids of the people mentioned.
        mentions: Vec<String>,
        /// The message being replied to, if any.
        quoting: Option<crate::model::ReplyTarget>,
    },
    /// Syncs chat mute state. `Some(0)` is indefinite and `None` unmutes.
    SetMuted(ChatId, Option<i64>),
    /// Locks or unlocks a chat (the locked folder).
    SetLocked(ChatId, bool),
    /// Creates a label; the worker owns the clock for its id.
    CreateLabel {
        /// The label's name.
        name: String,
        /// The label's colour as hex text.
        color_hex: String,
    },
    /// Renames and recolours a label.
    UpdateLabel {
        /// The label's id.
        id: String,
        /// The label's new name.
        name: String,
        /// The label's colour as hex text.
        color_hex: String,
    },
    /// Deletes a label and takes it off every chat.
    DeleteLabel(String),
    /// Replaces the labels of one chat.
    SetChatLabels {
        /// The chat concerned.
        chat: ChatId,
        /// The ids of the labels the chat wears.
        labels: Vec<String>,
    },
    /// Normalizes, encodes, and sends mono 48 kHz push-to-talk audio.
    SendVoice {
        /// The chat concerned.
        chat: ChatId,
        /// Mono 48 kHz audio samples.
        samples: Vec<f32>,
        /// The message being replied to, if any.
        quoting: Option<crate::model::ReplyTarget>,
    },
    /// Sends a recorded round video message (`video_note::Clip`).
    SendVideoNote {
        /// The chat concerned.
        chat: ChatId,
        /// The MP4 file.
        clip: Vec<u8>,
        /// The message being replied to, if any.
        quoting: Option<crate::model::ReplyTarget>,
    },
    /// Places a 1:1 call, or starts a call in a group for a group chat, offering video from the
    /// first frame when asked.
    ///
    /// `generation` is the one the window already drew the call under, and `cancel` is set when
    /// the reader hangs up before the offer has gone out, so the peer is never rung for it.
    StartCall {
        /// The chat concerned.
        chat: ChatId,
        /// Whether video is offered.
        video: bool,
        /// The generation the window drew the call under.
        generation: u64,
        /// Set when the reader hangs up before the offer has gone out.
        cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
    },
    /// Joins a call link by its token, with video for a video call's link. `generation` and
    /// `cancel` are what [`Command::StartCall`] carries.
    JoinCallLink {
        /// The call link's token.
        token: String,
        /// Whether video is offered.
        video: bool,
        /// The generation the window drew the call under.
        generation: u64,
        /// Set when the reader hangs up before the offer has gone out.
        cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
    },
    /// Answers the ringing incoming call with the real `<accept>`.
    AnswerCall,
    /// Declines the ringing incoming call with the real `<reject>`.
    DeclineCall,
    /// Ends the current call.
    HangupCall,
    /// Mutes or unmutes the current call's microphone through the engine.
    SetCallMuted(bool),
    /// Turns the current call's camera on or off.
    SetCallCamera(bool),
    /// Rebinds the current call's microphone; `None` is the system default.
    SetCallMicrophone(Option<String>),
    /// Rebinds the current call's speaker; `None` is the system default.
    SetCallSpeaker(Option<String>),
    /// Switches the current call's camera node.
    SetCallCameraDevice(Option<String>),
    /// Sends the screen the window captures in the camera's place in the
    /// current video call, or (`None`) goes back to how the camera was.
    ShareCallScreen(Option<crate::screen::Feed>),
    /// Lists the microphones, speakers and cameras the call screen offers.
    RefreshCallDevices,
    /// Reads the account's call entries for the Calls page.
    LoadCallLog,
    /// Reads the account's status updates for the Updates page.
    LoadStatuses,
    /// Posts a text status, painted on `background` (0xAARRGGBB). `attempt`
    /// comes back with the answer.
    SendStatusText {
        /// The attempt this belongs to.
        attempt: u64,
        /// The text.
        text: String,
        /// The background colour as 0xAARRGGBB.
        background: u32,
    },
    /// Posts a picture status, `path` pointing at the picture; `caption` rides
    /// along with it.
    SendStatusImage {
        /// The attempt this belongs to.
        attempt: u64,
        /// The file's path.
        path: PathBuf,
        /// The caption sent with it, if any.
        caption: Option<String>,
    },
    /// Picks a picture for a status post with the desktop picker; `token`
    /// comes back with the answer, so a late pick cannot fill a newer draft.
    PickStatusImage {
        /// Comes back with the answer, so a late one can be told apart.
        token: u64,
    },
    /// Marks one status viewed here and, when `receipts`, tells WhatsApp.
    MarkStatusViewed {
        /// The status post's id.
        id: String,
        /// The id of the sender.
        sender: String,
        /// Whether to send receipts to WhatsApp.
        receipts: bool,
    },
    /// Downloads a status's picture or video from the post's stored
    /// protobuf: a video once the viewer shows it, either one again after a
    /// failure.
    FetchStatusMedia {
        /// The status post's id.
        id: String,
    },
    /// Internal: a status we posted went out, under `session`.
    StatusPosted {
        /// The linked session this belongs to, so a stale completion is dropped.
        session: u64,
        /// The attempt this belongs to.
        attempt: u64,
        /// The posted status's id.
        id: String,
        /// What the status shows.
        content: Content,
        /// The background colour as 0xAARRGGBB, if any.
        background: Option<u32>,
    },
    /// Internal: a status picture or video finished downloading, or failed,
    /// under `session`.
    StatusDownloaded {
        /// The linked session this belongs to, so a stale completion is dropped.
        session: u64,
        /// The status post's id.
        id: String,
        /// The outcome: the value, or a description of the failure.
        result: Result<PathBuf, String>,
    },
    /// Internal: posting a status failed, under `session`.
    StatusFailed {
        /// The linked session this belongs to, so a stale completion is dropped.
        session: u64,
        /// The attempt this belongs to.
        attempt: u64,
        /// A description of the failure.
        error: String,
    },
    /// Sends a played receipt for a voice message.
    MarkPlayed {
        /// The chat concerned.
        chat: ChatId,
        /// The id of the message concerned.
        message: String,
        /// The id of the sender.
        sender: String,
        /// Whether to send receipts to WhatsApp.
        receipts: bool,
    },
    /// Sends a WebP sticker.
    SendSticker {
        /// The chat concerned.
        chat: ChatId,
        /// The file's path.
        path: PathBuf,
        /// The message being replied to, if any.
        quoting: Option<crate::model::ReplyTarget>,
    },
    /// Saves a sticker file.
    SaveSticker {
        /// The file's path.
        path: PathBuf,
    },
    /// Internal: the phone received one favorite change, or refused it.
    FavoritePushed {
        /// The sticker's content hash.
        hash: String,
        /// When the change was made.
        updated_at: i64,
        /// The outcome: the value, or a description of the failure.
        result: Result<Vec<u8>, String>,
    },
    /// Internal: every queued favorite change was sent.
    FavoritesPushed,
    /// Internal: the one-time replay of the phone's favorites finished.
    FavoritesRecovered {
        /// Whether the replay covered everything.
        complete: bool,
    },
    /// Internal: the one-time replay of the phone's contacts, for the first
    /// names saved before Chirpy kept them, finished.
    FirstNamesRecovered {
        /// Whether the replay covered everything.
        complete: bool,
    },
    /// Internal: the names of bot chats, from their profiles; `failed` when
    /// the query failed and should be asked again on the next connection.
    BotNames {
        /// The number of the query this answers.
        generation: u64,
        /// Pairs of id and name.
        names: Vec<(String, String)>,
        /// Whether the query failed.
        failed: bool,
    },
    /// Internal: the one-time replay of the phone's stars, for those made
    /// before Chirpy followed them, finished.
    StarsRecovered {
        /// Whether the replay covered everything.
        complete: bool,
    },
    /// Internal: a favorite from the phone finished downloading.
    FavoriteFetched {
        /// The sticker's content hash.
        hash: String,
        /// The outcome: the value, or a description of the failure.
        result: Result<PathBuf, String>,
    },
    /// Takes a sticker out of Recent here and on the phone.
    RemoveRecentSticker {
        /// The file's path.
        path: PathBuf,
    },
    /// Removes a saved sticker.
    ForgetSticker {
        /// The file's path.
        path: PathBuf,
    },
    /// Imports a pack from a signal.art link.
    ImportStickerUrl {
        /// The link's address.
        url: String,
    },
    /// Selects and imports a .wastickers or zip archive.
    PickStickerArchive,
    /// Asks for an audio file to use as a notification sound.
    PickNotificationSound {
        /// Whether this is the sound for mentions.
        mention: bool,
    },
    /// Stores a chat's own notification sound.
    SetChatSound {
        /// The chat concerned.
        chat: ChatId,
        /// The sound, or `None` to use the default.
        sound: Option<crate::model::NotificationSound>,
    },
    /// Asks for an audio file for one chat's notifications.
    PickChatSound(ChatId),
    /// Stores a chat's own voice message speed.
    SetChatVoiceSpeed {
        /// The chat concerned.
        chat: ChatId,
        /// The playback speed, or `None` to use the default.
        speed: Option<f32>,
    },
    /// Changes a chat's disappearing-message timer; `0` turns it off.
    SetDisappearingTimer {
        /// The chat concerned.
        chat: ChatId,
        /// The duration in seconds.
        seconds: u32,
    },
    /// Internal: a disappearing-timer change went out. `Ok` carries the sent
    /// message's id and setting time, whose server ack decides whether the
    /// timer is written. `session` identifies the account this completion
    /// belongs to.
    TimerSet {
        /// The chat concerned.
        chat: ChatId,
        /// The linked session this belongs to, so a stale completion is dropped.
        session: u64,
        /// The duration in seconds.
        seconds: u32,
        /// The outcome: the value, or a description of the failure.
        result: Result<(String, i64), String>,
    },
    /// Asks for a folder for new downloads.
    PickDownloadFolder,
    /// Asks for a wallpaper image and copies it into the state directory.
    PickWallpaperImage,
    /// Deletes the copied wallpaper image.
    RemoveWallpaperImage,
    /// Changes our display name and About text; `None` keeps the current one.
    SetProfile {
        /// Our new display name.
        name: Option<String>,
        /// The About text.
        about: Option<String>,
    },
    /// Asks for a picture and makes it our profile picture.
    PickProfilePicture,
    /// Internal: a picked picture, cropped and encoded as JPEG.
    SetProfilePicture(Vec<u8>),
    /// Renames a group on WhatsApp, for everyone in it.
    SetGroupName {
        /// The chat concerned.
        chat: ChatId,
        /// The group's new name.
        name: String,
    },
    /// Changes a group's description on WhatsApp; empty removes it.
    SetGroupDescription {
        /// The chat concerned.
        chat: ChatId,
        /// The description text.
        description: String,
    },
    /// Asks for a picture and makes it the group's photo.
    PickGroupPicture(ChatId),
    /// Sets the group's photo to a JPEG, or removes it with `None`.
    SetGroupPicture {
        /// The chat concerned.
        chat: ChatId,
        /// The JPEG-encoded photo, or `None` to remove it.
        jpeg: Option<Vec<u8>>,
    },
    /// Asks for a picture for a group being created, and answers with
    /// `Event::NewGroupPicture`: cropped and encoded as a group photo is.
    PickNewGroupPicture,
    /// Creates a group with us as its admin, answered by `Event::GroupCreated`.
    /// `members` are canonical chat ids; `picture` a staged JPEG from
    /// `PickNewGroupPicture`, set once the group exists.
    CreateGroup {
        /// Identifies the request, so a late answer can be told apart.
        request: u64,
        /// The group's name.
        subject: String,
        /// The people concerned, as chat ids.
        members: Vec<ChatId>,
        /// A staged JPEG for the group's photo, if any.
        picture: Option<std::path::PathBuf>,
        /// The community the group is made in, if any. We must be its admin.
        community: Option<ChatId>,
    },
    /// Internal: WhatsApp answered `CreateGroup`.
    GroupCreated {
        /// Identifies the request, so a late answer can be told apart.
        request: u64,
        /// The outcome: the value, or a description of the failure.
        result: Result<CreatedGroup, crate::new_group::CreateFailure>,
        /// The staged JPEG for the group's photo, if any.
        picture: Option<std::path::PathBuf>,
    },
    /// Asks for a group's invite link, answered by `Event::GroupInviteLink`;
    /// `reset` revokes the old link first, for admins.
    GroupInviteLink {
        /// The chat concerned.
        chat: ChatId,
        /// Whether the old link is revoked first.
        reset: bool,
    },
    /// Adds people to a group, answered by `Event::GroupMembersAdded`.
    /// `members` are canonical chat ids.
    AddGroupMembers {
        /// The chat concerned.
        chat: ChatId,
        /// The people concerned, as chat ids.
        members: Vec<ChatId>,
    },
    /// Changes one of a group's permissions, for its admins: `members`
    /// true lets every member (for approval, turns it on).
    SetGroupPermission {
        /// The chat concerned.
        chat: ChatId,
        /// Which group permission.
        permission: crate::group_admin::Permission,
        /// Whether every member has the permission (for approval, whether it is on).
        members: bool,
    },
    /// Makes a member an admin, dismisses one, or removes them.
    ChangeGroupMember {
        /// The chat concerned.
        chat: ChatId,
        /// The member concerned.
        member: ChatId,
        /// Which change is made to the member.
        change: crate::group_admin::MemberChange,
    },
    /// Internal: WhatsApp answered one of the group management commands.
    GroupManaged {
        /// The chat concerned.
        chat: ChatId,
        /// WhatsApp's answer.
        answer: GroupAnswer,
    },
    /// Internal: WhatsApp answered a change to a group's name, photo or
    /// timer. `session` is the account session the change was sent under; a
    /// completion from a departed session is discarded.
    GroupEdited {
        /// The chat concerned.
        chat: ChatId,
        /// What was changed.
        edit: GroupEdit,
        /// The linked session this belongs to, so a stale completion is dropped.
        session: u64,
        /// The outcome: the value, or a description of the failure.
        result: Result<(), String>,
    },
    /// Internal: the server accepted a profile change.
    ProfileSaved {
        /// Our new display name, when it changed.
        name: Option<String>,
        /// The About text.
        about: Option<String>,
        /// Whether the profile picture changed.
        picture: bool,
    },
    /// Where new downloads go; `None` is the cache.
    SetDownloadFolder(Option<std::path::PathBuf>),
    /// Whether archived chats stay archived when a new message arrives or is
    /// sent; when not, a new message unarchives the chat here.
    SetKeepChatsArchived(bool),
    /// The machine woke up from sleep: a link open across it can still look
    /// established while nothing arrives, so reconnect it now.
    Resumed,
    /// Asks where to save a copy of an attachment, then copies it there.
    SaveAttachmentAs {
        /// The cached file to copy.
        source: std::path::PathBuf,
        /// The suggested file name.
        name: String,
    },
    /// The reader tried to open this message's attachment and its file is
    /// gone: finds it again or lets it download again.
    AttachmentMissing {
        /// The chat concerned.
        chat: ChatId,
        /// The id of the message concerned.
        message: String,
        /// The carousel card the attachment belongs to, or `None` for the message itself.
        card: Option<usize>,
        /// The file's path.
        path: PathBuf,
    },
    /// Opens the log, or shows it in its folder, off the interface thread;
    /// only a failure reports back.
    OpenLog(PathBuf),
    /// Shows a downloaded attachment in its folder off the interface thread.
    ShowFileInFolder {
        /// The chat concerned.
        chat: ChatId,
        /// The id of the message concerned.
        message: String,
        /// The file's path.
        path: PathBuf,
    },
    /// Asks for one folder, then saves every named attachment into it.
    SaveAttachments {
        /// Pairs of the cached file's path and the name to save it under.
        files: Vec<(std::path::PathBuf, String)>,
    },
    /// Asks for one folder, then saves into it every attachment of `chat`
    /// that is on this computer, saying how many are not downloaded.
    SaveChatAttachments {
        /// The chat whose attachments are saved.
        chat: ChatId,
    },
    /// Reads and decodes an image file off the UI thread for clipboard writing.
    PrepareClipboardImage(PathBuf),
    /// Deletes an imported pack directory.
    DeleteStickerPack {
        /// The pack's directory.
        dir: PathBuf,
    },
    /// Internal pack-import result. An empty error means the picker was canceled.
    StickerPackImported {
        /// The outcome: the value, or a description of the failure.
        result: Result<String, String>,
    },
    /// Downloads a sticker pack shared in a chat so it can be viewed.
    ViewStickerPack {
        /// The chat concerned.
        chat: ChatId,
        /// The id of the message concerned.
        message: String,
    },
    /// Internal: a shared sticker pack finished downloading.
    StickerPackViewed {
        /// The outcome: the value, or a description of the failure.
        result: Result<(StickerPack, String), String>,
    },
    /// Copies a viewed pack into the packs here.
    AddStickerPack {
        /// The pack's directory.
        dir: PathBuf,
        /// The pack's name.
        name: String,
    },
    /// Sends a pack as a WhatsApp sticker pack message.
    SendStickerPack {
        /// The chat concerned.
        chat: ChatId,
        /// The pack's directory.
        dir: PathBuf,
    },
    /// Looks up the channel a link's code leads to.
    PreviewChannel(String),
    /// Follows the channel a link's code leads to.
    FollowChannel(String),
    /// Creates a community we own; answered by [`Event::CommunityCreated`].
    CreateCommunity {
        /// Matches the answer to the request.
        request: u64,
        /// The community's name.
        name: String,
        /// Its description, if any.
        description: Option<String>,
    },
    /// Internal: a community WhatsApp made, or why it did not.
    CommunityMade {
        /// Matches the answer to the request.
        request: u64,
        /// The outcome: the community's id, or a description of the failure.
        result: Result<ChatId, String>,
    },
    /// Makes a reusable call link; answered by [`Event::CallLinkCreated`].
    CreateCallLink {
        /// Whether the link is for video calls.
        video: bool,
    },
    /// Creates a channel we own.
    CreateChannel {
        /// Matches the answer to the request.
        request: u64,
        /// The channel's name.
        name: String,
        /// Its description, if any.
        description: Option<String>,
    },
    /// Internal: what a channel link leads to.
    ChannelPreviewed {
        /// The link's code.
        code: String,
        /// The outcome: the value, or a description of the failure.
        result: Result<crate::model::ChannelPreview, String>,
    },
    /// Internal: a channel followed, with whether we may post in it.
    ChannelFollowed {
        /// The link's code.
        code: String,
        /// The outcome: the channel and our posting right, or a description of the failure.
        result: Result<(crate::model::ChannelPreview, bool), String>,
    },
    /// Internal: a channel created.
    ChannelMade {
        /// Matches the answer to the request.
        request: u64,
        /// The outcome: the value, or a description of the failure.
        result: Result<crate::model::ChannelPreview, String>,
    },
    /// Saves a quick reply on the phone, a new one when `id` is `None`.
    SaveQuickReply {
        /// The reply being edited, if any.
        id: Option<String>,
        /// The word typed after `/`.
        shortcut: String,
        /// The text it writes.
        message: String,
    },
    /// Deletes a quick reply on the phone.
    DeleteQuickReply {
        /// The reply's id.
        id: String,
    },
    /// Internal: WhatsApp's answer to a quick reply change; `reply` is `None`
    /// for a deletion.
    QuickReplyChanged {
        /// The reply's id.
        id: String,
        /// The reply as saved, or `None` when it was deleted.
        reply: Option<crate::model::QuickReply>,
        /// When the change was made, in milliseconds.
        at: i64,
        /// Whether WhatsApp accepted it.
        accepted: bool,
    },
    /// Chooses a picture or a video to make a sticker from.
    PickStickerPicture,
    /// Internal: the chosen file as the [`Event::StickerPicture`] to emit,
    /// or an empty error when the choice was cancelled.
    StickerPicturePicked {
        /// The outcome: the value, or a description of the failure.
        result: Result<Box<Event>, String>,
    },
    /// Makes a sticker from a picture or a video, then adds it to favorites
    /// or, with a chat, sends it there.
    MakeSticker {
        /// The picture or video the sticker is made from.
        source: PathBuf,
        /// The crop area.
        crop: crate::model::StickerCrop,
        /// Whether the picture has see-through pixels.
        transparent: bool,
        /// The emojis the sticker is tagged with.
        emojis: Vec<String>,
        /// The chat concerned.
        chat: Option<ChatId>,
        /// The message being replied to, if any.
        quoting: Option<crate::model::ReplyTarget>,
    },
    /// Internal: a made sticker, and where it goes.
    StickerMade {
        /// The outcome: the value, or a description of the failure.
        result: Result<PathBuf, String>,
        /// The chat concerned.
        chat: Option<ChatId>,
        /// The message being replied to, if any.
        quoting: Option<crate::model::ReplyTarget>,
    },
    /// Builds a bounded pasted-picture preview away from the UI thread.
    PreparePicturePreview {
        /// The staged attachment this concerns.
        target: crate::model::AttachmentId,
        /// The width in pixels.
        width: usize,
        /// The height in pixels.
        height: usize,
        /// Straight-alpha RGBA pixels.
        rgba: Arc<Vec<u8>>,
    },
    /// Internal: the bounded preview produced by a blocking worker.
    PicturePreviewReady {
        /// The staged attachment this concerns.
        target: crate::model::AttachmentId,
        /// The image, or `None` when it could not be made.
        image: Option<crate::image::Rgba>,
    },
    /// Reads a staged picture's size, so the cropper can open on it.
    InspectPicture {
        /// The staged attachment this concerns.
        target: crate::model::AttachmentId,
        /// The file's path.
        path: PathBuf,
    },
    /// Internal: the inspected picture's size, or why it could not be read.
    PictureInspected {
        /// The staged attachment this concerns.
        target: crate::model::AttachmentId,
        /// The outcome: the value, or a description of the failure.
        result: Result<(u32, u32), String>,
    },
    /// Turns and crops a staged picture, writing the result beside the media
    /// cache so it can be sent in place of the original.
    ApplyPictureEdit {
        /// The staged attachment this concerns.
        target: crate::model::AttachmentId,
        /// Where the picture to edit comes from.
        source: crate::model::PictureSource,
        /// The width in pixels.
        width: u32,
        /// The height in pixels.
        height: u32,
        /// The crop area.
        crop: crate::model::PictureCrop,
        /// How many quarter turns the picture is rotated.
        turns: u8,
        /// What was drawn or written on it, in the turned picture's pixels.
        marks: Vec<crate::model::PictureMark>,
    },
    /// Internal: the edited picture, ready to replace the staged attachment.
    PictureEdited {
        /// The staged attachment this concerns.
        target: crate::model::AttachmentId,
        /// The outcome: the value, or a description of the failure.
        result: Result<PathBuf, String>,
    },
    /// Creates an empty local sticker pack under the given name.
    CreateStickerPack {
        /// The pack's name.
        name: String,
    },
    /// Files a sticker into a local pack by its content, or takes it out.
    /// The sticker's own file stays where it is.
    SetStickerPack {
        /// The pack's directory.
        pack: PathBuf,
        /// The sticker's file.
        sticker: PathBuf,
        /// Whether the sticker belongs to the pack.
        member: bool,
    },
    /// Saves a name through contact sync. `first_name` is the short display
    /// name; `to_phone` also adds it to the phone's address book.
    SaveContact {
        /// The contact's id.
        id: String,
        /// The full name, if any.
        full_name: String,
        /// The short display name, if any.
        first_name: Option<String>,
        /// Whether it is also added to the phone's address book.
        to_phone: bool,
    },
    /// Internal contact-save result.
    ContactSaved {
        /// Orders attempts, so a late answer cannot override a newer one.
        generation: u64,
        /// The contact's id.
        id: String,
        /// The full name that was saved.
        name: String,
        /// The short display name, if any.
        first_name: Option<String>,
        /// A description of the failure, or `None` on success.
        error: Option<String>,
    },
    /// Checks a number, optionally saves it, and opens its chat.
    NewContact {
        /// Identifies the request, so a late answer can be told apart.
        request: u64,
        /// The phone number.
        phone: String,
        /// The full name, if any.
        full_name: Option<String>,
        /// The short display name, if any.
        first_name: Option<String>,
        /// Whether it is also added to the phone's address book.
        to_phone: bool,
    },
    /// Internal number-lookup result.
    ContactChecked {
        /// Orders attempts, so a late answer cannot override a newer one.
        generation: u64,
        /// Identifies the request, so a late answer can be told apart.
        request: u64,
        /// The phone number.
        phone: String,
        /// The full name, if any.
        full_name: Option<String>,
        /// The short display name, if any.
        first_name: Option<String>,
        /// Whether it is also added to the phone's address book.
        to_phone: bool,
        /// The number WhatsApp has the account under, which can differ from `phone`; `None`
        /// when the number is not on WhatsApp.
        registered: Result<Option<String>, String>,
    },
    /// Downloads and sends a GIF as a short looping video.
    SendGif {
        /// The chat concerned.
        chat: ChatId,
        /// The GIF result to send.
        gif: Gif,
        /// The message being replied to, if any.
        quoting: Option<crate::model::ReplyTarget>,
    },
    /// Searches GIPHY or lists trending results for an empty query.
    SearchGifs {
        /// The search text.
        query: String,
        /// The GIPHY API key.
        key: String,
        /// How many results to skip.
        offset: usize,
        /// Identifies the request, so a late answer can be told apart.
        request: u64,
    },
    /// Downloads one GIF result's animated preview when its tile shows.
    FetchGifAnimation {
        /// The GIF result's id.
        id: String,
        /// The link's address.
        url: String,
        /// The file extension of the preview.
        extension: String,
    },
    /// Loads recent and saved stickers for the picker.
    RecentStickers,
    /// Asks for the business profile of a person, or of our own number.
    FetchBusinessProfile(ChatId),
    /// Writes our own business profile.
    SaveBusinessProfile(crate::model::BusinessProfileEdit),
    /// Asks for our own business catalog.
    FetchCatalog,
    /// Internal: WhatsApp answered a business request.
    BusinessAnswered(BusinessAnswer),
    /// Internal: a label made here was written to the phone, under `new`,
    /// or not (`None`).
    LabelPushed {
        /// The id it had here.
        old: String,
        /// The phone's id for it.
        new: Option<String>,
        /// The name that was written.
        name: String,
        /// The colour that was written.
        color_hex: String,
    },
    /// Reacts to a message with an emoji.
    React {
        /// The chat concerned.
        chat: ChatId,
        /// The id of the message concerned.
        message: String,
        /// The reaction emoji.
        emoji: String,
    },
    /// Archives or unarchives a chat on the phone and here.
    SetArchived(ChatId, bool),
    /// Internal: the phone's answer to an archive or unarchive request.
    Archived {
        /// The chat concerned.
        chat: ChatId,
        /// Whether the chat is archived.
        archived: bool,
        /// When it happened, as a Unix timestamp.
        at: i64,
        /// Identifies the request, so a late answer can be told apart.
        request: u64,
        /// The outcome: the value, or a description of the failure.
        result: Result<(), ()>,
    },
    /// Leaves a group or channel. `archive` also hides the chat in Archived.
    LeaveGroup {
        /// The chat concerned.
        chat: ChatId,
        /// Whether the chat is also archived.
        archive: bool,
    },
    /// Deletes a chat on the phone, then here once the phone agreed.
    DeleteChat(ChatId),
    /// Whether the phone deleted a chat requested through `DeleteChat`.
    ChatDeleted {
        /// The chat concerned.
        chat: ChatId,
        /// Whether the phone deleted the chat.
        deleted: bool,
        /// Unix timestamp the change applies up to.
        through: i64,
    },
    /// Clears a chat's messages on the phone, then here once the phone
    /// agreed. The chat itself stays.
    ClearChat(ChatId),
    /// Whether the phone cleared a chat requested through `ClearChat`.
    ChatCleared {
        /// The chat concerned.
        chat: ChatId,
        /// Whether the phone cleared the chat.
        cleared: bool,
        /// Unix timestamp the change applies up to.
        through: i64,
    },
    /// Pins or unpins a chat.
    SetPinned(ChatId, bool),
    /// Pins or unpins one message for everyone in the chat.
    SetMessagePinned {
        /// The chat concerned.
        chat: ChatId,
        /// The id of the message concerned.
        message: String,
        /// Whether the message is pinned.
        pinned: bool,
    },
    /// Result of a pin or unpin request.
    MessagePinned {
        /// The chat concerned.
        chat: ChatId,
        /// The id of the message concerned.
        message: String,
        /// Whether the message is pinned.
        pinned: bool,
        /// When the click was made. An older answer cannot overwrite a newer one.
        at: i64,
        /// Which attempt this answer belongs to.
        generation: u64,
        /// The link the request was sent on: an answer that outlives a
        /// logout must not write the next account's archive.
        session: u64,
        /// When the pin expires, as a Unix timestamp.
        expires_at: i64,
        /// The outcome: the value, or a description of the failure.
        result: Result<(), String>,
    },
    /// Marks a chat as a favorite, or removes the mark, here and on the phone.
    SetFavorite(ChatId, bool),
    /// The phone answered a favorites list sent at `at` holding the queued
    /// changes up to `through`.
    FavoritesSent {
        /// Unix timestamp the change applies up to.
        through: i64,
        /// When it happened, as a Unix timestamp.
        at: i64,
        /// Whether it succeeded.
        success: bool,
    },
    /// Requests a pairing code to link with the given phone number.
    PairWithPhone(String),
    /// Unlinks the device remotely and locally.
    Unlink,
    /// Unlinks this account and deletes its local folders.
    RemoveAccount,
    /// Drops the connection and reconnects.
    Reconnect,
    /// Starts a fresh WhatsApp client over the same device store, for a link
    /// the library ended for good (a spent QR-only pairing) and that a
    /// reconnect therefore cannot revive.
    Relink,
    /// Use this proxy setting and reconnect. Empty follows the environment.
    SetProxy(String),
    /// The language of the worker's own words to the person: file dialog
    /// titles and failure texts. A worker starts in it; this follows a change.
    SetLocale(crate::i18n::Locale),
    /// Sets aside an unreadable archive and the linked session, then starts
    /// over with a new archive and a new link.
    StartOverArchive,
    /// Whether the person is looking at Chirpy. While they are not, the
    /// linked phone keeps receiving push notifications.
    SetOnline(bool),
    /// Stops the runtime.
    Shutdown,
    /// Internal send result.
    Sent {
        /// The chat concerned.
        chat: ChatId,
        /// The message id.
        id: String,
        /// A description of the failure, or `None` on success.
        error: Option<String>,
    },
    /// Internal attachment-download result.
    Downloaded {
        /// The carousel card the attachment belongs to, or `None` for the message itself.
        card: Option<usize>,
        /// The chat concerned.
        chat: ChatId,
        /// The message id.
        id: String,
        /// The outcome: the value, or a description of the failure.
        result: Result<PathBuf, String>,
    },
    /// Internal motion-clip download result.
    MotionDownloaded {
        /// The chat concerned.
        chat: ChatId,
        /// The message id.
        id: String,
        /// The outcome: the value, or a description of the failure.
        result: Result<PathBuf, String>,
    },
    /// Internal link-picture download result.
    LinkPictureDownloaded {
        /// The chat concerned.
        chat: ChatId,
        /// The message id.
        id: String,
        /// The picture's file, when there is one.
        path: Option<PathBuf>,
    },
    /// Internal recent-sticker download result.
    StickerFetched {
        /// The sticker's content hash.
        hash: String,
        /// The outcome: the value, or a description of the failure.
        result: Result<PathBuf, String>,
    },
    /// Internal profile-picture result.
    AvatarFetched {
        /// The contact or chat the picture belongs to.
        id: String,
        /// Whether this is the full-size picture rather than the small one.
        full: bool,
        /// The file's path.
        path: Option<PathBuf>,
    },
    /// Internal retryable profile-picture failure.
    AvatarFailed {
        /// The contact or chat the picture belongs to.
        id: String,
        /// Whether this is the full-size picture rather than the small one.
        full: bool,
        /// Asks WhatsApp even when the cached copy is fresh.
        force: bool,
        /// The failed attempt's number, which the retry counts.
        attempt: u32,
    },
    /// Internal account about-text result.
    MeInfo {
        /// The About text.
        about: Option<String>,
    },
    /// Internal GIPHY result.
    GifResults {
        /// The search text.
        query: String,
        /// How many results to skip.
        offset: usize,
        /// Identifies the request, so a late answer can be told apart.
        request: u64,
        /// The results, or why they could not be had.
        results: Result<GifPage, GifError>,
    },
    /// Internal GIF animated-preview result.
    GifAnimated {
        /// The GIF result's id.
        id: String,
        /// The file's path.
        path: Option<PathBuf>,
    },
    /// Measures this account's media cache for Settings, answered by
    /// `Event::StorageStats` with the same `token`.
    LoadStorageStats {
        /// Comes back with the answer, so a late one can be told apart.
        token: u64,
    },
    /// Deletes the files in this account's media cache, never the archive,
    /// so attachments download again when viewed. Answered like
    /// `LoadStorageStats`, with `cleared` set.
    ClearMediaCache {
        /// Comes back with the answer, so a late one can be told apart.
        token: u64,
    },
    /// Internal: a measurement made off the runtime, after a clear when
    /// `cleared`.
    StorageMeasured {
        /// The measured sizes, or `None` when they could not be read.
        stats: Option<StorageStats>,
        /// Comes back with the answer, so a late one can be told apart.
        token: u64,
        /// Whether the cache was just emptied.
        cleared: bool,
    },
    /// Internal file-picker result.
    Picked {
        /// The chat concerned.
        chat: ChatId,
        /// The files' paths.
        paths: Vec<PathBuf>,
        /// Whether the files go as documents.
        documents: bool,
    },
    /// Internal uploaded attachment ready for archiving and sending.
    Outbound {
        /// The chat concerned.
        chat: ChatId,
        /// The message row to archive.
        row: Box<Message>,
        /// The message's raw protobuf bytes.
        raw: Vec<u8>,
        /// Its place in the chat's line, for an attachment that waits for the
        /// one staged before it.
        turn: Option<SendTurn>,
    },
    /// Phone numbers a group's metadata named, as (privacy id, number).
    LearnNumbers(Vec<(String, String)>),
    /// Internal send audience. The sender waits for it to be archived.
    GroupRecipients {
        /// The chat concerned.
        chat: ChatId,
        /// The message id.
        id: String,
        /// The ids of the people the message goes to.
        recipients: Vec<String>,
        /// Pairs of privacy id and phone number for the recipients.
        lids: Vec<(String, String)>,
        /// Reports whether the audience was archived.
        stored: tokio::sync::mpsc::UnboundedSender<bool>,
    },
    /// Internal group metadata result.
    GroupInfo {
        /// The chat concerned.
        chat: ChatId,
        /// Metadata request operation that produced this reply.
        request_generation: u64,
        /// The group's name, if known.
        name: Option<String>,
        /// The description text.
        description: String,
        /// Description notice generation when this metadata was requested.
        description_generation: u64,
        /// The members' ids.
        participants: Vec<String>,
        /// Whether only admins can send messages.
        read_only: bool,
        /// The disappearing-message duration in seconds, if set.
        ephemeral_expiration: Option<u32>,
        /// When the disappearing-message setting was made, if known.
        ephemeral_setting_timestamp: Option<i64>,
        /// The chat's leave generation when this metadata was asked for. A
        /// snapshot older than a confirmed leave cannot undo it.
        leave_generation: u64,
        /// Whether only admins may edit the group's name and photo.
        info_locked: bool,
        /// Whether we are an admin of the group.
        admin: bool,
        /// The chat's rename generation when this metadata was asked for. A
        /// snapshot older than a rename made here cannot restore the old name.
        subject_generation: u64,
        /// The group's permissions and admins.
        settings: crate::model::GroupSettings,
        /// The chat's management generation when this metadata was asked
        /// for. A snapshot older than a permission or member change made here
        /// cannot undo it.
        settings_generation: u64,
    },
    /// Refreshes WhatsApp Communities and their linked subgroups from WhatsApp.
    RefreshCommunities,
    /// Internal community hierarchy metadata learned from `fetch_metadata`.
    GroupCommunityMeta {
        /// The chat concerned.
        chat: ChatId,
        /// The metadata request operation this answer belongs to.
        request_generation: u64,
        /// The community this group belongs to, if any.
        parent_group_jid: Option<ChatId>,
        /// Whether this group is a community's parent group.
        is_parent_group: bool,
        /// Whether this is the community's default subgroup.
        is_default_sub_group: bool,
    },
    /// Internal result of refreshing participating communities and their subgroups.
    CommunitiesLoaded {
        /// The linked session this belongs to, so a stale completion is dropped.
        session: u64,
        /// Orders attempts, so a late answer cannot override a newer one.
        generation: u64,
        /// Each participating community paired with whether its subgroup list
        /// was fetched successfully (`false` preserves cached subgroups).
        communities: Vec<(crate::model::CommunityInfo, bool)>,
    },
    /// Internal failure when participating communities could not be refreshed.
    CommunitiesRefreshFailed {
        /// The linked session this belongs to, so a stale completion is dropped.
        session: u64,
        /// Orders attempts, so a late answer cannot override a newer one.
        generation: u64,
        /// A description of the failure.
        error: String,
    },
    /// Joins a subgroup inside a community.
    JoinCommunitySubgroup {
        /// The community.
        community: ChatId,
        /// The subgroup.
        subgroup: ChatId,
    },
    /// Internal result of joining a community subgroup.
    JoinSubgroupResult {
        /// The linked session this belongs to, so a stale completion is dropped.
        session: u64,
        /// The community.
        community: ChatId,
        /// The subgroup.
        subgroup: ChatId,
        /// The outcome: the value, or a description of the failure.
        result: Result<(), String>,
    },
    /// Internal pairing-code result.
    PairCode {
        /// The outcome: the value, or a description of the failure.
        result: Result<String, String>,
    },
    /// Internal account read-receipt setting.
    ReceiptsPrivacy {
        /// Whether it is disabled.
        disabled: bool,
    },
    /// Full account privacy snapshot, or a failed fetch.
    AccountPrivacy {
        /// Each privacy category with its current choice.
        values: Vec<(crate::privacy::PrivacyKind, crate::privacy::PrivacyChoice)>,
        /// Whether the fetch failed.
        failed: bool,
    },
    /// Asks the phone for the account privacy snapshot again.
    FetchAccountPrivacy,
    /// Writes one account privacy category on the phone.
    SetAccountPrivacy {
        /// Which privacy category.
        kind: crate::privacy::PrivacyKind,
        /// The chosen option, if any.
        choice: crate::privacy::PrivacyChoice,
    },
    /// A confirmed SET for one category.
    AccountPrivacySaved {
        /// Which privacy category.
        kind: crate::privacy::PrivacyKind,
    },
    /// A failed SET; the interface restores the last snapshot.
    AccountPrivacyFailed {
        /// Which privacy category.
        kind: crate::privacy::PrivacyKind,
    },
    /// Internal: followed channels and whether each is muted on the server.
    ChannelMutes(Vec<(String, bool)>),
    /// Internal: followed channels and whether we may post in each (owner or admin).
    ChannelAdmins(Vec<(String, bool)>),
    /// Internal: every followed channel and the name the server gives it
    /// (blank when it has none), from the query numbered `generation`.
    ChannelNames {
        /// The number of the query this answers.
        generation: u64,
        /// Pairs of id and name.
        names: Vec<(String, String)>,
    },
    /// Internal: the pictures of followed channels, or `None` when the list
    /// could not be read.
    ChannelPictures(Option<Vec<(ChatId, ChannelPicture)>>),
    /// Looks up the group behind an invite code without joining.
    PreviewInvite(String),
    /// Joins the group behind an invite code.
    JoinInvite(String),
    /// Internal result of joining through an invite.
    InviteJoined {
        /// The invite code.
        code: String,
        /// The outcome: the value, or a description of the failure.
        result: Result<(ChatId, bool), String>,
    },
}

#[derive(Debug)]
/// News from the runtime for the interface.
pub enum Event {
    /// The account's blocklist, or why it could not be read.
    Blocklist {
        /// The blocklist state.
        state: crate::blocking::Blocklist,
        /// A description of the failure, or `None` on success.
        error: Option<crate::blocking::Failure>,
    },
    /// Apply a privacy-id mapping together with its chat locks and blocklist.
    BlocklistMapped {
        /// The privacy id the chat was filed under.
        from: ChatId,
        /// The canonical id the chat is now filed under.
        to: ChatId,
        /// The chats changed by the mapping.
        chats: Vec<Chat>,
        /// The blocklist state.
        state: crate::blocking::Blocklist,
    },
    /// The phone's "Disable link previews", sent at start and on every change.
    LinkPreviewsDisabled(bool),
    /// What the page at `url` says about itself, or `None` when it said nothing.
    LinkPreview {
        /// The link's address.
        url: String,
        /// The preview, or `None` when the page said nothing.
        preview: Option<crate::model::ComposedPreview>,
    },
    /// Whether a reply to an interactive message is still being sent.
    InteractiveReplyState {
        /// The chat concerned.
        chat: ChatId,
        /// The id of the message concerned.
        message: String,
        /// Whether the reply is still being sent.
        pending: bool,
    },
    /// A new poll was sent, or failed with `error`.
    PollCreated {
        /// The chat concerned.
        chat: ChatId,
        /// A description of the failure, or `None` on success.
        error: Option<String>,
    },
    /// How many chats these messages may be forwarded to at once: one when
    /// any of them was forwarded many times, as on WhatsApp.
    ForwardLimit {
        /// The chat the messages come from.
        from_chat: ChatId,
        /// The ids of the messages concerned.
        messages: Vec<String>,
        /// How many chats the messages may be forwarded to at once.
        limit: usize,
    },
    /// A poll vote was sent, or failed with `error`.
    PollVoted {
        /// The chat concerned.
        chat: ChatId,
        /// The id of the message concerned.
        message: String,
        /// A description of the failure, or `None` on success.
        error: Option<String>,
    },
    /// The phone-link state changed.
    Link(LinkStatus),
    /// The account's primary phone was heard from: a message or receipt it
    /// sent, or history it shared. Sent at most once a minute, and once at
    /// start with the last time on record, so an interface can warn before
    /// WhatsApp unlinks a companion whose phone stays away for 14 days.
    PhoneSeen {
        /// When, in Unix seconds.
        at: i64,
    },
    /// Linked account identity.
    Me {
        /// Our own id.
        id: String,
        /// Our privacy id (`@lid`), when known.
        lid: Option<String>,
        /// Our display name, when known.
        name: Option<String>,
        /// The About text.
        about: Option<String>,
    },
    /// Full chat list, newest first.
    Chats(Vec<Chat>),
    /// Every label in creation order. Chats carry the labels they wear.
    Labels(Vec<crate::model::Label>),
    /// Every quick reply, by shortcut.
    QuickReplies(Vec<crate::model::QuickReply>),
    /// A business profile: `Ok(None)` when the number is no business.
    BusinessProfile {
        /// Whose profile, a person or our own number.
        chat: ChatId,
        /// The profile, or why it could not be read.
        result: Result<Option<crate::model::BusinessProfile>, crate::model::BusinessFailure>,
    },
    /// Our own business profile was written, or why not.
    BusinessProfileSaved(Result<(), crate::model::BusinessFailure>),
    /// Our own catalog, or why it could not be read.
    Catalog(Result<Vec<crate::model::Product>, crate::model::CatalogFailure>),
    /// What a channel link leads to.
    ChannelPreview {
        /// The link's code.
        code: String,
        /// The outcome: the value, or a description of the failure.
        result: Result<crate::model::ChannelPreview, String>,
    },
    /// A channel followed from a link, now filed.
    ChannelFollowed {
        /// The link's code.
        code: String,
        /// The outcome: the channel's id, or a description of the failure.
        result: Result<ChatId, String>,
    },
    /// A channel created here, now filed.
    ChannelCreated {
        /// Matches the answer to the request.
        request: u64,
        /// The outcome: the channel's id, or a description of the failure.
        result: Result<ChatId, String>,
    },
    /// A community created here.
    CommunityCreated {
        /// Matches the answer to the request.
        request: u64,
        /// The outcome: the community's id, or a description of the failure.
        result: Result<ChatId, String>,
    },
    /// A call link made with [`Command::CreateCallLink`], or why it was not.
    CallLinkCreated {
        /// Whether the link is for video calls.
        video: bool,
        /// The outcome: the link, or a description of the failure.
        result: Result<crate::calls::CallLinkUrl, String>,
    },
    /// Participating WhatsApp Communities and their linked subgroups.
    Communities(Vec<crate::model::CommunityInfo>),
    /// Failed attempt to refresh participating WhatsApp Communities.
    CommunitiesRefreshFailed(String),
    /// Outcome of joining a community subgroup.
    SubgroupJoined {
        /// The community.
        community: ChatId,
        /// The subgroup.
        subgroup: ChatId,
        /// A description of the failure, or `None` on success.
        error: Option<String>,
    },
    /// Unsent text stored for each chat, sent once at startup.
    Drafts(Vec<(ChatId, String)>),
    /// The starred messages of one chat, for the mark in the conversation.
    Stars {
        /// The chat concerned.
        chat: ChatId,
        /// The ids of the starred messages.
        ids: Vec<String>,
    },
    /// A star that changed in the archive: one the server accepted for a
    /// click here (`local`), or one made on the phone or another device.
    StarChanged {
        /// The chat concerned.
        chat: ChatId,
        /// The id of the message concerned.
        message: String,
        /// Whether the message is starred.
        starred: bool,
        /// Whether the change was made here rather than on another device.
        local: bool,
    },
    /// The starred messages, newest star first.
    StarredList(Vec<crate::archive::Starred>),
    /// Messages in one chat matching a search, newest first, echoing the
    /// query and range asked for so a stale answer can be told apart.
    ChatHits {
        /// The chat concerned.
        chat: ChatId,
        /// The search text.
        query: String,
        /// The start of the range, as a Unix timestamp, if any.
        from: Option<i64>,
        /// The end of the range, as a Unix timestamp, if any.
        until: Option<i64>,
        /// The messages concerned.
        messages: Vec<Message>,
        /// Whether the archive held more matches than `messages` carries, so
        /// the pane can say so instead of dropping them silently.
        truncated: bool,
    },
    /// One chat's media, documents and links, newest first, for the info
    /// panel, or why they could not be listed.
    ChatShared {
        /// Identifies the request, so a late answer can be told apart.
        request: u64,
        /// The outcome: the value, or a description of the failure.
        result: Result<crate::model::ChatMedia, String>,
    },
    /// What the info panel lists for a chat changed in the archive: a
    /// picture, a video, a document or a linked text was filed, imported,
    /// edited, revoked or deleted, or the chat was cleared.
    ChatSharedChanged(ChatId),
    /// A page of a chat's photos and playable videos, oldest first, answering
    /// `Command::LoadChatMedia` with the `around` it was asked with.
    ChatMedia {
        /// The chat concerned.
        chat: ChatId,
        /// The message the page is centred on, or `None` for the newest page.
        around: Option<String>,
        /// The items.
        items: Vec<crate::model::MediaItem>,
    },
    /// One chat changed.
    ChatUpdated(Box<Chat>),
    /// Active pins of one chat, for the line under its header.
    Pins {
        /// The chat concerned.
        chat: ChatId,
        /// The items.
        items: Vec<crate::archive::Pinned>,
    },
    /// A pin the server accepted, or refused, for one message.
    PinChanged {
        /// The chat concerned.
        chat: ChatId,
        /// The id of the message concerned.
        message: String,
        /// Whether the message is pinned.
        pinned: bool,
    },
    /// Chat messages in ascending order. `older` prepends them; `complete`
    /// means the archive has no earlier rows.
    Messages {
        /// The chat concerned.
        chat: ChatId,
        /// The messages concerned.
        messages: Vec<Message>,
        /// Whether the messages go before those already loaded.
        older: bool,
        /// Whether the archive has no earlier rows.
        complete: bool,
    },
    /// History toward a message (`Command::LoadUntil`) that could not be
    /// read, and why. It ends the chat's wait for older history as an empty
    /// older page does, and is one event so that the replied-message jump
    /// waiting on it says this error alone, never "not found" before it.
    HistoryUnavailable {
        /// The chat concerned.
        chat: ChatId,
        /// A description of the failure.
        error: String,
    },
    /// One message changed.
    MessageUpdated(Box<Message>),
    /// How much of a chat export has been written.
    ChatExportProgress {
        /// Identifies the request, so a late answer can be told apart.
        request: u64,
        /// How many items were exported so far.
        counts: crate::archive::chat_export::Counts,
    },
    /// A chat export finished, failed or was cancelled.
    ChatExportFinished {
        /// Identifies the request, so a late answer can be told apart.
        request: u64,
        /// The outcome: the value, or a description of the failure.
        result: Result<Option<(PathBuf, crate::archive::chat_export::Counts)>, String>,
    },
    /// The account's media cache as measured, `None` when it could not be
    /// read. `cleared` says the cache was just emptied, so files the
    /// interface still points into it are gone.
    StorageStats {
        /// The measured sizes, or `None` when they could not be read.
        stats: Option<StorageStats>,
        /// Comes back with the answer, so a late one can be told apart.
        token: u64,
        /// Whether the cache was just emptied.
        cleared: bool,
    },
    /// Files selected for the composer, to go as documents when `documents`.
    Picked {
        /// The chat concerned.
        chat: ChatId,
        /// The files' paths.
        paths: Vec<PathBuf>,
        /// Whether the files go as documents.
        documents: bool,
    },
    /// Live incoming message, for desktop notification when `notify` and
    /// for ending its sender's typing state either way.
    Incoming {
        /// The chat concerned.
        chat: ChatId,
        /// The incoming message.
        message: Box<Message>,
        /// Whether it should raise a notification: unread, and not replayed
        /// during history sync.
        notify: bool,
    },
    /// The contact list.
    Contacts(Vec<Contact>),
    /// Message search results with their query, newest first.
    SearchHits {
        /// The search text.
        query: String,
        /// The messages concerned.
        messages: Vec<Message>,
    },
    /// A person's typing or recording activity in a chat changed.
    Typing {
        /// The chat concerned.
        chat: ChatId,
        /// The id of the sender.
        sender: String,
        /// What the person is doing, or `None` when they stopped.
        activity: Option<ChatActivity>,
    },
    /// A contact's online state changed.
    Presence {
        /// The contact's id.
        id: String,
        /// Whether the contact is online.
        online: bool,
        /// When they were last seen, as a Unix timestamp, if known.
        last_seen: Option<i64>,
    },
    /// A profile picture finished loading, or none exists.
    Avatar {
        /// The contact or chat the picture belongs to.
        id: String,
        /// Whether this is the full-size picture rather than the small one.
        full: bool,
        /// The file's path.
        path: Option<PathBuf>,
    },
    /// A message was deleted.
    MessageDeleted {
        /// The chat concerned.
        chat: ChatId,
        /// The message id.
        id: String,
    },
    /// A chat was deleted here or on a linked device.
    ChatRemoved {
        /// The chat concerned.
        chat: ChatId,
    },
    /// A chat's messages were cleared while the chat itself stays.
    ChatCleared {
        /// The chat concerned.
        chat: ChatId,
        /// Unix timestamp the change applies up to.
        through: i64,
    },
    /// GIF search results or failure.
    Gifs {
        /// The search text.
        query: String,
        /// How many results to skip.
        offset: usize,
        /// Identifies the request, so a late answer can be told apart.
        request: u64,
        /// The results, or why they could not be had.
        results: Result<GifPage, GifError>,
    },
    /// A GIF result's animated preview finished downloading.
    GifAnimated {
        /// The GIF result's id.
        id: String,
        /// The file's path.
        path: Option<PathBuf>,
    },
    /// A picture or video chosen for the sticker maker: its file, size, and
    /// whether it has see-through pixels.
    StickerPicture {
        /// The file's path.
        path: PathBuf,
        /// A still of a video, which the window cannot draw from its file.
        preview: Option<PathBuf>,
        /// The width in pixels.
        width: u32,
        /// The height in pixels.
        height: u32,
        /// Whether the picture has see-through pixels.
        transparent: bool,
    },
    /// Bounded preview pixels; only the UI uploads the texture.
    PicturePreviewReady {
        /// The staged attachment this concerns.
        target: crate::model::AttachmentId,
        /// The image, or `None` when it could not be made.
        image: Option<crate::image::Rgba>,
    },
    /// A staged picture's size, so the cropper can open on it.
    PictureInspected {
        /// The staged attachment this concerns.
        target: crate::model::AttachmentId,
        /// The outcome: the value, or a description of the failure.
        result: Result<(u32, u32), String>,
    },
    /// An edited picture, ready to replace the staged attachment, or why it
    /// could not be written.
    PictureEdited {
        /// The staged attachment this concerns.
        target: crate::model::AttachmentId,
        /// The outcome: the value, or a description of the failure.
        result: Result<PathBuf, String>,
    },
    /// A shared sticker pack, ready to view, with its publisher; or why it
    /// could not be opened.
    StickerPackPreview(Result<(StickerPack, String), String>),
    /// Favorite stickers, packs, recent stickers, and stickers others sent,
    /// for the picker, with the emojis each sticker is tagged with.
    Stickers {
        /// Favorite sticker files.
        favorites: Vec<PathBuf>,
        /// Sticker packs.
        packs: Vec<StickerPack>,
        /// Recently used sticker files.
        recent: Vec<PathBuf>,
        /// Stickers others sent.
        received: Vec<PathBuf>,
        /// The emojis the sticker is tagged with.
        emojis: std::collections::HashMap<PathBuf, Vec<String>>,
    },
    /// An attachment download finished, or failed.
    Media {
        /// The carousel card the attachment belongs to, or `None` for the message itself.
        card: Option<usize>,
        /// The chat concerned.
        chat: ChatId,
        /// The id of the message concerned.
        message: String,
        /// The outcome: the value, or a description of the failure.
        result: Result<PathBuf, String>,
    },
    /// How far an attachment download has got, for its ring.
    DownloadProgress {
        /// The chat concerned.
        chat: ChatId,
        /// The id of the message concerned.
        message: String,
        /// How far along it is, from 0 to 100.
        percent: u8,
    },
    /// How far a file being sent has gone out, for the strip above the
    /// composer, and roughly how many seconds the rest takes. The first one,
    /// at 0, comes before it is prepared.
    UploadProgress {
        /// The upload's id.
        id: u64,
        /// Settles this upload against the reader's cancel.
        gate: crate::model::UploadGate,
        /// The chat concerned.
        chat: ChatId,
        /// The file's name.
        name: String,
        /// How far along it is, from 0 to 100.
        percent: u8,
        /// Roughly how many seconds the rest takes, if known.
        seconds_left: Option<u32>,
    },
    /// The upload with this id is over, sent or not.
    UploadEnded {
        /// The upload's id.
        id: u64,
    },
    /// A motion photo's clip finished downloading, or failed.
    Motion {
        /// The chat concerned.
        chat: ChatId,
        /// The id of the message concerned.
        message: String,
        /// The outcome: the value, or a description of the failure.
        result: Result<PathBuf, String>,
    },
    /// The larger picture of a link's preview, asked for with
    /// [`Command::DownloadLinkPicture`].
    LinkPicture {
        /// The chat concerned.
        chat: ChatId,
        /// The id of the message concerned.
        message: String,
        /// The picture's file. `None` when the message has no larger picture
        /// or it could not be fetched; the small one stays.
        path: Option<PathBuf>,
    },
    /// Link-time history sync state.
    Syncing(bool),
    /// Reported history-sync percentage.
    SyncProgress(u32),
    /// Phone-history result. `more` indicates whether another request may help.
    /// `silent` marks a background page the reader did not ask for, which must
    /// not count against the phone's answers.
    OlderFetched {
        /// The chat concerned.
        chat: ChatId,
        /// Whether another request may bring more.
        more: bool,
        /// Whether this was a background page the reader did not ask for.
        silent: bool,
    },
    /// Whether account privacy disables direct-chat read receipts.
    ReceiptsPrivacy {
        /// Whether it is disabled.
        disabled: bool,
    },
    /// Account privacy snapshot from the phone, or a failed fetch.
    AccountPrivacy {
        /// Each privacy category with its current choice.
        values: Vec<(crate::privacy::PrivacyKind, crate::privacy::PrivacyChoice)>,
        /// Whether the fetch failed.
        failed: bool,
    },
    /// A confirmed SET for one category.
    AccountPrivacySaved {
        /// Which privacy category.
        kind: crate::privacy::PrivacyKind,
    },
    /// A failed SET.
    AccountPrivacyFailed {
        /// Which privacy category.
        kind: crate::privacy::PrivacyKind,
    },
    /// How many chats this account may pin: more with WhatsApp Plus.
    PinLimit(usize),
    /// The followed message's receipts, sent when following starts and
    /// whenever one arrives.
    Receipts(crate::model::MessageReceipts),
    /// An audio file chosen for one chat's notifications.
    ChatSoundPicked {
        /// The chat concerned.
        chat: ChatId,
        /// The file's path.
        path: std::path::PathBuf,
    },
    /// A folder chosen for new downloads.
    DownloadFolderPicked(std::path::PathBuf),
    /// The copy of a chosen wallpaper image, or why it could not be used.
    WallpaperImagePicked(Result<std::path::PathBuf, String>),
    /// An audio file chosen as a notification sound.
    NotificationSoundPicked {
        /// Whether this is the sound for mentions.
        mention: bool,
        /// The file's path.
        path: std::path::PathBuf,
    },
    /// The group behind an invite link.
    InvitePreview {
        /// The invite code.
        code: String,
        /// The outcome: the value, or a description of the failure.
        result: Result<crate::model::InviteInfo, String>,
    },
    /// Joining through an invite finished; `pending` means admins must
    /// approve first.
    InviteJoined {
        /// The invite code.
        code: String,
        /// The outcome: the value, or a description of the failure.
        result: Result<(ChatId, bool), String>,
    },
    /// A picture picked for a group being created, staged as a JPEG.
    NewGroupPicture(Result<std::path::PathBuf, String>),
    /// A group's invite link, or why it could not be had.
    GroupInviteLink {
        /// The chat concerned.
        chat: ChatId,
        /// Whether the old link is revoked first.
        reset: bool,
        /// The outcome: the value, or a description of the failure.
        result: Result<crate::group_admin::InviteLink, crate::group_admin::Failure>,
    },
    /// `Command::AddGroupMembers` finished.
    GroupMembersAdded {
        /// The chat concerned.
        chat: ChatId,
        /// The outcome: the value, or a description of the failure.
        result: Result<crate::group_admin::Added, crate::group_admin::Failure>,
    },
    /// `Command::SetGroupPermission` finished; on success the chat is
    /// already updated.
    GroupPermissionSaved {
        /// The chat concerned.
        chat: ChatId,
        /// Which group permission.
        permission: crate::group_admin::Permission,
        /// The outcome: the value, or a description of the failure.
        result: Result<(), crate::group_admin::Failure>,
    },
    /// `Command::ChangeGroupMember` finished.
    GroupMemberChanged {
        /// The chat concerned.
        chat: ChatId,
        /// The member concerned.
        member: ChatId,
        /// Which change is made to the member.
        change: crate::group_admin::MemberChange,
        /// The outcome: the value, or a description of the failure.
        result: Result<(), crate::group_admin::Failure>,
    },
    /// `Command::CreateGroup` finished: the group is filed and can open.
    GroupCreated {
        /// Identifies the request, so a late answer can be told apart.
        request: u64,
        /// The outcome: the value, or a description of the failure.
        result: Result<crate::new_group::Created, crate::new_group::CreateFailure>,
    },
    /// Number lookup failed without opening a chat.
    ContactFailed {
        /// Identifies the request, so a late answer can be told apart.
        request: u64,
        /// A description of the failure.
        error: String,
    },
    /// Number lookup succeeded and its chat can open.
    ContactReady {
        /// Identifies the request, so a late answer can be told apart.
        request: u64,
        /// The id of the chat the number opens.
        id: String,
        /// The contact's name, if known.
        name: Option<String>,
    },
    /// The current call changed state. The UI renders this and nothing else.
    Call(Box<crate::calls::CallUpdate>),
    /// A group call Chirpy cannot join while [`crate::calls::GROUP_CALLS_ENABLED`] is off:
    /// ringing (`phase` is `Incoming`), so the window says who is calling and to answer on the
    /// phone, or over, so that word is taken back. It never takes the call screen.
    PhoneOnlyCall(Box<crate::calls::CallUpdate>),
    /// The devices the call screen can offer.
    CallDevices(Box<crate::calls::DeviceList>),
    /// The account's call entries, newest first, for the Calls page.
    CallLog(Vec<Message>),
    /// The account's status updates, newest first, for the Updates page.
    Statuses(Vec<StatusUpdate>),
    /// Our status post `attempt` went out: its draft can go.
    StatusPosted {
        /// The attempt this belongs to.
        attempt: u64,
    },
    /// Posting a status failed; the draft stays to retry.
    StatusFailed {
        /// The attempt this belongs to.
        attempt: u64,
        /// A description of the failure.
        error: String,
    },
    /// The picture picked for a status post, under the pick that asked, or
    /// none when the picker closed.
    StatusImagePicked {
        /// Comes back with the answer, so a late one can be told apart.
        token: u64,
        /// The file's path.
        path: Option<PathBuf>,
    },
    /// One video frame for the call screen: our own preview, the peer's picture, or both.
    CallVideo {
        /// Our own camera preview.
        local: Option<Arc<crate::image::Rgba>>,
        /// The peer's picture.
        remote: Option<Arc<crate::image::Rgba>>,
        /// Whose picture `remote` is on a group call, by chat id; `None` for the peer of a
        /// one-to-one call.
        from: Option<String>,
    },
    /// Informational toast message.
    Info(String),
    /// A decoded image ready to be written to the clipboard on the interface thread.
    ClipboardImage(Result<crate::model::DecodedImage, String>),
    /// A send was refused before anything left this computer. It returns
    /// what was being sent so the user loses neither text nor a recording.
    SendRefused {
        /// The chat concerned.
        chat: ChatId,
        /// The message being replied to, if any.
        quoting: Option<crate::model::ReplyTarget>,
        /// What was being sent.
        unsent: Unsent,
        /// Why the send was refused.
        reason: Refusal,
    },
    /// The account folders were deleted after RemoveAccount.
    AccountRemoved,
    /// Archiving or unarchiving a chat failed.
    ArchiveFailed {
        /// Whether the chat is archived.
        archived: bool,
        /// What went wrong.
        failure: ArchiveFailure,
    },
    /// An error message to show to the person.
    Error(String),
    /// A change to a group's name or photo went to WhatsApp (`saving`), or
    /// WhatsApp answered it.
    GroupSaving {
        /// The chat concerned.
        chat: ChatId,
        /// Whether the change is waiting on WhatsApp.
        saving: bool,
    },
    /// A disappearing-timer change went to WhatsApp (`saving`), or WhatsApp
    /// answered it, for a direct chat or a group. The chat keeps its current
    /// timer until the answer.
    TimerSaving {
        /// The chat concerned.
        chat: ChatId,
        /// Whether the change is waiting on WhatsApp.
        saving: bool,
    },
}

/// A change to a group's info, as sent to WhatsApp.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GroupEdit {
    /// The new subject.
    Name(String),
    /// The new description, empty when removed.
    Description(String),
    /// A new photo, or none.
    Picture {
        /// Whether the photo was removed rather than replaced.
        removed: bool,
    },
    /// The new disappearing-message duration in seconds; zero turns it off.
    Timer(u32),
}

/// WhatsApp's answer to a business request, read on the runtime and handed
/// on by the worker.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BusinessAnswer {
    /// A business profile was read.
    Profile {
        /// Whose profile.
        chat: ChatId,
        /// The profile, `None` when the number is no business.
        result: Result<Option<crate::model::BusinessProfile>, crate::model::BusinessFailure>,
    },
    /// Our own profile was written.
    Saved(Result<(), crate::model::BusinessFailure>),
    /// Our own catalog was read.
    Catalog(Result<Vec<crate::model::Product>, crate::model::CatalogFailure>),
}

/// WhatsApp's answer to a group management command, read on the runtime and
/// filed by the worker.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GroupAnswer {
    /// The answer to an invite-link request.
    Link {
        /// Whether the old link is revoked first.
        reset: bool,
        /// The outcome: the value, or a description of the failure.
        result: Result<crate::group_admin::InviteLink, crate::group_admin::Failure>,
    },
    /// The per-person answers to adding members.
    Added(Result<Vec<MemberAnswer>, crate::group_admin::Failure>),
    /// The answer to changing a group permission.
    Permission {
        /// Which group permission.
        permission: crate::group_admin::Permission,
        /// The people concerned, as chat ids.
        members: bool,
        /// The outcome: the value, or a description of the failure.
        result: Result<(), crate::group_admin::Failure>,
    },
    /// The answer to promoting, demoting or removing a member.
    Member {
        /// The member concerned.
        member: ChatId,
        /// Which change is made to the member.
        change: crate::group_admin::MemberChange,
        /// The outcome: the value, or a description of the failure.
        result: Result<Vec<MemberAnswer>, crate::group_admin::Failure>,
    },
}

/// What WhatsApp said about one person in a member change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemberAnswer {
    /// The person's canonical chat id.
    pub id: ChatId,
    /// WhatsApp's error code for them, such as "403"; `None` when accepted.
    pub error: Option<String>,
}

/// A group WhatsApp created for `Command::CreateGroup`, read on the runtime
/// and filed by the worker.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CreatedGroup {
    /// The group's canonical chat id.
    pub chat: ChatId,
    /// The group's name.
    pub subject: String,
    /// The members under canonical chat ids, ourselves included.
    pub participants: Vec<String>,
    /// Whether we are an admin, as the creator is.
    pub admin: bool,
    /// Whether only admins may edit the group's name and photo.
    pub info_locked: bool,
    /// Whether only admins can send messages.
    pub read_only: bool,
    /// Its permissions and admins.
    pub settings: crate::model::GroupSettings,
    /// When WhatsApp made it, in Unix seconds.
    pub created_at: i64,
    /// The people picked whom WhatsApp did not add. Empty when the members
    /// could not be confirmed.
    pub unadded: Vec<ChatId>,
}

/// Where a channel's picture lives on WhatsApp's media servers, as the
/// channel's metadata names it. Channels have no profile picture a contact
/// lookup would find.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChannelPicture {
    /// The full-size picture's direct path.
    pub full: Option<String>,
    /// The small preview's direct path.
    pub preview: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// Why archiving or unarchiving a chat failed.
pub enum ArchiveFailure {
    /// There is no WhatsApp connection.
    Offline,
    /// The chat could not be read from the archive.
    Read,
    /// The phone did not accept the change.
    Sync,
    /// The change could not be stored in the archive.
    Write,
}

/// Why the worker refused a send.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The chat is blocked.
    Blocked,
    /// There is no WhatsApp connection.
    Offline,
    /// The message being replied to cannot be quoted, because its row or its
    /// original protobuf is missing, unreadable, or deleted (a view-once
    /// message is quoted from its row, without one). Sending anyway
    /// would deliver the reply without its quote.
    QuoteUnavailable,
    /// View-once sends must be one photo, not a document or batch.
    UnsupportedViewOnce,
}

/// The content of a refused send.
#[derive(Clone, Debug, PartialEq)]
pub enum Unsent {
    /// Composer text in wire form, with `@user` mention tokens.
    Text(String),
    /// The spot a location was to send, so the dialog can come back with it.
    Location {
        /// The latitude in degrees.
        latitude: f64,
        /// The longitude in degrees.
        longitude: f64,
    },
    /// The samples of a voice recording.
    Voice(Vec<f32>),
    /// Files that were to be sent.
    Files {
        /// The files' paths.
        paths: Vec<PathBuf>,
        /// Whether the files go as documents.
        documents: bool,
        /// Whether it is sent as a view-once message.
        view_once: bool,
        /// The caption sent with it, if any.
        caption: Option<String>,
    },
    /// A pasted picture that was to be sent.
    Image {
        /// The width in pixels.
        width: u32,
        /// The height in pixels.
        height: u32,
        /// Straight-alpha RGBA pixels.
        rgba: Vec<u8>,
        /// Whether it is sent as a view-once message.
        view_once: bool,
        /// The caption sent with it, if any.
        caption: Option<String>,
    },
    /// A sticker.
    Sticker,
    /// A GIF.
    Gif,
    /// The MP4 of a recorded video message.
    VideoNote(Vec<u8>),
}

/// Workers without a link, for the interface's tests.
#[cfg(any(test, feature = "test-support"))]
pub mod testing {
    pub use super::worker::locked_contact_mapping_events;
}

/// Cross-thread wake handle: tells the host that events are waiting.
pub use crate::wake::{Notify, Waker};

/// UI handle to the backend runtime.
pub struct Backend {
    startup: Option<tokio::sync::oneshot::Sender<()>>,
    commands: mpsc::UnboundedSender<Command>,
    events: std::sync::mpsc::Receiver<Event>,
    thread: Option<std::thread::JoinHandle<()>>,
    offline: bool,
    #[cfg(any(test, feature = "demo"))]
    demo_commands: Option<std::sync::Mutex<Vec<Command>>>,
    #[cfg(any(test, feature = "demo"))]
    demo_events: Option<std::sync::mpsc::Sender<Event>>,
    #[cfg(any(test, feature = "demo"))]
    demo_waker: std::sync::Mutex<Waker>,
}

impl Backend {
    /// `locale` is the interface's language from the first moment: the worker
    /// opens the archive and links before it reads its first command, and it
    /// may have to say why that failed.
    ///
    /// `dialogs` shows the file choosers the account's work asks for.
    pub fn spawn(
        dirs: AccountDirs,
        locale: crate::i18n::Locale,
        waker: Waker,
        dialogs: crate::dialogs::Dialogs,
    ) -> Self {
        let (command_tx, command_rx) = mpsc::unbounded_channel();
        let (event_tx, event_rx) = std::sync::mpsc::channel();
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("chirpy-runtime")
            .enable_all()
            .build()
            .expect("unable to start the async runtime");
        let worker_commands = command_tx.clone();
        let (startup, started) = tokio::sync::oneshot::channel();
        let thread = std::thread::Builder::new()
            .name("chirpy-backend".to_string())
            .spawn(move || {
                runtime.block_on(async move {
                    if started.await.is_ok() {
                        worker::run(
                            dirs,
                            locale,
                            event_tx,
                            worker_commands,
                            command_rx,
                            waker,
                            dialogs,
                        )
                        .await;
                    }
                });
                runtime.shutdown_timeout(Duration::from_secs(3));
            })
            .expect("unable to start the backend thread");

        Self {
            startup: Some(startup),
            commands: command_tx,
            events: event_rx,
            thread: Some(thread),
            offline: false,
            #[cfg(any(test, feature = "demo"))]
            demo_commands: None,
            #[cfg(any(test, feature = "demo"))]
            demo_events: None,
            #[cfg(any(test, feature = "demo"))]
            demo_waker: Default::default(),
        }
    }

    /// Creates a disconnected backend and event sender for demos and tests.
    pub fn detached() -> (Self, std::sync::mpsc::Sender<Event>) {
        let (command_tx, _command_rx) = mpsc::unbounded_channel();
        let (event_tx, event_rx) = std::sync::mpsc::channel();
        (
            Self {
                startup: None,
                commands: command_tx,
                events: event_rx,
                thread: None,
                offline: true,
                #[cfg(any(test, feature = "demo"))]
                demo_commands: None,
                #[cfg(any(test, feature = "demo"))]
                demo_events: Some(event_tx.clone()),
                #[cfg(any(test, feature = "demo"))]
                demo_waker: Default::default(),
            },
            event_tx,
        )
    }

    /// A detached backend whose startup permit the test can watch.
    #[cfg(any(test, feature = "test-support"))]
    pub fn detached_with_startup() -> (Self, tokio::sync::oneshot::Receiver<()>) {
        let (mut backend, _) = Self::detached();
        let (startup, started) = tokio::sync::oneshot::channel();
        backend.startup = Some(startup);
        (backend, started)
    }

    /// Records commands without a runtime or network connection.
    #[cfg(any(test, feature = "test-support"))]
    pub fn recording() -> (Self, mpsc::UnboundedReceiver<Command>) {
        let (backend, inbox, _) = Self::recording_with_events();
        (backend, inbox)
    }

    /// Records commands and lets a test deliver events.
    #[cfg(any(test, feature = "test-support"))]
    pub fn recording_with_events() -> (
        Self,
        mpsc::UnboundedReceiver<Command>,
        std::sync::mpsc::Sender<Event>,
    ) {
        let (mut backend, events) = Self::detached();
        let (commands, inbox) = mpsc::unbounded_channel();
        backend.commands = commands;
        backend.offline = false;
        (backend, inbox, events)
    }

    /// Disables commands except shutdown.
    pub fn set_offline(&mut self, offline: bool) {
        self.offline = offline;
    }

    /// Whether commands are currently disabled.
    pub fn is_offline(&self) -> bool {
        self.offline
    }

    /// Queue runtime work, or handle local preview work in an offline demo.
    pub fn send(&self, command: Command) {
        if self.offline && !matches!(command, Command::Shutdown) {
            #[cfg(any(test, feature = "demo"))]
            if let Command::PreparePicturePreview {
                target,
                width,
                height,
                rgba,
            } = &command
                && let Some(events) = &self.demo_events
            {
                let (target, width, height, rgba) = (*target, *width, *height, Arc::clone(rgba));
                let events = events.clone();
                let waker = self.demo_waker();
                // Offline demos use the same command/event boundary, without a WhatsApp runtime.
                std::thread::Builder::new()
                    .name("demo-picture-preview".into())
                    .spawn(move || {
                        let image = picture_edit::preview(width, height, &rgba);
                        let _ = events.send(Event::PicturePreviewReady { target, image });
                        waker.wake();
                    })
                    .ok();
                return;
            }
            #[cfg(any(test, feature = "demo"))]
            if let Some(commands) = &self.demo_commands {
                commands
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .push(command);
            }
            return;
        }
        let _ = self.commands.send(command);
    }

    /// Wake an offline demo when its local preview worker finishes.
    #[cfg(any(test, feature = "demo"))]
    pub fn attach_demo_waker(&self, waker: Waker) {
        *self.demo_waker.lock().unwrap_or_else(|p| p.into_inner()) = waker;
    }

    #[cfg(any(test, feature = "demo"))]
    fn demo_waker(&self) -> Waker {
        self.demo_waker
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }

    /// Captures real UI commands for an offline demo's local responder.
    #[cfg(any(test, feature = "demo"))]
    pub fn record_demo_commands(&mut self) {
        assert!(self.offline && self.thread.is_none());
        self.demo_commands = Some(Default::default());
    }

    /// The commands a demo backend recorded since the last call.
    #[cfg(any(test, feature = "demo"))]
    pub fn take_demo_commands(&self) -> Vec<Command> {
        self.demo_commands
            .as_ref()
            .map_or_else(Vec::new, |commands| {
                std::mem::take(&mut *commands.lock().unwrap_or_else(|p| p.into_inner()))
            })
    }

    /// Delivers `event` to the window as the worker would, for an offline
    /// demo playing the other side of a call.
    #[cfg(any(test, feature = "demo"))]
    pub fn deliver_demo_event(&self, event: Event) {
        if let Some(events) = &self.demo_events {
            let _ = events.send(event);
            self.demo_waker().wake();
        }
    }

    /// Takes every event the runtime has queued.
    pub fn poll(&self) -> Vec<Event> {
        self.events.try_iter().collect()
    }

    /// Start database migrations only after the first window frame has been
    /// acknowledged by the update helper. Dropping this permit cancels startup.
    pub fn take_startup(&mut self) -> Option<tokio::sync::oneshot::Sender<()>> {
        self.startup.take()
    }

    /// Asks the runtime to stop, without waiting for it.
    pub fn request_shutdown(&mut self) {
        self.startup.take();
        self.send(Command::Shutdown);
    }

    /// Stops the runtime and waits for it, however long that takes, as
    /// removing an account must before deleting its files.
    pub fn shutdown(&mut self) {
        self.request_shutdown();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }

    /// Waits for a runtime asked to stop until `deadline`, and leaves it to
    /// end with the process after that. Quitting must not hang on archive
    /// work: the window is gone, and the tray's Show did nothing for as long
    /// as the first sync took (#839). The archive is SQLite, so writes cut
    /// short roll back. False when the runtime was still running.
    pub fn wait_for_shutdown(&mut self, deadline: Instant) -> bool {
        let Some(thread) = self.thread.take() else {
            return true;
        };
        while !thread.is_finished() {
            if Instant::now() >= deadline {
                tracing::warn!("the backend was still busy when Chirpy quit");
                return false;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let _ = thread.join();
        true
    }
}
