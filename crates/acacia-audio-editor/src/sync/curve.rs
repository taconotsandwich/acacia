//! An automation on the curve control: what each axis of a parameter and a
//! target means.

use acacia_audio::{AudioEventDefinition, Automation, AutomationTarget};
use acacia_audio_effects::CurveShape;
use acacia_editor_rs::{CurveAxis, CurveDomain, CurvePoint};

use crate::document::{CURVE_SHAPES, PanelCurve, PanelCurveDomain, parameter_axis, smooth_axis};

pub(super) type AutomationCurve = PanelCurve<AutomationDomain>;

/// What a parameter and a target mean on the control's axes. An automation has
/// one shape, so the control's one interpolation stands for the whole curve.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct AutomationDomain {
    x: CurveAxis,
    y: CurveAxis,
}

impl AutomationDomain {
    /// The axes of `automation`, wide enough for every point it holds.
    pub(super) fn of(event: &AudioEventDefinition, automation: &Automation) -> Self {
        let points = automation.points();
        Self {
            x: cover(
                parameter_axis(event, &automation.parameter),
                points.iter().map(|(x, _)| f64::from(*x)),
            ),
            y: cover(
                y_axis(&automation.target),
                points.iter().map(|(_, y)| f64::from(*y)),
            ),
        }
    }
}

impl PanelCurveDomain for AutomationDomain {
    const ID: &'static str = "sync-curve";
    const SIZE: [f32; 2] = [400.0, 200.0];
    /// The points the document.s handle pool can show.
    const CAPACITY: usize = 12;
}

impl CurveDomain for AutomationDomain {
    type Interpolation = CurveShape;

    fn x_axis(&self) -> CurveAxis {
        self.x.clone()
    }

    fn y_axis(&self) -> CurveAxis {
        self.y.clone()
    }

    fn interpolations(&self) -> &[CurveShape] {
        &CURVE_SHAPES
    }

    /// The runtime's own evaluation, so the line shows what plays.
    fn sample(&self, points: &[CurvePoint<CurveShape>], x: f64) -> f64 {
        let pairs = points.iter().map(|p| (p.x as f32, p.y as f32)).collect();
        match Automation::new("", AutomationTarget::Volume, pairs) {
            Ok(mut curve) => {
                curve.shape = points[0].interpolation;
                f64::from(curve.evaluate(x as f32))
            }
            Err(_) => points.first().map_or(0.0, |point| point.y),
        }
    }

    fn min_points(&self) -> usize {
        1
    }

    fn set_interpolation(
        &self,
        points: &mut [CurvePoint<CurveShape>],
        _selected: usize,
        interpolation: CurveShape,
    ) {
        for point in points {
            point.interpolation = interpolation;
        }
    }
}

/// What a value on `target` can be. Effect parameters depend on what stands in
/// the slot, which the bus decides, so they show as a unit range until a point
/// lies further.
pub(super) fn y_axis(target: &AutomationTarget) -> CurveAxis {
    match target {
        AutomationTarget::Volume | AutomationTarget::LayerVolume { .. } => {
            smooth_axis(0.0, 2.0, "x")
        }
        AutomationTarget::PlaybackRate | AutomationTarget::LayerPlaybackRate { .. } => {
            CurveAxis::new([1.0 / 16.0, 4.0], "x").with_snap(1.0 / 16.0)
        }
        AutomationTarget::Transposition => CurveAxis::new([-24.0, 24.0], "st").with_snap(0.5),
        _ => smooth_axis(0.0, 1.0, ""),
    }
}

fn cover(mut axis: CurveAxis, values: impl Iterator<Item = f64>) -> CurveAxis {
    for value in values {
        axis.range = [axis.range[0].min(value), axis.range[1].max(value)];
    }
    axis
}

/// The control's points for `automation`.
pub(super) fn control_points(automation: &Automation) -> Vec<CurvePoint<CurveShape>> {
    automation
        .points()
        .iter()
        .map(|(x, y)| CurvePoint::new(f64::from(*x), f64::from(*y), automation.shape))
        .collect()
}

/// What the control shows for `automation`.
pub(super) fn automation_curve(
    event: &AudioEventDefinition,
    automation: &Automation,
) -> (AutomationDomain, Vec<CurvePoint<CurveShape>>) {
    (
        AutomationDomain::of(event, automation),
        control_points(automation),
    )
}
