//! Made-up calls for `--demo`, with no network, microphone or camera. A
//! placed call rings and is answered a few seconds later; a message that
//! says "call me" (or "video call me") brings a call to us three seconds
//! after it is sent, and "add video" sent during a call makes the peer ask
//! to switch to video. A video call shows a moving test picture both ways.
//! Each call is filed in its chat and in the Calls view, as the worker
//! files real ones.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use chirpy_core::Waker;
use chirpy_core::backend::{Command, Event};
use chirpy_core::calls::{
    AudioDevice, CallOutcome, CallPhase, CallUpdate, CameraDevice, DeviceList, GroupCall,
};
use chirpy_core::image::Rgba;
use chirpy_core::model::{CALL_ENTRY_PREFIX, CallDirection, ChatId, ChatKind, Content, Message};

/// How long the peer's phone takes to start ringing.
const TO_RING: Duration = Duration::from_secs(1);
/// How long after placing it the peer answers.
const TO_ANSWER: Duration = Duration::from_secs(4);
/// How long after "call me" the call comes.
const TO_CALL_US: Duration = Duration::from_secs(3);
/// How long after "share your screen" the peer does: after a call asked for
/// in the same message has come.
const TO_SHARE: Duration = Duration::from_secs(8);
/// The test picture's frame interval.
const FRAME_GAP: Duration = Duration::from_millis(100);
/// The test picture's size.
const PICTURE: (usize, usize) = (320, 180);

/// A step the demo takes on its own once due.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Ring,
    Answer,
    CallUs {
        video: bool,
    },
    /// The peer asks to turn the voice call into video.
    AskVideo,
    /// The peer of a video call starts sharing their screen, or stops.
    ShareScreen,
}

/// One demo number's call.
#[derive(Default)]
pub struct DemoCalls {
    call: Option<CallUpdate>,
    steps: Vec<(Instant, Step, ChatId)>,
    /// Stops the thread that wakes the window for each frame.
    ticking: Option<Arc<AtomicBool>>,
    frame: u32,
    last_frame: Option<Instant>,
    /// The calls filed so far, oldest first.
    log: Vec<Message>,
    /// The call's end of a shared screen, held as a real call holds it, with
    /// whether the camera was on before.
    screen: Option<(chirpy_core::screen::Feed, bool)>,
}

impl DemoCalls {
    /// Answers a call command; `None` when `command` is not one.
    pub fn command(&mut self, command: &Command, waker: &Waker) -> Option<Vec<Event>> {
        let mut events = Vec::new();
        match command {
            Command::StartCall {
                chat,
                video,
                generation,
                cancel,
            } => {
                if !cancel.load(Ordering::Relaxed) {
                    let mut call = CallUpdate::placing(*generation, chat.to_string(), *video);
                    call.phase = CallPhase::Dialing;
                    call.camera_on = *video;
                    if ChatKind::from_id(chat) == ChatKind::Group {
                        call.group = Some(GroupCall::default());
                    }
                    self.call = Some(call.clone());
                    self.schedule(TO_RING, Step::Ring, chat.clone(), waker);
                    self.schedule(TO_ANSWER, Step::Answer, chat.clone(), waker);
                    events.push(Event::Call(Box::new(call)));
                }
            }
            Command::CreateCallLink { video } => {
                events.push(Event::CallLinkCreated {
                    video: *video,
                    result: chirpy_core::calls::CallLinkUrl::new("DemoCallLink2024", *video)
                        .ok_or_else(|| "The demo's call link is not well formed".to_owned()),
                });
            }
            Command::JoinCallLink {
                video,
                generation,
                cancel,
                ..
            } => {
                if !cancel.load(Ordering::Relaxed) {
                    let mut call = CallUpdate::placing(*generation, String::new(), *video);
                    call.phase = CallPhase::Dialing;
                    call.camera_on = *video;
                    call.group = Some(GroupCall {
                        link: true,
                        ..GroupCall::default()
                    });
                    self.call = Some(call.clone());
                    self.schedule(TO_ANSWER, Step::Answer, ChatId::new(), waker);
                    events.push(Event::Call(Box::new(call)));
                }
            }
            Command::AnswerCall => {
                if let Some(call) = self.call.as_mut().filter(|call| !call.phase.is_connected()) {
                    call.phase = CallPhase::Active;
                    call.started = Some(Instant::now());
                    call.camera_on = call.video;
                    join_roster(call);
                    events.push(Event::Call(Box::new(call.clone())));
                    self.tick(waker);
                }
            }
            Command::DeclineCall => events.extend(self.end(CallOutcome::Declined)),
            Command::HangupCall => {
                let answered = self
                    .call
                    .as_ref()
                    .is_some_and(|call| call.started.is_some());
                let outcome = if answered {
                    CallOutcome::Answered
                } else {
                    CallOutcome::NoAnswer
                };
                events.extend(self.end(outcome));
            }
            Command::SetCallMuted(muted) => self.change(&mut events, |call| call.muted = *muted),
            Command::SetCallCamera(on) => {
                // Either way the picture stops being the screen.
                self.screen = None;
                // Turning the camera on in a voice call makes it a video call.
                self.change(&mut events, |call| {
                    call.sharing_screen = false;
                    call.camera_on = *on;
                    if *on {
                        call.video = true;
                        call.video_requested = false;
                    }
                });
                if *on {
                    self.tick(waker);
                }
            }
            Command::SetCallMicrophone(id) => {
                self.change(&mut events, |call| call.microphone.clone_from(id));
            }
            Command::SetCallSpeaker(id) => {
                self.change(&mut events, |call| call.speaker.clone_from(id));
            }
            Command::SetCallCameraDevice(id) => {
                self.change(&mut events, |call| call.camera.clone_from(id));
            }
            // The window really captures the screen; the sample sends it nowhere.
            Command::ShareCallScreen(feed) => {
                let camera_before = match self.screen.take() {
                    Some((_, before)) => before,
                    None => self.call.as_ref().is_some_and(|call| call.camera_on),
                };
                let sharing = feed.is_some() && self.call.as_ref().is_some_and(|call| call.video);
                if let (true, Some(feed)) = (sharing, feed) {
                    self.screen = Some((feed.clone(), camera_before));
                }
                self.change(&mut events, |call| {
                    call.sharing_screen = sharing;
                    call.camera_on = !sharing && camera_before;
                });
            }
            Command::RefreshCallDevices => events.push(Event::CallDevices(Box::new(devices()))),
            Command::LoadCallLog => {
                events.push(Event::CallLog(self.log.iter().rev().cloned().collect()));
            }
            _ => return None,
        }
        Some(events)
    }

    /// A message we sent: "call me" brings a call from its chat.
    pub fn heard(&mut self, chat: &ChatId, text: &str, waker: &Waker) {
        let text = text.to_lowercase();
        if text.contains("add video") || text.contains("switch to video") {
            self.schedule(TO_CALL_US, Step::AskVideo, chat.clone(), waker);
        }
        if text.contains("share your screen") {
            self.schedule(TO_SHARE, Step::ShareScreen, chat.clone(), waker);
        }
        if text.contains("call me") {
            let video = text.contains("video");
            self.schedule(TO_CALL_US, Step::CallUs { video }, chat.clone(), waker);
        }
    }

    /// What is due by now: the steps whose time came, and a frame of the
    /// test picture while a video call is up.
    pub fn due(&mut self, waker: &Waker) -> Vec<Event> {
        let now = Instant::now();
        let mut events = Vec::new();
        let (due, later) = std::mem::take(&mut self.steps)
            .into_iter()
            .partition::<Vec<_>, _>(|(at, _, _)| *at <= now);
        self.steps = later;
        for (_, step, chat) in due {
            events.extend(self.step(step, &chat, now, waker));
        }
        events.extend(self.frame(now));
        events
    }

    fn step(&mut self, step: Step, chat: &ChatId, now: Instant, waker: &Waker) -> Option<Event> {
        if let Step::CallUs { video } = step {
            // A number already on a call is busy, as the worker is.
            if self.call.as_ref().is_some_and(|call| call.phase.is_live()) {
                return None;
            }
            let generation = chirpy_core::calls::next_generation();
            let mut call = CallUpdate::placing(generation, chat.to_string(), video);
            call.direction = CallDirection::Incoming;
            call.phase = CallPhase::Incoming;
            if ChatKind::from_id(chat) == ChatKind::Group {
                call.group = Some(GroupCall::default());
                // As the worker does: with group calls off, the phone rings
                // and this device says so.
                if !chirpy_core::calls::group_calls_enabled() {
                    return Some(Event::PhoneOnlyCall(Box::new(call)));
                }
            }
            self.call = Some(call.clone());
            return Some(Event::Call(Box::new(call)));
        }
        let call = self
            .call
            .as_mut()
            .filter(|call| call.chat == chat.as_str() && call.phase.is_live())?;
        if step == Step::AskVideo {
            if call.video {
                return None;
            }
            call.video_requested = true;
            return Some(Event::Call(Box::new(call.clone())));
        }
        if step == Step::ShareScreen {
            if !call.video {
                return None;
            }
            // The first member's in a group, the peer's otherwise.
            match call.group.as_mut() {
                Some(group) => {
                    let person = group.participants.first_mut()?;
                    person.sharing_screen = !person.sharing_screen;
                }
                None => call.peer_sharing_screen = !call.peer_sharing_screen,
            }
            return Some(Event::Call(Box::new(call.clone())));
        }
        if step == Step::Ring {
            call.phase = CallPhase::Ringing;
        } else {
            call.phase = CallPhase::Active;
            call.started = Some(now);
            join_roster(call);
        }
        let update = Event::Call(Box::new(call.clone()));
        if step == Step::Answer {
            self.tick(waker);
        }
        Some(update)
    }

    /// The next frame of the test picture, when a video call is up and one is due:
    /// one per member with a camera on a group call.
    fn frame(&mut self, now: Instant) -> Vec<Event> {
        let Some(call) = self.call.as_ref() else {
            return Vec::new();
        };
        if !call.video || call.phase != CallPhase::Active {
            return Vec::new();
        }
        if self.last_frame.is_some_and(|last| now - last < FRAME_GAP) {
            return Vec::new();
        }
        self.last_frame = Some(now);
        self.frame = self.frame.wrapping_add(1);
        let (width, height) = PICTURE;
        let remote = test_picture(width, height, self.frame, [72, 132, 196]);
        let local = call.camera_on.then(|| {
            Arc::new(test_picture(
                width / 2,
                height / 2,
                self.frame,
                [196, 140, 72],
            ))
        });
        let Some(group) = call.group.as_ref() else {
            return vec![Event::CallVideo {
                local,
                remote: Some(Arc::new(remote)),
                from: None,
            }];
        };
        let mut events = vec![Event::CallVideo {
            local,
            remote: None,
            from: None,
        }];
        for (index, person) in group.participants.iter().enumerate() {
            if person.video {
                let tint = [[72, 132, 196], [90, 170, 110], [190, 110, 150]][index % 3];
                events.push(Event::CallVideo {
                    local: None,
                    remote: Some(Arc::new(test_picture(
                        width,
                        height,
                        self.frame.wrapping_add(index as u32 * 5),
                        tint,
                    ))),
                    from: Some(person.id.clone()),
                });
            }
        }
        events
    }

    /// Wakes the window for every frame while a video call is up.
    fn tick(&mut self, waker: &Waker) {
        if !self.call.as_ref().is_some_and(|call| call.video) || self.ticking.is_some() {
            return;
        }
        let stop = Arc::new(AtomicBool::new(false));
        self.ticking = Some(stop.clone());
        let waker = waker.clone();
        std::thread::spawn(move || {
            while !stop.load(Ordering::Relaxed) {
                std::thread::sleep(FRAME_GAP);
                waker.wake();
            }
        });
    }

    fn schedule(&mut self, after: Duration, step: Step, chat: ChatId, waker: &Waker) {
        self.steps.push((Instant::now() + after, step, chat));
        let waker = waker.clone();
        std::thread::spawn(move || {
            std::thread::sleep(after);
            waker.wake();
        });
    }

    fn change(&mut self, events: &mut Vec<Event>, change: impl FnOnce(&mut CallUpdate)) {
        if let Some(call) = &mut self.call {
            change(call);
            events.push(Event::Call(Box::new(call.clone())));
        }
    }

    /// Ends the call as `outcome` and files it in its chat.
    fn end(&mut self, outcome: CallOutcome) -> Vec<Event> {
        if let Some(stop) = self.ticking.take() {
            stop.store(true, Ordering::Relaxed);
        }
        self.steps.clear();
        self.last_frame = None;
        self.screen = None;
        let Some(mut call) = self.call.take() else {
            return Vec::new();
        };
        call.phase = CallPhase::Ended;
        call.outcome = Some(outcome);
        let duration = call
            .started
            .map_or(0, |started| started.elapsed().as_secs());
        // A call joined by link belongs to no chat: only the Calls view
        // hears of it, as the worker files it.
        let link = call.group.as_ref().is_some_and(|group| group.link);
        let mut entry = crate::demo::demo_message(
            if link {
                chirpy_core::model::CALL_LINK_CHAT
            } else {
                &call.chat
            },
            &format!("{CALL_ENTRY_PREFIX}demo-{}", self.log.len() + 1),
            chirpy_core::util::now(),
            "",
            None,
        );
        entry.from_me = call.direction == CallDirection::Outgoing;
        if entry.from_me {
            entry.sender = String::new();
        }
        entry.content = Content::Call {
            video: call.video,
            status: outcome,
            duration,
            group: call.group.is_some(),
            participants: None,
        };
        self.log.push(entry.clone());
        if link {
            return vec![
                Event::Call(Box::new(call)),
                Event::CallLog(self.log.iter().rev().cloned().collect()),
            ];
        }
        vec![
            Event::Call(Box::new(call)),
            Event::Messages {
                chat: entry.chat.clone(),
                messages: vec![entry],
                older: false,
                complete: false,
            },
        ]
    }
}

/// The devices the demo offers, all made up.
fn devices() -> DeviceList {
    let audio = |id: &str, label: &str| AudioDevice {
        id: id.into(),
        label: label.into(),
    };
    DeviceList {
        microphones: vec![
            audio("demo-mic", "Built-in microphone"),
            audio("demo-headset-mic", "Headset microphone"),
        ],
        speakers: vec![
            audio("demo-speakers", "Built-in speakers"),
            audio("demo-headset", "Headset"),
        ],
        cameras: vec![CameraDevice {
            id: "0".into(),
            label: "Demo camera".into(),
        }],
    }
}

/// A `width` by `height` picture of diagonal bands in `tint` that move with `tick`.
pub fn test_picture(width: usize, height: usize, tick: u32, tint: [u8; 3]) -> Rgba {
    let mut pixels = Vec::with_capacity(width * height * 4);
    for y in 0..height {
        for x in 0..width {
            let band = ((x + y + tick as usize * 6) / 24).is_multiple_of(2);
            for channel in tint {
                pixels.push(if band { channel } else { channel / 4 * 3 });
            }
            pixels.push(255);
        }
    }
    Rgba::new(width, height, pixels)
}

/// A group call's roster once it is up: three made-up members, the first with
/// a camera, the last only asked to the call, as the library lists them.
fn join_roster(call: &mut CallUpdate) {
    if let Some(group) = call
        .group
        .as_mut()
        .filter(|group| !group.link && group.participants.is_empty())
    {
        group.caller = Some(crate::demo::MEMBERS[0].0.to_owned());
        group.participants = crate::demo::MEMBERS
            .iter()
            .enumerate()
            .map(|(index, (id, _))| chirpy_core::calls::Participant {
                id: (*id).to_owned(),
                joined: index < 2,
                video: call.video && index == 0,
                sharing_screen: false,
            })
            .collect();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn start(calls: &mut DemoCalls, video: bool) -> Vec<Event> {
        let command = Command::StartCall {
            chat: "15550100001@s.whatsapp.net".into(),
            video,
            generation: 7,
            cancel: Arc::default(),
        };
        calls.command(&command, &Waker::default()).unwrap()
    }

    fn make_due(calls: &mut DemoCalls) -> Vec<Event> {
        for step in &mut calls.steps {
            step.0 = Instant::now();
        }
        calls.due(&Waker::default())
    }

    fn phase(event: &Event) -> Option<CallPhase> {
        match event {
            Event::Call(call) => Some(call.phase),
            _ => None,
        }
    }

    fn filed(event: &Event) -> Option<CallOutcome> {
        match event {
            Event::Messages { messages, .. } => match messages[0].content {
                Content::Call { status, .. } => Some(status),
                _ => None,
            },
            _ => None,
        }
    }

    #[test]
    fn a_placed_call_rings_is_answered_and_is_filed_when_hung_up() {
        let mut calls = DemoCalls::default();
        let placed = start(&mut calls, false);
        assert_eq!(phase(&placed[0]), Some(CallPhase::Dialing));
        let due = make_due(&mut calls);
        assert_eq!(phase(due.last().unwrap()), Some(CallPhase::Active));
        let ended = calls
            .command(&Command::HangupCall, &Waker::default())
            .unwrap();
        assert_eq!(phase(&ended[0]), Some(CallPhase::Ended));
        assert_eq!(filed(&ended[1]), Some(CallOutcome::Answered));
        let log = calls
            .command(&Command::LoadCallLog, &Waker::default())
            .unwrap();
        assert!(matches!(&log[0], Event::CallLog(log)
            if log.len() == 1 && log[0].id.starts_with(CALL_ENTRY_PREFIX)));
    }

    #[test]
    fn a_video_call_sends_both_pictures_once_up() {
        let mut calls = DemoCalls::default();
        start(&mut calls, true);
        assert!(calls.due(&Waker::default()).is_empty());
        let due = make_due(&mut calls);
        assert!(due.iter().any(|event| matches!(
            event,
            Event::CallVideo {
                local: Some(_),
                remote: Some(_),
                ..
            }
        )));
        calls.command(&Command::HangupCall, &Waker::default());
        assert!(calls.ticking.is_none());
    }

    #[test]
    fn a_group_video_call_lists_its_roster_and_sends_a_picture_per_member() {
        let mut calls = DemoCalls::default();
        let command = Command::StartCall {
            chat: "120363000000000001@g.us".into(),
            video: true,
            generation: 8,
            cancel: Arc::default(),
        };
        calls.command(&command, &Waker::default()).unwrap();
        let due = make_due(&mut calls);
        let Some(Event::Call(call)) = due
            .iter()
            .find(|event| phase(event) == Some(CallPhase::Active))
        else {
            panic!("the call is answered");
        };
        let group = call.group.as_ref().expect("a group call");
        assert_eq!(group.participants.len(), 3);
        assert_eq!(group.joined().count(), 2);
        assert!(group.participants[0].video && !group.participants[1].video);
        let from: Vec<_> = due
            .iter()
            .filter_map(|event| match event {
                Event::CallVideo {
                    from: Some(from),
                    remote: Some(_),
                    ..
                } => Some(from.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(
            from,
            [crate::demo::MEMBERS[0].0],
            "only a member with a camera on"
        );
        calls.command(&Command::HangupCall, &Waker::default());
    }

    #[test]
    fn a_call_link_is_joined_without_a_chat_and_filed_for_the_calls_view_only() {
        let mut calls = DemoCalls::default();
        let join = Command::JoinCallLink {
            token: "AbCdEf1234567890".into(),
            video: false,
            generation: 9,
            cancel: Arc::default(),
        };
        let placed = calls.command(&join, &Waker::default()).unwrap();
        let Event::Call(call) = &placed[0] else {
            panic!("a call is placed");
        };
        assert!(call.chat.is_empty() && call.group.as_ref().is_some_and(|group| group.link));
        let due = make_due(&mut calls);
        assert_eq!(phase(due.last().unwrap()), Some(CallPhase::Active));
        let ended = calls
            .command(&Command::HangupCall, &Waker::default())
            .unwrap();
        assert_eq!(phase(&ended[0]), Some(CallPhase::Ended));
        assert!(matches!(&ended[1], Event::CallLog(log)
            if log.len() == 1 && log[0].chat == chirpy_core::model::CALL_LINK_CHAT));
        assert_eq!(ended.len(), 2, "no message is filed in any chat");
    }

    #[test]
    fn a_shared_screen_takes_the_cameras_place_and_gives_it_back() {
        let sharing = |events: &[Event]| match &events[0] {
            Event::Call(call) => (call.sharing_screen, call.camera_on),
            other => panic!("expected a call, got {other:?}"),
        };
        let mut calls = DemoCalls::default();
        start(&mut calls, true);
        make_due(&mut calls);
        let (screen, feed) = chirpy_core::screen::share();
        let on = calls
            .command(&Command::ShareCallScreen(Some(feed)), &Waker::default())
            .unwrap();
        assert_eq!(sharing(&on), (true, false));
        assert!(screen.wanted(), "the call holds the screen while it shares");
        let off = calls
            .command(&Command::ShareCallScreen(None), &Waker::default())
            .unwrap();
        assert_eq!(sharing(&off), (false, true), "the camera is back as it was");
        assert!(!screen.wanted());
        calls.command(&Command::HangupCall, &Waker::default());

        // A voice call has no video to carry a screen, so it lets the screen go.
        start(&mut calls, false);
        make_due(&mut calls);
        let (screen, feed) = chirpy_core::screen::share();
        let refused = calls
            .command(&Command::ShareCallScreen(Some(feed)), &Waker::default())
            .unwrap();
        assert_eq!(sharing(&refused), (false, false));
        assert!(!screen.wanted());
        calls.command(&Command::HangupCall, &Waker::default());
    }

    #[test]
    fn a_voice_call_gains_video_when_the_camera_goes_on_and_the_peer_may_ask_first() {
        let mut calls = DemoCalls::default();
        let chat: ChatId = "15550100001@s.whatsapp.net".into();
        start(&mut calls, false);
        make_due(&mut calls);
        calls.heard(&chat, "Can we add video?", &Waker::default());
        let asked = make_due(&mut calls);
        assert!(matches!(&asked[0], Event::Call(call) if call.video_requested && !call.video));
        let on = calls
            .command(&Command::SetCallCamera(true), &Waker::default())
            .unwrap();
        assert!(matches!(&on[0], Event::Call(call)
            if call.video && call.camera_on && !call.video_requested));
        calls.command(&Command::HangupCall, &Waker::default());
    }

    #[test]
    fn call_me_rings_us_unless_a_call_is_up() {
        let mut calls = DemoCalls::default();
        let chat: ChatId = "15550100002@s.whatsapp.net".into();
        calls.heard(&chat, "Video call me later", &Waker::default());
        let due = make_due(&mut calls);
        let Event::Call(call) = &due[0] else {
            panic!("a call comes");
        };
        assert_eq!(call.phase, CallPhase::Incoming);
        assert!(call.video);
        calls.heard(&chat, "call me", &Waker::default());
        assert!(make_due(&mut calls).is_empty(), "busy while ringing");
        let declined = calls
            .command(&Command::DeclineCall, &Waker::default())
            .unwrap();
        assert_eq!(filed(&declined[1]), Some(CallOutcome::Declined));
    }
}
