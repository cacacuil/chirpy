//! Recording a round video message: the camera's centred square with the
//! microphone's sound, as an MP4 a phone plays in its circle.
//!
//! A [`Camcorder`] opens the first camera on a thread of its own, as the
//! photo viewfinder does, and shows what it sees. Nothing is kept until
//! [`Camcorder::roll`]: from then each picture is encoded with openh264
//! (Constrained Baseline, what WhatsApp's clients decode) and the default
//! microphone records beside it. [`Camcorder::cut`] ends the take, and
//! [`Take::clip`] encodes the sound as AAC-LC (`ruaac`), lines it up with the
//! first picture and writes both tracks with the `mp4` crate, index first.
//! The take lives in memory only: a minute is a few megabytes.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use crate::audio::Recorder;
use crate::camera::{Read, Source};
use crate::image::Rgba;
use crate::wake::Waker;

/// The longest take: WhatsApp's own limit for a video message.
pub const LONGEST: Duration = Duration::from_secs(60);

/// The clip's side in pixels. A smaller camera keeps its own short side.
const SIDE: usize = 480;
/// The side of the picture the window shows while framing and recording.
const PREVIEW_SIDE: usize = 320;
/// The rate asked of the camera, and the most the clip keeps.
const FPS: u32 = 25;
/// The largest camera mode opened, either way round.
const CAMERA_BUDGET: (usize, usize) = (1280, 720);
const VIDEO_BITRATE: u32 = 1_000_000;
const AUDIO_BITRATE: u32 = 64_000;
/// The video track's clock: 90 kHz, as cameras and phones write it.
const VIDEO_TIMESCALE: u32 = 90_000;
/// Samples in one AAC access unit.
const AAC_FRAME: usize = 1024;
/// Pictures closer together than this are let go, so a 60 fps camera does
/// not double the clip's size.
const CLOSEST: Duration = Duration::from_millis(30);

/// One encoded picture of a take.
struct Frame {
    /// Since the take's first picture.
    at: Duration,
    /// An Annex B access unit.
    unit: Vec<u8>,
}

#[derive(Default)]
struct Shared {
    stop: AtomicBool,
    rolling: AtomicBool,
    /// The take reached [`LONGEST`] and stopped by itself.
    full: AtomicBool,
    preview: Mutex<Option<Arc<Rgba>>>,
    error: Mutex<Option<String>>,
    frames: Mutex<Vec<Frame>>,
    /// When the camera took the take's first picture.
    began: Mutex<Option<Instant>>,
    /// The side of the square the camera is cut to, in pixels.
    side: std::sync::atomic::AtomicU16,
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Shared {
    fn fail(&self, error: String, waker: &Waker) {
        tracing::warn!("[CAMERA] the video message stopped: {error}");
        *locked(&self.error) = Some(error);
        waker.wake();
    }
}

/// Where the pictures come from.
#[derive(Clone, Copy)]
enum Lens {
    Camera,
    /// A drawn picture at the camera's pace, for tests and the demo, which
    /// never open a real camera.
    #[cfg(any(test, feature = "demo"))]
    Pattern,
}

/// A camera opened to record a video message. Dropping it lets the camera
/// and the microphone go, and what was recorded with them.
pub struct Camcorder {
    shared: Arc<Shared>,
    thread: Option<std::thread::JoinHandle<()>>,
    microphone: Option<Recorder>,
    waker: Waker,
    lens: Lens,
}

impl Camcorder {
    /// Opens the first camera; every picture it delivers wakes `waker`.
    pub fn open(waker: Waker) -> Self {
        Self::with(Lens::Camera, waker)
    }

    /// A camcorder that films a drawn picture and records a synthetic voice.
    #[cfg(any(test, feature = "demo"))]
    pub fn simulated(waker: Waker) -> Self {
        Self::with(Lens::Pattern, waker)
    }

    fn with(lens: Lens, waker: Waker) -> Self {
        let shared = Arc::new(Shared::default());
        let spawned = {
            let shared = Arc::clone(&shared);
            let waker = waker.clone();
            std::thread::Builder::new()
                .name("video-message".to_owned())
                .spawn(move || shoot(&shared, lens, &waker))
        };
        let thread = match spawned {
            Ok(thread) => Some(thread),
            Err(error) => {
                shared.fail(error.to_string(), &waker);
                None
            }
        };
        Self {
            shared,
            thread,
            microphone: None,
            waker,
            lens,
        }
    }

    /// The square picture to show, once the camera has delivered one.
    pub fn preview(&self) -> Option<Arc<Rgba>> {
        locked(&self.shared.preview).clone()
    }

    /// Why the camera could not open or stopped delivering.
    pub fn error(&self) -> Option<String> {
        locked(&self.shared.error).clone()
    }

    /// Starts the take: pictures are kept from the next one on, and the
    /// microphone opens.
    pub fn roll(&mut self) {
        if self.microphone.is_some() {
            return;
        }
        self.microphone = Some(match self.lens {
            Lens::Camera => Recorder::start(self.waker.clone()),
            #[cfg(any(test, feature = "demo"))]
            Lens::Pattern => Recorder::simulated(self.waker.clone()),
        });
        self.shared.rolling.store(true, Ordering::Relaxed);
    }

    /// Whether a take was started.
    pub fn rolling(&self) -> bool {
        self.microphone.is_some()
    }

    /// How long the take has run: zero until its first picture.
    pub fn elapsed(&self) -> Duration {
        if self.full() {
            return LONGEST;
        }
        locked(&self.shared.began).map_or(Duration::ZERO, |began| began.elapsed().min(LONGEST))
    }

    /// Whether the take reached [`LONGEST`] and stopped by itself.
    pub fn full(&self) -> bool {
        self.shared.full.load(Ordering::Relaxed)
    }

    /// Ends the take and lets the camera and the microphone go.
    pub fn cut(mut self) -> Take {
        self.shared.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        let sound = self.microphone.take().and_then(|microphone| {
            let began = microphone.began()?;
            match microphone.finish() {
                Ok(samples) => Some((samples, began)),
                Err(error) => {
                    tracing::warn!("[CAMERA] the video message has no sound: {error}");
                    None
                }
            }
        });
        Take {
            frames: std::mem::take(&mut locked(&self.shared.frames)),
            side: self.shared.side.load(Ordering::Relaxed),
            began: *locked(&self.shared.began),
            sound,
        }
    }
}

impl Drop for Camcorder {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
    }
}

/// The size to read the camera at and the side of the square cut from its
/// middle: the short side becomes [`SIDE`], or stays when it is smaller.
fn framing(native: (usize, usize)) -> ((usize, usize), usize) {
    let short = native.0.min(native.1).max(2);
    let side = short.min(SIDE) & !1;
    let scaled = |length: usize| ((length * side).div_ceil(short) + 1) & !1;
    (
        (scaled(native.0).max(side), scaled(native.1).max(side)),
        side,
    )
}

/// Copies the centred `side` square of a YUV 4:2:0 picture of `size` into
/// `out`, as the same three planes.
fn crop(full: &[u8], size: (usize, usize), side: usize, out: &mut Vec<u8>) {
    let (width, height) = size;
    let (left, top) = (((width - side) / 2) & !1, ((height - side) / 2) & !1);
    out.clear();
    let mut plane = |plane: &[u8], stride: usize, left: usize, top: usize, side: usize| {
        for row in plane.chunks_exact(stride).skip(top).take(side) {
            out.extend_from_slice(&row[left..left + side]);
        }
    };
    let (luma, chroma) = (width * height, (width / 2) * (height / 2));
    plane(&full[..luma], width, left, top, side);
    plane(
        &full[luma..luma + chroma],
        width / 2,
        left / 2,
        top / 2,
        side / 2,
    );
    plane(
        &full[luma + chroma..luma + 2 * chroma],
        width / 2,
        left / 2,
        top / 2,
        side / 2,
    );
}

/// A square YUV 4:2:0 picture for the encoder.
struct Square<'a> {
    planes: &'a [u8],
    side: usize,
}

impl Square<'_> {
    fn split(&self) -> (&[u8], &[u8], &[u8]) {
        let (luma, chroma) = (self.side * self.side, (self.side / 2) * (self.side / 2));
        (
            &self.planes[..luma],
            &self.planes[luma..luma + chroma],
            &self.planes[luma + chroma..luma + 2 * chroma],
        )
    }
}

impl openh264::formats::YUVSource for Square<'_> {
    fn dimensions(&self) -> (usize, usize) {
        (self.side, self.side)
    }

    fn strides(&self) -> (usize, usize, usize) {
        (self.side, self.side / 2, self.side / 2)
    }

    fn y(&self) -> &[u8] {
        self.split().0
    }

    fn u(&self) -> &[u8] {
        self.split().1
    }

    fn v(&self) -> &[u8] {
        self.split().2
    }
}

/// The clip's H.264 encoder: a keyframe every two seconds, so a seek lands
/// near where it was asked, and every picture kept (a file has no path to
/// overrun).
fn encoder() -> Result<openh264::encoder::Encoder, openh264::Error> {
    use openh264::encoder::{
        BitRate, Encoder, EncoderConfig, FrameRate, IntraFramePeriod, Profile, RateControlMode,
    };
    let config = EncoderConfig::new()
        .profile(Profile::Baseline)
        .bitrate(BitRate::from_bps(VIDEO_BITRATE))
        .rate_control_mode(RateControlMode::Bitrate)
        .max_frame_rate(FrameRate::from_hz(FPS as f32))
        .intra_frame_period(IntraFramePeriod::from_num_frames(2 * FPS))
        .skip_frames(false);
    Encoder::with_api_config(openh264::OpenH264API::from_source(), config)
}

/// The pictures of one take as they are encoded.
struct Film {
    encoder: openh264::encoder::Encoder,
    first: Instant,
    last: Instant,
}

impl Film {
    fn start(at: Instant) -> Result<Self, String> {
        Ok(Self {
            encoder: encoder().map_err(|error| error.to_string())?,
            first: at,
            last: at,
        })
    }

    /// Encodes the square taken at `at`. `None` when the encoder made no
    /// picture of it.
    fn frame(&mut self, square: &Square<'_>, at: Instant) -> Result<Option<Frame>, String> {
        let unit = self
            .encoder
            .encode(square)
            .map_err(|error| error.to_string())?
            .to_vec();
        self.last = at;
        Ok((!unit.is_empty()).then(|| Frame {
            at: at.saturating_duration_since(self.first),
            unit,
        }))
    }
}

/// A drawn picture at the camera's pace: a light disc drifting over a
/// gradient, so a take of it visibly moves.
#[cfg(any(test, feature = "demo"))]
fn pattern(out: &mut [u8], size: (usize, usize), step: u32) {
    let (width, height) = size;
    let (luma, chroma) = (width * height, (width / 2) * (height / 2));
    let turn = step as f32 * 0.08;
    let (centre_x, centre_y) = (
        width as f32 * (0.5 + 0.18 * turn.cos()),
        height as f32 * (0.5 + 0.18 * turn.sin()),
    );
    let radius = width.min(height) as f32 * 0.22;
    for (index, pixel) in out[..luma].iter_mut().enumerate() {
        let (x, y) = ((index % width) as f32, (index / width) as f32);
        let inside = (x - centre_x).hypot(y - centre_y) < radius;
        *pixel = if inside {
            225
        } else {
            (70.0 + 80.0 * y / height as f32) as u8
        };
    }
    out[luma..luma + chroma].fill(150);
    out[luma + chroma..luma + 2 * chroma].fill(110);
}

/// The camcorder's thread: reads pictures until it is dropped or cut, shows
/// each, and keeps the ones of the take.
fn shoot(shared: &Shared, lens: Lens, waker: &Waker) {
    let mut camera = match lens {
        Lens::Camera => match Source::open(None, CAMERA_BUDGET, FPS) {
            Ok(source) => Some(source),
            Err(error) => return shared.fail(error, waker),
        },
        #[cfg(any(test, feature = "demo"))]
        Lens::Pattern => None,
    };
    let native = camera.as_ref().map_or((640, 480), Source::size);
    let (size, side) = framing(native);
    shared.side.store(side as u16, Ordering::Relaxed);
    let mut full = vec![0u8; size.0 * size.1 * 3 / 2];
    let mut square = Vec::with_capacity(side * side * 3 / 2);
    let mut film: Option<Film> = None;
    #[cfg(any(test, feature = "demo"))]
    let mut step = 0u32;
    while !shared.stop.load(Ordering::Relaxed) {
        let at = match &mut camera {
            Some(camera) => match camera.read(&mut full, size) {
                Read::Frame(at) => at,
                Read::Idle => continue,
                Read::Ended => {
                    shared.fail("the camera stopped delivering frames".to_owned(), waker);
                    break;
                }
            },
            #[cfg(any(test, feature = "demo"))]
            None => {
                std::thread::sleep(Duration::from_secs(1) / FPS);
                step += 1;
                pattern(&mut full, size, step);
                Instant::now()
            }
            #[cfg(not(any(test, feature = "demo")))]
            None => break,
        };
        crop(&full, size, side, &mut square);
        let picture = Square {
            planes: &square,
            side,
        };
        let (y, u, v) = picture.split();
        let shown = side.min(PREVIEW_SIDE);
        let preview = crate::image::rgb_image(
            y,
            u,
            v,
            (side, side / 2, side / 2),
            (side, side),
            (shown, shown),
            0,
        );
        *locked(&shared.preview) = Some(Arc::new(preview));
        if shared.rolling.load(Ordering::Relaxed) && !shared.full.load(Ordering::Relaxed) {
            let film = match &mut film {
                Some(film) => film,
                None => match Film::start(at) {
                    Ok(started) => {
                        *locked(&shared.began) = Some(at);
                        film.insert(started)
                    }
                    Err(error) => {
                        shared.fail(error, waker);
                        break;
                    }
                },
            };
            let since = at.saturating_duration_since(film.first);
            if since >= LONGEST {
                shared.full.store(true, Ordering::Relaxed);
            } else if since.is_zero() || at.saturating_duration_since(film.last) >= CLOSEST {
                match film.frame(&picture, at) {
                    Ok(Some(frame)) => locked(&shared.frames).push(frame),
                    Ok(None) => {}
                    Err(error) => {
                        shared.fail(error, waker);
                        break;
                    }
                }
            }
        }
        waker.wake();
    }
    if let Some(camera) = &mut camera {
        camera.stop();
    }
}

/// What a take recorded, before it is made into a file.
pub struct Take {
    frames: Vec<Frame>,
    /// The pictures' side in pixels.
    side: u16,
    began: Option<Instant>,
    /// The microphone's mono 48 kHz samples and when the first arrived.
    sound: Option<(Vec<f32>, Instant)>,
}

/// A recorded video message, ready to send.
pub struct Clip {
    /// The MP4 file.
    pub mp4: Vec<u8>,
    /// Its length, rounded to whole seconds.
    pub seconds: u32,
    /// The microphone gave nothing, so the clip has pictures only.
    pub silent: bool,
}

impl Take {
    /// Whether the take holds no picture: it was cut before the camera
    /// delivered one.
    pub fn is_empty(&self) -> bool {
        self.frames.is_empty()
    }

    /// Encodes the sound and writes the file. Takes a moment for a long
    /// take, so not on the window's thread.
    pub fn clip(self) -> Result<Clip, String> {
        let (Some(last), Some(began)) = (self.frames.last(), self.began) else {
            return Err("nothing was recorded".to_owned());
        };
        let length = last.at + Duration::from_secs(1) / FPS;
        let sound = self.sound.map(|(mut samples, heard)| {
            crate::voice::normalize(&mut samples);
            lined_up(samples, began, heard, length)
        });
        let mp4 = mux(&self.frames, self.side, sound.as_deref())?;
        Ok(Clip {
            mp4,
            silent: sound.is_none(),
            seconds: (length.as_secs_f64().round() as u32).max(1),
        })
    }
}

/// The sound as long as the pictures and starting with them: the microphone
/// opens a moment after the first picture, so that moment is silence, and
/// what it heard before or after the pictures is cut.
fn lined_up(mut samples: Vec<f32>, began: Instant, heard: Instant, length: Duration) -> Vec<f32> {
    let count = |time: Duration| (time.as_secs_f64() * f64::from(crate::voice::RATE)) as usize;
    let late = count(heard.saturating_duration_since(began));
    let early = count(began.saturating_duration_since(heard)).min(samples.len());
    samples.drain(..early);
    samples.splice(0..0, std::iter::repeat_n(0.0, late));
    samples.resize(count(length), 0.0);
    samples
}

/// The NAL units of an Annex B access unit, without their start codes.
fn nals(unit: &[u8]) -> Vec<&[u8]> {
    let mut starts = Vec::new();
    let mut at = 0;
    while at + 3 <= unit.len() {
        if unit[at..at + 3] == [0, 0, 1] {
            starts.push(at + 3);
            at += 3;
        } else {
            at += 1;
        }
    }
    starts
        .iter()
        .enumerate()
        .map(|(index, &start)| {
            let end = starts.get(index + 1).map_or(unit.len(), |next| next - 3);
            let nal = &unit[start..end.max(start)];
            // A four-byte start code leaves its first zero behind the unit before it.
            let trimmed = nal
                .iter()
                .rposition(|byte| *byte != 0)
                .map_or(0, |last| last + 1);
            &nal[..trimmed]
        })
        .filter(|nal| !nal.is_empty())
        .collect()
}

const NAL_IDR: u8 = 5;
const NAL_SPS: u8 = 7;
const NAL_PPS: u8 = 8;
const NAL_DELIMITER: u8 = 9;

fn nal_type(nal: &[u8]) -> u8 {
    nal[0] & 0x1F
}

/// The mono 48 kHz `samples` as AAC-LC access units of [`AAC_FRAME`] samples.
fn aac(samples: &[f32]) -> Result<Vec<Vec<u8>>, String> {
    let options = ruaac::EncoderOptions::new(crate::voice::RATE, 1).bitrate(AUDIO_BITRATE);
    let mut encoder = ruaac::AacEncoder::new(&options).map_err(|error| error.to_string())?;
    let mut units = Vec::with_capacity(samples.len() / AAC_FRAME + 3);
    let mut unit = Vec::new();
    for chunk in samples.chunks(AAC_FRAME) {
        if encoder
            .encode(chunk, &mut unit)
            .map_err(|error| error.to_string())?
        {
            units.push(std::mem::take(&mut unit));
        }
    }
    while encoder
        .finish(&mut unit)
        .map_err(|error| error.to_string())?
    {
        units.push(std::mem::take(&mut unit));
    }
    Ok(units)
}

/// Writes the pictures, and the sound if there is any, as an MP4 whose
/// index comes first.
fn mux(frames: &[Frame], side: u16, sound: Option<&[f32]>) -> Result<Vec<u8>, String> {
    use mp4::{
        AacConfig, AudioObjectType, AvcConfig, Bytes, ChannelConfig, MediaConfig, Mp4Config,
        Mp4Sample, Mp4Writer, SampleFreqIndex, TrackConfig, TrackType,
    };
    let said = |error: mp4::Error| error.to_string();
    let first = frames.first().ok_or("nothing was recorded")?;
    let parameter = |kind: u8| {
        nals(&first.unit)
            .into_iter()
            .find(|nal| nal_type(nal) == kind)
            .map(<[u8]>::to_vec)
            .ok_or("the encoder did not describe its pictures")
    };
    let (sps, pps) = (parameter(NAL_SPS)?, parameter(NAL_PPS)?);
    let brand = |name: &str| name.parse().map_err(|_| "a bad brand".to_owned());
    let config = Mp4Config {
        major_brand: brand("mp42")?,
        minor_version: 0,
        compatible_brands: vec![brand("mp42")?, brand("isom")?, brand("avc1")?],
        timescale: 1000,
    };
    let mut writer =
        Mp4Writer::write_start(std::io::Cursor::new(Vec::new()), &config).map_err(said)?;
    writer
        .add_track(&TrackConfig {
            track_type: TrackType::Video,
            timescale: VIDEO_TIMESCALE,
            language: "und".to_owned(),
            media_conf: MediaConfig::AvcConfig(AvcConfig {
                width: side,
                height: side,
                seq_param_set: sps,
                pic_param_set: pps,
            }),
        })
        .map_err(said)?;
    let sound = match sound {
        Some(samples) if !samples.is_empty() => aac(samples)?,
        _ => Vec::new(),
    };
    if !sound.is_empty() {
        writer
            .add_track(&TrackConfig {
                track_type: TrackType::Audio,
                timescale: crate::voice::RATE,
                language: "und".to_owned(),
                media_conf: MediaConfig::AacConfig(AacConfig {
                    bitrate: AUDIO_BITRATE,
                    profile: AudioObjectType::AacLowComplexity,
                    freq_index: SampleFreqIndex::Freq48000,
                    chan_conf: ChannelConfig::Mono,
                }),
            })
            .map_err(said)?;
    }
    let ticks = |time: Duration| (time.as_secs_f64() * f64::from(VIDEO_TIMESCALE)).round() as u64;
    let mut sound = sound.into_iter().enumerate().peekable();
    for (index, frame) in frames.iter().enumerate() {
        // Sound up to this picture goes first, so the two tracks lie
        // together in the file as they play.
        let until = frame.at.as_secs_f64() * f64::from(crate::voice::RATE);
        while let Some((unit, bytes)) =
            sound.next_if(|(unit, _)| ((unit * AAC_FRAME) as f64) <= until)
        {
            writer
                .write_sample(
                    2,
                    &Mp4Sample {
                        start_time: (unit * AAC_FRAME) as u64,
                        duration: AAC_FRAME as u32,
                        rendering_offset: 0,
                        is_sync: true,
                        bytes: Bytes::from(bytes),
                    },
                )
                .map_err(said)?;
        }
        let start = ticks(frame.at);
        let end = frames
            .get(index + 1)
            .map_or(start + u64::from(VIDEO_TIMESCALE / FPS), |next| {
                ticks(next.at)
            });
        let mut sample = Vec::with_capacity(frame.unit.len());
        let mut keyframe = false;
        for nal in nals(&frame.unit) {
            match nal_type(nal) {
                // The parameter sets live in the index; a delimiter has no place in a file.
                NAL_SPS | NAL_PPS | NAL_DELIMITER => continue,
                NAL_IDR => keyframe = true,
                _ => {}
            }
            sample.extend_from_slice(&(nal.len() as u32).to_be_bytes());
            sample.extend_from_slice(nal);
        }
        writer
            .write_sample(
                1,
                &Mp4Sample {
                    start_time: start,
                    duration: (end.saturating_sub(start)).max(1) as u32,
                    rendering_offset: 0,
                    is_sync: keyframe,
                    bytes: Bytes::from(sample),
                },
            )
            .map_err(said)?;
    }
    for (unit, bytes) in sound {
        writer
            .write_sample(
                2,
                &Mp4Sample {
                    start_time: (unit * AAC_FRAME) as u64,
                    duration: AAC_FRAME as u32,
                    rendering_offset: 0,
                    is_sync: true,
                    bytes: Bytes::from(bytes),
                },
            )
            .map_err(said)?;
    }
    writer.write_end().map_err(said)?;
    Ok(index_first(writer.into_writer().into_inner()))
}

/// Moves the index (`moov`) before the pictures and sound (`mdat`), so a
/// phone can start playing before the whole file has arrived. The writer
/// puts it last. A file laid out any other way than the writer's is
/// returned as it came.
fn index_first(file: Vec<u8>) -> Vec<u8> {
    let boxes = top_level(&file);
    let [(ftyp, b"ftyp"), (mdat, b"mdat"), (moov, b"moov")] = boxes.as_slice() else {
        return file;
    };
    let mut index = file[moov.clone()].to_vec();
    if !shift_offsets(&mut index, moov.len() as u64) {
        return file;
    }
    let mut out = Vec::with_capacity(file.len());
    out.extend_from_slice(&file[ftyp.clone()]);
    out.extend_from_slice(&index);
    out.extend_from_slice(&file[mdat.clone()]);
    out
}

/// The top-level boxes of an MP4 with 32-bit sizes: each one's bytes and
/// type. Empty when a box does not fit.
fn top_level(file: &[u8]) -> Vec<(std::ops::Range<usize>, &[u8; 4])> {
    let mut boxes = Vec::new();
    let mut at = 0;
    while at < file.len() {
        let Some((size, kind)) = box_header(&file[at..]) else {
            return Vec::new();
        };
        boxes.push((at..at + size, kind));
        at += size;
    }
    boxes
}

/// The size and type of the box `bytes` starts with, when it has a plain
/// 32-bit size that fits.
fn box_header(bytes: &[u8]) -> Option<(usize, &[u8; 4])> {
    let size = u32::from_be_bytes(*bytes.first_chunk::<4>()?) as usize;
    let kind = bytes.get(4..8)?.first_chunk::<4>()?;
    (size >= 8 && size <= bytes.len()).then_some((size, kind))
}

/// Adds `by` to every chunk offset under `bytes`, a box that holds tracks.
/// `false` when an offset would not fit or a box is malformed.
fn shift_offsets(bytes: &mut [u8], by: u64) -> bool {
    let Some((size, kind)) = box_header(bytes).map(|(size, kind)| (size, *kind)) else {
        return false;
    };
    match &kind {
        b"moov" | b"trak" | b"mdia" | b"minf" | b"stbl" => {
            let mut at = 8;
            while at < size {
                let Some((inner, _)) = box_header(&bytes[at..size]) else {
                    return false;
                };
                if !shift_offsets(&mut bytes[at..at + inner], by) {
                    return false;
                }
                at += inner;
            }
            true
        }
        // Version and flags, a count, then that many 32-bit offsets.
        b"stco" => bytes[16.min(size)..size]
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .all(|offset| {
                u32::try_from(u64::from(u32::from_be_bytes(*offset)) + by)
                    .map(|moved| *offset = moved.to_be_bytes())
                    .is_ok()
            }),
        b"co64" => {
            for offset in bytes[16.min(size)..size].as_chunks_mut::<8>().0 {
                *offset = (u64::from_be_bytes(*offset) + by).to_be_bytes();
            }
            true
        }
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A take of `seconds` of the drawn picture with a tone beside it, made
    /// as fast as the encoder goes.
    fn take(seconds: u32, sound: bool) -> Take {
        let began = Instant::now();
        let (size, side) = framing((640, 480));
        let mut full = vec![0u8; size.0 * size.1 * 3 / 2];
        let mut square = Vec::new();
        let mut film = Film::start(began).unwrap();
        let mut frames = Vec::new();
        for step in 0..seconds * FPS {
            pattern(&mut full, size, step);
            crop(&full, size, side, &mut square);
            let picture = Square {
                planes: &square,
                side,
            };
            let at = began + Duration::from_secs(1) * step / FPS;
            frames.extend(film.frame(&picture, at).unwrap());
        }
        let tone = (0..seconds * crate::voice::RATE)
            .map(|index| (index as f32 * 440.0 * std::f32::consts::TAU / 48_000.0).sin() * 0.4)
            .collect();
        Take {
            frames,
            side: side as u16,
            began: Some(began),
            sound: sound.then_some((tone, began)),
        }
    }

    #[test]
    fn the_camera_is_read_at_the_clips_height_and_cut_square() {
        assert_eq!(framing((640, 480)), ((640, 480), 480));
        assert_eq!(framing((1280, 720)), ((854, 480), 480));
        // A portrait camera is cut across, and a small one keeps its size.
        assert_eq!(framing((720, 1280)), ((480, 854), 480));
        assert_eq!(framing((320, 240)), ((320, 240), 240));

        // The cut is the middle: a picture bright only there stays bright.
        let (width, height, side) = (8usize, 4usize, 4usize);
        let mut full = vec![0u8; width * height * 3 / 2];
        for row in 0..height {
            full[row * width + 2..row * width + 6].fill(200);
        }
        let mut square = Vec::new();
        crop(&full, (width, height), side, &mut square);
        assert_eq!(square.len(), side * side * 3 / 2);
        assert!(square[..side * side].iter().all(|pixel| *pixel == 200));
    }

    #[test]
    fn an_access_unit_splits_into_its_units() {
        let unit = [
            0, 0, 0, 1, 0x09, 0xF0, 0, 0, 0, 1, 0x67, 1, 2, 0, 0, 1, 0x65, 9,
        ];
        let found = nals(&unit);
        assert_eq!(found, [&[0x09, 0xF0][..], &[0x67, 1, 2], &[0x65, 9]]);
        assert_eq!(nal_type(found[2]), NAL_IDR);
        assert!(nals(&[1, 2, 3]).is_empty());
    }

    #[test]
    fn the_sound_starts_with_the_first_picture_and_ends_with_the_last() {
        let began = Instant::now();
        let second = Duration::from_secs(1);
        // The microphone opened a tenth of a second late: that much silence leads.
        let late = lined_up(vec![1.0; 48_000], began, began + second / 10, second);
        assert_eq!(late.len(), 48_000);
        assert!(late[..4_800].iter().all(|sample| *sample == 0.0));
        assert!(late[4_800..].iter().all(|sample| *sample == 1.0));
        // It was already open: what it heard before the picture is cut, and
        // a take that outlasts its sound ends in silence.
        let early = lined_up(vec![1.0; 24_000], began + second / 10, began, second);
        assert_eq!(early.len(), 48_000);
        assert!(early[..19_200].iter().all(|sample| *sample == 1.0));
        assert!(early[19_200..].iter().all(|sample| *sample == 0.0));
    }

    /// The whole way: a take becomes a file this app's own reader, picture
    /// decoder and sound decoder play, with its index first.
    #[test]
    fn a_take_becomes_a_square_clip_with_sound() {
        let clip = take(2, true).clip().expect("the take is written");
        assert_eq!(clip.seconds, 2);
        assert!(!clip.silent);
        let kinds: Vec<_> = top_level(&clip.mp4)
            .into_iter()
            .map(|(_, kind)| *kind)
            .collect();
        assert_eq!(kinds, [*b"ftyp", *b"moov", *b"mdat"]);

        let poster = crate::mp4_video::poster(&clip.mp4).expect("the clip reads as a video");
        assert_eq!((poster.width, poster.height, poster.seconds), (480, 480, 2));
        let picture = poster.picture.expect("its pictures decode");
        assert_eq!(picture.width(), picture.height());

        let size = clip.mp4.len() as u64;
        let reader = mp4::Mp4Reader::read_header(std::io::Cursor::new(&clip.mp4), size).unwrap();
        assert_eq!(reader.tracks().len(), 2);
        let pictures = reader.tracks().get(&1).unwrap();
        assert_eq!(pictures.sample_count(), 2 * FPS);
        assert!(pictures.duration() > Duration::from_millis(1950));

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("note.mp4");
        std::fs::write(&path, &clip.mp4).unwrap();
        let (sound, rate, channels) = crate::video::sound_of(&path).expect("its sound decodes");
        assert_eq!((rate, channels), (48_000, 1));
        let seconds = sound.len() as f64 / 48_000.0;
        assert!((1.9..2.2).contains(&seconds), "{seconds} seconds of sound");
        // The tone survived: about as loud as it went in (0.4 peak, raised
        // by the same normalising a voice message gets).
        let loudness =
            (sound.iter().map(|sample| sample * sample).sum::<f32>() / sound.len() as f32).sqrt();
        assert!(loudness > 0.2, "the sound's loudness is {loudness}");
    }

    #[test]
    fn a_take_without_a_microphone_is_a_silent_clip() {
        let clip = take(1, false).clip().expect("the take is written");
        assert!(clip.silent);
        let size = clip.mp4.len() as u64;
        let reader = mp4::Mp4Reader::read_header(std::io::Cursor::new(&clip.mp4), size).unwrap();
        assert_eq!(reader.tracks().len(), 1);
        assert!(crate::mp4_video::poster(&clip.mp4).is_some());
    }

    #[test]
    fn a_take_cut_before_its_first_picture_is_refused() {
        let empty = Take {
            frames: Vec::new(),
            side: 480,
            began: None,
            sound: None,
        };
        assert!(empty.is_empty());
        assert!(empty.clip().is_err());
    }

    /// The camcorder itself, on the drawn picture and the synthetic voice:
    /// it shows what it sees, keeps nothing until it rolls, and its take
    /// makes a clip.
    #[test]
    fn the_camcorder_shows_then_records_when_told() {
        let within = |what: &dyn Fn() -> bool| {
            let began = Instant::now();
            while !what() && began.elapsed() < Duration::from_secs(10) {
                std::thread::sleep(Duration::from_millis(10));
            }
            what()
        };
        let mut camcorder = Camcorder::simulated(Waker::default());
        assert!(within(&|| camcorder.preview().is_some()), "a picture shows");
        let preview = camcorder.preview().unwrap();
        assert_eq!(
            (preview.width, preview.height),
            (PREVIEW_SIDE, PREVIEW_SIDE)
        );
        assert!(!camcorder.rolling());
        assert_eq!(camcorder.elapsed(), Duration::ZERO);
        assert!(locked(&camcorder.shared.frames).is_empty());

        camcorder.roll();
        assert!(camcorder.rolling());
        assert!(within(&|| camcorder.elapsed() >= Duration::from_millis(600)));
        let take = camcorder.cut();
        assert!(!take.is_empty());
        assert!(take.sound.is_some(), "the microphone recorded beside it");
        let clip = take.clip().expect("the take is written");
        assert!(clip.seconds >= 1);
        assert!(crate::mp4_video::poster(&clip.mp4).is_some());
    }
}
