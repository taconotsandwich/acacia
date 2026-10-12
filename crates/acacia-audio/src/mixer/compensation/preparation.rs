use super::*;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct CompensationPreparation {
    pub frames: u32,
    pub channels: usize,
    pub spatial_rendered: bool,
    pub sample_rate: u32,
    pub voices: usize,
    pub buses: usize,
    pub send_slots: usize,
}

impl CompensationPreparation {
    pub(crate) fn validate(self) -> Result<(), AudioError> {
        if !(1..=crate::MAX_AUDIO_CHANNELS).contains(&self.channels)
            || self.sample_rate == 0
            || !(1..=MAX_PHYSICAL_VOICES).contains(&self.voices)
            || !(1..=MAX_BUSES).contains(&self.buses)
            || !(super::super::topology::MAX_DYNAMIC_SENDS
                ..=super::super::topology::MAX_DYNAMIC_SENDS
                    + super::super::topology::MAX_CONFIG_SENDS)
                .contains(&self.send_slots)
        {
            return Err(invalid());
        }
        let count = self.voices * VOICE_ROUTES + self.buses + self.send_slots;
        let samples = (self.frames as usize)
            .checked_mul(self.channels)
            .and_then(|stride| stride.checked_mul(count))
            .ok_or_else(invalid)?;
        if samples > MAX_MEMORY_BYTES / size_of::<f32>() {
            return Err(invalid());
        }
        Ok(())
    }

    pub(crate) fn build(
        self,
        memory: &crate::AudioMemory,
    ) -> Result<Box<LatencyCompensation>, AudioError> {
        self.validate()?;
        let count = self.voices * VOICE_ROUTES + self.buses + self.send_slots;
        let stride = self.frames as usize * self.channels;
        let samples = stride * count;
        let meter_bytes = crate::memory::arc_storage_bytes::<CompensationMeter>() as u64;
        let bytes = samples as u64 * size_of::<f32>() as u64
            + count as u64 * size_of::<DelayLine>() as u64
            + size_of::<LatencyCompensation>() as u64
            + meter_bytes;
        let mut storage = memory.reserve(crate::AudioMemoryCategory::Dsp, bytes)?;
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

impl LatencyCompensation {
    pub(crate) fn recording_preparation(&self) -> Option<CompensationPreparation> {
        (!self.processed && self.enabled).then(|| self.preparation())
    }

    pub(super) fn preparation(&self) -> CompensationPreparation {
        CompensationPreparation {
            frames: self.meter.budget,
            channels: self.channels,
            spatial_rendered: self.spatial_rendered,
            sample_rate: self.sample_rate,
            voices: self.voice_count,
            buses: self.bus_count,
            send_slots: self.send_count,
        }
    }
}

fn invalid() -> AudioError {
    AudioError::InvalidParameter {
        name: "latency_compensation",
        reason: "invalid delay buffer dimensions or allocation exceeds 256 MiB",
    }
}
