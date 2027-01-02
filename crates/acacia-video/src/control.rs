//! The typed way a game drives its video surfaces.
//!
//! [`VideoState`] carries every command, and each takes the [`VideoSurface`]
//! it is for. A handle the document answers nothing for is refused with
//! [`VideoSurfaceError::UnknownSurface`].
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
//! [`play`]: VideoState::play
//! [`pause`]: VideoState::pause
//! [`stop`]: VideoState::stop
//! [`set_looping`]: VideoState::set_looping
//! [`set_speed`]: VideoState::set_speed
//! [`snapshot`]: VideoState::snapshot
//! [`seek`]: VideoState::seek
//! [`set_source`]: VideoState::set_source
//! [`clear_source`]: VideoState::clear_source
//! [`set_volume`]: VideoState::set_volume
//! [`set_muted`]: VideoState::set_muted
//! [`set_audio_enabled`]: VideoState::set_audio_enabled
//! [`set_audio_bus`]: VideoState::set_audio_bus
//! [`set_audio_priority`]: VideoState::set_audio_priority

use std::fmt;

use acacia_core::AssetRef;

use crate::clip::VideoClip;
use crate::instance::{SourceRequest, VideoState, VideoSurface, VideoSurfaceId};
use crate::session::PlaybackSession;

/// Why a command on a [`VideoSurface`] was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum VideoSurfaceError {
    /// The document holds no surface this handle names: its element is gone,
    /// or the handle is [`VideoSurface::NONE`].
    UnknownSurface,
    /// The clip reference names no clip.
    EmptyClip,
    /// The playback rate is negative or not finite.
    InvalidSpeed,
    /// The gain is negative or not finite.
    InvalidVolume,
    /// The position is not finite.
    InvalidPosition,
}

impl fmt::Display for VideoSurfaceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::UnknownSurface => "no video surface answers to this handle",
            Self::EmptyClip => "video source names no clip",
            Self::InvalidSpeed => "video speed must be finite and not negative",
            Self::InvalidVolume => "video volume must be finite and not negative",
            Self::InvalidPosition => "video position must be finite",
        })
    }
}

impl std::error::Error for VideoSurfaceError {}

fn is_finite_nonnegative(value: f32) -> bool {
    value.is_finite() && value >= 0.0
}

/// Commands are quiet when the surface has no session -- a source that failed
/// to load, or one still loading: [`VideoState::snapshot`] already says why the
/// surface is not playing. A handle that names no surface is an error, and so
/// is a value no surface can take.
impl VideoState {
    /// The surface the UI element `element` presents.
    ///
    /// The element is the one the script already holds from its document.
    /// `None` when the element presents no surface: it is not a `<video>`
    /// element, or the video system has not run since the element was mounted.
    #[cfg(feature = "ui")]
    pub fn surface_of(&self, element: &acacia_ui_mount::Element<'_, '_>) -> Option<VideoSurface> {
        self.surface_of_element(element.entity()).map(VideoSurfaceId::surface)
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
    pub fn set_source(&mut self, surface: VideoSurface, clip: AssetRef<VideoClip>) -> Result<(), VideoSurfaceError> {
        if clip.is_nil() {
            return Err(VideoSurfaceError::EmptyClip);
        }
        let id = self.known(surface)?;
        self.request_source(&id, SourceRequest::Set(clip));
        Ok(())
    }

    /// Show nothing, whatever the markup says.
    ///
    /// The surface stays addressable and keeps its history: what it is, how
    /// many sources it has had, and why the last one failed all outlive the
    /// clip. Only the picture goes.
    pub fn clear_source(&mut self, surface: VideoSurface) -> Result<(), VideoSurfaceError> {
        let id = self.known(surface)?;
        self.request_source(&id, SourceRequest::Clear);
        Ok(())
    }

    /// Start, or resume from a pause.
    ///
    /// A clip sitting at its end restarts from zero rather than ending again
    /// immediately, which is the only reading of `play` that does anything.
    /// That restart happens on the next tick, because it is a seek.
    pub fn play(&mut self, surface: VideoSurface) -> Result<(), VideoSurfaceError> {
        self.with_session(surface, PlaybackSession::play)
    }

    /// Hold the current frame. A stopped surface stays stopped, because pausing
    /// what is not running would lose the rewind a stop stands for.
    pub fn pause(&mut self, surface: VideoSurface) -> Result<(), VideoSurfaceError> {
        self.with_session(surface, PlaybackSession::pause)
    }

    /// Stop and rewind to the start, so the next [`Self::play`] begins from
    /// zero. The frame on screen is the one that was showing until the decoder
    /// has the first frame again.
    pub fn stop(&mut self, surface: VideoSurface) -> Result<(), VideoSurfaceError> {
        self.with_session(surface, PlaybackSession::stop)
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
    /// whole of that contract. A position that is not finite is refused.
    pub fn seek(&mut self, surface: VideoSurface, seconds: f64) -> Result<(), VideoSurfaceError> {
        if !seconds.is_finite() {
            return Err(VideoSurfaceError::InvalidPosition);
        }
        self.with_session(surface, |session| session.seek(seconds))
    }

    /// Whether reaching the end wraps to the start instead of stopping. Read
    /// by the tick that crosses the end, so setting it during the last frame of
    /// a clip still decides what that clip does.
    pub fn set_looping(&mut self, surface: VideoSurface, looping: bool) -> Result<(), VideoSurfaceError> {
        self.with_session(surface, |session| session.set_looping(looping))
    }

    /// Playback rate. Zero holds the picture without leaving
    /// [`crate::VideoPlaybackState::Playing`]; positive values below the mixer's
    /// 0.01 floor use that floor, and a negative rate is refused rather than
    /// run backwards, as is one that is not finite.
    pub fn set_speed(&mut self, surface: VideoSurface, speed: f32) -> Result<(), VideoSurfaceError> {
        if !is_finite_nonnegative(speed) {
            return Err(VideoSurfaceError::InvalidSpeed);
        }
        self.with_session(surface, |session| session.set_speed(speed))
    }

    /// Linear gain, one being the clip as it was authored. Not capped at one;
    /// negative and non-finite values are refused.
    pub fn set_volume(&mut self, surface: VideoSurface, volume: f32) -> Result<(), VideoSurfaceError> {
        if !is_finite_nonnegative(volume) {
            return Err(VideoSurfaceError::InvalidVolume);
        }
        let id = self.known(surface)?;
        self.audio_settings_mut(&id).set_volume(volume);
        Ok(())
    }

    /// Silence the surface without giving up its voice.
    ///
    /// A muted surface still holds a mixer voice running at zero gain, so the
    /// sample cursor the video clock follows keeps running and unmuting does
    /// not have to find the picture again. [`Self::set_audio_enabled`] is the
    /// one that gives the voice back.
    pub fn set_muted(&mut self, surface: VideoSurface, muted: bool) -> Result<(), VideoSurfaceError> {
        let id = self.known(surface)?;
        self.audio_settings_mut(&id).set_muted(muted);
        Ok(())
    }

    /// Whether this surface routes audio to the mixer at all.
    ///
    /// Switching it off releases the voice, which is the point: a wall of
    /// background clips should not each hold one. The video clock then falls
    /// back to engine time, the same as for a clip with no audio track and for
    /// a build without the `audio` feature.
    pub fn set_audio_enabled(&mut self, surface: VideoSurface, enabled: bool) -> Result<(), VideoSurfaceError> {
        let id = self.known(surface)?;
        self.audio_settings_mut(&id).set_enabled(enabled);
        Ok(())
    }

    /// The mixer bus the voice plays on.
    ///
    /// A bus can only be chosen when a voice starts, so changing it restarts
    /// the voice on the next tick -- audible as a gap if the surface is playing.
    #[cfg(feature = "audio")]
    pub fn set_audio_bus(
        &mut self,
        surface: VideoSurface,
        bus: acacia_audio::AudioBusId,
    ) -> Result<(), VideoSurfaceError> {
        let id = self.known(surface)?;
        self.audio_settings_mut(&id).set_bus(bus);
        Ok(())
    }

    /// What the voice is worth when the mixer runs out of them. Chosen when a
    /// voice starts, so changing it restarts the voice the way the bus does.
    #[cfg(feature = "audio")]
    pub fn set_audio_priority(
        &mut self,
        surface: VideoSurface,
        priority: acacia_audio::AudioPriority,
    ) -> Result<(), VideoSurfaceError> {
        let id = self.known(surface)?;
        self.audio_settings_mut(&id).set_priority(priority);
        Ok(())
    }

    fn known(&self, surface: VideoSurface) -> Result<VideoSurfaceId, VideoSurfaceError> {
        self.find(surface).cloned().ok_or(VideoSurfaceError::UnknownSurface)
    }

    fn with_session(
        &mut self,
        surface: VideoSurface,
        command: impl FnOnce(&mut PlaybackSession),
    ) -> Result<(), VideoSurfaceError> {
        let id = self.known(surface)?;
        if let Some(session) = self.sessions.get_mut(&id) {
            command(session);
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "tests/control/mod.rs"]
mod tests;
