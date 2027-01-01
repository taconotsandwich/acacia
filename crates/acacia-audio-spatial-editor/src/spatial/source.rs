//! The handles of a 2D and 3D source and the gizmos of a listener. A source's
//! near and far distances drag along its X axis, and its cone's angles
//! around its forward axis, the node's Z (Y in 2D), the same axis the
//! runtime's cone reads. The World View guide (`super::world_view`) draws
//! the ranges the handles drag.

use acacia_editor_protocol::viewport::{GizmoDepthMode, GizmoIconComponent, GizmoKind, ToolShape};
use glam::{Vec2, Vec3};

use super::{
    fields::Fields,
    geometry::{Color, Pose, Pose2D},
    gizmo::Gizmo,
    handle::{Drag, Handle},
};

pub(crate) const SOURCE: &str = "acacia.audio.AudioSource3D";
pub(crate) const SOURCE_2D: &str = "acacia.audio.AudioSource2D";
pub(crate) const LISTENER: &str = "acacia.audio.AudioListener3D";
pub(crate) const LISTENER_2D: &str = "acacia.audio.AudioListener2D";

/// A listener's forward and up axes, in the theme's Z and Y axis colors.
const FORWARD_COLOR: Color = super::geometry::srgb(0x6c, 0xb6, 0xff, 1.0);
const UP_COLOR: Color = super::geometry::srgb(0x7b, 0xd8, 0x8f, 1.0);

/// The length of a listener's axes, and of a source's cone with no range.
const AXIS_LENGTH: f32 = 1.0;
/// The least a source's near distance drags to: the runtime divides by it.
const NEAREST: f32 = 0.01;
/// The largest full angle a cone covers.
const FULL_CIRCLE: f32 = std::f32::consts::TAU;

/// How far along its forward axis a source's cone reaches: its far distance,
/// and a unit for a source with no range.
pub(crate) fn cone_length(max_distance: f32) -> f32 {
    max_distance.max(AXIS_LENGTH)
}

/// The rim of a cone of full `angle` radians around the unit `forward` from
/// `origin`, `length` from its tip: the rim's center and radius.
pub(crate) fn cone_rim(origin: Vec3, forward: Vec3, angle: f32, length: f32) -> (Vec3, f32) {
    let half = angle * 0.5;
    (origin + forward * (half.cos() * length), half.sin() * length)
}

/// The scene view marks every 2D and 3D source with the audio icon, so a
/// source without a mesh can be seen and clicked.
pub(crate) fn register_icons(registry: &mut acacia_editor_protocol::EditorRegistry) {
    for component in [SOURCE, SOURCE_2D] {
        registry.add(GizmoIconComponent {
            component,
            kind: GizmoKind::Audio,
        });
    }
}

pub(crate) fn source(fields: &Fields, pose: Pose) -> Gizmo {
    let mut gizmo = Gizmo::default();
    let min = fields.scalar("MinDistance");
    let max = fields.scalar("MaxDistance");
    let axis = pose.direction(Vec3::X);
    let distance = |path: &str, at: f32, min: f32, max: f32| Handle {
        component: SOURCE,
        path: path.to_owned(),
        at: pose.position + axis * at,
        drag: Drag::Distance {
            origin: pose.position,
            axis,
            min,
            max,
        },
    };
    gizmo.handles.push(distance("MinDistance", min, NEAREST, max));
    gizmo.handles.push(distance("MaxDistance", max, min, f32::MAX));
    if fields.flag("ConeEnabled") {
        cone(fields, pose, &mut gizmo);
    }
    gizmo
}

fn cone(fields: &Fields, pose: Pose, gizmo: &mut Gizmo) {
    let inner = fields.scalar("ConeInnerAngle");
    let outer = fields.scalar("ConeOuterAngle");
    let length = cone_length(fields.scalar("MaxDistance"));
    let forward = pose.direction(Vec3::Z);
    let side = pose.direction(Vec3::X);
    let mut rim = |path: &str, angle: f32, min: f32, max: f32| {
        let (center, radius) = cone_rim(pose.position, forward, angle, length);
        gizmo.handles.push(Handle {
            component: SOURCE,
            path: path.to_owned(),
            at: center + side * radius,
            drag: Drag::Angle {
                origin: pose.position,
                forward,
                side,
                min,
                max,
            },
        });
    };
    rim("ConeInnerAngle", inner, 0.0, outer);
    rim("ConeOuterAngle", outer, inner, FULL_CIRCLE);
}

/// A listener's forward and up. Its fields are a mix index, a weight and a
/// volume, with no place in the scene to drag.
pub(crate) fn listener(pose: Pose) -> Gizmo {
    let axis = |direction: Vec3, color: Color| ToolShape::Line {
        from: pose.position.to_array(),
        to: pose.point(direction * AXIS_LENGTH).to_array(),
        color,
        depth_mode: GizmoDepthMode::Overlay,
    };
    Gizmo {
        shapes: vec![axis(Vec3::Z, FORWARD_COLOR), axis(Vec3::Y, UP_COLOR)],
        handles: Vec::new(),
    }
}

pub(crate) fn source_2d(fields: &Fields, pose: Pose2D) -> Gizmo {
    let mut gizmo = Gizmo::default();
    let min = fields.scalar("MinDistance");
    let max = fields.scalar("MaxDistance");
    let center = pose.position.extend(0.0);
    let axis = pose.direction(Vec2::X).extend(0.0);
    let distance = |path: &str, at: f32, lo: f32, hi: f32| Handle {
        component: SOURCE_2D,
        path: path.to_owned(),
        at: center + axis * at,
        drag: Drag::Distance {
            origin: center,
            axis,
            min: lo,
            max: hi,
        },
    };
    gizmo.handles.push(distance("MinDistance", min, NEAREST, max));
    gizmo.handles.push(distance("MaxDistance", max, min, f32::MAX));
    if fields.flag("ConeEnabled") {
        let inner = fields.scalar("ConeInnerAngle");
        let outer = fields.scalar("ConeOuterAngle");
        let length = cone_length(max);
        let forward = pose.direction(Vec2::Y).extend(0.0);
        let side = pose.direction(Vec2::X).extend(0.0);
        let mut rim = |path: &str, angle: f32, lo: f32, hi: f32| {
            let (tip_center, span) = cone_rim(center, forward, angle, length);
            gizmo.handles.push(Handle {
                component: SOURCE_2D,
                path: path.to_owned(),
                at: tip_center + side * span,
                drag: Drag::Angle {
                    origin: center,
                    forward,
                    side,
                    min: lo,
                    max: hi,
                },
            });
        };
        rim("ConeInnerAngle", inner, 0.0, outer);
        rim("ConeOuterAngle", outer, inner, FULL_CIRCLE);
    }
    gizmo
}

pub(crate) fn listener_2d(pose: Pose2D) -> Gizmo {
    let origin = pose.position.extend(0.0);
    let axis = |dir: Vec2, color: Color| ToolShape::Line {
        from: origin.to_array(),
        to: pose.point(dir * AXIS_LENGTH).extend(0.0).to_array(),
        color,
        depth_mode: GizmoDepthMode::Overlay,
    };
    Gizmo {
        shapes: vec![axis(Vec2::Y, FORWARD_COLOR), axis(Vec2::X, UP_COLOR)],
        handles: Vec::new(),
    }
}
