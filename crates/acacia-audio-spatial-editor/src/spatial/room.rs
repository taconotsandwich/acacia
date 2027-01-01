//! The gizmos of rooms and portals: their bounds reuse `acacia-zone-editor`'s
//! shared 2D and 3D shape wireframes and handle draggers from the node's
//! co-located enabled `Zone2D` or `Zone3D` component in world space (with scale).

use acacia_core::engine::ToScript;
use acacia_editor_protocol::viewport::ToolShape;
use acacia_zone::{ZoneShape2D, ZoneShape3D};
use acacia_zone_editor::gizmos::{
    geometry::{GizmoPrimitive, build_zone_2d_gizmos, build_zone_3d_gizmos},
    handles::{ZoneHandleKind, build_handles_2d, build_handles_3d},
};
use glam::{Vec2, Vec3};

use super::{
    fields::Fields,
    geometry::{Color, Pose, Pose2D, WorldPose},
    gizmo::Gizmo,
    handle::{Drag, Handle},
};

pub(crate) const ROOM: &str = "acacia.audio.AudioRoom";
pub(crate) const PORTAL: &str = "acacia.audio.AudioPortal";
pub(crate) const ZONE_2D: &str = "acacia.zone.Zone2D";
pub(crate) const ZONE_3D: &str = "acacia.zone.Zone3D";

const SHAPE: &str = "Shape";
const SIZE: &str = "Size";
const RADIUS: &str = "Radius";
const HALF_HEIGHT: &str = "HalfHeight";
const POINTS: &str = "Points";
const OPENNESS: &str = "Openness";

const DEFAULT_SIZE_2D: Vec2 = Vec2::ONE;
const DEFAULT_SIZE_3D: Vec3 = Vec3::ONE;
const DEFAULT_RADIUS: f32 = 0.5;
const DEFAULT_HALF_HEIGHT: f32 = 0.5;

const ROOM_COLOR: Color = [0.35, 0.85, 0.55, 1.0];
const OPEN_PORTAL: Color = [0.95, 0.6, 0.95, 1.0];
const CLOSED_PORTAL: Color = [0.4, 0.25, 0.4, 1.0];
const INVALID_PORTAL: Color = [0.95, 0.25, 0.25, 0.95];

/// Co-located zone fields resolved for an `AudioRoom` or `AudioPortal` node.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ZoneAttachment<'a> {
    pub(crate) zone_2d: Option<(&'a Fields, bool)>,
    pub(crate) zone_3d: Option<(&'a Fields, bool)>,
}

impl<'a> ZoneAttachment<'a> {
    pub(crate) fn from_attached(attached: &'a [super::scene::Attached]) -> Self {
        let find = |id: &str| {
            attached
                .iter()
                .find(|entry| entry.component == id)
                .map(|entry| (&entry.fields, entry.enabled))
        };
        Self {
            zone_2d: find(ZONE_2D),
            zone_3d: find(ZONE_3D),
        }
    }

    pub(crate) fn has_conflict(self) -> bool {
        matches!((self.zone_2d, self.zone_3d), (Some((_, true)), Some((_, true))))
    }
}

#[cfg(test)]
pub(crate) fn room(zone: Option<&Fields>, pose: Pose) -> Gizmo {
    room_for(
        ZoneAttachment {
            zone_2d: None,
            zone_3d: zone.map(|fields| (fields, true)),
        },
        WorldPose::ThreeD(pose),
    )
}

pub(crate) fn room_for(zones: ZoneAttachment<'_>, pose: WorldPose) -> Gizmo {
    bounds_for(zones, pose, ROOM_COLOR, false)
}

/// A portal's bounds, dimmer the more closed it is.
#[cfg(test)]
pub(crate) fn portal(fields: &Fields, zone: Option<&Fields>, pose: Pose) -> Gizmo {
    portal_for(
        fields,
        ZoneAttachment {
            zone_2d: None,
            zone_3d: zone.map(|entry| (entry, true)),
        },
        WorldPose::ThreeD(pose),
    )
}

pub(crate) fn portal_for(fields: &Fields, zones: ZoneAttachment<'_>, pose: WorldPose) -> Gizmo {
    let openness = fields.scalar(OPENNESS).clamp(0.0, 1.0);
    let mut color = CLOSED_PORTAL;
    for (channel, open) in color.iter_mut().zip(OPEN_PORTAL) {
        *channel += (open - *channel) * openness;
    }
    bounds_for(zones, pose, color, true)
}

/// The `Zone2D` shape as authored on the node.
pub(crate) fn authored_shape_2d(zone: &Fields) -> ZoneShape2D {
    match zone.text(SHAPE) {
        "Rect" => {
            let mut size = zone.vec2(SIZE);
            if size == Vec2::ZERO {
                size = DEFAULT_SIZE_2D;
            }
            ZoneShape2D::Rect { size: size.to_script() }
        }
        "Circle" => {
            let mut radius = zone.scalar(RADIUS);
            if radius == 0.0 {
                radius = DEFAULT_RADIUS;
            }
            ZoneShape2D::Circle { radius }
        }
        "Capsule" => {
            let mut radius = zone.scalar(RADIUS);
            if radius == 0.0 {
                radius = DEFAULT_RADIUS;
            }
            ZoneShape2D::Capsule {
                radius,
                half_height: zone.scalar(HALF_HEIGHT),
            }
        }
        "Polygon" => ZoneShape2D::Polygon {
            points: zone.vec2s(POINTS).to_script(),
        },
        _ => ZoneShape2D::Global,
    }
}

/// The `Zone3D` shape as authored on the node.
pub(crate) fn authored_shape(zone: &Fields) -> ZoneShape3D {
    match zone.text(SHAPE) {
        "Box" => {
            let mut size = zone.vector(SIZE);
            if size == Vec3::ZERO {
                size = DEFAULT_SIZE_3D;
            }
            ZoneShape3D::Box { size: size.to_script() }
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
            points: zone.vectors(POINTS).to_script(),
        },
        _ => ZoneShape3D::Global,
    }
}

pub(crate) fn is_portal_shape_2d(shape: &ZoneShape2D) -> bool {
    matches!(shape, ZoneShape2D::Rect { .. } | ZoneShape2D::Circle { .. })
}

pub(crate) fn is_portal_shape_3d(shape: &ZoneShape3D) -> bool {
    matches!(shape, ZoneShape3D::Box { .. } | ZoneShape3D::Sphere { .. })
}

fn bounds_for(zones: ZoneAttachment<'_>, pose: WorldPose, color: Color, portal_only: bool) -> Gizmo {
    if zones.has_conflict() {
        return Gizmo::default();
    }
    match pose {
        WorldPose::TwoD(pose2d) => {
            let Some((zone, true)) = zones.zone_2d else {
                return Gizmo::default();
            };
            bounds_2d(zone, pose2d, color, portal_only)
        }
        WorldPose::ThreeD(pose3d) => {
            let Some((zone, true)) = zones.zone_3d else {
                return Gizmo::default();
            };
            bounds_3d(zone, pose3d, color, portal_only)
        }
    }
}

fn bounds_2d(zone: &Fields, pose: Pose2D, color: Color, portal_only: bool) -> Gizmo {
    let shape = authored_shape_2d(zone);
    if matches!(shape, ZoneShape2D::Global) {
        return Gizmo::default();
    }
    let valid_portal = !portal_only || is_portal_shape_2d(&shape);
    let draw_color = if valid_portal { color } else { INVALID_PORTAL };
    let Ok(zone_gizmo) = build_zone_2d_gizmos(&shape, pose.position, pose.rotation, pose.scale, 0.0, 0.0) else {
        return Gizmo::default();
    };
    let shapes = zone_gizmo
        .primitives
        .into_iter()
        .filter_map(|prim| primitive_to_tool_shape(prim, draw_color))
        .collect();
    if !valid_portal {
        return Gizmo {
            shapes,
            handles: Vec::new(),
        };
    }
    let handles = build_handles_2d(&shape, pose.position, pose.rotation, pose.scale, 0.0)
        .into_iter()
        .filter(|handle| !matches!(handle.kind, ZoneHandleKind::BlendDistance))
        .map(|handle| Handle {
            component: ZONE_2D,
            path: handle.path.clone(),
            at: handle.position.extend(0.0),
            drag: Drag::Zone2D(Box::new(handle)),
        })
        .collect();
    Gizmo { shapes, handles }
}

fn bounds_3d(zone: &Fields, pose: Pose, color: Color, portal_only: bool) -> Gizmo {
    let shape = authored_shape(zone);
    if matches!(shape, ZoneShape3D::Global) {
        return Gizmo::default();
    }
    let valid_portal = !portal_only || is_portal_shape_3d(&shape);
    let draw_color = if valid_portal { color } else { INVALID_PORTAL };
    let Ok(zone_gizmo) = build_zone_3d_gizmos(&shape, pose.position, pose.rotation, pose.scale, 0.0) else {
        return Gizmo::default();
    };
    let shapes = zone_gizmo
        .primitives
        .into_iter()
        .filter_map(|prim| primitive_to_tool_shape(prim, draw_color))
        .collect();
    if !valid_portal {
        return Gizmo {
            shapes,
            handles: Vec::new(),
        };
    }
    let mut zone_handles: Vec<_> = build_handles_3d(&shape, pose.position, pose.rotation, pose.scale, 0.0)
        .into_iter()
        .filter(|handle| !matches!(handle.kind, ZoneHandleKind::BlendDistance))
        .collect();
    // Present positive-axis box faces first (+X, +Y, +Z), then negative faces.
    zone_handles.sort_by_key(|handle| match handle.kind {
        ZoneHandleKind::BoxSizeAxis { axis, sign } => (0u8, if sign > 0.0 { 0u8 } else { 1u8 }, axis),
        _ => (1u8, 0u8, 0usize),
    });
    let handles = zone_handles
        .into_iter()
        .map(|handle| Handle {
            component: ZONE_3D,
            path: handle.path.clone(),
            at: handle.position,
            drag: Drag::Zone3D(Box::new(handle)),
        })
        .collect();
    Gizmo { shapes, handles }
}

fn primitive_to_tool_shape(prim: GizmoPrimitive, color: Color) -> Option<ToolShape> {
    match prim {
        GizmoPrimitive::Line {
            from, to, depth_mode, ..
        } => Some(ToolShape::Line {
            from,
            to,
            color,
            depth_mode,
        }),
        GizmoPrimitive::WireBox {
            center,
            rotation,
            size,
            depth_mode,
            ..
        } => Some(ToolShape::WireBox {
            center,
            rotation,
            size,
            color,
            depth_mode,
        }),
        GizmoPrimitive::WireSphere {
            center,
            rotation,
            radius,
            depth_mode,
            ..
        } => Some(ToolShape::WireSphere {
            center,
            rotation: Some(rotation),
            radius,
            color,
            depth_mode,
        }),
        GizmoPrimitive::WireDisc {
            center,
            normal,
            radius,
            depth_mode,
            ..
        } => Some(ToolShape::WireDisc {
            center,
            normal,
            radius,
            color,
            depth_mode,
        }),
        GizmoPrimitive::ScreenSquare { .. } => None,
    }
}
