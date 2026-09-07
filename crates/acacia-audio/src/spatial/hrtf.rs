use super::panning::constant_power_pan;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Spatializer {
    #[default]
    Panning,
    StructuralHrtf,
}

pub trait HrtfSpatializer: Send + 'static {
    fn set_direction(&mut self, azimuth: f32, elevation: f32);
    fn process(&mut self, input: [f32; 2]) -> [f32; 2];
    fn reset(&mut self);
    fn tail_frames(&self) -> usize;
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
}

#[cfg(feature = "hrtf")]
mod structural;
#[cfg(feature = "hrtf")]
pub use structural::StructuralHrtf;

pub(crate) fn build(kind: Spatializer, sample_rate: u32) -> Box<dyn HrtfSpatializer> {
    match kind {
        Spatializer::Panning => Box::new(PanningSpatializer::default()),
        Spatializer::StructuralHrtf => {
            #[cfg(feature = "hrtf")]
            {
                Box::new(StructuralHrtf::new(sample_rate))
            }
            #[cfg(not(feature = "hrtf"))]
            {
                let _ = sample_rate;
                panic!("StructuralHrtf requires the hrtf feature");
            }
        }
    }
}
