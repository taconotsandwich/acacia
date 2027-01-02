use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_effects::{CurveShape, CurveShapeInternal as _};
pub mod control;
pub use control::AutomationTrack;
pub use control::{AudioAutomation, AudioAutomationTarget};

use acacia_audio_core::memory::{MemoryReservation, arc_storage_bytes};
use acacia_audio_core::{AudioError, AudioMemory, AudioMemoryCategory};
use std::{ops::RangeInclusive, sync::Arc};

/// A scalar value at an absolute DSP sample. The target defines its units and
/// range; `shape` describes the transition to the following point.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
#[non_exhaustive]
pub struct AudioAutomationPoint {
    pub dsp_sample: u64,
    pub value: f32,
    pub shape: CurveShape,
}

impl AudioAutomationPoint {
    pub const fn new(dsp_sample: u64, value: f32, shape: CurveShape) -> Self {
        Self {
            dsp_sample,
            value,
            shape,
        }
    }
}

#[derive(Debug)]
struct Points {
    values: Box<[AudioAutomationPoint]>,
    _storage: MemoryReservation,
}

/// An immutable curve on the DSP clock. Endpoint values are held outside the
/// curve; an empty curve returns None so each target can supply its neutral
/// value. Curves use absolute DSP samples, independent of voice and bus pauses.
#[derive(Debug, Clone, Default)]
pub struct AutomationCurve {
    points: Option<Arc<Points>>,
    enabled: bool,
    bounds: Option<(f32, f32)>,
}

impl AutomationCurve {
    pub const MAX_POINTS: usize = 4096;

    pub fn new(points: &[AudioAutomationPoint], memory: &AudioMemory) -> Result<Self, AudioError> {
        Self::prepare(points.len(), points.iter().copied(), memory)
    }

    fn prepare(
        count: usize,
        points: impl Iterator<Item = AudioAutomationPoint> + Clone,
        memory: &AudioMemory,
    ) -> Result<Self, AudioError> {
        let bounds = inspect(points.clone())?;
        let points = if count == 0 {
            None
        } else {
            let storage = memory.reserve(
                AudioMemoryCategory::Dsp,
                (arc_storage_bytes::<Points>() + count * size_of::<AudioAutomationPoint>()) as u64,
            )?;
            let mut values = Vec::with_capacity(count);
            values.extend(points);
            debug_assert_eq!(values.len(), count);
            Some(Arc::new(Points {
                values: values.into_boxed_slice(),
                _storage: storage,
            }))
        };
        Ok(Self {
            points,
            enabled: true,
            bounds,
        })
    }
    pub fn validate_points(points: &[AudioAutomationPoint]) -> Result<(), AudioError> {
        inspect(points.iter().copied()).map(|_| ())
    }

    pub fn validate_points_range(points: &[AudioAutomationPoint], min: f32, max: f32) -> Result<(), AudioError> {
        validate_bounds(inspect(points.iter().copied())?, min, max)
    }

    pub fn points(&self) -> &[AudioAutomationPoint] {
        if self.enabled {
            self.points.as_ref().map_or(&[], |points| points.values.as_ref())
        } else {
            &[]
        }
    }

    pub fn bounds(&self) -> Option<(f32, f32)> {
        self.enabled.then_some(self.bounds).flatten()
    }
    pub fn disable(&mut self) {
        self.enabled = false;
    }

    pub fn with_point(&self, point: AudioAutomationPoint, memory: &AudioMemory) -> Result<Self, AudioError> {
        let points = self.points();
        let (index, replaced) = match points.binary_search_by_key(&point.dsp_sample, |p| p.dsp_sample) {
            Ok(index) => (index, 1),
            Err(index) => (index, 0),
        };
        let count = points.len() + 1 - replaced;
        let values = points[..index]
            .iter()
            .copied()
            .chain(std::iter::once(point))
            .chain(points[index + replaced..].iter().copied());
        Self::prepare(count, values, memory)
    }

    pub fn without_points(&self, range: RangeInclusive<u64>, memory: &AudioMemory) -> Result<Self, AudioError> {
        if range.is_empty() {
            return Err(invalid("automation range must be ordered"));
        }
        let values = self
            .points()
            .iter()
            .copied()
            .filter(|point| !range.contains(&point.dsp_sample));
        Self::prepare(values.clone().count(), values, memory)
    }

    pub fn value_at(&self, sample: u64) -> Option<f32> {
        let points = self.points();
        let first = points.first()?;
        let right = points.partition_point(|point| point.dsp_sample <= sample);
        if right == 0 {
            return Some(first.value);
        }
        let left = points[right - 1];
        let Some(right) = points.get(right) else {
            return Some(left.value);
        };
        let t = (sample - left.dsp_sample) as f64 / (right.dsp_sample - left.dsp_sample) as f64;
        let weight = left.shape.sample(t);
        Some((f64::from(left.value) * (1.0 - weight) + f64::from(right.value) * weight) as f32)
    }
}

fn inspect(points: impl Iterator<Item = AudioAutomationPoint>) -> Result<Option<(f32, f32)>, AudioError> {
    let mut bounds: Option<(f32, f32)> = None;
    let mut previous = None;
    for (index, point) in points.enumerate() {
        if index >= AutomationCurve::MAX_POINTS {
            return Err(invalid("too many automation points"));
        }
        if !point.value.is_finite() {
            return Err(invalid("automation value must be finite"));
        }
        if previous.is_some_and(|sample| sample >= point.dsp_sample) {
            return Err(invalid("automation points must have strictly increasing samples"));
        }
        previous = Some(point.dsp_sample);
        bounds = Some(bounds.map_or((point.value, point.value), |(min, max)| {
            (min.min(point.value), max.max(point.value))
        }));
    }
    Ok(bounds)
}

fn validate_bounds(bounds: Option<(f32, f32)>, min: f32, max: f32) -> Result<(), AudioError> {
    if bounds.is_some_and(|(low, high)| low < min || high > max) {
        Err(invalid("automation value is outside the target range"))
    } else {
        Ok(())
    }
}
fn invalid(reason: &'static str) -> AudioError {
    AudioError::InvalidParameter {
        name: "automation points",
        reason,
    }
}

pub trait AutomationCurveInternal: Sized {
    fn validate_range(&self, min: f32, max: f32) -> Result<(), AudioError>;
}

impl AutomationCurveInternal for AutomationCurve {
    fn validate_range(&self, min: f32, max: f32) -> Result<(), AudioError> {
        validate_bounds(self.bounds(), min, max)
    }
}

#[cfg(test)]
#[path = "../tests/clock/automation.rs"]
mod tests;
