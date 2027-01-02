use super::panning::constant_power_pan;
use super::spatializer::AudioSpatializer;
use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_effects::AudioProcessorSnapshotError;
use serde::{Deserialize, Serialize};
mod snapshot;

/// The spatializers the engine itself renders with.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum BuiltInSpatializer {
    #[default]
    Panning,
    Hrtf,
}

impl BuiltInSpatializer {
    /// The built-in `spatializer` names, or `None` for one a plugin registers.
    pub fn of(spatializer: &AudioSpatializer) -> Option<Self> {
        [Self::Panning, Self::Hrtf]
            .into_iter()
            .find(|kind| AudioSpatializer::from(*kind) == *spatializer)
    }
}

impl From<BuiltInSpatializer> for AudioSpatializer {
    fn from(kind: BuiltInSpatializer) -> Self {
        match kind {
            BuiltInSpatializer::Panning => Self::PANNING,
            BuiltInSpatializer::Hrtf => Self::HRTF,
        }
    }
}

pub trait HrtfSpatializer: Send + 'static {
    fn set_direction(&mut self, azimuth: f32, elevation: f32);
    fn process(&mut self, input: [f32; 2]) -> [f32; 2];
    fn reset(&mut self);
    fn tail_frames(&self) -> usize;
    /// Processing delay in output frames, excluding intentional propagation
    /// or ear arrival differences encoded in an impulse response.
    /// It must remain constant across direction changes for this instance.
    fn latency_frames(&self) -> usize {
        0
    }
    fn snapshot_size(&self) -> Result<usize, AudioProcessorSnapshotError> {
        Err(AudioProcessorSnapshotError::Unsupported)
    }
    fn write_snapshot(&self, _output: &mut dyn std::io::Write) -> Result<usize, AudioProcessorSnapshotError> {
        Err(AudioProcessorSnapshotError::Unsupported)
    }
    fn restore_snapshot(&mut self, _input: &[u8]) -> Result<(), AudioProcessorSnapshotError> {
        Err(AudioProcessorSnapshotError::Unsupported)
    }
}

impl std::fmt::Debug for dyn HrtfSpatializer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("HrtfSpatializer")
    }
}

#[derive(Debug)]
pub struct PanningSpatializer {
    gains: [f32; 2],
    _storage: Option<acacia_audio_core::memory::MemoryReservation>,
}

impl Default for PanningSpatializer {
    fn default() -> Self {
        let (left, right) = constant_power_pan(0.0);
        Self {
            gains: [left, right],
            _storage: None,
        }
    }
}

impl HrtfSpatializer for PanningSpatializer {
    fn set_direction(&mut self, azimuth: f32, _elevation: f32) {
        let angle = if azimuth.is_finite() {
            azimuth.sin().clamp(-1.0, 1.0).asin()
        } else {
            0.0
        };
        let (left, right) = constant_power_pan(angle);
        self.gains = [left, right];
    }
    fn process(&mut self, input: [f32; 2]) -> [f32; 2] {
        [input[0] * self.gains[0], input[1] * self.gains[1]]
    }
    fn reset(&mut self) {}
    fn tail_frames(&self) -> usize {
        0
    }
    fn snapshot_size(&self) -> Result<usize, AudioProcessorSnapshotError> {
        snapshot::size(BuiltInSpatializer::Panning, self.gains)
    }
    fn write_snapshot(&self, output: &mut dyn std::io::Write) -> Result<usize, AudioProcessorSnapshotError> {
        snapshot::write(BuiltInSpatializer::Panning, self.gains, output)
    }
    fn restore_snapshot(&mut self, input: &[u8]) -> Result<(), AudioProcessorSnapshotError> {
        let gains: [f32; 2] = snapshot::read(BuiltInSpatializer::Panning, input)?;
        if gains.iter().any(|gain| !(0.0..=1.0).contains(gain)) {
            return Err(AudioProcessorSnapshotError::InvalidState);
        }
        self.gains = gains;
        Ok(())
    }
}

#[cfg(feature = "hrtf")]
mod dataset;
#[cfg(feature = "hrtf")]
mod measured;
#[cfg(feature = "hrtf")]
pub use dataset::{HrtfDataset, HrtfMeasurement};
#[cfg(feature = "hrtf")]
pub use measured::MeasuredHrtf;

pub fn build(
    kind: BuiltInSpatializer,
    sample_rate: u32,
    memory: &acacia_audio_core::AudioMemory,
) -> Result<Box<dyn HrtfSpatializer>, acacia_audio_core::AudioError> {
    match kind {
        BuiltInSpatializer::Panning => {
            let storage = memory.reserve(
                acacia_audio_core::AudioMemoryCategory::Dsp,
                size_of::<PanningSpatializer>() as u64,
            )?;
            Ok(Box::new(PanningSpatializer {
                _storage: Some(storage),
                ..Default::default()
            }))
        }
        BuiltInSpatializer::Hrtf => {
            #[cfg(feature = "hrtf")]
            {
                Ok(MeasuredHrtf::new(HrtfDataset::kemar(sample_rate, memory)?)?)
            }
            #[cfg(not(feature = "hrtf"))]
            {
                let _ = sample_rate;
                Err(acacia_audio_core::AudioError::InvalidParameter {
                    name: "spatializer",
                    reason: "HRTF requires the hrtf feature",
                })
            }
        }
    }
}

#[cfg(all(test, feature = "hrtf"))]
#[path = "../tests/spatial/dataset.rs"]
mod tests;

#[cfg(test)]
#[path = "../tests/spatial/snapshots.rs"]
mod snapshot_tests;

#[cfg(all(test, feature = "hrtf"))]
#[path = "../tests/spatial/memory.rs"]
mod memory_tests;

#[cfg(test)]
#[path = "../tests/spatial/renderer_memory.rs"]
mod renderer_memory;
