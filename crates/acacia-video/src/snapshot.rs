//! Everything a game can ask about one surface, read at a single instant.

use crate::audio_settings::VideoAudioSettings;
use crate::decode::registry::Selection;
use crate::error::VideoPlaybackError;
use crate::instance::{VideoSurface, VideoSurfaceId};
use crate::session::{PlaybackSession, VideoPlaybackState, VideoReadiness};

/// One surface's transport, source, and failure, as of one moment.
///
/// Transport values are read together rather than one at a time. Reading them
/// separately -- the way the `<Video>` DOM attributes are read today -- can
/// return a position from before a seek beside a state from after it, which
/// describes a moment that never happened. A game branching on that pair acts
/// on a state the engine was never in.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct VideoSnapshot {
    /// The surface this describes.
    pub surface: VideoSurface,
    /// Whether [`Self::surface`] survives an edit to the document. False means
    /// the element carries no authored id, so the handle is worth comparing
    /// within a frame and never worth storing.
    pub surface_is_stable: bool,
    /// Which source this is for the surface, counting from one, or zero when no
    /// source ever loaded. A source change resets the transport without changing
    /// the identity, so this is what separates a stale reading from a current
    /// one.
    pub generation: u32,
    pub readiness: VideoReadiness,
    pub state: VideoPlaybackState,
    /// Seconds from the start of the clip.
    pub position: f64,
    /// The clip's length, or zero while it is still loading.
    pub duration: f64,
    /// Playback rate. Zero holds the picture without leaving [`VideoPlaybackState::Playing`].
    pub speed: f32,
    pub is_looping: bool,
    /// Whether the clip carries an audio track at all. A silent clip is not a
    /// failure, and a game muting one should not have to guess which it has.
    pub has_audio: bool,
    pub audio_underrun_frames: u64,
    /// Linear gain, where one is the clip as authored. This and the audio
    /// fields below belong to the surface rather than to the clip on it, so
    /// they read the same across a source change and are answerable before any
    /// source has loaded.
    pub volume: f32,
    /// Whether the surface is silenced while still holding its voice.
    pub is_muted: bool,
    /// Whether the surface routes audio to the mixer at all.
    pub audio_enabled: bool,
    /// The mixer bus the voice plays on.
    #[cfg(feature = "audio")]
    pub audio_bus: acacia_audio::AudioBusId,
    /// What the voice is worth when the mixer runs out of them.
    #[cfg(feature = "audio")]
    pub audio_priority: acacia_audio::AudioPriority,
    /// Frame size in pixels, or zero by zero before the clip has loaded.
    pub width: u32,
    pub height: u32,
    /// Which backend is decoding this source, and what the ones ahead of it
    /// said. `None` until a decoder has been opened, which is also the answer
    /// while the source is still loading and after it has failed.
    pub(crate) selection: Option<Selection>,
    /// Why the surface has no picture, if it has none. Outlives the event that
    /// reported it.
    ///
    /// It can be set while [`Self::readiness`] is [`VideoReadiness::Ready`] and the
    /// transport is playing, and that pair is not a contradiction: a
    /// [`crate::VideoErrorCategory::Presentation`] failure is a decoded frame
    /// the GPU refused, so the clip is healthy and the box is blank. VideoReadiness
    /// is not moved to `Failed` for one, because that would say the source
    /// failed, and it did not.
    pub error: Option<VideoPlaybackError>,
}

impl VideoSnapshot {
    pub(crate) fn of(
        id: &VideoSurfaceId,
        generation: u32,
        audio: VideoAudioSettings,
        session: &PlaybackSession,
        error: Option<VideoPlaybackError>,
    ) -> Self {
        let clip = session.clip().get();
        Self {
            surface: id.surface(),
            surface_is_stable: id.is_stable(),
            generation,
            readiness: session.readiness(),
            state: session.state(),
            position: session.position(),
            duration: session.duration(),
            speed: session.speed(),
            is_looping: session.looping(),
            has_audio: clip.as_ref().is_some_and(|clip| clip.audio_internal().is_some()),
            audio_underrun_frames: session.audio_underrun_frames(),
            volume: audio.volume(),
            is_muted: audio.muted(),
            audio_enabled: audio.enabled(),
            #[cfg(feature = "audio")]
            audio_bus: audio.bus(),
            #[cfg(feature = "audio")]
            audio_priority: audio.priority(),
            width: clip.as_ref().map_or(0, |clip| clip.width),
            height: clip.as_ref().map_or(0, |clip| clip.height),
            selection: session.selection().cloned(),
            error,
        }
    }

    /// A surface the document still holds but nothing is playing on.
    ///
    /// There is no transport to report, so the fields that describe one read as
    /// a stopped clip of no length. What the surface does carry is why. A
    /// failure recorded against it means a source that would not load or a
    /// session that failed and was torn down; no failure means no source, or
    /// one asked for that the next run of the video system opens.
    pub(crate) fn without_session(
        id: &VideoSurfaceId,
        generation: u32,
        audio: VideoAudioSettings,
        source_requested: bool,
        error: Option<VideoPlaybackError>,
    ) -> Self {
        Self {
            surface: id.surface(),
            surface_is_stable: id.is_stable(),
            generation,
            readiness: if error.is_some() {
                VideoReadiness::Failed
            } else if source_requested {
                VideoReadiness::Loading
            } else {
                VideoReadiness::NoSource
            },
            state: VideoPlaybackState::Stopped,
            position: 0.0,
            duration: 0.0,
            speed: 1.0,
            is_looping: false,
            has_audio: false,
            audio_underrun_frames: 0,
            volume: audio.volume(),
            is_muted: audio.muted(),
            audio_enabled: audio.enabled(),
            #[cfg(feature = "audio")]
            audio_bus: audio.bus(),
            #[cfg(feature = "audio")]
            audio_priority: audio.priority(),
            width: 0,
            height: 0,
            selection: None,
            error,
        }
    }
}
