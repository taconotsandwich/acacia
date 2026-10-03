use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

use super::MidiMessage;
use crate::{AudioError, AudioState, DspClock, ScheduledTime};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MidiQueueOptions {
    pub capacity: u32,
    pub max_bytes: u32,
}

impl Default for MidiQueueOptions {
    fn default() -> Self {
        Self {
            capacity: 1024,
            max_bytes: 1_048_576,
        }
    }
}

impl MidiQueueOptions {
    pub fn validate(self) -> Result<(), AudioError> {
        if !(1..=65536).contains(&self.capacity) || !(1..=67_108_864).contains(&self.max_bytes) {
            return Err(super::invalid(
                "queue requires 1..=65536 messages and 1..=67108864 bytes",
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct MidiScheduleId(u64);

impl MidiScheduleId {
    pub fn raw(self) -> u64 {
        self.0
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MidiQueueStatus {
    pub pending: u32,
    pub pending_bytes: u64,
    pub accepted: u64,
    pub dispatched: u64,
    pub cancelled: u64,
    pub rejected: u64,
    pub late: u64,
    pub active: bool,
}

#[derive(Debug)]
pub struct MidiDispatch {
    pub id: MidiScheduleId,
    pub scheduled_sample: u64,
    pub actual_sample: u64,
    pub message: MidiMessage,
}

struct Pending {
    id: MidiScheduleId,
    at: ScheduledTime,
    message: MidiMessage,
}

/// A bounded control-thread queue on an existing audio runtime's DSP clock.
/// Polling delivers due messages in deadline/admission order. A device worker
/// may poll this queue; it does not perform MIDI I/O on the audio callback.
pub struct MidiScheduler {
    clock: Arc<DspClock>,
    generation: u64,
    runtime: Option<(crate::state::AudioRuntimeControl, u64)>,
    options: MidiQueueOptions,
    pending: Vec<Pending>,
    status: MidiQueueStatus,
}

impl MidiScheduler {
    pub fn new(audio: &AudioState, options: MidiQueueOptions) -> Result<Self, AudioError> {
        options.validate()?;
        let value = Self {
            clock: audio.clock_handle(),
            generation: audio.schedule_generation(),
            runtime: audio.runtime_lifecycle(),
            options,
            pending: Vec::with_capacity(options.capacity as usize),
            status: Default::default(),
        };
        value.require_active()?;
        Ok(value)
    }

    pub fn status(&self) -> MidiQueueStatus {
        MidiQueueStatus {
            pending: self.pending.len() as u32,
            active: self.active(),
            ..self.status
        }
    }

    pub fn schedule(
        &mut self,
        at: impl Into<ScheduledTime>,
        message: MidiMessage,
    ) -> Result<MidiScheduleId, AudioError> {
        let at = at.into();
        let result = self.admit(at, message);
        if result.is_err() {
            self.status.rejected = self.status.rejected.saturating_add(1);
        }
        result
    }

    fn admit(
        &mut self,
        at: ScheduledTime,
        message: MidiMessage,
    ) -> Result<MidiScheduleId, AudioError> {
        self.require_active()?;
        at.validate_clock(&self.clock, self.generation)?;
        let bytes = message.as_bytes().len() as u64;
        if self.pending.len() == self.options.capacity as usize
            || self.status.pending_bytes + bytes > u64::from(self.options.max_bytes)
        {
            return Err(super::invalid(
                "scheduled message count or byte budget exhausted",
            ));
        }
        static NEXT_ID: AtomicU64 = AtomicU64::new(1);
        let id = NEXT_ID
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |id| id.checked_add(1))
            .map(MidiScheduleId)
            .map_err(|_| super::invalid("schedule identifiers exhausted"))?;
        self.pending.push(Pending { id, at, message });
        self.status.pending_bytes += bytes;
        self.status.accepted = self.status.accepted.saturating_add(1);
        Ok(id)
    }

    pub fn cancel(&mut self, id: MidiScheduleId) -> bool {
        let Some(index) = self.pending.iter().position(|event| event.id == id) else {
            return false;
        };
        let event = self.pending.swap_remove(index);
        self.status.pending_bytes -= event.message.as_bytes().len() as u64;
        self.status.cancelled = self.status.cancelled.saturating_add(1);
        true
    }

    pub fn clear(&mut self) -> usize {
        let count = self.pending.len();
        self.pending.clear();
        self.status.pending_bytes = 0;
        self.status.cancelled = self.status.cancelled.saturating_add(count as u64);
        count
    }

    /// Past deadlines dispatch immediately; clock/session pause holds all
    /// deadlines. Re-read musical deadlines each poll because tempo edits can
    /// change their order. Returned actual_sample exposes polling lateness.
    pub fn pop_due(&mut self) -> Result<Option<MidiDispatch>, AudioError> {
        self.require_active()?;
        if self.clock.is_paused() {
            return Ok(None);
        }
        let now = self.clock.current_samples();
        let Some((index, sample, _)) = self
            .pending
            .iter()
            .enumerate()
            .map(|(index, event)| (index, event.at.dsp_sample(), event.id.0))
            .filter(|(_, sample, _)| *sample <= now)
            .min_by_key(|(_, sample, id)| (*sample, *id))
        else {
            return Ok(None);
        };
        let event = self.pending.swap_remove(index);
        self.status.pending_bytes -= event.message.as_bytes().len() as u64;
        self.status.dispatched = self.status.dispatched.saturating_add(1);
        self.status.late = self.status.late.saturating_add(u64::from(sample < now));
        Ok(Some(MidiDispatch {
            id: event.id,
            scheduled_sample: sample,
            actual_sample: now,
            message: event.message,
        }))
    }

    fn active(&self) -> bool {
        self.runtime
            .as_ref()
            .is_none_or(|(control, generation)| control.current_generation() == *generation)
    }

    fn require_active(&self) -> Result<(), AudioError> {
        if self.active() {
            Ok(())
        } else {
            Err(super::invalid("audio runtime has been retired"))
        }
    }
}
