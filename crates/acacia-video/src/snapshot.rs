//! Everything a game can ask about one surface, read at a single instant.

use crate::audio_settings::VideoAudioSettings;
use crate::decode::registry::Selection;
use crate::error::VideoPlaybackError;
use crate::instance::{VideoSurfaceId, VideoSurfaceToken};
use crate::presentation::VideoPresentation;
use crate::session::{PlaybackSession, VideoPlaybackState, VideoReadiness};

/// One surface's transport, source, and failure, as of one moment.
///
/// Transport values are read together rather than one at a time. Reading them
/// separately -- the way the `<Video>` DOM attributes are read today -- can
/// return a position from before a seek beside a state from after it, which
/// describes a moment that never happened. A game branching on that pair acts
/// on a state the engine was never in.
#[derive(Clone, Debug, PartialEq)]
pub struct VideoSnapshot {
    /// The surface this describes.
    pub surface: VideoSurfaceToken,
    /// Whether [`Self::surface`] survives an edit to the document. False means
    /// the element carries no authored id, so the token is worth comparing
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
    pub looping: bool,
    /// Whether the clip carries an audio track at all. A silent clip is not a
    /// failure, and a game muting one should not have to guess which it has.
    pub has_audio: bool,
    pub audio_underrun_frames: u64,
    /// What this surface asks of the mixer. A property of the surface rather
    /// than of the clip on it, so it reads the same across a source change and
    /// is answerable before any source has loaded.
    pub audio: VideoAudioSettings,
    /// How the picture is placed in the box the layout gave it. A property of
    /// the surface for the same reason [`Self::audio`] is.
    pub presentation: VideoPresentation,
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
    pub last_error: Option<VideoPlaybackError>,
}

impl VideoSnapshot {
    pub(crate) fn of(
        id: &VideoSurfaceId,
        generation: u32,
        audio: VideoAudioSettings,
        presentation: VideoPresentation,
        session: &PlaybackSession,
        last_error: Option<VideoPlaybackError>,
    ) -> Self {
        let clip = session.clip().get();
        Self {
            surface: id.token(),
            surface_is_stable: id.is_stable(),
            generation,
            readiness: session.readiness(),
            state: session.state(),
            position: session.position(),
            duration: session.duration(),
            speed: session.speed(),
            looping: session.looping(),
            has_audio: clip.as_ref().is_some_and(|clip| clip.audio_internal().is_some()),
            audio_underrun_frames: session.audio_underrun_frames(),
            audio,
            presentation,
            width: clip.as_ref().map_or(0, |clip| clip.width),
            height: clip.as_ref().map_or(0, |clip| clip.height),
            selection: session.selection().cloned(),
            last_error,
        }
    }

    /// A surface the document still holds but nothing is playing on.
    ///
    /// There is no transport to report, so the fields that describe one read as
    /// a stopped clip of no length. What the surface does carry is why. A
    /// failure recorded against it means a source that would not load or a
    /// session that failed and was torn down; no failure means no source yet,
    /// which is not an error and does not read as one.
    pub(crate) fn without_session(
        id: &VideoSurfaceId,
        generation: u32,
        audio: VideoAudioSettings,
        presentation: VideoPresentation,
        last_error: Option<VideoPlaybackError>,
    ) -> Self {
        Self {
            surface: id.token(),
            surface_is_stable: id.is_stable(),
            generation,
            readiness: if last_error.is_some() {
                VideoReadiness::Failed
            } else {
                VideoReadiness::Loading
            },
            state: VideoPlaybackState::Stopped,
            position: 0.0,
            duration: 0.0,
            speed: 1.0,
            looping: false,
            has_audio: false,
            audio_underrun_frames: 0,
            audio,
            presentation,
            width: 0,
            height: 0,
            selection: None,
            last_error,
        }
    }
}
