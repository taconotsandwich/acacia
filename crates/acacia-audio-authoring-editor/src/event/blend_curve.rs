//! One layer's crossfade on the curve control: the parameter across, the level
//! up. The points are the crossfade's own values, so a drag writes what the
//! runtime reads, and the line is the gain it plays.

use std::fmt;

use acacia_audio::AudioEvent;
use acacia_audio_effects::CurveShape;
use acacia_audio_event_model::layer_crossfade::LayerCrossfade;
use acacia_editor_rs::{CurveAxis, CurveDomain, CurvePoint};

use crate::curve::{CURVE_SHAPES, PanelCurve, PanelCurveDomain, parameter_axis};

/// A crossfade has four corners at most, which is every handle it needs.
const CAPACITY: usize = 4;
pub(super) type BlendCurve = PanelCurve<BlendDomain>;

/// What a crossfade means on the control's axes. A crossfade has one shape, so
/// the control's one interpolation stands for the whole curve.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct BlendDomain {
    x: CurveAxis,
}

impl BlendDomain {
    /// The axes of `crossfade`, wide enough for what it holds.
    pub(super) fn of(event: &AudioEvent, crossfade: &LayerCrossfade) -> Self {
        let mut x = parameter_axis(event, &crossfade.parameter);
        x.range = [
            x.range[0].min(f64::from(crossfade.start)),
            x.range[1].max(f64::from(crossfade.end)),
        ];
        Self { x }
    }
}

impl PanelCurveDomain for BlendDomain {
    const ID: &'static str = "blend";
    const SIZE: [f32; 2] = [400.0, 160.0];
    const CAPACITY: usize = CAPACITY;
}

impl CurveDomain for BlendDomain {
    type Interpolation = CurveShape;

    fn x_axis(&self) -> CurveAxis {
        self.x.clone()
    }

    /// A corner is either silent or at full level; the shape does the rest.
    fn y_axis(&self) -> CurveAxis {
        CurveAxis::new([0.0, 1.0], "").with_snap(1.0)
    }

    fn interpolations(&self) -> &[CurveShape] {
        &CURVE_SHAPES
    }

    fn sample(&self, points: &[CurvePoint<CurveShape>], x: f64) -> f64 {
        crossfade_of("", points).map_or(0.0, |crossfade| f64::from(gain(&crossfade, x as f32)))
    }

    fn set_interpolation(&self, points: &mut [CurvePoint<CurveShape>], _selected: usize, interpolation: CurveShape) {
        for point in points {
            point.interpolation = interpolation;
        }
    }
}

/// The layer's gain at `value`, as the runtime's private `LayerCrossfade::gain`
/// plays it, over the same public shape. A test holds the two together.
pub(super) fn gain(crossfade: &LayerCrossfade, value: f32) -> f32 {
    if !(crossfade.start..=crossfade.end).contains(&value) {
        return 0.0;
    }
    let rise = if crossfade.fade_in > 0.0 {
        (value - crossfade.start) / crossfade.fade_in
    } else {
        1.0
    };
    let fall = if crossfade.fade_out > 0.0 {
        (crossfade.end - value) / crossfade.fade_out
    } else {
        1.0
    };
    crossfade.shape.sample(f64::from(rise.min(fall))) as f32
}

/// The corners of `crossfade`. A fade of zero has no corner of its own, nor has
/// a top with no length, so what shows is only what the crossfade holds.
pub(super) fn points_of(crossfade: &LayerCrossfade) -> Vec<CurvePoint<CurveShape>> {
    let start = f64::from(crossfade.start);
    let end = f64::from(crossfade.end);
    let rise = start + f64::from(crossfade.fade_in);
    let fall = end - f64::from(crossfade.fade_out);
    let corner = |x, y| CurvePoint::new(x, y, crossfade.shape);
    let mut points = Vec::with_capacity(CAPACITY);
    if crossfade.fade_in > 0.0 {
        points.push(corner(start, 0.0));
    }
    points.push(corner(rise, 1.0));
    if fall > rise {
        points.push(corner(fall, 1.0));
    }
    if crossfade.fade_out > 0.0 {
        points.push(corner(end, 0.0));
    }
    points
}

/// Failure when editing or deriving a layer crossfade on the blend panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum BlendError {
    NotLayered,
    MissingLayer,
    MissingParameter,
    MissingCrossfade,
    NoPeakPoint,
}

impl fmt::Display for BlendError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotLayered => write!(f, "Only a layered instrument blends."),
            Self::MissingLayer => write!(f, "This instrument has no such layer."),
            Self::MissingParameter => write!(f, "Name the parameter this layer fades over."),
            Self::MissingCrossfade => write!(f, "This layer has no crossfade."),
            Self::NoPeakPoint => write!(
                f,
                "A layer with no point at full level never sounds; keep one at the top."
            ),
        }
    }
}

impl std::error::Error for BlendError {}

/// The crossfade `points` draw, in the runtime's values. The range is where the
/// points begin and end, and the fades run to the first and last at full level.
pub(super) fn crossfade_of(parameter: &str, points: &[CurvePoint<CurveShape>]) -> Result<LayerCrossfade, BlendError> {
    let at_top = |point: &&CurvePoint<CurveShape>| point.y >= 0.5;
    let (Some(first), Some(last)) = (points.first(), points.last()) else {
        return Err(BlendError::NoPeakPoint);
    };
    let (Some(rise), Some(fall)) = (points.iter().find(at_top), points.iter().rev().find(at_top)) else {
        return Err(BlendError::NoPeakPoint);
    };
    let start = first.x as f32;
    let end = last.x as f32;
    let room = f64::from(end) - f64::from(start);
    let fade_in = (rise.x - f64::from(start)) as f32;
    let mut fade_out = (f64::from(end) - fall.x) as f32;
    // Rounding to the runtime's precision must not carry the fades past the range.
    if f64::from(fade_in) + f64::from(fade_out) > room {
        fade_out = ((room - f64::from(fade_in)) * (1.0 - f64::from(f32::EPSILON))).max(0.0) as f32;
    }
    Ok(LayerCrossfade {
        parameter: parameter.to_owned(),
        start,
        end,
        fade_in,
        fade_out,
        shape: first.interpolation,
    })
}

/// What the control shows for `crossfade`.
pub(super) fn crossfade_curve(
    event: &AudioEvent,
    crossfade: &LayerCrossfade,
) -> (BlendDomain, Vec<CurvePoint<CurveShape>>) {
    (BlendDomain::of(event, crossfade), points_of(crossfade))
}
