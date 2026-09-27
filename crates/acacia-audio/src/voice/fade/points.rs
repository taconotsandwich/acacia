use std::{ops::RangeInclusive, sync::Arc};

use crate::{AudioError, FadeShape};

/// A gain multiplier on the engine's DSP clock. `shape` describes the
/// transition from this point to the following point.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FadePoint {
    pub dsp_sample: u64,
    pub volume: f32,
    pub shape: FadeShape,
}

/// An immutable, sample-accurate gain curve. Endpoint values are held outside
/// the curve; an empty curve has unity gain. Voice/bus pauses do not move its
/// points, whereas pausing the DSP clock freezes it. The curve multiplies the
/// ordinary volume, fades, and snapshots instead of changing their values.
#[derive(Debug, Clone, Default)]
pub struct FadeCurve {
    points: Option<Arc<[FadePoint]>>,
    enabled: bool,
}

impl FadeCurve {
    pub const MAX_POINTS: usize = 4096;

    pub fn new(points: &[FadePoint]) -> Result<Self, AudioError> {
        if points.len() > Self::MAX_POINTS {
            return Err(invalid("too many fade points"));
        }
        for point in points {
            if !point.volume.is_finite() || point.volume < 0.0 {
                return Err(invalid("fade volume must be finite and non-negative"));
            }
        }
        if points
            .windows(2)
            .any(|pair| pair[0].dsp_sample >= pair[1].dsp_sample)
        {
            return Err(invalid("fade points must have strictly increasing samples"));
        }
        Ok(Self {
            points: (!points.is_empty()).then(|| Arc::from(points)),
            enabled: true,
        })
    }

    pub fn points(&self) -> &[FadePoint] {
        if self.enabled {
            self.points.as_deref().unwrap_or_default()
        } else {
            &[]
        }
    }

    // Runtime reset must not free a curve on the callback. Retain its bounded
    // storage until the next replacement or graph reclamation.
    pub(crate) fn disable(&mut self) {
        self.enabled = false;
    }

    /// Insert a point or replace the point at the same DSP sample.
    pub fn with_point(&self, point: FadePoint) -> Result<Self, AudioError> {
        let mut points = self.points().to_vec();
        match points.binary_search_by_key(&point.dsp_sample, |point| point.dsp_sample) {
            Ok(index) => points[index] = point,
            Err(index) => points.insert(index, point),
        }
        Self::new(&points)
    }

    pub fn without_points(&self, range: RangeInclusive<u64>) -> Result<Self, AudioError> {
        if range.is_empty() {
            return Err(invalid("fade range must be ordered"));
        }
        let points: Vec<_> = self
            .points()
            .iter()
            .copied()
            .filter(|point| !range.contains(&point.dsp_sample))
            .collect();
        Self::new(&points)
    }

    pub fn gain_at(&self, sample: u64) -> f32 {
        let points = self.points();
        let Some(first) = points.first() else {
            return 1.0;
        };
        let right = points.partition_point(|point| point.dsp_sample <= sample);
        if right == 0 {
            return first.volume;
        }
        let left = points[right - 1];
        let Some(right) = points.get(right) else {
            return left.volume;
        };
        let t = (sample - left.dsp_sample) as f64 / (right.dsp_sample - left.dsp_sample) as f64;
        let weight = f64::from(left.shape.sample(t as f32));
        (f64::from(left.volume) * (1.0 - weight) + f64::from(right.volume) * weight) as f32
    }
}

fn invalid(reason: &'static str) -> AudioError {
    AudioError::InvalidParameter {
        name: "fade points",
        reason,
    }
}
