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

/// What the decoder has to show this tick.
///
/// Three facts rather than one, because the decoder keeps its picture and the
/// interesting states are the ones where that picture is not the answer. There
/// is something to draw; it covers where the clock is; and no seek is still in
/// flight. Drawing wants the first, a stall is the second going false, and a
/// seek completes on the third.
#[derive(Clone, Copy)]
pub(super) struct Picture {
    has_frame: bool,
    covers_clock: bool,
    settled: bool,
}

impl Picture {
    fn of(stream: &StreamState, clock: f64) -> Self {
        let current = stream.current();
        Self {
            has_frame: current.is_some(),
            covers_clock: current.is_some_and(|frame| frame.pts + frame.duration > clock),
            settled: stream.settled(),
        }
    }

    /// A picture that answers where the clock is. Tests only -- the session
    /// itself never states any of these, it reads them off the stream.
    #[cfg(test)]
    pub(super) fn settled(covers_clock: bool) -> Self {
        Self {
            has_frame: covers_clock,
            covers_clock,
            settled: true,
        }
    }

    /// A picture with a seek still in flight: whatever is on screen is from
    /// before the seek, so it is drawn and it answers nothing.
    #[cfg(test)]
    pub(super) fn seeking(has_frame: bool) -> Self {
        Self {
            has_frame,
            covers_clock: false,
            settled: false,
        }
    }

    /// The decoder has fallen behind: the frame on screen no longer covers the
    /// clock, and nothing was asked for that has not arrived.
    #[cfg(test)]
    pub(super) fn behind() -> Self {
        Self {
            has_frame: true,
            covers_clock: false,
            settled: true,
        }
    }
}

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
            reloaded: std::mem::take(&mut self.reloaded),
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
        let duration = clip.duration;

        // A hot reload can swap the asset behind the handle. The running worker
        // decodes the clip it was opened on and the voice is playing the clip
        // it was started on, so both have to go, together and in this tick.
        // The full policy is on [`crate::session`].
        let video_clip_changed = self
            .stream
            .as_ref()
            .is_some_and(|stream| !stream.matches_clip(clip));
        #[cfg(feature = "audio")]
        let audio_clip_changed = self
            .audio
            .stream
            .as_ref()
            .is_some_and(|stream| !stream.matches_clip(clip));
        #[cfg(not(feature = "audio"))]
        let audio_clip_changed = false;
        if video_clip_changed || audio_clip_changed {
            self.reloaded = true;
            self.stream = None;
            // Clamped before the voice is stopped, because stopping it records
            // where a restarted one begins: a position the replacement does not
            // have would be handed straight back to the mixer.
            if duration.is_finite() && duration > 0.0 && self.clock.position() > duration {
                self.clock.set_position(duration);
            }
            self.stop_audio(audio);
            // The replacement has shown nothing yet, so its first frame is a
            // first frame. `ever_presented` is the half that is observable:
            // without it the wait for that frame is reported as a decoder
            // falling behind, when what the surface is doing is loading.
            // `frame_presented` reaches false on its own on any tick the
            // picture is wanted -- a stream opened this tick cannot already
            // cover the clock -- and is written here anyway rather than left
            // to that: it is the flag `Ready` turns on, and one tick where the
            // order came out otherwise would lose the event for good.
            self.frame_presented = false;
            self.ever_presented = false;
        }

        // Playing after a completed non-looping run starts from the beginning
        // rather than immediately ending again.
        if self.state == PlaybackState::Playing
            && duration.is_finite()
            && duration > 0.0
            && self.clock.position() >= duration
        {
            self.apply_seek(0.0, duration);
            if let Err(error) = self.reset_audio_after_seek(audio) {
                let backend = self.selection().map(|selection| selection.chosen);
                return self.fail(PlaybackError::decode(&error, backend), audio);
            }
        }
        if let Some(target) = self.seek_request.take() {
            self.apply_seek(target, duration);
            self.announce_seek = true;
            if let Err(error) = self.reset_audio_after_seek(audio) {
                let backend = self.selection().map(|selection| selection.chosen);
                return self.fail(PlaybackError::decode(&error, backend), audio);
            }
        }

        let master = match self.route_audio(clip, audio) {
            Ok(master) => master,
            Err(error) => {
                let backend = self.selection().map(|selection| selection.chosen);
                return self.fail(PlaybackError::decode(&error, backend), audio);
            }
        };
        let mut events = self.step_clock(master, dt, duration);
        if events.contains(&VideoEventKind::Ended) {
            #[cfg(feature = "audio")]
            {
                self.audio.natural_end = true;
            }
        }

        match self.drive_stream(clip) {
            Err(error) => {
                let backend = self.selection().map(|selection| selection.chosen);
                let mut update = self.fail(PlaybackError::decode(&error, backend), audio);
                events.append(&mut update.events);
                SessionUpdate::of(events, update.readiness)
            }
            // Nothing was asked for, so there is nothing to report and nothing
            // to remember: `frame_presented` is left where it was, which is
            // what keeps a surface coming back from hidden out of raising a
            // second `Ready` for a picture it never stopped holding.
            Ok(None) => SessionUpdate::of(events, Readiness::Ready),
            Ok(Some(picture)) => {
                self.note_picture(picture, &mut events);
                SessionUpdate::of(events, Readiness::Ready)
            }
        }
    }

    /// Report what the picture did this tick.
    ///
    /// Presenting is the clock being covered rather than a frame merely
    /// existing, and that one change is what both events here turn on. A cover
    /// where there was none is a picture appearing, whatever put it there, so
    /// it is one rule rather than one per cause; a cover lost while playing is
    /// the decoder falling behind, which is what a stall is.
    ///
    /// Both wait on `settled`, because until a seek is answered a picture that
    /// does not cover the clock is that seek rather than a decoder falling
    /// behind -- a clip wrapping round to its start is the ordinary case, and
    /// reporting one as a stall would call every loop a fault.
    ///
    /// `SeekCompleted` is the one that does not also wait on the clock being
    /// covered. A seek into the tail of a clip whose soundtrack outlasts its
    /// picture is finished when the decoder says there is nothing further;
    /// holding it back until a frame covers a time no frame covers would never
    /// report at all.
    pub(super) fn note_picture(&mut self, picture: Picture, events: &mut Vec<VideoEventKind>) {
        if picture.covers_clock {
            if !self.frame_presented {
                events.push(VideoEventKind::Ready);
            }
            self.ever_presented = true;
        }
        if picture.settled {
            if picture.has_frame && std::mem::take(&mut self.announce_seek) {
                events.push(VideoEventKind::SeekCompleted);
            }
            if !picture.covers_clock && self.state == PlaybackState::Playing && self.ever_presented
            {
                events.push(VideoEventKind::Stalled);
            }
        }
        self.frame_presented = picture.covers_clock;
    }

    /// Keep the decoder on the frame the clock covers, opening one if this
    /// session has none yet.
    ///
    /// Reports `None` when nobody is showing the picture. Asking for nothing is
    /// the whole of the visibility policy's saving, and a session hidden before
    /// it ever played never reaches the open below at all -- so it also leaves
    /// its slot in the decode budget to the surfaces that are on screen.
    fn drive_stream(&mut self, clip: &Arc<VideoClip>) -> Result<Option<Picture>, VideoError> {
        if !self.picture_wanted {
            // The seek is left standing rather than consumed. Whatever asked
            // for it -- a `seek()` while hidden, or becoming hidden at all --
            // still needs it honoured by the first request after the picture is
            // wanted again.
            return Ok(None);
        }
        let seek = std::mem::take(&mut self.stream_seek);
        let clock = self.clock.position();
        if self.stream.is_none() {
            // A fresh decoder starts wherever the clock already is, so the
            // first request polls: `StreamState` seeks on its own when it has
            // no frame and the clock is past zero.
            let mut stream = StreamState::for_clip(clip.clone(), &self.budget)?;
            let opened = stream
                .poll_frame(clock)
                .map(|_| Some(Picture::of(&stream, clock)));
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
        request.map(|_| Some(Picture::of(stream, clock)))
    }

    /// Stop on an error: the transport halts and the decoder is released, so a
    /// caller that keeps the session sees a `Failed` readiness rather than a
    /// stalled picture.
    pub(super) fn fail(&mut self, error: PlaybackError, audio: AudioTick<'_>) -> SessionUpdate {
        self.state = PlaybackState::Stopped;
        self.stream = None;
        self.stop_audio(audio);
        self.frame_presented = false;
        self.last_error = Some(error.clone());
        SessionUpdate::of(vec![VideoEventKind::Error(error)], Readiness::Failed)
    }

    /// Move the clock and tell the decoder to fetch that position's frame.
    ///
    /// The picture stays where it was until that frame lands. The stream is
    /// what knows a seek is in flight, so nothing here has to remember it: a
    /// picture that stops covering the clock while a seek is unanswered is the
    /// seek, and only once the seek is answered is it a stall.
    pub(super) fn apply_seek(&mut self, seconds: f64, duration: f64) {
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
        #[cfg(feature = "audio")]
        let audio_priming = self
            .audio
            .stream
            .as_ref()
            .is_some_and(|stream| !stream.is_primed());
        #[cfg(not(feature = "audio"))]
        let audio_priming = false;
        let motion = Motion {
            duration,
            speed: self.speed,
            looping: self.looping,
            playing: self.state == PlaybackState::Playing && !audio_priming,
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
