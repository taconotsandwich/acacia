mod control;
pub(crate) use control::AutomationTrack;
pub use control::{AutomationHandle, ClockAutomationTarget};

use std::{ops::RangeInclusive, sync::Arc};

use crate::{AudioError, FadeShape};

/// A scalar value at an absolute DSP sample. The target defines its units and
/// range; `shape` describes the transition to the following point.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct AutomationPoint {
    pub dsp_sample: u64,
    pub value: f32,
    pub shape: FadeShape,
}

/// An immutable curve on the DSP clock. Endpoint values are held outside the
/// curve; an empty curve returns None so each target can supply its neutral
/// value. Curves use absolute DSP samples, independent of voice and bus pauses.
#[derive(Debug, Clone, Default)]
pub struct AutomationCurve {
    points: Option<Arc<[AutomationPoint]>>,
    enabled: bool,
    bounds: Option<(f32, f32)>,
}

impl AutomationCurve {
    pub const MAX_POINTS: usize = 4096;

    pub fn new(points: &[AutomationPoint]) -> Result<Self, AudioError> {
        if points.len() > Self::MAX_POINTS {
            return Err(invalid("too many automation points"));
        }
        let mut bounds: Option<(f32, f32)> = None;
        for point in points {
            if !point.value.is_finite() {
                return Err(invalid("automation value must be finite"));
            }
            bounds = Some(bounds.map_or((point.value, point.value), |(min, max)| {
                (min.min(point.value), max.max(point.value))
            }));
        }
        if points
            .windows(2)
            .any(|pair| pair[0].dsp_sample >= pair[1].dsp_sample)
        {
            return Err(invalid(
                "automation points must have strictly increasing samples",
            ));
        }
        Ok(Self {
            points: (!points.is_empty()).then(|| Arc::from(points)),
            enabled: true,
            bounds,
        })
    }

    pub fn points(&self) -> &[AutomationPoint] {
        if self.enabled {
            self.points.as_deref().unwrap_or_default()
        } else {
            &[]
        }
    }

    /// Minimum and maximum values, including held endpoints. The supported
    /// shapes are monotone between points, so interpolation stays in bounds.
    pub fn bounds(&self) -> Option<(f32, f32)> {
        self.enabled.then_some(self.bounds).flatten()
    }

    pub(crate) fn validate_range(&self, min: f32, max: f32) -> Result<(), AudioError> {
        if self
            .bounds()
            .is_some_and(|(low, high)| low < min || high > max)
        {
            Err(invalid("automation value is outside the target range"))
        } else {
            Ok(())
        }
    }

    // Runtime reset must not free a curve on the callback. Retain its bounded
    // storage until the next replacement or graph reclamation.
    pub(crate) fn disable(&mut self) {
        self.enabled = false;
    }

    /// Insert a point or replace the point at the same DSP sample.
    pub fn with_point(&self, point: AutomationPoint) -> Result<Self, AudioError> {
        let mut points = self.points().to_vec();
        match points.binary_search_by_key(&point.dsp_sample, |point| point.dsp_sample) {
            Ok(index) => points[index] = point,
            Err(index) => points.insert(index, point),
        }
        Self::new(&points)
    }

    pub fn without_points(&self, range: RangeInclusive<u64>) -> Result<Self, AudioError> {
        if range.is_empty() {
            return Err(invalid("automation range must be ordered"));
        }
        let points: Vec<_> = self
            .points()
            .iter()
            .copied()
            .filter(|point| !range.contains(&point.dsp_sample))
            .collect();
        Self::new(&points)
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
        let weight = f64::from(left.shape.sample(t as f32));
        Some((f64::from(left.value) * (1.0 - weight) + f64::from(right.value) * weight) as f32)
    }
}

fn invalid(reason: &'static str) -> AudioError {
    AudioError::InvalidParameter {
        name: "automation points",
        reason,
    }
}
