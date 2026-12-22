//! The typed way a game drives one video surface.
//!
//! # When a command takes effect
//!
//! Transport commands -- [`play`], [`pause`], [`stop`], [`set_looping`],
//! [`set_speed`] -- move the session on the spot, so the next
//! [`snapshot`] already reads the new state.
//!
//! [`seek`], [`set_source`], and [`clear_source`] are requests the surface
//! holds until the next run of the video system, one frame later. That is not
//! laziness in either case. A seek has to be clamped against a duration that a
//! clip still loading does not have yet, so applying it on the spot would clamp
//! it against zero; and opening a source needs the asset server, which the
//! presenter has and a controller does not. One frame is the same boundary a
//! markup change is honoured on.
//!
//! What follows from the delay is that repeated requests before that frame
//! collapse to the last one. A game may seek every frame it holds a scrub bar
//! without asking the decoder for a position nobody will see.
//!
//! The audio settings -- [`set_volume`], [`set_muted`], [`set_audio_enabled`],
//! [`set_audio_bus`], [`set_audio_priority`] -- are recorded on the spot and
//! reach the mixer on that same next frame, when the tick sends whatever the
//! running voice does not already match. They differ from everything above in
//! two ways worth knowing. They apply to a surface that has no session at all,
//! because they belong to the surface rather than to the clip on it; and for
//! the same reason they outlive a source change, so a surface a game turned
//! down does not come back at full volume on the next clip.
//!
//! How the picture sits in its box and what the element shows without one are
//! not here: the element's markup (`poster`, `error-poster`,
//! `poster-when-stopped`) and its CSS (`object-fit`, `object-position`) own
//! them.
//!
//! [`play`]: VideoSurface::play
//! [`pause`]: VideoSurface::pause
//! [`stop`]: VideoSurface::stop
//! [`set_looping`]: VideoSurface::set_looping
//! [`set_speed`]: VideoSurface::set_speed
//! [`snapshot`]: VideoSurface::snapshot
//! [`seek`]: VideoSurface::seek
//! [`set_source`]: VideoSurface::set_source
//! [`clear_source`]: VideoSurface::clear_source
//! [`set_volume`]: VideoSurface::set_volume
//! [`set_muted`]: VideoSurface::set_muted
//! [`set_audio_enabled`]: VideoSurface::set_audio_enabled
//! [`set_audio_bus`]: VideoSurface::set_audio_bus
//! [`set_audio_priority`]: VideoSurface::set_audio_priority

use acacia_core::AssetRef;

use crate::audio_settings::VideoAudioSettings;
use crate::clip::VideoClip;
use crate::instance::{SourceRequest, VideoState, VideoSurfaceId, VideoSurfaceToken};
use crate::session::PlaybackSession;
use crate::snapshot::VideoSnapshot;

impl VideoState {
    /// The surface a token names, ready to be driven.
    ///
    /// Resolving is the check: a token for a surface the document no longer
    /// holds gives `None`, so a game cannot address one that is gone.
    pub(crate) fn surface(&mut self, token: VideoSurfaceToken) -> Option<VideoSurface<'_>> {
        let id = self.find(token)?.clone();
        Some(VideoSurface { state: self, id })
    }
}

/// One video surface, and everything a game may ask of it.
///
/// Commands are quiet when the surface has no session -- a source that failed
/// to load, or one still loading. That is deliberate: the alternative is a
/// result on every call that a game would have to handle identically at every
/// site, when [`VideoSurface::snapshot`] already says why the surface is not
/// playing and says it once.
pub struct VideoSurface<'a> {
    state: &'a mut VideoState,
    id: VideoSurfaceId,
}

#[cfg(feature = "ui")]
impl<'a> VideoSurface<'a> {
    /// The surface the UI element `element` presents, ready to be driven.
    ///
    /// The element is the one the script already holds from its document;
    /// video adapts it to its playback controls. `None` when the element
    /// presents no surface: it is not a `<video>` element, or the video system
    /// has not run since the element was mounted.
    pub fn of(video: &'a mut VideoState, element: &acacia_ui_mount::Element<'_, '_>) -> Option<Self> {
        let id = video.surface_of_element(element.entity())?.clone();
        Some(Self { state: video, id })
    }
}

impl VideoSurface<'_> {
    /// The value that names this surface outside the engine.
    pub fn token(&self) -> VideoSurfaceToken {
        self.id.token()
    }

    /// The identity behind the token.
    pub fn id(&self) -> &VideoSurfaceId {
        &self.id
    }

    /// Everything about the surface, read at one instant.
    ///
    /// This is the read side in full: position, duration, state, readiness,
    /// rate, looping, audio, dimensions, backend, and the last failure. There
    /// are no per-field accessors, because reading fields one at a time is the
    /// thing [`VideoSnapshot`] exists to stop.
    pub fn get_snapshot(&self) -> VideoSnapshot {
        self.state
            .snapshot(self.id.token())
            // Held through a `&mut VideoState`, so nothing could have dropped
            // the surface between resolving it and reading it.
            .expect("a resolved surface is still in the state that resolved it")
    }

    /// Play `clip` instead of the source the element's markup names.
    ///
    /// It does not open here: opening needs the asset server, which the
    /// presenter has and a controller does not. The next run of the video
    /// system loads it, which is the same frame boundary a markup `src` change
    /// is honoured on.
    ///
    /// The request holds until the markup names a different source, at which
    /// point the document wins again -- the rule authored transport follows.
    ///
    /// The surface starts over on the source it is handed: a new session, at
    /// position zero, stopped unless the element autoplays, and counting one
    /// generation higher. A clip the asset server cannot load fails the
    /// surface the way a markup `src` that names nothing does.
    pub fn set_source(&mut self, clip: AssetRef<VideoClip>) {
        self.state.request_source(&self.id, SourceRequest::Set(clip));
    }

    /// Show nothing, whatever the markup says.
    ///
    /// The surface stays addressable and keeps its history: what it is, how
    /// many sources it has had, and why the last one failed all outlive the
    /// clip. Only the picture goes.
    pub fn clear_source(&mut self) {
        self.state.request_source(&self.id, SourceRequest::Clear);
    }

    /// Start, or resume from a pause.
    ///
    /// A clip sitting at its end restarts from zero rather than ending again
    /// immediately, which is the only reading of `play` that does anything.
    /// That restart happens on the next tick, because it is a seek.
    pub fn play(&mut self) {
        if let Some(session) = self.session() {
            session.play();
        }
    }

    /// Hold the current frame. A stopped surface stays stopped, because pausing
    /// what is not running would lose the rewind a stop stands for.
    pub fn pause(&mut self) {
        if let Some(session) = self.session() {
            session.pause();
        }
    }

    /// Stop and rewind to the start, so the next [`Self::play`] begins from
    /// zero. The frame on screen is the one that was showing until the decoder
    /// has the first frame again.
    pub fn stop(&mut self) {
        if let Some(session) = self.session() {
            session.stop();
        }
    }

    /// Ask for a position, in seconds from the start.
    ///
    /// Applied by the next tick rather than on the spot, so it is clamped
    /// against a duration that is known by then: a seek issued while the clip
    /// is still loading still lands. Successive seeks before that tick collapse
    /// to the last one.
    ///
    /// What a caller then observes, in order: the position moves and the
    /// soundtrack restarts there on that same tick, and the picture follows
    /// when its frame has been decoded. Audio arrives first because it is the
    /// master clock -- holding it back until the picture caught up would stop
    /// time itself while a scrub bar is being dragged. Until the frame lands
    /// the surface keeps showing the one from before the seek rather than
    /// blanking, and the arrival is what raises `SeekCompleted`. The frame is
    /// the one covering the requested time; there is no exact-time mode,
    /// because a frame occupies an interval. See [`crate::stream`] for the
    /// whole of that contract.
    pub fn seek(&mut self, seconds: f64) {
        if let Some(session) = self.session() {
            session.seek(seconds);
        }
    }

    /// Whether reaching the end wraps to the start instead of stopping. Read
    /// by the tick that crosses the end, so setting it during the last frame of
    /// a clip still decides what that clip does.
    pub fn set_looping(&mut self, looping: bool) {
        if let Some(session) = self.session() {
            session.set_looping(looping);
        }
    }

    /// Playback rate. Zero holds the picture without leaving
    /// [`crate::VideoPlaybackState::Playing`]; positive values below the mixer's
    /// 0.01 floor use that floor, and a negative rate is refused rather than
    /// run backwards.
    pub fn set_speed(&mut self, speed: f32) {
        if let Some(session) = self.session() {
            session.set_speed(speed);
        }
    }

    /// What this surface asks of the mixer, read together.
    ///
    /// Also on [`VideoSnapshot::audio`], which is where a game reading the rest
    /// of the surface should take it from. This is for the case where the
    /// settings are all that is wanted.
    pub fn audio(&self) -> VideoAudioSettings {
        self.state.audio_settings(&self.id)
    }

    /// Linear gain, one being the clip as it was authored. Not capped at one;
    /// negative and non-finite values are refused.
    pub fn set_volume(&mut self, volume: f32) {
        self.state.audio_settings_mut(&self.id).set_volume(volume);
    }

    /// Silence the surface without giving up its voice.
    ///
    /// A muted surface still holds a mixer voice running at zero gain, so the
    /// sample cursor the video clock follows keeps running and unmuting does
    /// not have to find the picture again. [`Self::set_audio_enabled`] is the
    /// one that gives the voice back.
    pub fn set_muted(&mut self, muted: bool) {
        self.state.audio_settings_mut(&self.id).set_muted(muted);
    }

    /// Whether this surface routes audio to the mixer at all.
    ///
    /// Switching it off releases the voice, which is the point: a wall of
    /// background clips should not each hold one. The video clock then falls
    /// back to engine time, the same as for a clip with no audio track and for
    /// a build without the `audio` feature.
    pub fn set_audio_enabled(&mut self, enabled: bool) {
        self.state.audio_settings_mut(&self.id).set_enabled(enabled);
    }

    /// The mixer bus the voice plays on.
    ///
    /// A bus can only be chosen when a voice starts, so changing it restarts
    /// the voice on the next tick -- audible as a gap if the surface is playing.
    #[cfg(feature = "audio")]
    pub fn set_audio_bus(&mut self, bus: acacia_audio::AudioBusId) {
        self.state.audio_settings_mut(&self.id).set_bus(bus);
    }

    /// What the voice is worth when the mixer runs out of them. Chosen when a
    /// voice starts, so changing it restarts the voice the way the bus does.
    #[cfg(feature = "audio")]
    pub fn set_audio_priority(&mut self, priority: acacia_audio::AudioPriority) {
        self.state.audio_settings_mut(&self.id).set_priority(priority);
    }

    fn session(&mut self) -> Option<&mut PlaybackSession> {
        self.state.sessions.get_mut(&self.id)
    }
}

#[cfg(test)]
#[path = "tests/control/mod.rs"]
mod tests;
