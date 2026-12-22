//! The one call a window shows, across every linked number.
//!
//! Each number's worker owns at most one call; the window owns at most one
//! across them all. This is the window's side: which update is the call on
//! screen, which is stale or another number's, when an offer to a second
//! number is declined, how long a finished call stays to say how it ended,
//! and which tone plays. It draws nothing: an interface feeds it the
//! workers' [`CallUpdate`]s and the reader's actions, and draws what it
//! holds.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crate::backend::Command;
use crate::call_tones::Tone;
use crate::calls::{
    CallOutcome, CallPhase, CallUpdate, DeviceKind, GroupCall, PeerAudio, SilenceReason,
    next_generation,
};
use crate::i18n::{Locale, gettext};
use crate::model::{AccountId, CallDirection, ChatId, ChatKind};

/// How long a call that ended stays on screen to say how.
pub const FAREWELL: Duration = Duration::from_millis(1500);

/// How long a call may stay "Connecting…" before the window gives up on an
/// answer that never came. Placing checks the devices (the first use on
/// macOS asks permission) and the peer's devices, so this is generous.
pub const PLACING_TIMEOUT: Duration = Duration::from_secs(60);

/// What an interface does after [`CallScreen::apply`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Applied {
    /// Send [`Command::DeclineCall`] to the number the update came from: it
    /// is an offer to a second number while a call is up.
    pub decline: bool,
    /// A call to us has just started ringing: announce it.
    pub ringing: bool,
    /// The call that was announced no longer rings: take its notification
    /// back, for this number and chat.
    pub stop_announcing: Option<(AccountId, String)>,
}

/// The call on screen and what the window remembers about it.
#[derive(Default)]
pub struct CallScreen {
    call: Option<CallUpdate>,
    account: Option<AccountId>,
    /// The call the reader hung up or declined here: the worker's last
    /// words about it are not drawn.
    dismissed: Option<u64>,
    /// Set to stop a call still being placed from being offered.
    cancel: Option<Arc<AtomicBool>>,
    placed: Option<Instant>,
    /// When a finished call leaves the screen.
    until: Option<Instant>,
    /// The ringing call that was announced.
    announced: Option<u64>,
    /// The ringing call whose ringtone may sound.
    rings: Option<u64>,
    /// The call Answer was sent for, so it is sent once.
    answering: Option<u64>,
    /// The reader stepped away from the call screen.
    pub hidden: bool,
}

impl CallScreen {
    /// The call on screen, live or saying how it ended.
    pub fn call(&self) -> Option<&CallUpdate> {
        self.call.as_ref()
    }

    /// The number the call is on.
    pub fn account(&self) -> Option<&AccountId> {
        self.account.as_ref()
    }

    /// Whether a call is up or ringing, on any number.
    pub fn live(&self) -> bool {
        self.call.as_ref().is_some_and(|call| call.phase.is_live())
    }

    /// Whether this chat of this number has the live call.
    pub fn live_in(&self, account: &AccountId, chat: &str) -> bool {
        self.account.as_ref() == Some(account)
            && self
                .call
                .as_ref()
                .is_some_and(|call| call.chat == chat && call.phase.is_live())
    }

    /// Whether the full call screen is up: a live call the reader has not
    /// stepped away from, or one saying how it ended. A ringing call shows
    /// as a prompt to answer instead.
    pub fn open(&self) -> bool {
        self.call
            .as_ref()
            .is_some_and(|call| call.phase != CallPhase::Incoming)
            && !self.hidden
    }

    /// Applies one update from `account`'s worker at `now`. `audible` says
    /// whether a call that starts ringing may sound its ringtone (the
    /// chat is not muted and sounds are on).
    pub fn apply(
        &mut self,
        account: &AccountId,
        update: CallUpdate,
        audible: bool,
        now: Instant,
    ) -> Applied {
        let mut applied = Applied::default();
        let other_account = self
            .account
            .as_ref()
            .is_some_and(|current| current != account);
        if other_account && self.live() {
            // One call at a time: an offer to another number while a call is
            // up is declined there, and its later updates are not this call's.
            applied.decline = update.phase == CallPhase::Incoming;
            return applied;
        }
        if self.dismissed == Some(update.generation) {
            return applied;
        }
        if !other_account && let Some(current) = &self.call {
            // An older call's update is stale, except that a call to us takes
            // the place of one only being placed: the worker refuses that one
            // as busy.
            if current.generation > update.generation && current.phase != CallPhase::Placing {
                return applied;
            }
            // The end of a call other than the live one on screen is not
            // drawn over it.
            if !update.phase.is_live()
                && current.generation != update.generation
                && current.phase.is_live()
            {
                return applied;
            }
        }
        if update.phase != CallPhase::Placing {
            self.placed = None;
        }
        if update.phase != CallPhase::Incoming && self.announced == Some(update.generation) {
            self.announced = None;
            applied.stop_announcing = Some((account.clone(), update.chat.clone()));
        }
        let ringing = update.phase == CallPhase::Incoming
            && self
                .call
                .as_ref()
                .is_none_or(|current| current.generation != update.generation);
        let finished = !update.phase.is_live();
        let was_live = self.live() && !other_account;
        if finished || update.direction == CallDirection::Incoming {
            self.cancel = None;
        }
        let generation = update.generation;
        self.call = Some(update);
        self.account = Some(account.clone());
        if finished {
            if !was_live && self.until.is_none() {
                // Nothing was drawn for this call: nothing to take down.
                self.clear();
                return applied;
            }
            self.until = Some(now + FAREWELL);
        } else {
            self.until = None;
            if !was_live {
                self.hidden = false;
            }
        }
        if ringing {
            applied.ringing = true;
            self.announced = Some(generation);
            if audible {
                self.rings = Some(generation);
            }
        }
        applied
    }

    /// Places a call to `chat` on `account`: the screen shows it at once,
    /// and the returned command goes to that number's worker. `None` while
    /// another call is live.
    pub fn place(
        &mut self,
        account: &AccountId,
        chat: ChatId,
        video: bool,
        now: Instant,
    ) -> Option<Command> {
        if self.live() {
            return None;
        }
        let generation = next_generation();
        let cancel = Arc::new(AtomicBool::new(false));
        let mut placing = CallUpdate::placing(generation, chat.to_string(), video);
        if ChatKind::from_id(&chat) == ChatKind::Group {
            placing.group = Some(GroupCall::default());
        }
        self.apply(account, placing, false, now);
        self.cancel = Some(Arc::clone(&cancel));
        self.placed = Some(now);
        Some(Command::StartCall {
            chat,
            video,
            generation,
            cancel,
        })
    }

    /// Joins the call link `token` on `account`, drawn as connecting at once
    /// as a placed call is. The call has no chat and is a group call by
    /// link ([`GroupCall::link`]). `None` while another call is live.
    pub fn place_link(
        &mut self,
        account: &AccountId,
        token: String,
        video: bool,
        now: Instant,
    ) -> Option<Command> {
        if self.live() {
            return None;
        }
        let generation = next_generation();
        let cancel = Arc::new(AtomicBool::new(false));
        let mut placing = CallUpdate::placing(generation, String::new(), video);
        placing.group = Some(GroupCall {
            link: true,
            ..GroupCall::default()
        });
        self.apply(account, placing, false, now);
        self.cancel = Some(Arc::clone(&cancel));
        self.placed = Some(now);
        Some(Command::JoinCallLink {
            token,
            video,
            generation,
            cancel,
        })
    }

    /// Whether Answer should go out now: once per call.
    pub fn answer(&mut self) -> bool {
        let Some(call) = &self.call else {
            return false;
        };
        if call.phase != CallPhase::Incoming || self.answering == Some(call.generation) {
            return false;
        }
        self.answering = Some(call.generation);
        // Picking up silences the ringtone at once.
        self.rings = None;
        true
    }

    /// Takes down the call the reader hung up or declined here, at once:
    /// they know how it ended. Returns the number and chat whose
    /// notification goes with it.
    pub fn dismiss(&mut self) -> Option<(AccountId, String)> {
        if let Some(cancel) = self.cancel.take() {
            // A call still being placed is not offered at all.
            cancel.store(true, Ordering::Relaxed);
        }
        let call = self.call.take()?;
        let account = self.account.take()?;
        self.dismissed = Some(call.generation);
        let announced = self.announced.take() == Some(call.generation);
        self.clear();
        announced.then_some((account, call.chat))
    }

    /// Ends the farewell and a placing call that never heard back. True when
    /// what is on screen changed.
    pub fn tick(&mut self, now: Instant) -> bool {
        if self.until.is_some_and(|until| now >= until) {
            self.clear();
            return true;
        }
        if let Some(placed) = self.placed
            && now.duration_since(placed) >= PLACING_TIMEOUT
            && let Some(account) = self.account.clone()
            && let Some(call) = self
                .call
                .clone()
                .filter(|call| call.phase == CallPhase::Placing)
        {
            tracing::warn!("[CALL] the call was not placed in time");
            if let Some(cancel) = self.cancel.take() {
                cancel.store(true, Ordering::Relaxed);
            }
            self.apply(&account, call.not_placed(), false, now);
            return true;
        }
        false
    }

    /// When [`Self::tick`] next has something to do.
    pub fn next_deadline(&self) -> Option<Instant> {
        self.until
            .or_else(|| self.placed.map(|placed| placed + PLACING_TIMEOUT))
    }

    /// The tone the call calls for: the ringback while the peer's phone
    /// rings, the ringtone while a call to us waits and may sound.
    pub fn tone(&self) -> Option<Tone> {
        let call = self.call.as_ref()?;
        match (call.phase, call.direction) {
            (CallPhase::Ringing, CallDirection::Outgoing) => Some(Tone::Ringback),
            (CallPhase::Incoming, _) if self.rings == Some(call.generation) => Some(Tone::Ringtone),
            _ => None,
        }
    }

    /// Forgets the call of a number being removed or unlinked: its worker
    /// ends it.
    pub fn forget_account(&mut self, account: &AccountId) {
        if self.account.as_ref() == Some(account) {
            self.clear();
        }
    }

    fn clear(&mut self) {
        self.call = None;
        self.account = None;
        self.until = None;
        self.placed = None;
        self.cancel = None;
        self.rings = None;
        self.hidden = false;
    }
}

// How a call reads, in the reader's language: the same in every window.

/// The line under the peer's name, from the backend's phase and nothing else.
pub fn status(locale: Locale, call: &CallUpdate) -> String {
    match call.phase {
        // The button was pressed and the offer is still on its way out.
        CallPhase::Placing => gettext(locale, "Connecting…").into_owned(),
        // The offer is out; no device of the peer's has said it rings yet.
        CallPhase::Dialing => gettext(locale, "Calling…").into_owned(),
        // The peer's phone rings: its preaccept arrived.
        CallPhase::Ringing => gettext(locale, "Ringing…").into_owned(),
        // Answered, and the media is still coming up.
        CallPhase::Connecting | CallPhase::Accepted => gettext(locale, "Connecting…").into_owned(),
        // The length runs from when the media came up, not from the button.
        CallPhase::Active => call
            .started
            .map(|started| crate::util::call_duration(started.elapsed().as_secs()))
            .unwrap_or_else(|| gettext(locale, "Connecting…").into_owned()),
        CallPhase::Ended | CallPhase::Failed => call
            .outcome
            .map(|outcome| outcome_text(locale, outcome, call.phase))
            .unwrap_or_else(|| gettext(locale, "Call ended").into_owned()),
        CallPhase::Incoming => incoming_text(locale, call, None),
    }
}

/// How a call that is over reads.
pub fn outcome_text(locale: Locale, outcome: CallOutcome, phase: CallPhase) -> String {
    match outcome {
        CallOutcome::Answered => gettext(locale, "Call ended").into_owned(),
        CallOutcome::Missed => gettext(locale, "Missed call").into_owned(),
        CallOutcome::Declined => gettext(locale, "Declined").into_owned(),
        CallOutcome::Busy => gettext(locale, "Busy").into_owned(),
        CallOutcome::Failed => gettext(locale, "Could not connect").into_owned(),
        CallOutcome::NoAnswer => gettext(locale, "No answer").into_owned(),
        CallOutcome::ConnectionLost if phase == CallPhase::Ended => {
            gettext(locale, "Connection lost").into_owned()
        }
        CallOutcome::ConnectionLost => gettext(locale, "Could not connect").into_owned(),
        CallOutcome::AnsweredElsewhere => {
            gettext(locale, "Answered on another device").into_owned()
        }
        CallOutcome::DeclinedElsewhere => {
            gettext(locale, "Declined on another device").into_owned()
        }
    }
}

/// What moved under the call: a device that went away, or the peer's audio
/// not arriving, said rather than swallowed.
pub fn notes(locale: Locale, call: &CallUpdate) -> Vec<String> {
    let mut notes: Vec<String> = call
        .lost_devices
        .iter()
        .map(|lost| {
            let template = match lost.kind {
                DeviceKind::Microphone => gettext(
                    locale,
                    "Microphone “{name}” is not available; using the system default",
                ),
                DeviceKind::Speaker => gettext(
                    locale,
                    "Speaker “{name}” is not available; using the system default",
                ),
                DeviceKind::Camera => gettext(locale, "Camera “{name}” is not available"),
            };
            template.replace("{name}", &lost.name)
        })
        .collect();
    notes.extend(call.peer_audio.map(|audio| peer_audio_text(locale, audio)));
    // Never left unsaid: the screen is leaving this computer.
    if call.sharing_screen {
        notes.push(gettext(locale, "You are sharing your screen").into_owned());
    }
    notes
}

/// What the engine says about the peer's audio, in the reader's language.
fn peer_audio_text(locale: Locale, audio: PeerAudio) -> String {
    match audio {
        PeerAudio::Stalled => gettext(locale, "No audio is arriving from this call").into_owned(),
        PeerAudio::Silent(SilenceReason::NoDecoder) => {
            gettext(locale, "This call's audio cannot be decoded").into_owned()
        }
        PeerAudio::Silent(
            SilenceReason::AuthenticationFailing
            | SilenceReason::UnexpectedPayloadType
            | SilenceReason::CodecRejectingFrames
            | SilenceReason::CodecFlapping
            | SilenceReason::Unknown,
        ) => gettext(locale, "The other side's audio is not getting through").into_owned(),
    }
}

/// What a ringing call says it is: a one-to-one call its kind, a group call
/// also who is calling, as WhatsApp's own prompt does. The desktop
/// notification says the same.
pub fn incoming_text(locale: Locale, call: &CallUpdate, caller: Option<&str>) -> String {
    match (call.group.is_some(), caller, call.video) {
        (false, _, false) => gettext(locale, "Incoming voice call").into_owned(),
        (false, _, true) => gettext(locale, "Incoming video call").into_owned(),
        (true, Some(name), false) => {
            gettext(locale, "Group voice call from {name}").replace("{name}", name)
        }
        (true, Some(name), true) => {
            gettext(locale, "Group video call from {name}").replace("{name}", name)
        }
        (true, None, false) => gettext(locale, "Incoming group voice call").into_owned(),
        (true, None, true) => gettext(locale, "Incoming group video call").into_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calls::CallOutcome;

    fn number(id: &str) -> AccountId {
        AccountId::parse(id).unwrap()
    }

    fn update(generation: u64, phase: CallPhase, direction: CallDirection) -> CallUpdate {
        let mut update = CallUpdate::placing(generation, "100@s.whatsapp.net".into(), false);
        update.phase = phase;
        update.direction = direction;
        update
    }

    fn incoming(generation: u64) -> CallUpdate {
        update(generation, CallPhase::Incoming, CallDirection::Incoming)
    }

    fn ended(generation: u64) -> CallUpdate {
        let mut update = update(generation, CallPhase::Ended, CallDirection::Incoming);
        update.outcome = Some(CallOutcome::Missed);
        update
    }

    #[test]
    fn a_ringing_call_is_announced_once_and_rings_when_audible() {
        let mut screen = CallScreen::default();
        let now = Instant::now();
        assert!(screen.apply(&number("1"), incoming(7), true, now).ringing);
        assert!(!screen.apply(&number("1"), incoming(7), true, now).ringing);
        assert_eq!(screen.tone(), Some(Tone::Ringtone));
        let mut quiet = CallScreen::default();
        assert!(quiet.apply(&number("1"), incoming(8), false, now).ringing);
        assert_eq!(quiet.tone(), None);
    }

    #[test]
    fn a_call_link_is_placed_as_a_chatless_group_call_by_link() {
        let mut screen = CallScreen::default();
        let now = Instant::now();
        let command = screen.place_link(&number("1"), "AbCdEf1234567890".into(), true, now);
        assert!(matches!(
            command,
            Some(Command::JoinCallLink { ref token, video: true, .. }) if token == "AbCdEf1234567890"
        ));
        let call = screen.call().unwrap();
        assert!(call.chat.is_empty() && call.group.as_ref().is_some_and(|group| group.link));
        assert!(screen.live());
        assert!(
            screen
                .place_link(&number("1"), "AbCdEf1234567890".into(), false, now)
                .is_none()
        );
    }

    #[test]
    fn a_second_numbers_offer_is_declined_while_a_call_is_up() {
        let mut screen = CallScreen::default();
        let now = Instant::now();
        screen.apply(&number("1"), incoming(7), true, now);
        let applied = screen.apply(&number("2"), incoming(9), true, now);
        assert!(applied.decline && !applied.ringing);
        assert_eq!(screen.account(), Some(&number("1")));
        assert_eq!(screen.call().unwrap().generation, 7);
    }

    #[test]
    fn a_call_that_ends_says_how_then_goes() {
        let mut screen = CallScreen::default();
        let now = Instant::now();
        screen.apply(&number("1"), incoming(7), true, now);
        let applied = screen.apply(&number("1"), ended(7), true, now);
        assert_eq!(
            applied.stop_announcing,
            Some((number("1"), "100@s.whatsapp.net".into()))
        );
        assert!(screen.call().is_some() && !screen.live() && screen.tone().is_none());
        assert!(!screen.tick(now + FAREWELL / 2));
        assert!(screen.tick(now + FAREWELL));
        assert!(screen.call().is_none());
    }

    #[test]
    fn a_finished_call_nobody_saw_is_not_drawn() {
        let mut screen = CallScreen::default();
        screen.apply(&number("1"), ended(7), true, Instant::now());
        assert!(screen.call().is_none());
    }

    #[test]
    fn hanging_up_takes_the_call_down_and_ignores_its_last_words() {
        let mut screen = CallScreen::default();
        let now = Instant::now();
        let Some(Command::StartCall { cancel, .. }) =
            screen.place(&number("1"), "100@s.whatsapp.net".into(), false, now)
        else {
            panic!("placing a call sends StartCall");
        };
        let generation = screen.call().unwrap().generation;
        assert_eq!(screen.call().unwrap().phase, CallPhase::Placing);
        assert_eq!(screen.dismiss(), None);
        assert!(
            cancel.load(Ordering::Relaxed),
            "a call being placed is never offered"
        );
        screen.apply(
            &number("1"),
            update(generation, CallPhase::Ringing, CallDirection::Outgoing),
            false,
            now,
        );
        assert!(screen.call().is_none());
    }

    #[test]
    fn a_call_cannot_be_placed_while_another_is_live() {
        let mut screen = CallScreen::default();
        let now = Instant::now();
        screen.apply(&number("1"), incoming(7), true, now);
        assert!(
            screen
                .place(&number("2"), "200@s.whatsapp.net".into(), false, now)
                .is_none()
        );
    }

    #[test]
    fn a_call_to_us_takes_the_place_of_one_still_being_placed() {
        let mut screen = CallScreen::default();
        let now = Instant::now();
        screen.place(&number("1"), "100@s.whatsapp.net".into(), false, now);
        let placed = screen.call().unwrap().generation;
        // An offer the worker took first carries an older generation.
        assert!(
            screen
                .apply(&number("1"), incoming(placed - 1), true, now)
                .ringing
        );
        assert_eq!(screen.call().unwrap().phase, CallPhase::Incoming);
    }

    #[test]
    fn a_call_the_worker_never_answers_for_does_not_stay_connecting() {
        let mut screen = CallScreen::default();
        let now = Instant::now();
        screen.place(&number("1"), "100@s.whatsapp.net".into(), false, now);
        assert!(screen.tick(now + PLACING_TIMEOUT));
        let call = screen.call().unwrap();
        assert_eq!(call.phase, CallPhase::Failed);
        assert_eq!(call.outcome, Some(CallOutcome::Failed));
    }

    #[test]
    fn answer_goes_out_once_and_silences_the_ringtone() {
        let mut screen = CallScreen::default();
        screen.apply(&number("1"), incoming(7), true, Instant::now());
        assert!(screen.answer());
        assert!(!screen.answer());
        assert_eq!(screen.tone(), None);
    }

    #[test]
    fn the_ringback_plays_only_while_the_peer_rings() {
        let mut screen = CallScreen::default();
        let now = Instant::now();
        screen.place(&number("1"), "100@s.whatsapp.net".into(), false, now);
        let generation = screen.call().unwrap().generation;
        let mut ringing = update(generation, CallPhase::Ringing, CallDirection::Outgoing);
        screen.apply(&number("1"), ringing.clone(), false, now);
        assert_eq!(screen.tone(), Some(Tone::Ringback));
        ringing.phase = CallPhase::Active;
        screen.apply(&number("1"), ringing, false, now);
        assert_eq!(screen.tone(), None);
    }

    #[test]
    fn removing_the_calls_number_takes_it_away() {
        let mut screen = CallScreen::default();
        screen.apply(&number("1"), incoming(7), true, Instant::now());
        screen.forget_account(&number("2"));
        assert!(screen.live());
        screen.forget_account(&number("1"));
        assert!(screen.call().is_none());
    }
}

/// The most tiles a group call lays out; the rest are counted on the last.
pub const MAX_TILES: usize = 12;
/// The gap between tiles.
pub const TILE_GAP: f32 = 10.0;
/// The narrowest a tile may be, 3:4, and (see [`TILE_ASPECT_MAX`]) the widest. A tile fills its cell between
/// the two, and each picture covers its tile from its middle: a phone's
/// upright picture and a computer's wide one both fit, and the grid no longer
/// leaves most of the room empty around 4:3 tiles, as a three-person call did.
pub const TILE_ASPECT_MIN: f32 = 3.0 / 4.0;
/// See [`TILE_ASPECT_MIN`]: the widest, 16:9.
pub const TILE_ASPECT_MAX: f32 = 16.0 / 9.0;

/// Lays out `count` tiles in `area`, as large as they fit: each fills its
/// cell within [`TILE_ASPECT_MIN`] and [`TILE_ASPECT_MAX`], the column count
/// that leaves the biggest tile wins, the grid sits in the middle, and a short
/// last row is centred under the others.
pub fn tile_grid(count: usize, width: f32, height: f32, gap: f32) -> Vec<TileRect> {
    if count == 0 || width <= 0.0 || height <= 0.0 {
        return Vec::new();
    }
    let mut best: Option<(usize, (f32, f32))> = None;
    for columns in 1..=count {
        let rows = count.div_ceil(columns);
        let cell = (
            (width - gap * (columns - 1) as f32) / columns as f32,
            (height - gap * (rows - 1) as f32) / rows as f32,
        );
        if cell.0 <= 0.0 || cell.1 <= 0.0 {
            continue;
        }
        let aspect = cell.0 / cell.1;
        let tile = if aspect > TILE_ASPECT_MAX {
            (cell.1 * TILE_ASPECT_MAX, cell.1)
        } else if aspect < TILE_ASPECT_MIN {
            (cell.0, cell.0 / TILE_ASPECT_MIN)
        } else {
            cell
        };
        if best.is_none_or(|(_, size)| tile.0 * tile.1 > size.0 * size.1) {
            best = Some((columns, tile));
        }
    }
    let Some((columns, tile)) = best else {
        return Vec::new();
    };
    let rows = count.div_ceil(columns);
    let used = rows as f32 * tile.1 + gap * (rows - 1) as f32;
    let top = (height - used) / 2.0;
    (0..count)
        .map(|index| {
            let (row, column) = (index / columns, index % columns);
            let in_row = if row == rows - 1 {
                count - row * columns
            } else {
                columns
            };
            let row_width = in_row as f32 * tile.0 + gap * (in_row - 1) as f32;
            let left = (width - row_width) / 2.0;
            TileRect {
                x: left + column as f32 * (tile.0 + gap),
                y: top + row as f32 * (tile.1 + gap),
                width: tile.0,
                height: tile.1,
            }
        })
        .collect()
}

/// One tile's place in the grid, from the grid's top left corner.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TileRect {
    /// Distance from the grid's left edge.
    pub x: f32,
    /// Distance from the grid's top edge.
    pub y: f32,
    /// The tile's width.
    pub width: f32,
    /// The tile's height.
    pub height: f32,
}

#[cfg(test)]
mod tile_tests {
    use super::*;

    #[test]
    fn tiles_fill_the_room_without_overlapping() {
        let (width, height) = (1200.0, 600.0);
        for count in 1..=MAX_TILES {
            let tiles = tile_grid(count, width, height, TILE_GAP);
            assert_eq!(tiles.len(), count);
            for (index, tile) in tiles.iter().enumerate() {
                assert!(
                    tile.x >= -0.5
                        && tile.y >= -0.5
                        && tile.x + tile.width <= width + 0.5
                        && tile.y + tile.height <= height + 0.5,
                    "{count} tiles: {tile:?} leaves the room"
                );
                let aspect = tile.width / tile.height;
                assert!((TILE_ASPECT_MIN - 0.01..=TILE_ASPECT_MAX + 0.01).contains(&aspect));
                for other in &tiles[index + 1..] {
                    let apart = tile.x + tile.width <= other.x + 1.0
                        || other.x + other.width <= tile.x + 1.0
                        || tile.y + tile.height <= other.y + 1.0
                        || other.y + other.height <= tile.y + 1.0;
                    assert!(apart, "{count} tiles overlap");
                }
            }
        }
        // Two people on a wide window sit side by side, as large as fits.
        let two = tile_grid(2, width, height, TILE_GAP);
        assert!((two[0].y - two[1].y).abs() < 0.5);
        // Five are three over two, the short row centred.
        let five = tile_grid(5, width, height, TILE_GAP);
        let middle = (five[3].x + five[4].x + five[4].width) / 2.0;
        assert!((middle - width / 2.0).abs() < 0.5);
        assert!(tile_grid(0, width, height, TILE_GAP).is_empty());
    }

    /// Three people in a call screen beside the chat list: the tiles take the
    /// room's height instead of shrinking to 4:3 strips across its middle.
    #[test]
    fn three_tiles_use_most_of_the_room() {
        let tiles = tile_grid(3, 800.0, 700.0, TILE_GAP);
        let used: f32 = tiles.iter().map(|tile| tile.width * tile.height).sum();
        assert!(used > 800.0 * 700.0 * 0.7, "{used}");
    }
}
