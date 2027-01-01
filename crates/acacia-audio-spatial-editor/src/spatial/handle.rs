//! A gizmo's draggable handles: which field each writes, the declarative
//! `ToolHandle` emitted to the viewport host, and how a dragged world position
//! becomes that field's value.

use acacia_editor_protocol::viewport::{GizmoMarkerShape, ToolHandle, ToolHandleValue};
use acacia_editor_rs::PropertyValue;
use acacia_zone_editor::gizmos::handles::{
    EditedZoneProperty, ZoneHandle2D, ZoneHandle3D, drag_handle_2d, drag_handle_3d,
};
use glam::{Vec2, Vec3};

use super::geometry::{Pose, WorldPose};

const HANDLE_SIZE_PX: f32 = 10.0;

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

/// An angle as the Inspector shows it, to a thousandth of a radian, so that
/// typing what the row says gives what the drag stored.
fn thousandths(angle: f32) -> f32 {
    (angle * 1000.0).round() / 1000.0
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
    /// A cone's full angle in radians around the unit `forward`, in the plane
    /// it shares with the unit `side`.
    Angle {
        origin: Vec3,
        forward: Vec3,
        side: Vec3,
        min: f32,
        max: f32,
    },
    /// A position in `pose`'s space.
    Point { pose: Pose },
    /// Shared 2D zone handle delegated to `acacia-zone-editor`.
    Zone2D(Box<ZoneHandle2D>),
    /// Shared 3D zone handle delegated to `acacia-zone-editor`.
    Zone3D(Box<ZoneHandle3D>),
}

/// One draggable handle of a gizmo.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Handle {
    pub(crate) component: &'static str,
    pub(crate) path: String,
    pub(crate) at: Vec3,
    pub(crate) drag: Drag,
}

impl Handle {
    /// Build a declarative [`ToolHandle`] for this spatial handle.
    pub(crate) fn to_tool_handle(&self, id: u64, pose: WorldPose) -> ToolHandle {
        match &self.drag {
            Drag::Distance { axis, .. } => {
                let label = format!("Adjust {}", self.path);
                match pose {
                    WorldPose::TwoD(_) => ToolHandle::free_move_2d(id, self.at.truncate().to_array())
                        .with_size_px(HANDLE_SIZE_PX)
                        .with_shape(GizmoMarkerShape::Diamond)
                        .with_label(label),
                    WorldPose::ThreeD(_) => {
                        ToolHandle::axis_slider(id, self.at.to_array(), axis.to_array()).with_label(label)
                    }
                }
            }
            Drag::Angle { .. } => {
                let label = format!("Adjust {}", self.path);
                match pose {
                    WorldPose::TwoD(_) => ToolHandle::free_move_2d(id, self.at.truncate().to_array())
                        .with_size_px(HANDLE_SIZE_PX)
                        .with_shape(GizmoMarkerShape::Diamond)
                        .with_label(label),
                    WorldPose::ThreeD(_) => ToolHandle::free_move_3d(id, self.at.to_array())
                        .with_size_px(HANDLE_SIZE_PX)
                        .with_shape(GizmoMarkerShape::Diamond)
                        .with_label(label),
                }
            }
            Drag::Point { .. } => ToolHandle::free_move_3d(id, self.at.to_array())
                .with_size_px(HANDLE_SIZE_PX)
                .with_shape(GizmoMarkerShape::Diamond)
                .with_label("Move Emitter Position"),
            Drag::Zone2D(handle) => handle.to_tool_handle(id),
            Drag::Zone3D(handle) => handle.to_tool_handle(id),
        }
    }

    /// Evaluate the field's value from a declarative handle drag payload.
    pub(crate) fn evaluate(&self, value: ToolHandleValue) -> Option<FieldValue> {
        match (&self.drag, value) {
            (&Drag::Distance { origin, axis, min, max }, ToolHandleValue::Position3D { value }) => {
                let distance = (Vec3::from_array(value) - origin).dot(axis);
                Some(FieldValue::Scalar(bounded(distance, min, max)))
            }
            (&Drag::Distance { origin, axis, min, max }, ToolHandleValue::Position2D { value }) => {
                let distance = (Vec2::from_array(value).extend(0.0) - origin).dot(axis);
                Some(FieldValue::Scalar(bounded(distance, min, max)))
            }
            (
                &Drag::Angle {
                    origin,
                    forward,
                    side,
                    min,
                    max,
                },
                ToolHandleValue::Position3D { value },
            ) => {
                let point = Vec3::from_array(value) - origin;
                let half = point.dot(side).atan2(point.dot(forward)).abs();
                Some(FieldValue::Scalar(bounded(thousandths(half * 2.0), min, max)))
            }
            (
                &Drag::Angle {
                    origin,
                    forward,
                    side,
                    min,
                    max,
                },
                ToolHandleValue::Position2D { value },
            ) => {
                let point = Vec2::from_array(value).extend(0.0) - origin;
                let half = point.dot(side).atan2(point.dot(forward)).abs();
                Some(FieldValue::Scalar(bounded(thousandths(half * 2.0), min, max)))
            }
            (&Drag::Point { pose }, ToolHandleValue::Position3D { value }) => {
                Some(FieldValue::Vector(pose.local(Vec3::from_array(value))))
            }
            (Drag::Zone2D(handle), ToolHandleValue::Position2D { value }) => {
                let result = drag_handle_2d(handle, Vec2::from_array(value))?;
                Some(edited_zone_to_field(result.value))
            }
            (Drag::Zone3D(handle), ToolHandleValue::Position3D { value }) => {
                let result = drag_handle_3d(handle, Vec3::from_array(value))?;
                Some(edited_zone_to_field(result.value))
            }
            _ => None,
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
