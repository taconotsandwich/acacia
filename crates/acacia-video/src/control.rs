//! The typed way a game drives one video surface.

use acacia_core::Entity;

use crate::instance::{SourceRequest, VideoState, VideoSurfaceId, VideoSurfaceToken};
use crate::session::PlaybackSession;
use crate::snapshot::VideoSnapshot;

impl VideoState {
    /// The surface a token names, ready to be driven.
    ///
    /// Resolving is the check: a token for a surface the document no longer
    /// holds gives `None`, so a game cannot address one that is gone.
    pub fn surface(&mut self, token: VideoSurfaceToken) -> Option<VideoSurface<'_>> {
        let id = self.find(token)?.clone();
        Some(VideoSurface { state: self, id })
    }

    /// The surface an authored element id names on this canvas.
    ///
    /// The same identity `<Video id="intro">` is keyed by, so a game binds to
    /// the name it wrote in the markup rather than to a handle it has to have
    /// been handed.
    pub fn surface_by_element(
        &mut self,
        canvas: Entity,
        element: &str,
    ) -> Option<VideoSurface<'_>> {
        self.surface(VideoSurfaceId::authored(canvas, element).token())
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
    pub fn snapshot(&self) -> VideoSnapshot {
        self.state
            .snapshot(self.id.token())
            // Held through a `&mut VideoState`, so nothing could have dropped
            // the surface between resolving it and reading it.
            .expect("a resolved surface is still in the state that resolved it")
    }

    /// Start or resume. A clip sitting at its end restarts from zero.
    /// Play this source instead of the one the element's markup names.
    ///
    /// It does not open here: opening needs the asset server, which the
    /// presenter has and a controller does not. The next run of the video
    /// system loads it, which is the same frame boundary a markup `src` change
    /// is honoured on.
    ///
    /// The request holds until the markup names a different source, at which
    /// point the document wins again -- the rule authored transport follows.
    pub fn set_source(&mut self, src: impl Into<String>) {
        self.state
            .request_source(&self.id, SourceRequest::Set(src.into()));
    }

    /// Show nothing, whatever the markup says.
    ///
    /// The surface stays addressable and keeps its history: what it is, how
    /// many sources it has had, and why the last one failed all outlive the
    /// clip. Only the picture goes.
    pub fn clear_source(&mut self) {
        self.state.request_source(&self.id, SourceRequest::Clear);
    }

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

    /// Stop and rewind to the start.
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
    pub fn seek(&mut self, seconds: f64) {
        if let Some(session) = self.session() {
            session.seek(seconds);
        }
    }

    pub fn set_looping(&mut self, looping: bool) {
        if let Some(session) = self.session() {
            session.set_looping(looping);
        }
    }

    /// Playback rate. Zero holds the picture without leaving
    /// [`crate::PlaybackState::Playing`]; a negative rate is refused rather
    /// than run backwards.
    pub fn set_speed(&mut self, speed: f32) {
        if let Some(session) = self.session() {
            session.set_speed(speed);
        }
    }

    fn session(&mut self) -> Option<&mut PlaybackSession> {
        self.state.sessions.get_mut(&self.id)
    }
}

#[cfg(test)]
#[path = "tests/control/mod.rs"]
mod tests;
