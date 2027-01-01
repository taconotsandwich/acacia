//! Lock-free atomic snapshot of live mixer reverb send bus slots (`0..MAX_REVERB_BUSES`).

use acacia_audio_core::engine::RawId as _;
use std::sync::atomic::{AtomicU32, Ordering};

use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_core::{AudioBusId, AudioError, AudioMemory, AudioMemoryCategory};
use acacia_audio_spatial::MAX_REVERB_BUSES;
use serde::{Deserialize, Serialize};

use super::state::reverb_zones::ReverbSends;

const FLAG_ACTIVE: u32 = 1 << 0;
const FLAG_RETIRING: u32 = 1 << 1;
const FLAG_FADE_ACTIVE: u32 = 1 << 2;
const NO_BUS: u32 = u32::MAX;

/// Control-thread view of one mixer reverb send slot at the end of the last rendered block.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct ReverbBusSlotTelemetry {
    pub slot: usize,
    pub bus: Option<AudioBusId>,
    pub active: bool,
    pub retiring: bool,
    pub target_level: f32,
    pub current_level: f32,
    pub fade_active: bool,
    pub fade_seconds: f32,
    pub fade_elapsed_samples: u32,
    pub fade_duration_samples: u32,
    pub drain_frames: u32,
    pub active_voices: u32,
    pub retiring_voices: u32,
}

#[derive(Debug)]
struct AtomicReverbSlot {
    bus_id: AtomicU32,
    flags: AtomicU32,
    target_bits: AtomicU32,
    current_bits: AtomicU32,
    fade_seconds_bits: AtomicU32,
    fade_elapsed_samples: AtomicU32,
    fade_duration_samples: AtomicU32,
    drain_frames: AtomicU32,
    active_voices: AtomicU32,
    retiring_voices: AtomicU32,
}

impl Default for AtomicReverbSlot {
    fn default() -> Self {
        Self {
            bus_id: AtomicU32::new(NO_BUS),
            flags: AtomicU32::new(0),
            target_bits: AtomicU32::new(0),
            current_bits: AtomicU32::new(0),
            fade_seconds_bits: AtomicU32::new(0),
            fade_elapsed_samples: AtomicU32::new(0),
            fade_duration_samples: AtomicU32::new(0),
            drain_frames: AtomicU32::new(0),
            active_voices: AtomicU32::new(0),
            retiring_voices: AtomicU32::new(0),
        }
    }
}

impl AtomicReverbSlot {
    fn clear(&self) {
        self.bus_id.store(NO_BUS, Ordering::Relaxed);
        self.flags.store(0, Ordering::Relaxed);
        self.target_bits.store(0, Ordering::Relaxed);
        self.current_bits.store(0, Ordering::Relaxed);
        self.fade_seconds_bits.store(0, Ordering::Relaxed);
        self.fade_elapsed_samples.store(0, Ordering::Relaxed);
        self.fade_duration_samples.store(0, Ordering::Relaxed);
        self.drain_frames.store(0, Ordering::Relaxed);
        self.active_voices.store(0, Ordering::Relaxed);
        self.retiring_voices.store(0, Ordering::Relaxed);
    }

    fn read(&self, slot: usize) -> ReverbBusSlotTelemetry {
        let raw_bus = self.bus_id.load(Ordering::Acquire);
        let flags = self.flags.load(Ordering::Acquire);
        ReverbBusSlotTelemetry {
            slot,
            bus: (raw_bus != NO_BUS).then_some(AudioBusId::from_raw(raw_bus)),
            active: (flags & FLAG_ACTIVE) != 0,
            retiring: (flags & FLAG_RETIRING) != 0,
            target_level: f32::from_bits(self.target_bits.load(Ordering::Acquire)),
            current_level: f32::from_bits(self.current_bits.load(Ordering::Acquire)),
            fade_active: (flags & FLAG_FADE_ACTIVE) != 0,
            fade_seconds: f32::from_bits(self.fade_seconds_bits.load(Ordering::Acquire)),
            fade_elapsed_samples: self.fade_elapsed_samples.load(Ordering::Acquire),
            fade_duration_samples: self.fade_duration_samples.load(Ordering::Acquire),
            drain_frames: self.drain_frames.load(Ordering::Acquire),
            active_voices: self.active_voices.load(Ordering::Acquire),
            retiring_voices: self.retiring_voices.load(Ordering::Acquire),
        }
    }
}

/// Shared lock-free telemetry buffer for all [`MAX_REVERB_BUSES`] mixer reverb send slots.
#[derive(Debug, Default)]
pub struct ReverbSendTelemetry {
    slots: [AtomicReverbSlot; MAX_REVERB_BUSES],
    _storage: Option<acacia_audio_core::memory::MemoryReservation>,
}

impl ReverbSendTelemetry {
    pub fn new(memory: &AudioMemory) -> Result<std::sync::Arc<Self>, AudioError> {
        let storage = memory.reserve(
            AudioMemoryCategory::Dsp,
            acacia_audio_core::memory::arc_storage_bytes::<Self>() as u64,
        )?;
        Ok(std::sync::Arc::new(Self {
            _storage: Some(storage),
            ..Self::default()
        }))
    }

    pub fn clear(&self) {
        for slot in &self.slots {
            slot.clear();
        }
    }

    /// Publish aggregated per-slot telemetry from the audio thread with zero allocations.
    pub(crate) fn publish<'a>(
        &self,
        configured_buses: &[Option<AudioBusId>; MAX_REVERB_BUSES],
        voices: impl Iterator<Item = &'a ReverbSends> + Clone,
    ) {
        for (index, slot_atomic) in self.slots.iter().enumerate() {
            let configured = configured_buses[index];
            let mut observed_bus = configured;
            let mut active = configured.is_some();
            let mut retiring = false;
            let mut target_level = 0.0f32;
            let mut current_level = 0.0f32;
            let mut fade_active = false;
            let mut fade_seconds = 0.0f32;
            let mut fade_elapsed = 0u32;
            let mut fade_duration = 0u32;
            let mut drain_frames = 0u32;
            let mut active_voices = 0u32;
            let mut retiring_voices = 0u32;

            for voice in voices.clone() {
                let send = voice.sends[index];
                let fade = &voice.fades[index];
                let drain = voice.drain_frames[index];
                let has_state = send.is_some() || fade.active || fade.current > 0.0 || drain.is_some();
                if !has_state {
                    continue;
                }
                if observed_bus.is_none() {
                    observed_bus = send.map(|entry| entry.bus);
                }
                let is_slot_retiring = configured != send.map(|entry| entry.bus)
                    || (configured.is_none()
                        && (send.is_some() || fade.active || fade.current > 0.0 || drain.is_some()));
                if is_slot_retiring {
                    retiring = true;
                    retiring_voices = retiring_voices.saturating_add(1);
                } else if send.is_some() {
                    active = true;
                    active_voices = active_voices.saturating_add(1);
                }
                target_level = target_level.max(fade.target);
                current_level = current_level.max(fade.current);
                fade_seconds = fade_seconds.max(voice.fade_seconds[index]);
                if fade.active {
                    fade_active = true;
                    if fade.duration_samples() >= fade_duration {
                        fade_duration = fade.duration_samples();
                        fade_elapsed = fade.elapsed_samples();
                    }
                } else if fade.duration_samples() > fade_duration {
                    fade_duration = fade.duration_samples();
                    fade_elapsed = fade.elapsed_samples();
                }
                if let Some(remaining) = drain {
                    drain_frames = drain_frames.max(remaining);
                }
            }

            let bus_raw = if active || retiring {
                observed_bus.map_or(NO_BUS, |bus| bus.raw())
            } else {
                NO_BUS
            };
            let mut flags = 0u32;
            if active {
                flags |= FLAG_ACTIVE;
            }
            if retiring {
                flags |= FLAG_RETIRING;
            }
            if fade_active {
                flags |= FLAG_FADE_ACTIVE;
            }
            slot_atomic.bus_id.store(bus_raw, Ordering::Relaxed);
            slot_atomic.target_bits.store(target_level.to_bits(), Ordering::Relaxed);
            slot_atomic
                .current_bits
                .store(current_level.to_bits(), Ordering::Relaxed);
            slot_atomic
                .fade_seconds_bits
                .store(fade_seconds.to_bits(), Ordering::Relaxed);
            slot_atomic.fade_elapsed_samples.store(fade_elapsed, Ordering::Relaxed);
            slot_atomic
                .fade_duration_samples
                .store(fade_duration, Ordering::Relaxed);
            slot_atomic.drain_frames.store(drain_frames, Ordering::Relaxed);
            slot_atomic.active_voices.store(active_voices, Ordering::Relaxed);
            slot_atomic.retiring_voices.store(retiring_voices, Ordering::Relaxed);
            slot_atomic.flags.store(flags, Ordering::Release);
        }
    }

    pub fn read(&self) -> [ReverbBusSlotTelemetry; MAX_REVERB_BUSES] {
        std::array::from_fn(|index| self.slots[index].read(index))
    }
}
