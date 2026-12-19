//! What a view asks the app to do. Views push these; `App::apply` carries
//! them out after the frame.

use std::path::PathBuf;

use crate::model::*;

#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    FetchBlocklist,
    SetBlocked {
        chat: ChatId,
        blocked: bool,
    },
    Open(Page),
    /// Opens settings, or closes them when they are already showing.
    ToggleSettings,
    /// Steps back to the previously visited page, chat, or dialog, as a
    /// browser's back button does.
    NavigateBack,
    /// Steps forward again after a back step.
    NavigateForward,
    OpenChat(ChatId),
    /// Starts a voice call with the chat: the person, or everyone in a group.
    StartCall(ChatId),
    /// Starts a video call with the chat: the person, or everyone in a group.
    StartVideoCall(ChatId),
    /// Picks a call history row on the Calls page: its chat opens beside the
    /// list at the call, with the chat's own call buttons in its header.
    /// Carries the row's first call, which picks the row out.
    PickCall {
        chat: ChatId,
        message: String,
    },
    /// Opens the new-call list over the Calls list, or closes it.
    ShowNewCall(bool),
    /// Opens one poster's statuses in the Updates page's viewer.
    OpenStatusSender(ChatId),
    /// Closes the status viewer.
    CloseStatusViewer,
    /// Steps through the open poster's statuses.
    NextStatus,
    PreviousStatus,
    /// Opens the status composer, or closes it.
    ComposeStatus,
    /// Posts the composer's text status on its background.
    PostStatusText {
        text: String,
        background: u32,
    },
    /// Picks a picture for the status composer.
    PickStatusImage,
    /// Posts the composer's picture with its caption.
    PostStatusImage {
        path: PathBuf,
        caption: Option<String>,
    },
    /// The viewer shows this status: it is marked viewed here and on
    /// WhatsApp, if the window shows it to the person.
    MarkStatusViewed {
        id: String,
        sender: ChatId,
    },
    /// Downloads a status picture or video again, after a failure.
    RetryStatusMedia {
        id: String,
    },
    /// The viewer shows a video status that has not downloaded yet: it is
    /// asked for once.
    FetchStatusVideo {
        id: String,
    },
    /// Answers the ringing incoming call.
    AnswerCall,
    /// Declines the ringing incoming call.
    DeclineCall,
    /// Ends the current call.
    HangupCall,
    /// Mutes or unmutes the current call's microphone.
    SetCallMuted(bool),
    /// Turns the current call's camera on or off.
    SetCallCamera(bool),
    /// Rebinds the current call's microphone; `None` is the system default.
    SetCallMicrophone(Option<String>),
    /// Rebinds the current call's speaker; `None` is the system default.
    SetCallSpeaker(Option<String>),
    /// Switches the current call's camera node.
    SetCallCameraDevice(Option<String>),
    /// Steps away from the full call screen without ending the call.
    LeaveCallSurface,
    /// Opens the full call screen again.
    ReturnToCall,
    /// Takes the call surface full screen, or leaves full screen again. The window moves; the call
    /// does not.
    ToggleCallFullscreen,
    /// Creates and opens a chat for a contact without one.
    StartChat {
        id: ChatId,
        name: String,
        dismiss_dialog: bool,
    },
    /// Puts a template in the named chat's composer without sending it, the
    /// way a share link's `text=` asks. Carries the chat it belongs to, since
    /// a chat the app refuses to open must not put its text in another one.
    PrefillComposer {
        chat: ChatId,
        text: String,
    },
    /// Opens a chat at a message search result.
    OpenMessage {
        chat: ChatId,
        message: String,
    },
    /// Opens the search pane beside the open chat, or focuses its field.
    OpenChatSearch,
    /// Closes the pane and drops its query and day.
    CloseChatSearch,
    /// Opens the info panel beside the conversation for a chat or a group
    /// member, on its overview.
    OpenInfo(ChatId),
    CloseInfo,
    /// Moves the open info panel between its overview and its media view.
    ShowInfo(InfoView),
    /// Asks the worker again for the panel's listing after it failed.
    RetryInfoMedia,
    /// Closes the contact name editor without saving.
    CloseContactEdit,
    /// Replaces the query of the open chat's search.
    ChatSearch(String),
    /// Restricts the in-chat search to a local calendar day.
    SetChatSearchDay(Option<jiff::civil::Date>),
    CloseChat,
    SendText {
        chat: ChatId,
        text: String,
        /// Quoted message id.
        quoting: Option<crate::model::ReplyTarget>,
    },
    /// Sends a spot as a location message.
    SendLocation {
        chat: ChatId,
        latitude: f64,
        longitude: f64,
        /// Quoted message, in this chat or, for a private reply, in its group.
        quoting: Option<ReplyTarget>,
    },
    ReplyInteractive {
        chat: ChatId,
        message: String,
        button: usize,
        choice: Option<usize>,
    },
    CreatePoll {
        chat: ChatId,
        draft: PollDraft,
    },
    RefreshPoll {
        chat: ChatId,
        message: String,
    },
    VotePoll {
        chat: ChatId,
        message: String,
        choices: Vec<usize>,
    },
    /// Updates our typing state in a chat.
    Composing {
        chat: ChatId,
        composing: bool,
    },
    MarkRead(ChatId),
    /// Marks a read chat unread, here and on the phone; does not invent a
    /// pending count.
    MarkUnread(ChatId),
    /// Pages older messages from the archive, then the phone. `explicit` when
    /// the reader scrolled to the top, rather than a short chat filling its
    /// view: only the reader's own requests report a phone that is silent.
    LoadOlder {
        chat: ChatId,
        explicit: bool,
    },
    /// Requests messages older than the local archive, for the reader.
    FetchOlder(ChatId),
    ReloadHistory {
        chat: ChatId,
        message: String,
    },
    Download {
        /// The reader asked for it (a click, a menu item): exempt from the
        /// automatic download limit.
        manual: bool,
        card: Option<usize>,
        chat: ChatId,
        message: String,
    },
    /// A downloaded picture or sticker at `path` could not be drawn: its file
    /// is gone, and it downloads again like any other attachment, or it does
    /// not decode, and its bubble offers a retry.
    UnreadableMedia {
        chat: ChatId,
        message: String,
        path: PathBuf,
    },
    /// Downloads a motion photo's clip.
    DownloadMotion {
        chat: ChatId,
        message: String,
    },
    /// Plays a motion photo's clip over its photo, downloading it first, or
    /// goes back to the photo.
    ToggleMotion {
        chat: ChatId,
        message: String,
    },
    /// Plays or pauses a downloaded voice or audio message.
    PlayVoice {
        message: String,
        path: PathBuf,
    },
    /// Seeks to a fraction from 0 to 1 and starts playback.
    SeekVoice {
        message: String,
        path: PathBuf,
        fraction: f32,
    },
    /// Plays or pauses the clip in the player from the bar another chat
    /// shows it in.
    ToggleVoice,
    /// Stops the clip in the player.
    StopVoice,
    /// Sets the voice playback speed to one of the supported speeds.
    SetVoiceSpeed(f32),
    /// Plays or pauses a downloaded video inside its message.
    PlayVideo {
        message: String,
        path: PathBuf,
    },
    /// Plays a video in the open chat once its download finishes.
    PlayVideoWhenDownloaded(String),
    /// Jumps to a fraction from 0 to 1 of the playing video.
    SeekVideo {
        message: String,
        fraction: f32,
    },
    /// Mutes or unmutes video playback.
    ToggleVideoSound,
    /// Plays videos at the next of 1x, 1.5x and 2x.
    CycleVideoSpeed,
    /// Plays a downloaded video, or a motion photo's clip (`message` is then
    /// the photo), in the full-window viewer, starting it if it is not the
    /// one loaded. Closing the viewer puts a video back in its message.
    ExpandVideo {
        message: String,
        path: PathBuf,
    },
    /// Starts, cancels, or sends a voice recording.
    StartRecording,
    CancelRecording,
    SendRecording,
    /// Drops a voice message the worker refused to send.
    DiscardUnsentVoice,
    /// Opens a downloaded image in Chirpy's native preview. Only the file
    /// extension and existence are checked here, and anything else opens
    /// externally; an image that then fails to decode shows a message with an
    /// Open externally button inside the preview.
    PreviewImage {
        path: PathBuf,
        /// The chat whose album the viewer browses from here.
        chat: ChatId,
        /// The message this picture came from, so the album can be positioned.
        message: String,
        /// Which of an interactive message's pictures, as `MediaItem::card`.
        card: Option<usize>,
    },
    /// Moves the viewer to the next (`1`) or previous (`-1`) item of the album:
    /// the Right and Left arrow keys, and the arrows over the picture.
    ViewerStep(i8),
    /// Shows one item of the album the viewer already has, by message id.
    ViewImage {
        message: String,
        /// Which of an interactive message's pictures, as `MediaItem::card`.
        card: Option<usize>,
    },
    ZoomImageIn,
    /// Scales the previewed image by a factor, as the wheel or a pinch asks.
    ZoomImageBy(f32),
    /// Shows the previewed image at its original size.
    ImageActualSize,
    ZoomImageOut,
    FitImage,
    CloseImagePreview,
    /// Shows a downloaded sticker large, with a favorite toggle.
    PreviewSticker(PathBuf),
    CloseStickerPreview,
    OpenFile(PathBuf),
    /// Opens Chirpy's log, or shows it in its folder when no application
    /// takes it, and says so when neither works.
    OpenLog(PathBuf),
    OpenFolder(PathBuf),
    ShowFileInFolder {
        chat: ChatId,
        message: String,
        path: PathBuf,
    },
    /// Saves a copy of a downloaded attachment where the person chooses.
    ExportChat {
        chat: ChatId,
        include_media: bool,
    },
    CancelChatExport,
    SaveAttachmentAs {
        path: PathBuf,
        name: String,
    },
    /// Saves a group of downloaded album attachments into one chosen folder.
    SaveAttachments {
        files: Vec<(PathBuf, String)>,
    },
    OpenUrl(String),
    /// Joins a call link once its confirmation is accepted.
    JoinCallLink {
        token: String,
        video: bool,
    },
    CopyText(String),
    CopyImage(PathBuf),
    /// Closes the toast at this index. Only errors wait to be dismissed.
    DismissToast(usize),
    /// Starts a reply to a message in the open chat.
    Reply(String),
    /// Opens the group sender's direct chat with this message quoted.
    ReplyPrivately {
        chat: ChatId,
        message: String,
    },
    CancelReply,
    /// Stops sending the file with this upload id.
    CancelUpload(u64),
    /// Takes away the link preview above the composer, for its link only:
    /// the message goes without one.
    DismissLinkPreview,
    /// Starts selecting messages in the open chat with none picked yet.
    StartSelection,
    /// Adds a chat to the forwarding dialog's recipients or removes it,
    /// within the forwarding limit. Nothing is sent.
    ToggleForwardRecipient(ChatId),
    /// Shows the chosen recipients for confirmation (two or more).
    ReviewForward,
    /// Returns from the confirmation to the recipient list, keeping it.
    BackToForwardSelection,
    /// Forwards to the chosen recipients: one at once, several after
    /// their confirmation.
    ConfirmForward,
    /// Starts selecting messages in the open chat, beginning with this one.
    SelectMessage(String),
    /// Adds a message to the selection or removes it.
    ToggleSelected(String),
    /// Selects every message from the last one clicked to this one.
    SelectRange(String),
    /// Selects the messages a mouse drag has swept, from the row it began on
    /// to the row under the pointer, starting a selection if none was open.
    SweepMessages {
        anchor: String,
        to: String,
    },
    /// The mouse button that swept messages was released.
    EndSweep,
    /// Leaves selection mode.
    CancelSelection,
    /// Loads an outgoing message into the composer for editing.
    Edit(String),
    CancelEdit,
    /// Revokes an outgoing message for everyone. The chat travels with the
    /// message because the reader may switch chats before confirming.
    DeleteForEveryone {
        chat: ChatId,
        id: String,
    },
    /// Deletes a message locally, in the chat it belongs to.
    DeleteForMe {
        chat: ChatId,
        id: String,
    },
    /// Stars or unstars one message from its bubble's menu.
    SetStar {
        chat: ChatId,
        message: String,
        starred: bool,
    },
    /// Opens the attachment picker for the current chat. With `documents`
    /// the picked files go as documents, pictures included.
    Attach {
        documents: bool,
    },
    /// Opens the camera to take a photo for the open chat.
    OpenCamera,
    /// Closes the camera without taking a photo.
    CloseCamera,
    /// Stages the camera's current frame as a photo and opens the cropper
    /// on it, closing the camera.
    TakePhoto,
    /// Opens or closes the composer tools menu.
    SetComposerTools(bool),
    SendFiles(Vec<PathBuf>),
    /// Clipboard image as straight-alpha RGBA.
    PasteImage {
        width: usize,
        height: usize,
        rgba: Vec<u8>,
    },
    /// Toggles a picker tab.
    TogglePicker(PickerTab),
    ClosePicker,
    /// Opens the full emoji picker to react to a message. `beside_menu` keeps
    /// the message's context menu open next to it, as when the picker comes
    /// from the menu's "+"; the hover button opens the picker alone.
    /// `from_list`: opened by the message list's E, so closing the picker
    /// returns focus to the list.
    OpenReactionPicker {
        chat: ChatId,
        message: String,
        beside_menu: bool,
        from_list: bool,
    },
    /// Inserts an emoji at the composer cursor.
    InsertEmoji(String),
    /// Replaces an active `:query` with its selected emoji.
    InsertEmojiCompletion {
        emoji: String,
        start: usize,
        end: usize,
    },
    CloseEmojiSuggestions,
    /// Replaces the active `@` query with a selected group member.
    InsertMention {
        id: String,
        name: String,
        start: usize,
        end: usize,
    },
    CloseMentions,
    SendSticker(PathBuf),
    /// Saves a sticker for the picker.
    SaveSticker(PathBuf),
    /// Removes a saved sticker.
    ForgetSticker(PathBuf),
    /// Takes a sticker out of Recent.
    RemoveRecentSticker(PathBuf),
    /// Imports a sticker pack from a signal.art link.
    ImportStickerUrl(String),
    /// Selects and imports a .wastickers or zip file.
    PickStickerArchive,
    /// Deletes a pack directory.
    DeleteStickerPack(PathBuf),
    /// Creates a local sticker pack.
    CreateStickerPack(String),
    /// Shows one list in the sticker tab.
    SelectStickerShelf(StickerShelf),
    /// Opens a sticker pack shared in the open chat.
    ViewStickerPack(String),
    /// Adds the sticker pack being viewed to the packs here.
    AddStickerPack,
    /// Sends a pack to the open chat as a WhatsApp sticker pack.
    ShareStickerPack(PathBuf),
    /// Chooses a picture for the sticker maker.
    PickStickerPicture,
    /// Makes the drafted sticker, then sends it to the open chat or adds it
    /// to favorites.
    MakeSticker {
        send: bool,
    },
    /// Files a sticker into a local pack, or takes it out of it.
    SetStickerPack {
        pack: PathBuf,
        sticker: PathBuf,
        member: bool,
    },
    /// Opens the contact-name editor for `id`, prefilled with `name` and
    /// split as the contact's saved first name says.
    EditContact {
        id: String,
        name: String,
    },
    /// Saves a contact through WhatsApp contact sync. `first` is the short
    /// display name and `last` completes the full name.
    SaveContact {
        id: String,
        first: String,
        last: String,
    },
    /// Checks a number, optionally saves it, and opens its chat.
    /// `to_phone` is the dialog's "Save to phone" choice; `None` uses the
    /// last one.
    NewContact {
        phone: String,
        first: String,
        last: String,
        to_phone: Option<bool>,
    },
    /// Searches GIFs or lists trending results for an empty query.
    SearchGifs(String),
    MoreGifs,
    /// Wraps the selected character range in WhatsApp markup.
    FormatComposer {
        format: ComposerFormat,
        start: usize,
        end: usize,
    },
    /// Copies the composer's selected character range.
    CopyComposer {
        start: usize,
        end: usize,
    },
    /// Copies and removes the composer's selected character range.
    CutComposer {
        start: usize,
        end: usize,
    },
    /// Selects the composer's whole draft.
    SelectComposerAll,
    /// Pastes the clipboard into the composer through the keyboard path.
    PasteComposer,
    /// Fetches one GIF result's animated preview when its tile shows.
    FetchGifAnimation {
        id: String,
        url: String,
        extension: String,
    },
    SendGif(Gif),
    React {
        chat: ChatId,
        message: String,
        emoji: String,
    },
    SetArchived(ChatId, bool),
    /// Leaves a group or a channel. `archive` also hides the chat in Archived.
    LeaveGroup {
        chat: ChatId,
        archive: bool,
    },
    /// Deletes a chat here and on the phone.
    DeleteChat(ChatId),
    /// Clears a chat's messages here and on the phone, keeping the chat.
    ClearChat(ChatId),
    SetPinned(ChatId, bool),
    /// Pins or unpins one message for everyone in the chat.
    SetMessagePinned {
        chat: ChatId,
        message: String,
        pinned: bool,
    },
    /// Marks a chat as a favorite, or removes the mark, here and on the phone.
    SetFavorite(ChatId, bool),
    ShowDialog(Dialog),
    CloseDialog,
    ToggleSidebar,
    SetChatFilter(ChatFilter),
    /// Picks the chip the Calls page's history shows.
    SetCallFilter(CallFilter),
    /// Picks the label the chat list shows; `None` shows every chat.
    SelectLabel(Option<String>),
    /// Refreshes WhatsApp Communities and their linked subgroups from the server.
    RefreshCommunities,
    /// Selects a community in the Communities tab, or clears the selection.
    SelectCommunity(Option<ChatId>),
    /// Opens the Communities tab focused on a specific community.
    OpenCommunity(ChatId),
    /// Joins a subgroup inside a community.
    JoinCommunitySubgroup {
        community: ChatId,
        subgroup: ChatId,
    },
    /// Replaces the labels worn by one chat.
    SetChatLabels {
        chat: ChatId,
        labels: Vec<String>,
    },
    /// Creates a label from the name and colour in the manager dialog.
    CreateLabel {
        name: String,
        color_hex: String,
    },
    /// Renames and recolours a label.
    UpdateLabel {
        id: String,
        name: String,
        color_hex: String,
    },
    /// Deletes a label and takes it off every chat.
    DeleteLabel(String),
    /// Shows or leaves the archived chats.
    ShowArchived(bool),
    /// Shows or hides the starred messages in the left panel.
    ToggleStarred,
    /// Shows or leaves the unread chats of every account, in the left panel.
    ShowAllUnread(bool),
    /// Opens a chat listed among every account's unread ones, in its own
    /// account.
    OpenUnreadIn {
        account: AccountId,
        chat: ChatId,
    },
    /// Mutes (`true`) or unmutes every followed channel.
    MuteAllChannels(bool),
    /// Joins the group of the invite being previewed.
    JoinGroup,
    /// Gives the New chat dialog's contacts check boxes, to make a group.
    StartNewGroup,
    /// Picks someone for the new group, or lets them go.
    ToggleNewGroupMember(ChatId),
    /// From choosing the new group's members to naming it.
    NewGroupNext,
    /// One step back: from naming to choosing, from choosing to the list.
    NewGroupBack,
    /// Asks for a photo for the new group.
    PickNewGroupPicture,
    RemoveNewGroupPicture,
    /// Creates the group the New chat dialog put together.
    CreateGroup,
    /// Asks WhatsApp for a group's invite link, for the info panel.
    FetchInviteLink(ChatId),
    /// Copies the group's invite link, once it is known, with a toast.
    CopyInviteLink(ChatId),
    /// Revokes the group's invite link; WhatsApp answers with a new one.
    ResetInviteLink(ChatId),
    /// Adds the people picked in the Add members dialog to its group.
    AddGroupMembers,
    /// Changes one of the group's permissions: `members` true lets every
    /// member, false only admins (for approval: true turns it on).
    SetGroupPermission {
        chat: ChatId,
        permission: crate::group_admin::Permission,
        members: bool,
    },
    /// Makes a member an admin, dismisses one, or removes them.
    ChangeGroupMember {
        chat: ChatId,
        member: ChatId,
        change: crate::group_admin::MemberChange,
    },
    /// A chat opened from the main list, kept there under the Unread filter.
    KeepUnread(ChatId),
    /// Focuses the chat-list search and leaves the open chat alone.
    FocusChatList,
    FocusSearch,
    /// Focuses the search field on the Settings page.
    FocusSettingsSearch,
    /// Filters the Settings page to the rows matching this text.
    SearchSettings(String),
    FocusComposer,
    SetShortcutHints(bool),
    DismissChatLockHint,
    OpenLockedFolder,
    UnlockLockedFolder(String),
    CreateChatLockCode(String),
    MessageYourself,
    CloseLockedFolder,
    SetChatLockCode(Option<String>),
    ScrollToBottom,
    /// Scrolls the open chat by about a page, or to the top of its history.
    ScrollPage(Scroll),
    /// Moves the open chat's current message, from its focused message list.
    MessageCursor(crate::ui::list_nav::Step),
    /// Gives the open chat's message list keyboard focus.
    FocusMessages,
    /// Makes a clicked message the open chat's current message and gives
    /// the list focus, without the ring a keyboard move shows.
    PointMessage(String),
    /// Opens a message's context menu in the open chat, from the keyboard.
    OpenMessageMenu(String),
    /// The menu asked for by `OpenMessageMenu` is open: stop asking, so it
    /// opens once and closes as any menu does.
    MessageMenuOpened,
    /// Scrolls the open chat to a message.
    ScrollTo(String),
    /// Goes to a replied message from the keys: as `ScrollTo`, but the
    /// message list moves only once the message is loaded.
    GoToReplied(String),
    /// Updates chat-list search text.
    Search(String),
    ShowUpdate,
    CloseUpdate,
    DownloadUpdate,
    InstallUpdate,
    SetTheme(crate::settings::ThemeChoice),
    /// Draws the interface in the platform's font or in the bundled Inter.
    SetFont(crate::settings::FontChoice),
    /// Windows and Linux: draws Chirpy's own title bar and window buttons
    /// (`true`) or the desktop's. Decorations are fixed when a window is
    /// made, so the window is replaced.
    SetCustomTitlebar(bool),
    SetInterfaceLanguage(Option<crate::i18n::Locale>),
    SetCustomTheme(String),
    SetWallpaperColor(crate::settings::WallpaperColor),
    SetWallpaperDoodles(bool),
    /// Asks for an image to use as the chat wallpaper.
    PickWallpaperImage,
    /// Goes back to the wallpaper colour and deletes the copied image.
    RemoveWallpaperImage,
    ReloadThemes,
    OpenThemesFolder,
    SettingsChanged,
    /// Writes one WhatsApp account privacy category on the phone.
    SetAccountPrivacy {
        kind: crate::privacy::PrivacyKind,
        choice: crate::privacy::PrivacyChoice,
    },
    /// Registers or removes the login entry that starts Chirpy in the tray.
    SetStartWithSystem(bool),
    /// Sets the sound for mentions and replies to us (`true`) or for
    /// other new messages.
    SetNotificationSound {
        mention: bool,
        sound: NotificationSound,
    },
    /// Asks for an audio file to use as a notification sound.
    PickNotificationSound {
        mention: bool,
    },
    /// Sets a chat's own notification sound; `None` follows Settings.
    SetChatSound {
        chat: ChatId,
        sound: Option<NotificationSound>,
    },
    /// Asks for an audio file for one chat's notifications.
    PickChatSound(ChatId),
    /// Sets a chat's own voice message speed; `None` follows Settings.
    SetChatVoiceSpeed {
        chat: ChatId,
        speed: Option<f32>,
    },
    /// Changes a chat's disappearing-message timer; `0` turns it off.
    SetDisappearingTimer {
        chat: ChatId,
        seconds: u32,
    },
    /// Asks for a folder for new downloads.
    PickDownloadFolder,
    /// Changes our display name and About text; `None` keeps the current one.
    SetProfile {
        name: Option<String>,
        about: Option<String>,
    },
    /// Asks for a picture and makes it our profile picture.
    PickProfilePicture,
    /// Opens the group name editor in the group info dialog, starting from
    /// the current name.
    EditGroupName(String),
    /// Closes the group name editor without renaming.
    CloseGroupName,
    /// Renames a group on WhatsApp; the editor closes.
    SetGroupName {
        chat: ChatId,
        name: String,
    },
    /// Opens the group description editor, holding the current text.
    EditGroupDescription(String),
    /// Closes the group description editor without changing it.
    CloseGroupDescription,
    /// Changes a group's description on WhatsApp; the editor closes. Empty
    /// text removes it.
    SetGroupDescription {
        chat: ChatId,
        description: String,
    },
    /// Asks for a picture and makes it the group's photo.
    PickGroupPicture(ChatId),
    /// Removes the group's photo.
    RemoveGroupPicture(ChatId),
    /// Sets or resets (`None`) the folder for new downloads.
    SetDownloadFolder(Option<PathBuf>),
    /// Keeps archived chats archived when a new message comes, or not.
    SetKeepChatsArchived(bool),
    /// Saves the proxy setting and reconnects. Empty follows the environment.
    SetProxy(String),
    /// Plays a notification sound once, as a preview.
    PreviewSound(NotificationSound),
    ZoomBy(f32),
    ResetZoom,
    /// Requests a pairing code for a phone number.
    PairWithPhone(String),
    /// Unlinks the device remotely and locally.
    Unlink,
    /// Hides everything behind the app lock, when a password is set.
    LockApp,
    /// Tries the password typed on the lock screen.
    UnlockApp,
    /// Opens (`true`) or closes the lock screen's question about unlinking.
    ForgotAppPassword(bool),
    /// Unlinks this computer from the lock screen. The lock lifts, and its
    /// password is forgotten, once WhatsApp has unlinked it.
    UnlinkLockedApp,
    /// Opens a password form in Settings, or closes it with `None`.
    AppLockForm(Option<crate::app_lock::FormMode>),
    /// Submits the Settings password form.
    SubmitAppLockForm,
    /// How long Chirpy may go unused before it locks.
    SetAutoLock(crate::settings::AutoLock),
    Reconnect,
    /// Sets aside an archive whose key is gone and links again.
    StartOverArchive,
    Quit,
    /// Shows the window, creating it when running headless.
    ShowWindow,
    /// Closes the window while keeping the app in the tray.
    HideWindow,
    /// Applies the configured close-button behavior.
    CloseWindow,
    /// Shows another linked account in the window.
    SwitchAccount(AccountId),
    /// Moves to the next (`1`) or previous (`-1`) account, wrapping round.
    CycleAccount(i8),
    /// Starts linking another number beside the ones already here.
    AddAccount,
    /// Leaves an account being added before it was linked.
    CancelAddAccount,
    /// Unlinks an account and deletes what is stored here for it.
    RemoveAccount(AccountId),
    /// Deletes one account's cached attachments, never its archive.
    ClearMediaCache(AccountId),
    /// Turns one account's desktop notifications on or off, from the account
    /// switcher, without showing that account. It stays linked either way.
    SetAccountNotifications(AccountId, bool),
    /// Mutes until Unix time, indefinitely with `Some(0)`, or unmutes with `None`.
    SetMuted(ChatId, Option<i64>),
    /// Moves a chat into or out of the locked folder.
    SetLocked(ChatId, bool),
    /// Sends pending attachments with the composer text as caption.
    SendPending {
        /// Account and mentions captured when the composer queues the send.
        account: AccountId,
        chat: ChatId,
        caption: String,
        mentions: Vec<ComposerMention>,
    },
    /// Removes one pending attachment.
    RemovePending(usize),
    /// Sends the one eligible staged photo as a WhatsApp view-once message.
    SetPendingViewOnce(bool),
    /// Opens the cropper on a staged picture.
    EditPicture(AttachmentId),
    /// Keeps the crop and the turn, replacing the staged picture.
    ApplyPictureEdit,
    /// Closes the cropper, leaving the staged picture as it was.
    CancelPictureEdit,
    /// Removes all pending attachments and keeps the composer draft.
    ClearPending,
}
