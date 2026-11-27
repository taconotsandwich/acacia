use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_midi::MidiQueueOptions;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::MidiHost;
use acacia_audio_clock::ScheduledTime;
use acacia_audio_core::AudioError;
use acacia_audio_core::memory::MemoryReservation;
use acacia_audio_midi::message::MidiMessage;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct MidiScheduleId(pub(crate) u64);

impl MidiScheduleId {
    pub fn raw(self) -> u64 {
        self.0
    }
}

#[cfg(feature = "script-bridge")]
pub trait MidiScheduleIdInternal: Sized {
    fn from_raw(raw: u64) -> Self;
}

#[cfg(feature = "script-bridge")]
impl MidiScheduleIdInternal for MidiScheduleId {
    fn from_raw(raw: u64) -> Self {
        Self(raw)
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
    _storage: MemoryReservation,
}

struct Pending {
    id: MidiScheduleId,
    at: ScheduledTime,
    message: MidiMessage,
    storage: MemoryReservation,
}

/// A bounded control-thread queue on an existing audio runtime's DSP clock.
/// Polling delivers due messages in deadline/admission order. A device worker
/// may poll this queue; it does not perform MIDI I/O on the audio callback.
pub struct MidiScheduler {
    runtime: super::runtime::Runtime,
    options: MidiQueueOptions,
    pending: Vec<Pending>,
    status: MidiQueueStatus,
    storage: MemoryReservation,
}

impl MidiScheduler {
    pub fn new(audio: &impl MidiHost, options: MidiQueueOptions) -> Result<Self, AudioError> {
        options.validate()?;
        let runtime = super::runtime::Runtime::new(audio)?;
        let storage = audio.memory().reserve(
            acacia_audio_core::AudioMemoryCategory::Dsp,
            u64::from(options.capacity) * size_of::<Pending>() as u64,
        )?;
        let value = Self {
            runtime,
            options,
            pending: Vec::with_capacity(options.capacity as usize),
            status: Default::default(),
            storage,
        };
        Ok(value)
    }

    pub fn status(&self) -> MidiQueueStatus {
        MidiQueueStatus {
            pending: self.pending.len() as u32,
            active: self.runtime.active(),
            ..self.status
        }
    }

    pub fn schedule(
        &mut self,
        at: impl Into<ScheduledTime>,
        message: MidiMessage,
    ) -> Result<MidiScheduleId, AudioError> {
        self.schedule_with(at.into(), message.as_bytes().len(), || Ok(message))
    }

    fn schedule_with(
        &mut self,
        at: ScheduledTime,
        length: usize,
        build: impl FnOnce() -> Result<MidiMessage, AudioError>,
    ) -> Result<MidiScheduleId, AudioError> {
        let result = self.admit(at, length, build);
        if result.is_err() {
            self.status.rejected = self.status.rejected.saturating_add(1);
        }
        result
    }

    fn admit(
        &mut self,
        at: ScheduledTime,
        length: usize,
        build: impl FnOnce() -> Result<MidiMessage, AudioError>,
    ) -> Result<MidiScheduleId, AudioError> {
        self.runtime.validate_time(&at)?;
        let bytes = length as u64;
        if self.pending.len() == self.options.capacity as usize
            || self.status.pending_bytes + bytes > u64::from(self.options.max_bytes)
        {
            return Err(super::invalid(
                "scheduled message count or byte budget exhausted",
            ));
        }
        let storage = self.storage.reserve_additional(bytes)?;
        let message = build()?;
        static NEXT_ID: AtomicU64 = AtomicU64::new(1);
        let id = NEXT_ID
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |id| id.checked_add(1))
            .map(MidiScheduleId)
            .map_err(|_| super::invalid("schedule identifiers exhausted"))?;
        self.pending.push(Pending {
            id,
            at,
            message,
            storage,
        });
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
        self.pop_due_if(|_| true)
    }
}

pub trait MidiSchedulerInternal: Sized {
    #[cfg(feature = "script-bridge")]
    fn schedule_bytes(
        &mut self,
        at: ScheduledTime,
        bytes: &[u8],
    ) -> Result<MidiScheduleId, AudioError>;
    fn pop_due_if(
        &mut self,
        accept: impl FnOnce(&MidiMessage) -> bool,
    ) -> Result<Option<MidiDispatch>, AudioError>;
}

impl MidiSchedulerInternal for MidiScheduler {
    #[cfg(feature = "script-bridge")]
    fn schedule_bytes(
        &mut self,
        at: ScheduledTime,
        bytes: &[u8],
    ) -> Result<MidiScheduleId, AudioError> {
        acacia_audio_midi::message::validate(bytes)?;
        self.schedule_with(at, bytes.len(), || MidiMessage::new(bytes))
    }

    fn pop_due_if(
        &mut self,
        accept: impl FnOnce(&MidiMessage) -> bool,
    ) -> Result<Option<MidiDispatch>, AudioError> {
        self.runtime.require_active()?;
        if self.runtime.clock.is_paused() {
            return Ok(None);
        }
        let now = self.runtime.clock.current_samples();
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
        if !accept(&self.pending[index].message) {
            return Ok(None);
        }
        let event = self.pending.swap_remove(index);
        self.status.pending_bytes -= event.message.as_bytes().len() as u64;
        self.status.dispatched = self.status.dispatched.saturating_add(1);
        self.status.late = self.status.late.saturating_add(u64::from(sample < now));
        Ok(Some(MidiDispatch {
            id: event.id,
            scheduled_sample: sample,
            actual_sample: now,
            message: event.message,
            _storage: event.storage,
        }))
    }
}
