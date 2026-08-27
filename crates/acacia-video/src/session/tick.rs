// One frame of a session: what the transport did, what the clock crossed, and
// what the decoder had to show for it. Split from the parent for the line cap;
// a child module sees the parent's private fields, so this is a file boundary
// rather than a visibility one. `pub(super)` on the halves the parent's tests
// drive is that claim held to: they were private to `session` before the split
// and they reach exactly as far now.

use std::sync::Arc;

use super::{
    AudioTick, PlaybackSession, PlaybackState, Readiness, SessionUpdate, VideoClip, VideoError,
    VideoEventKind,
};
use crate::error::PlaybackError;
use crate::session::{ClockStep, Motion};
use crate::stream::StreamState;

impl PlaybackSession {
    /// Advance one frame of engine time: route audio, move the clock, and keep
    /// the decoder pointed at the frame the clock now covers.
    ///
    /// Transport is reported twice around the tick rather than once, and the
    /// order is the point: what a caller asked for since the last tick comes
    /// first, then what this tick itself did -- so an end reads `Ended` then
    /// `Stopped`, and a failure reads `Error` then `Stopped`.
    pub fn tick(&mut self, dt: f64, audio: AudioTick<'_>) -> SessionUpdate {
        let mut events = Vec::new();
        self.note_transport(&mut events);
        let mut update = self.tick_inner(dt, audio);
        events.append(&mut update.events);
        self.note_transport(&mut events);
        SessionUpdate {
            events,
            readiness: update.readiness,
        }
    }

    /// Report the transport moving since this last ran. Silent when it has not.
    pub(super) fn note_transport(&mut self, events: &mut Vec<VideoEventKind>) {
        if self.state == self.reported_state {
            return;
        }
        self.reported_state = self.state;
        events.push(match self.state {
            PlaybackState::Playing => VideoEventKind::Started,
            PlaybackState::Paused => VideoEventKind::Paused,
            PlaybackState::Stopped => VideoEventKind::Stopped,
        });
    }

    fn tick_inner(&mut self, dt: f64, audio: AudioTick<'_>) -> SessionUpdate {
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
                // The picture is gone with it, and the replacement has shown
                // nothing yet -- so the next frame is this source's first, and
                // having none until then is loading rather than stalling.
                self.frame_presented = false;
                self.ever_presented = false;
                self.repositioning = false;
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
            self.announce_seek = true;
            self.reset_audio_after_seek(audio);
        }

        let master = self.route_audio(clip, audio);
        let mut events = self.step_clock(master, dt, duration);
        if events.contains(&VideoEventKind::Ended) {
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
                self.note_picture(has_frame, &mut events);
                SessionUpdate {
                    events,
                    readiness: Readiness::Ready,
                }
            }
        }
    }

    /// Report what the picture did this tick.
    ///
    /// A frame where there was none is a picture appearing, whatever put it
    /// there, so it is one rule rather than one per cause. `SeekCompleted`
    /// rides alongside to say the frame is the one that was asked for.
    pub(super) fn note_picture(&mut self, has_frame: bool, events: &mut Vec<VideoEventKind>) {
        if has_frame {
            if !self.frame_presented {
                events.push(VideoEventKind::Ready);
            }
            self.ever_presented = true;
            self.repositioning = false;
            if std::mem::take(&mut self.announce_seek) {
                events.push(VideoEventKind::SeekCompleted);
            }
        } else if self.state == PlaybackState::Playing && self.ever_presented && !self.repositioning
        {
            events.push(VideoEventKind::Stalled);
        }
        self.frame_presented = has_frame;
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
    pub(super) fn fail(&mut self, error: PlaybackError, audio: AudioTick<'_>) -> SessionUpdate {
        self.state = PlaybackState::Stopped;
        self.stream = None;
        self.stop_audio(audio);
        self.frame_presented = false;
        self.repositioning = false;
        self.last_error = Some(error.clone());
        SessionUpdate {
            events: vec![VideoEventKind::Error(error)],
            readiness: Readiness::Failed,
        }
    }

    /// Move the clock and tell the decoder to fetch that position's frame.
    ///
    /// The picture goes with it: a seek clears the stream's current frame, so
    /// until the new one lands there is nothing to show, and that absence is a
    /// reposition rather than a stall.
    pub(super) fn apply_seek(&mut self, seconds: f64, duration: f64) {
        self.clock.seek_to(seconds, duration);
        self.stream_seek = true;
        self.repositioning = true;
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
}
