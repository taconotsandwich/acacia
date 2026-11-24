//! The event's markers on the curve control, in one lane across the clip's
//! seconds. A drag previews on the control and reaches the document once, when
//! it ends; Escape takes it back and nothing is written.

use acacia_audio::{AudioEventDefinition, Marker};
use acacia_audio_effects::CurveShape;
use acacia_editor_rs::{CurveAxis, CurveDomain, CurvePoint};

use crate::document::{PanelCurve, PanelCurveDomain};

/// The markers the document's handle pool can show.
const CAPACITY: usize = 16;
/// How far apart a drag can land two markers: a millisecond is 48 samples.
const SNAP_SECONDS: f64 = 0.001;
/// How much room the lane leaves after the last marker.
const HEADROOM: f64 = 1.25;

pub(super) type MarkerStrip = PanelCurve<MarkerDomain>;

/// How far the lane runs. The editor does not know how long a clip plays, so it
/// runs past the last marker, far enough to drag it on.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct MarkerDomain {
    end: f64,
}

impl PanelCurveDomain for MarkerDomain {
    const ID: &'static str = "markers";
    const SIZE: [f32; 2] = [400.0, 48.0];
    const CAPACITY: usize = CAPACITY;
}

impl CurveDomain for MarkerDomain {
    type Interpolation = CurveShape;

    fn x_axis(&self) -> CurveAxis {
        CurveAxis::new([0.0, self.end], "s").with_snap(SNAP_SECONDS)
    }

    /// One lane: a grid no drag can reach the next line of holds a marker on its
    /// middle, however far a hand wanders.
    fn y_axis(&self) -> CurveAxis {
        CurveAxis::new([-1.0, 1.0], "").with_snap(f64::MAX)
    }

    fn interpolations(&self) -> &[CurveShape] {
        &[CurveShape::Constant]
    }

    fn sample(&self, _points: &[CurvePoint<CurveShape>], _x: f64) -> f64 {
        0.0
    }

    /// The last marker leaves through its row, because a curve holds a point.
    fn min_points(&self) -> usize {
        1
    }

    fn set_interpolation(
        &self,
        _points: &mut [CurvePoint<CurveShape>],
        _selected: usize,
        _interpolation: CurveShape,
    ) {
    }
}

/// The document's markers by position, the order the control holds them in. The
/// document may hold them in any order, and a marker's index is its identity.
fn by_position(markers: &[Marker]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..markers.len()).collect();
    order.sort_by(|a, b| {
        markers[*a]
            .position_seconds
            .total_cmp(&markers[*b].position_seconds)
    });
    order
}

/// The event's markers as the control takes them, when it has any. Two markers
/// at one place are not a curve, and the control says so.
pub(super) fn marker_curve(
    event: &AudioEventDefinition,
) -> Option<(MarkerDomain, Vec<CurvePoint<CurveShape>>)> {
    let markers = &event.timeline.markers;
    let order = by_position(markers);
    let last = f64::from(markers[*order.last()?].position_seconds);
    let points = order
        .iter()
        .map(|index| {
            let position = f64::from(markers[*index].position_seconds);
            CurvePoint::new(position, 0.0, CurveShape::Constant)
        })
        .collect();
    let end = (last * HEADROOM).ceil().max(1.0);
    Some((MarkerDomain { end }, points))
}

/// A name no marker of `markers` has.
fn fresh_name(markers: &[Marker]) -> String {
    (markers.len() + 1..)
        .map(|number| format!("marker-{number}"))
        .find(|name| !markers.iter().any(|marker| marker.name == *name))
        .unwrap_or_default()
}

/// Write what a finished gesture did to the markers. A move leaves every other
/// marker's position and every marker's name and index as they were, a new
/// marker goes last so no index moves, and only a delete closes a gap.
pub(super) fn write_points(
    event: &mut AudioEventDefinition,
    previous: &[CurvePoint<CurveShape>],
    points: &[CurvePoint<CurveShape>],
) -> Result<(), String> {
    let markers = &mut event.timeline.markers;
    if previous.len() != markers.len() {
        return Err("The markers changed during the gesture.".to_owned());
    }
    let order = by_position(markers);
    let differs = previous
        .iter()
        .zip(points)
        .position(|(before, after)| before.x != after.x);
    if points.len() == previous.len() {
        if let Some(moved) = differs {
            markers[order[moved]].position_seconds = points[moved].x as f32;
        }
    } else if points.len() > previous.len() {
        let inserted = points[differs.unwrap_or(previous.len())];
        markers.push(Marker {
            name: fresh_name(markers),
            position_seconds: inserted.x as f32,
        });
    } else {
        markers.remove(order[differs.unwrap_or(points.len())]);
    }
    Ok(())
}
