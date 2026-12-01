//! The gizmos of rooms and portals: the bounds the runtime places them by, in
//! the node's position and rotation, as `world_bounds` moves them.

use acacia_audio::ReverbZoneBounds;
use acacia_editor_protocol::viewport::ToolShape;
use glam::Vec3;

use super::{
    fields::Fields,
    geometry::{Color, Pose},
    gizmo::Gizmo,
    handle::{Drag, Handle},
};

pub(crate) const ROOM: &str = "acacia.audio.AudioRoom";
pub(crate) const PORTAL: &str = "acacia.audio.AudioPortal";

const SHAPE: &str = "BoundsShape";
const CENTER: &str = "BoundsCenter";
const RADIUS: &str = "BoundsRadius";
const HALF_EXTENTS: &str = "BoundsHalfExtents";
const ROTATION: &str = "BoundsRotation";
const OPENNESS: &str = "Openness";

/// What the runtime reads for a sphere or box with no size authored, which
/// the Inspector's routes give as zero.
const DEFAULT_RADIUS: f32 = 10.0;
const DEFAULT_HALF_EXTENT: f32 = 5.0;
/// The least a size drags to: the runtime refuses bounds with none.
const SMALLEST: f32 = 0.01;

const ROOM_COLOR: Color = [0.35, 0.85, 0.55, 1.0];
const OPEN_PORTAL: Color = [0.95, 0.6, 0.95, 1.0];
const CLOSED_PORTAL: Color = [0.4, 0.25, 0.4, 1.0];

pub(crate) fn room(fields: &Fields, pose: Pose) -> Gizmo {
    bounds(ROOM, fields, pose, ROOM_COLOR)
}

/// A portal's bounds, dimmer the more closed it is. Its rooms are names, with
/// no place in the scene until the rooms are resolved.
pub(crate) fn portal(fields: &Fields, pose: Pose) -> Gizmo {
    let openness = fields.scalar(OPENNESS).clamp(0.0, 1.0);
    let mut color = CLOSED_PORTAL;
    for (channel, open) in color.iter_mut().zip(OPEN_PORTAL) {
        *channel += (open - *channel) * openness;
    }
    bounds(PORTAL, fields, pose, color)
}

/// The bounds as authored, before the node places them, as the runtime reads
/// them.
pub(crate) fn authored_bounds(fields: &Fields) -> ReverbZoneBounds {
    let center = fields.vector(CENTER);
    if fields.text(SHAPE) == "Box" {
        let mut half_extents = fields.vector(HALF_EXTENTS);
        if half_extents == Vec3::ZERO {
            half_extents = Vec3::splat(DEFAULT_HALF_EXTENT);
        }
        let rotation = fields.quaternion(ROTATION);
        return ReverbZoneBounds::Box {
            center,
            half_extents,
            rotation,
        };
    }
    let mut radius = fields.scalar(RADIUS);
    if radius == 0.0 {
        radius = DEFAULT_RADIUS;
    }
    ReverbZoneBounds::Sphere { center, radius }
}

fn bounds(component: &'static str, fields: &Fields, pose: Pose, color: Color) -> Gizmo {
    let center = pose.point(fields.vector(CENTER));
    let mut gizmo = Gizmo::default();
    gizmo.handles.push(Handle {
        component,
        path: CENTER.to_owned(),
        at: center,
        drag: Drag::Point { at: center, pose },
    });
    match authored_bounds(fields) {
        ReverbZoneBounds::Box {
            half_extents, rotation, ..
        } => {
            let rotation = pose.rotation * rotation;
            gizmo.shapes.push(ToolShape::WireBox {
                center: center.to_array(),
                rotation: Some(rotation.to_array()),
                size: (half_extents * 2.0).to_array(),
                color,
                overlay: true,
            });
            for (index, axis) in Vec3::AXES.into_iter().enumerate() {
                let axis = rotation * axis;
                gizmo.handles.push(Handle {
                    component,
                    path: HALF_EXTENTS.to_owned(),
                    at: center + axis * half_extents[index],
                    drag: Drag::Extent {
                        origin: center,
                        axis,
                        index,
                        half_extents,
                        min: SMALLEST,
                    },
                });
            }
        }
        ReverbZoneBounds::Sphere { radius, .. } => {
            gizmo.shapes.push(ToolShape::WireSphere {
                center: center.to_array(),
                rotation: Some(pose.rotation.to_array()),
                radius,
                color,
                overlay: true,
            });
            let axis = pose.direction(Vec3::X);
            gizmo.handles.push(Handle {
                component,
                path: RADIUS.to_owned(),
                at: center + axis * radius,
                drag: Drag::Distance {
                    origin: center,
                    axis,
                    min: SMALLEST,
                    max: f32::MAX,
                },
            });
        }
    }
    gizmo
}
