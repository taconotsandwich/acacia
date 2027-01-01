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
//!
//! # Hot reload
//!
//! An asset reload swaps the clip behind a handle a session is already
//! holding. The session did not ask for it, the surface's `src` has not
//! changed, and there is no new session to install -- so the policy is about
//! what survives the swap rather than about what replaces it.
//!
//! - **The transport survives.** A clip that was playing goes on playing and a
//!   paused one stays paused. Reloading is the author changing the media, not
//!   a viewer touching the controls, and pausing a running clip because a file
//!   was written is a command nobody gave.
//! - **The position survives in absolute time**, clamped into the replacement.
//!   Normalized progress was the alternative and it is wrong for the case that
//!   actually happens: an author trims a clip's head and wants to keep looking
//!   at the shot they were looking at, which is a time rather than a fraction.
//!   A reload that trims past where the surface was sitting leaves a paused
//!   surface on the new last frame and restarts a playing one, which is the
//!   play-from-ended rule in [`crate::control`] rather than a new one.
//! - **The decoder and the voice do not survive, and they go together.** The
//!   worker decodes the clip it was opened on and the voice is playing the old
//!   soundtrack, so both are torn down in the tick that notices and both are
//!   rebuilt by the end of it. Doing one without the other is how a picture
//!   comes to run against the wrong sound.
//! - **The surface's source generation moves.** It is the only thing that tells
//!   a game its last reading was of a different clip, and after a reload every
//!   earlier reading is. Only the presenter can move it, because the session
//!   does not know which surface it belongs to -- hence
//!   [`SessionUpdate::reloaded`], which is what the presenter acts on.
//! - **It is reported as a source change**, because that is what it is:
//!   `SourceReplaced` for the generation that ended, then `SourceLoading` for
//!   the one that arrived, then `Ready` when the replacement's first frame
//!   lands. A game that reacts to a source change needs no second code path
//!   for the reloading case.

use acacia_core::AssetState;
use acacia_loader::Handle;

use std::sync::Arc;

use crate::clip::VideoClip;
use crate::decode::budget::DecodeBudget;
use crate::decode::registry::Selection;
use crate::decode::{VideoError, VideoFrame};
use crate::error::VideoPlaybackError;
use crate::events::VideoEventKind;
use crate::stream::StreamState;

pub mod clock;
mod tick;

pub use clock::{ClockSource, ClockStep, Motion, PlaybackClock};

pub(crate) const MIN_PLAYBACK_SPEED: f32 = 0.01;

/// What the transport is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum VideoPlaybackState {
    #[default]
    Stopped,
    Playing,
    Paused,
}

impl VideoPlaybackState {
    /// The value this state travels as across the ABI.
    ///
    /// Written out rather than derived from the discriminant so that reordering
    /// the variants cannot silently renumber a contract, which is the same
    /// reason `VideoErrorCategory`'s ABI code exists.
    pub(crate) fn code_internal(self) -> u8 {
        match self {
            Self::Stopped => 0,
            Self::Playing => 1,
            Self::Paused => 2,
        }
    }
}

/// How far along a session is, as a presenter sees it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VideoReadiness {
    /// The clip has not finished loading. There is nothing to present.
    Loading,
    /// The clip is loaded and the session is decoding.
    Ready,
    /// The session stopped on an error and holds no decoder.
    Failed,
}

impl VideoReadiness {
    /// The value this readiness travels as across the ABI. Written out for the
    /// reason `VideoPlaybackState`'s ABI code is.
    pub(crate) fn code_internal(self) -> u8 {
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
    pub readiness: VideoReadiness,
    /// The clip behind this session's handle was replaced under it: a hot
    /// reload, rather than a caller naming a different source.
    ///
    /// Set at the tick boundary and nowhere else, so the steps inside a tick
    /// leave it false. The presenter is what acts on it -- see the hot-reload
    /// policy on this module.
    pub reloaded: bool,
}

impl SessionUpdate {
    /// The shape every step inside a tick returns. `reloaded` is written once,
    /// by [`PlaybackSession::tick`], out of what the whole tick noticed.
    fn of(events: Vec<VideoEventKind>, readiness: VideoReadiness) -> Self {
        Self {
            events,
            readiness,
            reloaded: false,
        }
    }

    fn quiet(readiness: VideoReadiness) -> Self {
        Self::of(Vec::new(), readiness)
    }
}

/// The mixer handles a session may drive this tick.
///
/// The voice id comes from the caller because voice ids are allocated out of a
/// space the session cannot see.
#[cfg(feature = "audio")]
#[derive(Clone, Copy)]
pub struct AudioRoute<'a> {
    pub state: Option<&'a acacia_audio::engine::AudioState>,
    pub clock: Option<&'a acacia_audio::AudioClock>,
    pub voice: u32,
    /// What the surface asks of the mixer. Passed in rather than held by the
    /// session because the surface owns it -- a source change replaces the
    /// session and must not replace the volume with it.
    pub settings: crate::audio_settings::VideoAudioSettings,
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
pub(crate) struct AudioRouting {
    pub(crate) voice: Option<u32>,
    pub(crate) stream: Option<crate::audio_stream::AudioDecodeStream>,
    pub(crate) retired_streams: Vec<crate::audio_stream::AudioDecodeStream>,
    pub(crate) retired_underrun_frames: u64,
    pub(crate) start_position: f64,
    pub(crate) last_master_position: f64,
    pub(crate) speed: f32,
    pub(crate) looping: bool,
    pub(crate) paused: bool,
    pub(crate) pending_seek: Option<f64>,
    pub(crate) natural_end: bool,
    /// What the running voice was last told, which is not what the surface
    /// asks for -- the difference between the two is the command to send. The
    /// first three can only be chosen when a voice starts, so a change to any
    /// of them restarts it; the gain can be changed on a voice already
    /// playing. All three are meaningful only while `voice` is `Some`, and
    /// starting one writes all three, so a stop leaves them where they were.
    pub(crate) bus: acacia_audio::AudioBusId,
    pub(crate) priority: acacia_audio::AudioPriority,
    pub(crate) volume: f32,
}

#[cfg(feature = "audio")]
impl AudioRouting {
    fn new() -> Self {
        Self {
            voice: None,
            stream: None,
            retired_streams: Vec::new(),
            retired_underrun_frames: 0,
            start_position: 0.0,
            last_master_position: 0.0,
            speed: 1.0,
            looping: false,
            paused: false,
            pending_seek: None,
            natural_end: false,
            bus: acacia_audio::AudioBusId::MASTER,
            priority: acacia_audio::AudioPriority::new(200),
            volume: 1.0,
        }
    }
}

/// Source, decoder, clock, transport, audio, and state for one playing video.
pub struct PlaybackSession {
    clip: Handle<VideoClip>,
    src: String,
    /// The world's decode budget, carried so the decoder this session opens is
    /// counted against the document that asked for it.
    budget: Arc<DecodeBudget>,
    state: VideoPlaybackState,
    looping: bool,
    speed: f32,
    clock: PlaybackClock,
    stream: Option<StreamState>,
    /// The last loaded clip this session ticked, even when no picture was
    /// wanted and therefore no stream existed to identify a hot reload.
    observed_clip: Option<Arc<VideoClip>>,
    /// A seek asked for since the last tick. Held rather than applied on the
    /// spot so it lands after the restart-from-end check and so a seek issued
    /// while the clip is still loading is not clamped against a duration
    /// nobody knows yet.
    seek_request: Option<f64>,
    /// The next decode request must seek rather than poll forward.
    stream_seek: bool,
    /// Whether anyone is showing this session's picture. See
    /// [`Self::set_picture_wanted`].
    picture_wanted: bool,
    /// The transport state the last event described. Transport events are the
    /// difference between this and [`Self::state`], so every path that moves
    /// the transport -- a command, the markup, the clock reaching the end --
    /// reports itself without having to remember to.
    reported_state: VideoPlaybackState,
    /// Whether the last tick had a frame to present. The edge into `true` is
    /// what `Ready` reports, and the edge out of it is what makes a stall
    /// visible.
    frame_presented: bool,
    /// Whether this source has ever shown a frame. Before it has, having no
    /// picture is loading rather than stalling.
    ever_presented: bool,
    /// Whether the reposition in flight was asked for. Only then is its landing
    /// a `SeekCompleted`: a clip restarting from its end repositions too, and
    /// nobody asked.
    announce_seek: bool,
    /// The failure that stopped this session, kept after the event carrying it
    /// has been drained. A game that polls rather than listens has no other way
    /// to ask why a surface went quiet.
    last_error: Option<VideoPlaybackError>,
    /// A hot reload was noticed and has not been reported yet. Taken by the
    /// tick that reports it, so a presenter that ticks a session and reads the
    /// update sees each reload exactly once.
    reloaded: bool,
    #[cfg(feature = "audio")]
    pub(crate) audio: AudioRouting,
}

impl PlaybackSession {
    pub fn new(clip: Handle<VideoClip>, src: String, budget: Arc<DecodeBudget>) -> Self {
        Self {
            clip,
            src,
            budget,
            state: VideoPlaybackState::Stopped,
            looping: false,
            speed: 1.0,
            clock: PlaybackClock::default(),
            stream: None,
            observed_clip: None,
            seek_request: None,
            stream_seek: false,
            picture_wanted: true,
            reported_state: VideoPlaybackState::Stopped,
            frame_presented: false,
            ever_presented: false,
            announce_seek: false,
            last_error: None,
            reloaded: false,
            #[cfg(feature = "audio")]
            audio: AudioRouting::new(),
        }
    }

    /// What this session was opened from: the markup's `src`, or for a clip
    /// handed to [`crate::VideoSurface::set_source`] its catalog key, or its
    /// asset id where the catalog has no key for it.
    pub fn src(&self) -> &str {
        &self.src
    }

    pub fn clip(&self) -> &Handle<VideoClip> {
        &self.clip
    }

    pub fn state(&self) -> VideoPlaybackState {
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
    pub fn readiness(&self) -> VideoReadiness {
        match self.clip.state() {
            AssetState::Failed | AssetState::Missing => VideoReadiness::Failed,
            AssetState::NotLoaded | AssetState::Loading => VideoReadiness::Loading,
            AssetState::Loaded => {
                if self.clip.get().is_some() {
                    VideoReadiness::Ready
                } else {
                    VideoReadiness::Loading
                }
            }
        }
    }

    /// Why this session stopped, or `None` if it has not failed.
    ///
    /// Outlives the event that reported it: an event is drained once, and a
    /// game that polls a surface each frame would otherwise never see one.
    pub fn last_error(&self) -> Option<&VideoPlaybackError> {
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

    /// Tell the session whether anyone is showing its picture.
    ///
    /// This is not a transport command and deliberately moves nothing: a
    /// session nobody is showing keeps its clock, keeps its soundtrack, and
    /// stops asking the decoder for frames. The full policy, and the list of
    /// what the presenter counts as hidden, is in
    /// [`crate::ui::visibility`](../ui/visibility/index.html).
    ///
    /// Wanting the picture again seeks rather than polls. A poll decodes
    /// forward through every frame between the picture held and the clock,
    /// which is one frame in ordinary playback and a frame per hidden frame
    /// after a spell offscreen; a seek lands on the enclosing keyframe and
    /// costs a GOP however long the session was away.
    pub fn set_picture_wanted(&mut self, wanted: bool) {
        if wanted && !self.picture_wanted {
            self.stream_seek = true;
        }
        self.picture_wanted = wanted;
    }

    /// Whether anyone is showing this session's picture.
    pub fn picture_wanted(&self) -> bool {
        self.picture_wanted
    }

    pub fn set_looping(&mut self, looping: bool) {
        self.looping = looping;
    }

    pub fn set_speed(&mut self, speed: f32) {
        self.speed = finite_nonnegative_f32(speed);
    }

    pub fn play(&mut self) {
        self.state = VideoPlaybackState::Playing;
    }

    /// Hold the current frame. A stopped session is left alone: pausing what is
    /// not running would lose the reset-to-zero a stop stands for.
    pub fn pause(&mut self) {
        if self.state == VideoPlaybackState::Playing {
            self.state = VideoPlaybackState::Paused;
        }
    }

    pub fn stop(&mut self) {
        self.state = VideoPlaybackState::Stopped;
        self.clock.rewind();
        #[cfg(feature = "audio")]
        {
            self.audio.natural_end = false;
        }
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

    /// Missing soundtrack frames the mixer has replaced with silence.
    #[cfg(feature = "audio")]
    pub fn audio_underrun_frames(&self) -> u64 {
        crate::audio_route::underrun_frames(self)
    }

    /// Missing soundtrack frames the mixer has replaced with silence.
    #[cfg(not(feature = "audio"))]
    pub fn audio_underrun_frames(&self) -> u64 {
        0
    }

    /// Forget which wrap of a looping clip the master clock was on. A voice
    /// that has been stopped and restarted counts wraps from zero again.
    #[cfg(feature = "audio")]
    pub(crate) fn reset_loop_index(&mut self) {
        self.clock.reset_loop_index();
    }

    #[cfg(feature = "audio")]
    fn route_audio(&mut self, clip: &Arc<VideoClip>, audio: AudioTick<'_>) -> Result<Option<f64>, VideoError> {
        let Some(route) = audio else {
            return Ok(None);
        };
        crate::audio_route::route_audio_and_master(self, clip, route.voice, route.settings, route.state, route.clock)
    }

    #[cfg(not(feature = "audio"))]
    fn route_audio(&mut self, _clip: &Arc<VideoClip>, _audio: AudioTick<'_>) -> Result<Option<f64>, VideoError> {
        Ok(None)
    }

    #[cfg(feature = "audio")]
    pub(crate) fn stop_audio(&mut self, audio: AudioTick<'_>) {
        crate::audio_route::stop_audio(self, audio.and_then(|route| route.state));
    }

    #[cfg(not(feature = "audio"))]
    pub(crate) fn stop_audio(&mut self, _audio: AudioTick<'_>) {}

    #[cfg(feature = "audio")]
    fn reset_audio_after_seek(&mut self, audio: AudioTick<'_>) -> Result<(), VideoError> {
        crate::audio_route::reset_audio_after_seek(self, audio.and_then(|route| route.state))
    }

    #[cfg(not(feature = "audio"))]
    fn reset_audio_after_seek(&mut self, _audio: AudioTick<'_>) -> Result<(), VideoError> {
        Ok(())
    }

    /// The decode worker, for the crate's own tests to inspect.
    #[cfg(all(test, feature = "ui"))]
    pub(crate) fn stream(&self) -> Option<&StreamState> {
        self.stream.as_ref()
    }

    #[cfg(any(test, feature = "counter-benchmarks"))]
    pub(crate) fn stream_mut(&mut self) -> Option<&mut StreamState> {
        self.stream.as_mut()
    }

    /// Drop the decode worker before installing a controlled one. Tests only.
    #[cfg(all(test, feature = "ui"))]
    pub(crate) fn clear_stream_for_test(&mut self) {
        self.stream = None;
    }

    /// Install a controlled decode worker. Tests only.
    #[cfg(all(test, feature = "ui"))]
    pub(crate) fn set_stream_for_test(&mut self, stream: StreamState) {
        self.stream = Some(stream);
    }

    /// Put the session where a completed non-looping run leaves it: clock at
    /// the end, transport stopped, and that stop already reported. Tests only --
    /// reaching that state for real means decoding the whole clip.
    #[cfg(all(test, feature = "ui"))]
    pub(crate) fn park_ended(&mut self) {
        self.clock.set_position(self.duration());
        self.state = VideoPlaybackState::Stopped;
        self.reported_state = VideoPlaybackState::Stopped;
    }

    /// Place the clock without asking the transport or the decoder. Tests only.
    #[cfg(all(test, feature = "ui"))]
    pub(crate) fn park_at(&mut self, seconds: f64) {
        self.clock.set_position(seconds);
    }
}

fn finite_nonnegative_f64(value: f64) -> f64 {
    if value.is_finite() { value.max(0.0) } else { 0.0 }
}

fn finite_nonnegative_f32(value: f32) -> f32 {
    if !value.is_finite() || value <= 0.0 {
        return 0.0;
    }
    value.max(MIN_PLAYBACK_SPEED)
}

#[cfg(test)]
#[path = "tests/session/mod.rs"]
mod tests;
