use super::*;
use acacia_audio_core::memory::AudioMemoryInternal;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct CompensationPreparation {
    pub frames: u32,
    pub channels: usize,
    pub max_frames: usize,
    pub spatial_rendered: bool,
    pub sample_rate: u32,
    pub voices: usize,
    pub buses: usize,
    pub send_slots: usize,
}

impl CompensationPreparation {
    test_access! {
        pub(crate) fn validate(self) -> Result<(), AudioError> {
            if !(1..=acacia_audio_core::MAX_AUDIO_CHANNELS).contains(&self.channels)
                || self.sample_rate == 0
                || self.max_frames == 0
                || !(1..=MAX_PHYSICAL_VOICES).contains(&self.voices)
                || !(1..=MAX_BUSES).contains(&self.buses)
                || !(super::super::topology::MAX_DYNAMIC_SENDS
                    ..=super::super::topology::MAX_DYNAMIC_SENDS
                        + super::super::topology::MAX_CONFIG_SENDS)
                    .contains(&self.send_slots)
            {
                return Err(invalid());
            }
            if self
                .samples()
                .is_none_or(|samples| samples > MAX_MEMORY_BYTES / size_of::<f32>())
            {
                return Err(invalid());
            }
            Ok(())
        }
    }

    pub(super) fn line_count(self) -> usize {
        self.voices * VOICE_ROUTES
            + self.buses
            + self.send_slots
            + (self.voices + self.buses) * acacia_audio_effects::MAX_EFFECTS
    }

    pub(super) fn samples(self) -> Option<usize> {
        let routes = (self.frames as usize).checked_mul(self.line_count())?;
        let history = (self.frames as usize)
            .checked_add(self.max_frames.checked_mul(2)?)?
            .checked_mul(self.buses)?;
        routes.checked_add(history)?.checked_mul(self.channels)
    }
    test_access! {

        pub(super) fn storage_bytes(self) -> u64 {
            self.samples().expect("validated preparation") as u64 * size_of::<f32>() as u64
                + self.line_count() as u64 * size_of::<DelayLine>() as u64
                + (self.voices + self.buses) as u64 * size_of::<ChainTiming>() as u64
                + size_of::<LatencyCompensation>() as u64
                + acacia_audio_core::memory::arc_storage_bytes::<CompensationMeter>() as u64
        }
    }

    test_access! {

        pub(crate) fn build(
            self,
            memory: &acacia_audio_core::AudioMemory,
        ) -> Result<Box<LatencyCompensation>, AudioError> {
            self.validate()?;
            let count = self.line_count();
            let stride = self.frames as usize * self.channels;
            let samples = self.samples().expect("validated preparation");
            let meter_bytes =
                acacia_audio_core::memory::arc_storage_bytes::<CompensationMeter>() as u64;
            let bytes = self.storage_bytes();
            let mut storage = memory.reserve(acacia_audio_core::AudioMemoryCategory::Dsp, bytes)?;
            let meter_storage = storage.split(meter_bytes);
            let mut memory = Vec::new();
            memory.try_reserve_exact(samples).map_err(|_| invalid())?;
            memory.resize(samples, 0.0);
            Ok(Box::new(LatencyCompensation {
                meter: Arc::new(CompensationMeter {
                    budget: self.frames,
                    value: AtomicU64::new((LatencyCompensationState::Pending as u64) << 32),
                    _storage: meter_storage,
                }),
                memory: memory.into_boxed_slice(),
                lines: (0..count).map(|_| DelayLine::default()).collect(),
                channels: self.channels,
                max_frames: self.max_frames,
                timings: vec![ChainTiming::default(); self.voices + self.buses].into_boxed_slice(),
                key_history: std::array::from_fn(|_| KeyHistory::default()),
                spatial_rendered: self.spatial_rendered,
                sample_rate: self.sample_rate,
                stride,
                voice_count: self.voices,
                bus_count: self.buses,
                send_count: self.send_slots,
                downstream: [0; MAX_BUSES],
                path: [0; MAX_BUSES],
                active: false,
                enabled: true,
                processed: false,
                _storage: storage,
            }))
        }
    }
}

impl LatencyCompensation {
    pub(crate) fn recording_preparation(&self) -> Option<CompensationPreparation> {
        (!self.processed && self.enabled).then(|| self.preparation())
    }

    pub(super) fn preparation(&self) -> CompensationPreparation {
        CompensationPreparation {
            frames: self.meter.budget,
            channels: self.channels,
            max_frames: self.max_frames,
            spatial_rendered: self.spatial_rendered,
            sample_rate: self.sample_rate,
            voices: self.voice_count,
            buses: self.bus_count,
            send_slots: self.send_count,
        }
    }
}
test_access! {

fn invalid() -> AudioError {
    AudioError::InvalidParameter {
        name: "latency_compensation",
        reason: "invalid delay buffer dimensions or allocation exceeds 256 MiB",
    }
}
}
