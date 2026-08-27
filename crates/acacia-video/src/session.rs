//! One playing video.
//!
//! A [`PlaybackSession`] owns everything a clip needs in order to play: the
//! source handle, the decoder worker, the transport, the clock, and the audio
//! voice. It owns no presentation state and no document identity.
//!
//! That split is the point. A presenter reads [`PlaybackSession::presented`]
//! and decides for itself where the pixels go -- the UI surface uploads them
//! into a keyed texture, and a render-texture or offscreen-capture presenter
//! would do something else with the same borrow. `presented` takes `&self`, so
//! several presenters can read one session in a tick; nothing here has to
//! change for one decoded stream to feed more than one of them later.

use std::sync::Arc;

use acacia_loader::{Handle, HandleState};

use crate::clip::VideoClip;
use crate::decode::registry::Selection;
use crate::decode::{VideoError, VideoFrame};
use crate::error::PlaybackError;
use crate::events::VideoEventKind;
use crate::stream::StreamState;

pub mod clock;

pub use clock::{ClockSource, ClockStep, Motion, PlaybackClock};

/// What the transport is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum PlaybackState {
    #[default]
    Stopped,
    Playing,
    Paused,
}

impl PlaybackState {
    /// The value this state travels as across the ABI.
    ///
    /// Written out rather than derived from the discriminant so that reordering
    /// the variants cannot silently renumber a contract, which is the same
    /// reason `VideoErrorCategory::code` exists.
    pub fn code(self) -> u8 {
        match self {
            Self::Stopped => 0,
            Self::Playing => 1,
            Self::Paused => 2,
        }
    }
}

/// How far along a session is, as a presenter sees it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Readiness {
    /// The clip has not finished loading. There is nothing to present.
    Loading,
    /// The clip is loaded and the session is decoding.
    Ready,
    /// The session stopped on an error and holds no decoder.
    Failed,
}

impl Readiness {
    /// The value this readiness travels as across the ABI. Written out for the
    /// reason [`PlaybackState::code`] is.
    pub fn code(self) -> u8 {
        match self {
            Self::Loading => 0,
            Self::Ready => 1,
            Self::Failed => 2,
        }
    }
}

/// The frame a presenter should be showing, and a revision that changes only
/// when the picture does.
///
/// Borrowed rather than handed over, so more than one presenter can read the
/// same frame in a tick and each decide from `revision` whether it has work.
#[derive(Clone, Copy)]
pub struct PresentedFrame<'a> {
    pub frame: &'a VideoFrame,
    pub revision: u64,
}

/// What one [`PlaybackSession::tick`] produced.
///
/// `events` are in the order they happened; the caller addresses them to
/// whatever surface identity it keeps, which the session deliberately does not
/// know.
pub struct SessionUpdate {
    pub events: Vec<VideoEventKind>,
    pub readiness: Readiness,
}

impl SessionUpdate {
    fn quiet(readiness: Readiness) -> Self {
        Self {
            events: Vec::new(),
            readiness,
        }
    }
}

/// The mixer handles a session may drive this tick.
///
/// The voice id comes from the caller because voice ids are allocated out of a
/// space the session cannot see.
#[cfg(feature = "audio")]
#[derive(Clone, Copy)]
pub struct AudioRoute<'a> {
    pub state: Option<&'a acacia_audio::AudioState>,
    pub clock: Option<&'a acacia_audio::AudioClock>,
    pub voice: u32,
}

/// What a tick needs from the audio engine, or nothing at all in a build
/// without the `audio` feature -- one call shape either way.
#[cfg(feature = "audio")]
pub type AudioTick<'a> = Option<AudioRoute<'a>>;
#[cfg(not(feature = "audio"))]
pub type AudioTick<'a> = ();

/// The mixer voice a session is driving, and what it needs to keep the video
/// clock locked to the audio sample cursor.
#[cfg(feature = "audio")]
#[derive(Debug)]
pub(crate) struct AudioRouting {
    pub(crate) voice: Option<u32>,
    pub(crate) start_samples: Option<u64>,
    pub(crate) start_position: f64,
    pub(crate) speed: f32,
    pub(crate) looping: bool,
    pub(crate) paused: bool,
    pub(crate) pause_started: Option<u64>,
}

#[cfg(feature = "audio")]
impl AudioRouting {
    fn new() -> Self {
        Self {
            voice: None,
            start_samples: None,
            start_position: 0.0,
            speed: 1.0,
            looping: false,
            paused: false,
            pause_started: None,
        }
    }
}

/// Source, decoder, clock, transport, audio, and state for one playing video.
pub struct PlaybackSession {
    clip: Handle<VideoClip>,
    src: String,
    state: PlaybackState,
    looping: bool,
    speed: f32,
    clock: PlaybackClock,
    stream: Option<StreamState>,
    /// A seek asked for since the last tick. Held rather than applied on the
    /// spot so it lands after the restart-from-end check and so a seek issued
    /// while the clip is still loading is not clamped against a duration
    /// nobody knows yet.
    seek_request: Option<f64>,
    /// The next decode request must seek rather than poll forward.
    stream_seek: bool,
    started_emitted: bool,
    /// The failure that stopped this session, kept after the event carrying it
    /// has been drained. A game that polls rather than listens has no other way
    /// to ask why a surface went quiet.
    last_error: Option<PlaybackError>,
    #[cfg(feature = "audio")]
    pub(crate) audio: AudioRouting,
}

impl PlaybackSession {
    pub fn new(clip: Handle<VideoClip>, src: String) -> Self {
        Self {
            clip,
            src,
            state: PlaybackState::Stopped,
            looping: false,
            speed: 1.0,
            clock: PlaybackClock::default(),
            stream: None,
            seek_request: None,
            stream_seek: false,
            started_emitted: false,
            last_error: None,
            #[cfg(feature = "audio")]
            audio: AudioRouting::new(),
        }
    }

    /// The authored `src` this session was opened from.
    pub fn src(&self) -> &str {
        &self.src
    }

    pub fn clip(&self) -> &Handle<VideoClip> {
        &self.clip
    }

    pub fn state(&self) -> PlaybackState {
        self.state
    }

    pub fn looping(&self) -> bool {
        self.looping
    }

    pub fn speed(&self) -> f32 {
        self.speed
    }

    /// Where the transport currently sits, in seconds.
    pub fn position(&self) -> f64 {
        self.clock.position()
    }

    /// What moves this session's position.
    pub fn clock_source(&self) -> ClockSource {
        self.clock.source()
    }

    /// Hand the clock to a different master. The position stays put, so a
    /// clip handed to a timeline mid-play does not jump.
    pub fn set_clock_source(&mut self, source: ClockSource) {
        self.clock.set_source(source);
    }

    /// The clip's length, or zero while it is still loading.
    pub fn duration(&self) -> f64 {
        self.clip.get().map_or(0.0, |clip| clip.duration)
    }

    pub fn progress(&self) -> f64 {
        let duration = finite_nonnegative_f64(self.duration());
        if duration > 0.0 {
            finite_nonnegative_f64(self.clock.position() / duration).clamp(0.0, 1.0)
        } else {
            0.0
        }
    }

    /// Whether the clip is loaded, still loading, or beyond recovery.
    ///
    /// This is the view before a tick runs. [`SessionUpdate::readiness`] is the
    /// view after, and differs when the tick itself failed.
    pub fn readiness(&self) -> Readiness {
        match self.clip.state() {
            HandleState::Failed | HandleState::Missing => Readiness::Failed,
            HandleState::NotLoaded | HandleState::Loading => Readiness::Loading,
            HandleState::Loaded => {
                if self.clip.get().is_some() {
                    Readiness::Ready
                } else {
                    Readiness::Loading
                }
            }
        }
    }

    /// Why this session stopped, or `None` if it has not failed.
    ///
    /// Outlives the event that reported it: an event is drained once, and a
    /// game that polls a surface each frame would otherwise never see one.
    pub fn last_error(&self) -> Option<&PlaybackError> {
        self.last_error.as_ref()
    }

    /// Which backend decodes this session, and what the others said. `None`
    /// until a decoder has been opened.
    pub fn selection(&self) -> Option<&Selection> {
        self.stream.as_ref().map(StreamState::selection)
    }

    /// The frame a presenter should be showing, if one has been decoded.
    pub fn presented(&self) -> Option<PresentedFrame<'_>> {
        let stream = self.stream.as_ref()?;
        Some(PresentedFrame {
            frame: stream.current()?,
            revision: stream.revision(),
        })
    }

    pub fn set_looping(&mut self, looping: bool) {
        self.looping = looping;
    }

    pub fn set_speed(&mut self, speed: f32) {
        self.speed = finite_nonnegative_f32(speed);
    }

    pub fn play(&mut self) {
        self.state = PlaybackState::Playing;
    }

    /// Hold the current frame. A stopped session is left alone: pausing what is
    /// not running would lose the reset-to-zero a stop stands for.
    pub fn pause(&mut self) {
        if self.state == PlaybackState::Playing {
            self.state = PlaybackState::Paused;
        }
    }

    pub fn stop(&mut self) {
        self.state = PlaybackState::Stopped;
        self.clock.rewind();
        self.started_emitted = false;
    }

    /// Ask for a new position. Applied by the next [`Self::tick`], clamped to
    /// the clip's length once that length is known.
    pub fn seek(&mut self, seconds: f64) {
        if seconds.is_finite() {
            self.seek_request = Some(seconds);
        }
    }

    /// The seek waiting for the next tick, if one was asked for.
    ///
    /// Successive seeks collapse to the last one, which is what this reports:
    /// asking three times before a tick moves the transport once.
    pub fn pending_seek(&self) -> Option<f64> {
        self.seek_request
    }

    /// Advance one frame of engine time: route audio, move the clock, and keep
    /// the decoder pointed at the frame the clock now covers.
    pub fn tick(&mut self, dt: f64, audio: AudioTick<'_>) -> SessionUpdate {
        match self.readiness() {
            Readiness::Failed => {
                let detail = self
                    .clip
                    .error()
                    .map(|error| error.to_string())
                    .unwrap_or_else(|| "video asset is missing".to_string());
                let message = format!("load video asset '{}' failed: {detail}", self.src);
                self.fail(PlaybackError::source(message), audio)
            }
            Readiness::Loading => {
                // The decoder holds a clip that is being replaced under it.
                self.stream = None;
                self.stop_audio(audio);
                SessionUpdate::quiet(Readiness::Loading)
            }
            Readiness::Ready => {
                let clip = self.clip.get().expect("readiness proved the clip loaded");
                self.tick_loaded(dt, &clip, audio)
            }
        }
    }

    fn tick_loaded(
        &mut self,
        dt: f64,
        clip: &Arc<VideoClip>,
        audio: AudioTick<'_>,
    ) -> SessionUpdate {
        // A hot reload can swap the asset behind the handle. The running worker
        // decodes the clip it was opened on, so it has to go.
        if self.stream.as_ref().is_some_and(|s| !s.matches_clip(clip)) {
            self.stream = None;
            self.stop_audio(audio);
        }

        // Playing after a completed non-looping run starts from the beginning
        // rather than immediately ending again.
        let duration = clip.duration;
        if self.state == PlaybackState::Playing
            && duration.is_finite()
            && duration > 0.0
            && self.clock.position() >= duration
        {
            self.apply_seek(0.0, duration);
            self.reset_audio_after_seek(audio);
        }
        if let Some(target) = self.seek_request.take() {
            self.apply_seek(target, duration);
            self.reset_audio_after_seek(audio);
        }

        let master = self.route_audio(clip, audio);
        let mut events = self.step_clock(master, dt, duration);
        if events.contains(&VideoEventKind::Ended) {
            self.started_emitted = false;
            self.stop_audio(audio);
        }

        match self.drive_stream(clip) {
            Err(error) => {
                let backend = self.selection().map(|selection| selection.chosen);
                let mut update = self.fail(PlaybackError::decode(&error, backend), audio);
                events.append(&mut update.events);
                SessionUpdate {
                    events,
                    readiness: update.readiness,
                }
            }
            Ok(has_frame) => {
                if has_frame && self.state == PlaybackState::Playing && !self.started_emitted {
                    events.push(VideoEventKind::Started);
                    self.started_emitted = true;
                }
                SessionUpdate {
                    events,
                    readiness: Readiness::Ready,
                }
            }
        }
    }

    /// Keep the decoder on the frame the clock covers, opening one if this
    /// session has none yet. Reports whether a frame is ready to present.
    fn drive_stream(&mut self, clip: &Arc<VideoClip>) -> Result<bool, VideoError> {
        let seek = std::mem::take(&mut self.stream_seek);
        let clock = self.clock.position();
        if self.stream.is_none() {
            // A fresh decoder starts wherever the clock already is, so the
            // first request polls: `StreamState` seeks on its own when it has
            // no frame and the clock is past zero.
            let mut stream = StreamState::for_clip(clip.clone())?;
            let opened = stream.poll_frame(clock).map(|_| stream.current().is_some());
            if opened.is_ok() {
                self.stream = Some(stream);
            }
            return opened;
        }
        let stream = self.stream.as_mut().expect("checked just above");
        let request = if seek {
            stream.seek_frame(clock)
        } else {
            stream.poll_frame(clock)
        };
        request.map(|_| stream.current().is_some())
    }

    /// Stop on an error: the transport halts and the decoder is released, so a
    /// caller that keeps the session sees a `Failed` readiness rather than a
    /// stalled picture.
    fn fail(&mut self, error: PlaybackError, audio: AudioTick<'_>) -> SessionUpdate {
        self.state = PlaybackState::Stopped;
        self.stream = None;
        self.stop_audio(audio);
        self.last_error = Some(error.clone());
        SessionUpdate {
            events: vec![VideoEventKind::Error(error)],
            readiness: Readiness::Failed,
        }
    }

    fn apply_seek(&mut self, seconds: f64, duration: f64) {
        self.clock.seek_to(seconds, duration);
        self.stream_seek = true;
    }

    /// Move the clock one tick and translate what it crossed into transport
    /// state and events. The clock reports boundaries; deciding that reaching
    /// the end of a non-looping clip stops the transport is this side's call.
    pub(crate) fn step_clock(
        &mut self,
        master: Option<f64>,
        dt: f64,
        duration: f64,
    ) -> Vec<VideoEventKind> {
        let motion = Motion {
            duration,
            speed: self.speed,
            looping: self.looping,
            playing: self.state == PlaybackState::Playing,
        };
        match self.clock.step(master, dt, motion) {
            ClockStep::Advanced => Vec::new(),
            ClockStep::Looped => vec![VideoEventKind::Looped],
            ClockStep::Ended => {
                self.state = PlaybackState::Stopped;
                vec![VideoEventKind::Ended]
            }
        }
    }

    /// Forget which wrap of a looping clip the master clock was on. A voice
    /// that has been stopped and restarted counts wraps from zero again.
    #[cfg(feature = "audio")]
    pub(crate) fn reset_loop_index(&mut self) {
        self.clock.reset_loop_index();
    }

    #[cfg(feature = "audio")]
    fn route_audio(&mut self, clip: &VideoClip, audio: AudioTick<'_>) -> Option<f64> {
        let route = audio?;
        crate::audio_route::route_audio_and_master(
            self,
            clip,
            route.voice,
            route.state,
            route.clock,
        )
    }

    #[cfg(not(feature = "audio"))]
    fn route_audio(&mut self, _clip: &VideoClip, _audio: AudioTick<'_>) -> Option<f64> {
        None
    }

    #[cfg(feature = "audio")]
    pub(crate) fn stop_audio(&mut self, audio: AudioTick<'_>) {
        crate::audio_route::stop_audio(self, audio.and_then(|route| route.state));
    }

    #[cfg(not(feature = "audio"))]
    pub(crate) fn stop_audio(&mut self, _audio: AudioTick<'_>) {}

    #[cfg(feature = "audio")]
    fn reset_audio_after_seek(&mut self, audio: AudioTick<'_>) {
        crate::audio_route::reset_audio_after_seek(self, audio.and_then(|route| route.state));
    }

    #[cfg(not(feature = "audio"))]
    fn reset_audio_after_seek(&mut self, _audio: AudioTick<'_>) {}

    /// The decode worker, for the crate's own tests to inspect.
    #[cfg(all(test, feature = "ui"))]
    pub(crate) fn stream(&self) -> Option<&StreamState> {
        self.stream.as_ref()
    }

    /// Put the session where a completed non-looping run leaves it: clock at
    /// the end, transport stopped, no start event owed. Tests only -- reaching
    /// that state for real means decoding the whole clip.
    #[cfg(all(test, feature = "ui"))]
    pub(crate) fn park_ended(&mut self) {
        self.clock.set_position(self.duration());
        self.state = PlaybackState::Stopped;
        self.started_emitted = false;
    }

    /// Place the clock without asking the transport or the decoder. Tests only.
    #[cfg(all(test, feature = "ui"))]
    pub(crate) fn park_at(&mut self, seconds: f64) {
        self.clock.set_position(seconds);
    }
}

fn finite_nonnegative_f64(value: f64) -> f64 {
    if value.is_finite() {
        value.max(0.0)
    } else {
        0.0
    }
}

fn finite_nonnegative_f32(value: f32) -> f32 {
    if value.is_finite() {
        value.max(0.0)
    } else {
        0.0
    }
}

#[cfg(test)]
#[path = "tests/session/mod.rs"]
mod tests;
