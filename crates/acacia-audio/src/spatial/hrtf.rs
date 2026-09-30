use super::panning::constant_power_pan;
use serde::{Deserialize, Serialize};
mod snapshot;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Spatializer {
    #[default]
    Panning,
    Hrtf,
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
    fn snapshot_size(&self) -> Result<usize, crate::DspSnapshotError> {
        Err(crate::DspSnapshotError::Unsupported)
    }
    fn write_snapshot(
        &self,
        _output: &mut dyn std::io::Write,
    ) -> Result<usize, crate::DspSnapshotError> {
        Err(crate::DspSnapshotError::Unsupported)
    }
    fn restore_snapshot(&mut self, _input: &[u8]) -> Result<(), crate::DspSnapshotError> {
        Err(crate::DspSnapshotError::Unsupported)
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
}

impl Default for PanningSpatializer {
    fn default() -> Self {
        let (left, right) = constant_power_pan(0.0);
        Self {
            gains: [left, right],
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
    fn snapshot_size(&self) -> Result<usize, crate::DspSnapshotError> {
        snapshot::size(Spatializer::Panning, self.gains)
    }
    fn write_snapshot(
        &self,
        output: &mut dyn std::io::Write,
    ) -> Result<usize, crate::DspSnapshotError> {
        snapshot::write(Spatializer::Panning, self.gains, output)
    }
    fn restore_snapshot(&mut self, input: &[u8]) -> Result<(), crate::DspSnapshotError> {
        let gains: [f32; 2] = snapshot::read(Spatializer::Panning, input)?;
        if gains.iter().any(|gain| !(0.0..=1.0).contains(gain)) {
            return Err(crate::DspSnapshotError::InvalidState);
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

pub(crate) fn build(kind: Spatializer, sample_rate: u32) -> Box<dyn HrtfSpatializer> {
    match kind {
        Spatializer::Panning => Box::new(PanningSpatializer::default()),
        Spatializer::Hrtf => {
            #[cfg(feature = "hrtf")]
            {
                Box::new(MeasuredHrtf::new(
                    HrtfDataset::kemar(sample_rate).expect("validated HRTF output rate"),
                ))
            }
            #[cfg(not(feature = "hrtf"))]
            {
                let _ = sample_rate;
                panic!("Hrtf requires the hrtf feature");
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
