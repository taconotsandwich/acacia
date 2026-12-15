//! A gizmo's draggable points: which field each writes and how a pointer's
//! ray becomes that field's value.

use acacia_editor_rs::PropertyValue;
use acacia_zone_editor::gizmos::handles::{
    EditedZoneProperty, ZoneHandle2D, ZoneHandle3D, drag_handle_2d, drag_handle_3d,
};
use glam::{Vec2, Vec3};

use super::geometry::{Pose, Ray};

/// How far from a handle a ray still takes it, per unit of distance from the
/// eye.
const PICK_TOLERANCE: f32 = 0.02;

/// A value a drag gives a field.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum FieldValue {
    Scalar(f32),
    Vec2(Vec2),
    Vector(Vec3),
}

impl From<FieldValue> for PropertyValue {
    fn from(value: FieldValue) -> Self {
        match value {
            FieldValue::Scalar(value) => PropertyValue::float(decimal(value)),
            FieldValue::Vec2(value) => PropertyValue::vec2(value),
            FieldValue::Vector(value) => PropertyValue::vec3(value),
        }
    }
}

/// The number `value` prints as, the one a person typing it would write. A
/// plain widening would store a float's rounding error as digits.
fn decimal(value: f32) -> f64 {
    value.to_string().parse().unwrap_or(f64::from(value))
}

/// `value` held to `min..=max`. Authored bounds can cross, so this does not
/// assert that they are ordered; the upper one wins.
fn bounded(value: f32, min: f32, max: f32) -> f32 {
    value.max(min).min(max)
}

/// What dragging a handle does. Each keeps its field inside `min..=max`, so a
/// gesture writes one field and leaves the fields it is bounded by alone.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Drag {
    /// The distance from `origin` along the unit `axis`.
    Distance {
        origin: Vec3,
        axis: Vec3,
        min: f32,
        max: f32,
    },
    /// A cone's full angle in degrees around the unit `forward`, in the plane
    /// it shares with the unit `side`.
    Angle {
        origin: Vec3,
        forward: Vec3,
        side: Vec3,
        min: f32,
        max: f32,
    },
    /// A position in `pose`'s space, moved across the plane through `at` that
    /// faces the pointer.
    Point { at: Vec3, pose: Pose },
    /// Shared 2D zone handle delegated to `acacia-zone-editor`.
    Zone2D(Box<ZoneHandle2D>),
    /// Shared 3D zone handle delegated to `acacia-zone-editor`.
    Zone3D(Box<ZoneHandle3D>),
}

/// One draggable point of a gizmo.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Handle {
    pub(crate) component: &'static str,
    pub(crate) path: String,
    pub(crate) at: Vec3,
    pub(crate) drag: Drag,
}

impl Handle {
    /// The field's value with the pointer on `ray`. `None` when the ray gives
    /// no answer, as one running along the handle's axis does.
    pub(crate) fn value(&self, ray: Ray) -> Option<FieldValue> {
        match &self.drag {
            &Drag::Distance { origin, axis, min, max } => {
                let distance = ray.nearest_on_line(origin, axis)?;
                Some(FieldValue::Scalar(bounded(distance, min, max)))
            }
            &Drag::Angle {
                origin,
                forward,
                side,
                min,
                max,
            } => {
                let point = ray.on_plane(origin, forward.cross(side))? - origin;
                let half = point.dot(side).atan2(point.dot(forward)).abs();
                Some(FieldValue::Scalar(bounded(half.to_degrees() * 2.0, min, max)))
            }
            &Drag::Point { at, pose } => {
                let point = ray.on_plane(at, ray.direction())?;
                Some(FieldValue::Vector(pose.local(point)))
            }
            Drag::Zone2D(handle) => {
                let point = ray
                    .on_plane(Vec3::ZERO, Vec3::Z)
                    .or_else(|| ray.on_plane(Vec3::ZERO, Vec3::NEG_Z))
                    .map(Vec3::truncate)
                    .unwrap_or_else(|| ray.origin().truncate());
                let result = drag_handle_2d(handle, point)?;
                Some(edited_zone_to_field(result.value))
            }
            Drag::Zone3D(handle) => {
                let zone_ray = acacia_zone_editor::gizmos::handles::picking_ray(
                    ray.origin().to_array(),
                    ray.direction().to_array(),
                )?;
                let result = drag_handle_3d(handle, &zone_ray)?;
                Some(edited_zone_to_field(result.value))
            }
        }
    }
}

fn edited_zone_to_field(value: EditedZoneProperty) -> FieldValue {
    match value {
        EditedZoneProperty::Float(scalar) => FieldValue::Scalar(scalar),
        EditedZoneProperty::Vec2(v) => FieldValue::Vec2(Vec2::from_array(v)),
        EditedZoneProperty::Vec3(v) => FieldValue::Vector(Vec3::from_array(v)),
    }
}

/// The handle `ray` takes: the nearest within reach.
pub(crate) fn pick(handles: &[Handle], ray: Ray) -> Option<&Handle> {
    handles
        .iter()
        .map(|handle| (handle, ray.distance_to(handle.at)))
        .filter(|(handle, distance)| *distance <= ray.origin().distance(handle.at) * PICK_TOLERANCE)
        .min_by(|(_, a), (_, b)| a.total_cmp(b))
        .map(|(handle, _)| handle)
}
