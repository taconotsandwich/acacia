//! [`CurveDomain`] for 2D skeletal animation per-channel cubic Bezier curves
//! (`[cx1, cy1, cx2, cy2]`, `Linear`, and `Stepped`), sharing [`evaluate_bezier_2d`]
//! and [`validate_bezier_handles_2d`] directly with `acacia-animation2d`.

use acacia_animation2d::tracks::{evaluate_bezier_2d, validate_bezier_handles_2d};
use acacia_editor_rs::{CurveAxis, CurveDomain, CurvePoint};

/// Outgoing interpolation mode for one 2D scalar curve span `(t0, y0) -> (t1, y1)`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Bezier2DSpanMode {
    #[default]
    Linear,
    Stepped,
    /// Outgoing and incoming control points `[cx1, cy1, cx2, cy2]` in domain units
    /// (`t0 <= cx1 <= t1` and `t0 <= cx2 <= t1`).
    Bezier([f32; 4]),
}

/// [`CurveDomain`] driving [`acacia_editor_rs::CurveEditor`] for one scalar
/// channel of an `AnimationClip2D` timeline.
#[derive(Clone, Debug, PartialEq)]
pub struct Bezier2DCurveDomain {
    time_axis: CurveAxis,
    value_axis: CurveAxis,
    interpolations: Vec<Bezier2DSpanMode>,
}

impl Bezier2DCurveDomain {
    pub fn new(duration: f64, value_range: [f64; 2], value_unit: impl Into<String>) -> Self {
        let max_t = if duration.is_finite() && duration > 0.0 {
            duration
        } else {
            1.0
        };
        let [low, high] = if value_range[0].is_finite() && value_range[1].is_finite() && value_range[0] < value_range[1]
        {
            value_range
        } else {
            [-1.0, 1.0]
        };
        Self {
            time_axis: CurveAxis::new([0.0, max_t], "s"),
            value_axis: CurveAxis::new([low, high], value_unit),
            interpolations: vec![Bezier2DSpanMode::Linear, Bezier2DSpanMode::Stepped],
        }
    }

    pub fn with_time_range(mut self, min_t: f64, max_t: f64) -> Self {
        if min_t.is_finite() && max_t.is_finite() && min_t < max_t {
            self.time_axis = CurveAxis::new([min_t, max_t], "s");
        }
        self
    }

    /// Registers `modes` so [`CurveEditor`] accepts every active cubic Bezier
    /// span `[cx1, cy1, cx2, cy2]` alongside `Linear` and `Stepped`.
    pub fn with_span_modes(mut self, modes: impl IntoIterator<Item = Bezier2DSpanMode>) -> Self {
        for mode in modes {
            self.register_span_mode(mode);
        }
        self
    }

    pub fn register_span_mode(&mut self, mode: Bezier2DSpanMode) {
        if !self.interpolations.contains(&mode) {
            self.interpolations.push(mode);
        }
    }

    /// Clamps `[cx1, cy1, cx2, cy2]` so `cx1` and `cx2` lie monotonically within
    /// `[t0, t1]` and `cy1`, `cy2` lie within `value_axis.range`.
    pub fn clamp_bezier_handles(&self, t0: f64, t1: f64, handles: [f32; 4]) -> Result<[f32; 4], &'static str> {
        if !t0.is_finite() || !t1.is_finite() || t0 > t1 || handles.iter().any(|v| !v.is_finite()) {
            return Err("Bezier handle coordinates and key times must be finite with t0 <= t1");
        }
        let lo_t = t0 as f32;
        let hi_t = t1 as f32;
        let lo_y = self.value_axis.range[0] as f32;
        let hi_y = self.value_axis.range[1] as f32;
        let clamped = [
            handles[0].clamp(lo_t, hi_t),
            handles[1].clamp(lo_y, hi_y),
            handles[2].clamp(lo_t, hi_t),
            handles[3].clamp(lo_y, hi_y),
        ];
        validate_bezier_handles_2d(lo_t, hi_t, clamped)?;
        Ok(clamped)
    }
}

impl CurveDomain for Bezier2DCurveDomain {
    type Interpolation = Bezier2DSpanMode;

    fn x_axis(&self) -> CurveAxis {
        self.time_axis.clone()
    }

    fn y_axis(&self) -> CurveAxis {
        self.value_axis.clone()
    }

    fn interpolations(&self) -> &[Self::Interpolation] {
        &self.interpolations
    }

    fn min_points(&self) -> usize {
        1
    }

    fn sample(&self, points: &[CurvePoint<Self::Interpolation>], x: f64) -> f64 {
        if points.is_empty() {
            return 0.0;
        }
        if points.len() == 1 || x <= points[0].x {
            return points[0].y;
        }
        let last = points[points.len() - 1];
        if x >= last.x {
            return last.y;
        }
        let seg = points
            .partition_point(|pt| pt.x <= x)
            .saturating_sub(1)
            .min(points.len() - 2);
        let p0 = points[seg];
        let p1 = points[seg + 1];
        let span = p1.x - p0.x;
        if span <= 1e-9 {
            return p1.y;
        }
        match p0.interpolation {
            Bezier2DSpanMode::Stepped => p0.y,
            Bezier2DSpanMode::Linear => {
                let alpha = ((x - p0.x) / span).clamp(0.0, 1.0);
                p0.y + (p1.y - p0.y) * alpha
            }
            Bezier2DSpanMode::Bezier(handles) => {
                let t0 = p0.x as f32;
                let t1 = p1.x as f32;
                let clamped = [
                    handles[0].clamp(t0, t1),
                    handles[1],
                    handles[2].clamp(t0, t1),
                    handles[3],
                ];
                f64::from(evaluate_bezier_2d(t0, p0.y as f32, clamped, t1, p1.y as f32, x as f32))
            }
        }
    }
}
