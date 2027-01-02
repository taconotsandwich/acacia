use acacia_audio_midi::{file::MidiFileTimedEvent, file::MidiFileTimeline};

use crate::MidiHost;
use acacia_audio_clock::AudioScheduledTime;
use acacia_audio_core::AudioError;
use acacia_audio_midi::file::cursor::Cursor;
use acacia_audio_midi::file::invalid;

#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub struct MidiFileDispatch<'a> {
    pub scheduled_sample: u64,
    pub actual_sample: u64,
    pub iteration: u64,
    pub event: MidiFileTimedEvent<'a>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct MidiFilePlaybackStatus {
    pub position_frame: u64,
    pub iteration: u64,
    pub dispatched: u64,
    pub late: u64,
    pub active: bool,
    pub paused: bool,
    pub looping: bool,
    pub finished: bool,
    pub stopped: bool,
}

/// A lazy file-event dispatcher on an existing DSP clock. Polling does not
/// allocate or send MIDI I/O. Each call delivers at most one due event,
/// including metadata and timed SysEx packets, in file timeline order.
pub struct MidiFilePlayback {
    runtime: super::super::runtime::Runtime,
    cursor: Cursor,
    at: AudioScheduledTime,
    fixed_start: Option<u64>,
    shift: u64,
    paused_at: Option<u64>,
    stopped: bool,
    dispatched: u64,
    late: u64,
}

mod sealed {
    pub trait Sealed {}

    impl Sealed for acacia_audio_midi::file::MidiFileTimeline {}
}

/// What playing a file adds to [`MidiFileTimeline`].
pub trait MidiFileTimelineScriptExt: sealed::Sealed {
    /// Play the timeline from `at` on the DSP clock of `audio`, the world's
    /// `Audio` resource for a script.
    fn create_playback(
        &self,
        audio: &impl MidiHost,
        at: impl Into<AudioScheduledTime>,
    ) -> Result<MidiFilePlayback, AudioError>;
}

impl MidiFileTimelineScriptExt for MidiFileTimeline {
    fn create_playback(
        &self,
        audio: &impl MidiHost,
        at: impl Into<AudioScheduledTime>,
    ) -> Result<MidiFilePlayback, AudioError> {
        let runtime = super::super::runtime::Runtime::new(audio)?;
        let at = at.into();
        runtime.validate_time(&at)?;
        if self.info().sample_rate != runtime.clock.sample_rate() {
            return Err(invalid("timeline sample rate must match its DSP clock"));
        }
        at.deadline_sample()
            .checked_add(self.info().duration_frames)
            .ok_or_else(|| invalid("scheduled file exceeds the DSP sample range"))?;
        Ok(MidiFilePlayback {
            runtime,
            cursor: Cursor::new(self.clone()),
            at,
            fixed_start: None,
            shift: 0,
            paused_at: None,
            stopped: false,
            dispatched: 0,
            late: 0,
        })
    }
}

impl MidiFilePlayback {
    pub fn get_timeline(&self) -> &MidiFileTimeline {
        &self.cursor.timeline
    }

    fn start(&self) -> Result<u64, AudioError> {
        self.fixed_start
            .unwrap_or_else(|| self.at.deadline_sample())
            .checked_add(self.shift)
            .ok_or_else(|| invalid("paused file start exceeds the DSP sample range"))
    }

    fn require_open(&self) -> Result<(), AudioError> {
        self.runtime.require_active()?;
        if self.stopped {
            return Err(invalid("file playback has stopped"));
        }
        Ok(())
    }

    pub fn status(&self) -> Result<MidiFilePlaybackStatus, AudioError> {
        let now = self.paused_at.unwrap_or_else(|| self.runtime.clock.current_samples());
        Ok(MidiFilePlaybackStatus {
            position_frame: self.cursor.position(now.saturating_sub(self.start()?)),
            iteration: self.cursor.iteration,
            dispatched: self.dispatched,
            late: self.late,
            active: self.runtime.active(),
            paused: !self.stopped && (self.paused_at.is_some() || self.runtime.clock.is_paused()),
            looping: self.cursor.looping,
            finished: self.stopped || self.cursor.finished(),
            stopped: self.stopped,
        })
    }

    /// Local pause holds both the current position and any pending start delay.
    /// DSP-clock/session pause already holds the shared clock itself.
    pub fn set_paused(&mut self, paused: bool) -> Result<(), AudioError> {
        self.require_open()?;
        let now = self.runtime.clock.current_samples();
        if paused {
            if self.paused_at.is_none() {
                self.fixed_start = Some(self.start()?);
                self.shift = 0;
                self.paused_at = Some(now);
            }
        } else if let Some(since) = self.paused_at {
            let shift = self
                .shift
                .checked_add(now.saturating_sub(since))
                .ok_or_else(|| invalid("pause duration overflow"))?;
            self.fixed_start
                .unwrap_or_else(|| self.at.deadline_sample())
                .checked_add(shift)
                .and_then(|start| start.checked_add(self.get_timeline().info().duration_frames - self.cursor.offset))
                .ok_or_else(|| invalid("resumed file exceeds the DSP sample range"))?;
            self.shift = shift;
            self.paused_at = None;
        }
        Ok(())
    }

    /// Move the event cursor without synthesizing controller/note chase events.
    /// A pending start remains scheduled. Once started, the new frame is anchored
    /// at the current (or locally paused) DSP position. Seeking re-arms EOF.
    pub fn seek(&mut self, frame: u64) -> Result<(), AudioError> {
        self.require_open()?;
        if frame > self.get_timeline().info().duration_frames {
            return Err(invalid("seek exceeds the file duration"));
        }
        let now = self.paused_at.unwrap_or_else(|| self.runtime.clock.current_samples());
        let previous = self.start()?;
        let start = previous.max(now);
        start
            .checked_add(self.get_timeline().info().duration_frames - frame)
            .ok_or_else(|| invalid("seeked file exceeds the DSP sample range"))?;
        self.cursor.seek(frame)?;
        self.fixed_start = Some(start);
        self.shift = 0;
        Ok(())
    }

    /// Loop the entire sequence. End events are delivered before the next
    /// iteration's start events at the same DSP sample. Zero-length loops fail.
    pub fn set_looping(&mut self, looping: bool) -> Result<(), AudioError> {
        self.require_open()?;
        self.cursor.set_looping(looping)
    }

    /// Stop dispatch permanently. This does not send all-notes-off messages.
    pub fn stop(&mut self) {
        if !self.stopped {
            self.paused_at.get_or_insert(self.runtime.clock.current_samples());
            self.stopped = true;
        }
    }

    /// Musical start deadlines follow accepted tempo edits until the first
    /// event is consumed or local pause/seek anchors the transport. The file's
    /// own tempo map governs its subsequent timing.
    pub fn pop_due(&mut self) -> Result<Option<MidiFileDispatch<'_>>, AudioError> {
        self.pop_due_if(|_| true)
    }
}

pub trait MidiFilePlaybackInternal: Sized {
    fn pop_due_if(
        &mut self,
        accept: impl FnOnce(&MidiFileDispatch<'_>) -> bool,
    ) -> Result<Option<MidiFileDispatch<'_>>, AudioError>;
}

impl MidiFilePlaybackInternal for MidiFilePlayback {
    fn pop_due_if(
        &mut self,
        accept: impl FnOnce(&MidiFileDispatch<'_>) -> bool,
    ) -> Result<Option<MidiFileDispatch<'_>>, AudioError> {
        self.runtime.require_active()?;
        if self.stopped || self.paused_at.is_some() || self.runtime.clock.is_paused() {
            return Ok(None);
        }
        let Some(due) = self.cursor.peek()? else {
            return Ok(None);
        };
        let start = self.start()?;
        let scheduled = start
            .checked_add(due.offset)
            .ok_or_else(|| invalid("file event exceeds the DSP sample range"))?;
        let actual = self.runtime.clock.current_samples();
        if actual < scheduled {
            return Ok(None);
        }
        let dispatch = MidiFileDispatch {
            scheduled_sample: scheduled,
            actual_sample: actual,
            iteration: due.iteration,
            event: self.cursor.timeline.get_event(due.index as u32).unwrap(),
        };
        if !accept(&dispatch) {
            return Ok(None);
        }
        self.cursor.accept(due);
        self.fixed_start = Some(start);
        self.shift = 0;
        self.dispatched = self.dispatched.saturating_add(1);
        self.late = self.late.saturating_add(u64::from(actual > scheduled));
        Ok(Some(MidiFileDispatch {
            scheduled_sample: scheduled,
            actual_sample: actual,
            iteration: due.iteration,
            event: self.cursor.timeline.get_event(due.index as u32).unwrap(),
        }))
    }
}

#[cfg(test)]
#[path = "../tests/midi/file_playback.rs"]
mod tests;
