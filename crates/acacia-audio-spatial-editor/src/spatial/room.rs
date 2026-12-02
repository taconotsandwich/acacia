//! The gizmos of rooms and portals: their bounds come from the node's
//! co-located enabled `Zone3D` component in the node's world position and rotation.

use acacia_editor_protocol::viewport::ToolShape;
use acacia_zone::{ZoneGeometry3D, ZoneShape3D};
use glam::Vec3;

use super::{
    fields::Fields,
    geometry::{Color, Pose},
    gizmo::Gizmo,
    handle::{Drag, Handle},
};

pub(crate) const ROOM: &str = "acacia.audio.AudioRoom";
pub(crate) const PORTAL: &str = "acacia.audio.AudioPortal";
pub(crate) const ZONE_3D: &str = "acacia.zone.Zone3D";

const SHAPE: &str = "Shape";
const SIZE: &str = "Size";
const RADIUS: &str = "Radius";
const HALF_HEIGHT: &str = "HalfHeight";
const POINTS: &str = "Points";
const OPENNESS: &str = "Openness";

/// Default extents matching `ZoneShape3D::decode_group` when fields are omitted.
const DEFAULT_SIZE: Vec3 = Vec3::ONE;
const DEFAULT_RADIUS: f32 = 0.5;
const DEFAULT_HALF_HEIGHT: f32 = 0.5;
/// The least a radius or half-extent drags to: `ZoneShape3D::validate` requires `> 0`.
const SMALLEST: f32 = 0.01;

const ROOM_COLOR: Color = [0.35, 0.85, 0.55, 1.0];
const OPEN_PORTAL: Color = [0.95, 0.6, 0.95, 1.0];
const CLOSED_PORTAL: Color = [0.4, 0.25, 0.4, 1.0];

pub(crate) fn room(zone: Option<&Fields>, pose: Pose) -> Gizmo {
    zone.map_or_else(Gizmo::default, |zone| bounds(zone, pose, ROOM_COLOR, true))
}

/// A portal's bounds, dimmer the more closed it is. Its rooms are names, with
/// no place in the scene until the rooms are resolved.
pub(crate) fn portal(fields: &Fields, zone: Option<&Fields>, pose: Pose) -> Gizmo {
    let Some(zone) = zone else {
        return Gizmo::default();
    };
    let openness = fields.scalar(OPENNESS).clamp(0.0, 1.0);
    let mut color = CLOSED_PORTAL;
    for (channel, open) in color.iter_mut().zip(OPEN_PORTAL) {
        *channel += (open - *channel) * openness;
    }
    bounds(zone, pose, color, false)
}

/// The `Zone3D` shape as authored on the node.
pub(crate) fn authored_shape(zone: &Fields) -> ZoneShape3D {
    match zone.text(SHAPE) {
        "Box" => {
            let mut size = zone.vector(SIZE);
            if size == Vec3::ZERO {
                size = DEFAULT_SIZE;
            }
            ZoneShape3D::Box { size }
        }
        "Sphere" => {
            let mut radius = zone.scalar(RADIUS);
            if radius == 0.0 {
                radius = DEFAULT_RADIUS;
            }
            ZoneShape3D::Sphere { radius }
        }
        "Capsule" => {
            let mut radius = zone.scalar(RADIUS);
            if radius == 0.0 {
                radius = DEFAULT_RADIUS;
            }
            ZoneShape3D::Capsule {
                radius,
                half_height: zone.scalar(HALF_HEIGHT),
            }
        }
        "Cylinder" => {
            let mut radius = zone.scalar(RADIUS);
            if radius == 0.0 {
                radius = DEFAULT_RADIUS;
            }
            let mut half_height = zone.scalar(HALF_HEIGHT);
            if half_height == 0.0 {
                half_height = DEFAULT_HALF_HEIGHT;
            }
            ZoneShape3D::Cylinder { radius, half_height }
        }
        "ConvexHull" => ZoneShape3D::ConvexHull {
            points: zone.vectors(POINTS),
        },
        _ => ZoneShape3D::Global,
    }
}

fn bounds(zone: &Fields, pose: Pose, color: Color, allow_all_shapes: bool) -> Gizmo {
    let mut gizmo = Gizmo::default();
    let shape = authored_shape(zone);
    let center = pose.position;
    match shape {
        ZoneShape3D::Global => {}
        ZoneShape3D::Box { size } => {
            gizmo.shapes.push(ToolShape::WireBox {
                center: center.to_array(),
                rotation: Some(pose.rotation.to_array()),
                size: size.to_array(),
                color,
                overlay: true,
            });
            for (index, local_axis) in Vec3::AXES.into_iter().enumerate() {
                let axis = pose.direction(local_axis);
                gizmo.handles.push(Handle {
                    component: ZONE_3D,
                    path: SIZE.to_owned(),
                    at: center + axis * (size[index] * 0.5),
                    drag: Drag::Extent {
                        origin: center,
                        axis,
                        index,
                        extents: size,
                        scale: 2.0,
                        min: SMALLEST,
                    },
                });
            }
        }
        ZoneShape3D::Sphere { radius } => {
            gizmo.shapes.push(ToolShape::WireSphere {
                center: center.to_array(),
                rotation: Some(pose.rotation.to_array()),
                radius,
                color,
                overlay: true,
            });
            let axis = pose.direction(Vec3::X);
            gizmo.handles.push(Handle {
                component: ZONE_3D,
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
        ZoneShape3D::Capsule { radius, half_height } if allow_all_shapes => {
            draw_capsule(&mut gizmo, pose, radius, half_height, color);
        }
        ZoneShape3D::Cylinder { radius, half_height } if allow_all_shapes => {
            draw_cylinder(&mut gizmo, pose, radius, half_height, color);
        }
        ZoneShape3D::ConvexHull { .. } if allow_all_shapes => {
            if let Ok(geom) = ZoneGeometry3D::prepare(&shape, center, pose.rotation, Vec3::ONE)
                && let Some(aabb) = geom.bounds()
            {
                let midpoint = (aabb.min + aabb.max) * 0.5;
                let size = aabb.max - aabb.min;
                gizmo.shapes.push(ToolShape::WireBox {
                    center: midpoint.to_array(),
                    rotation: None,
                    size: size.to_array(),
                    color,
                    overlay: true,
                });
            }
        }
        ZoneShape3D::Capsule { .. } | ZoneShape3D::Cylinder { .. } | ZoneShape3D::ConvexHull { .. } => {}
    }
    gizmo
}

fn draw_capsule(gizmo: &mut Gizmo, pose: Pose, radius: f32, half_height: f32, color: Color) {
    let up = pose.direction(Vec3::Y);
    let side = pose.direction(Vec3::X);
    let forward = pose.direction(Vec3::Z);
    for sign in [-1.0_f32, 1.0] {
        gizmo.shapes.push(ToolShape::WireSphere {
            center: (pose.position + up * (sign * half_height)).to_array(),
            rotation: Some(pose.rotation.to_array()),
            radius,
            color,
            overlay: true,
        });
    }
    for dir in [side, -side, forward, -forward] {
        let offset = dir * radius;
        gizmo.shapes.push(ToolShape::Line {
            from: (pose.position + offset - up * half_height).to_array(),
            to: (pose.position + offset + up * half_height).to_array(),
            color,
            overlay: true,
        });
    }
    push_cylindrical_handles(gizmo, pose, radius, half_height, 0.0);
}

fn draw_cylinder(gizmo: &mut Gizmo, pose: Pose, radius: f32, half_height: f32, color: Color) {
    let up = pose.direction(Vec3::Y);
    let side = pose.direction(Vec3::X);
    let forward = pose.direction(Vec3::Z);
    for sign in [-1.0_f32, 1.0] {
        gizmo.shapes.push(ToolShape::WireDisc {
            center: (pose.position + up * (sign * half_height)).to_array(),
            normal: up.to_array(),
            radius,
            color,
            overlay: true,
        });
    }
    for dir in [side, -side, forward, -forward] {
        let offset = dir * radius;
        gizmo.shapes.push(ToolShape::Line {
            from: (pose.position + offset - up * half_height).to_array(),
            to: (pose.position + offset + up * half_height).to_array(),
            color,
            overlay: true,
        });
    }
    push_cylindrical_handles(gizmo, pose, radius, half_height, SMALLEST);
}

fn push_cylindrical_handles(gizmo: &mut Gizmo, pose: Pose, radius: f32, half_height: f32, min_half_height: f32) {
    let side = pose.direction(Vec3::X);
    let up = pose.direction(Vec3::Y);
    gizmo.handles.push(Handle {
        component: ZONE_3D,
        path: RADIUS.to_owned(),
        at: pose.position + side * radius,
        drag: Drag::Distance {
            origin: pose.position,
            axis: side,
            min: SMALLEST,
            max: f32::MAX,
        },
    });
    gizmo.handles.push(Handle {
        component: ZONE_3D,
        path: HALF_HEIGHT.to_owned(),
        at: pose.position + up * half_height,
        drag: Drag::Distance {
            origin: pose.position,
            axis: up,
            min: min_half_height,
            max: f32::MAX,
        },
    });
}
