//! The gizmos of a 3D source and listener. A source's attenuation is two
//! spheres and its cone two rings around its forward axis, the node's Z, the
//! same axis the runtime's cone reads.

use acacia_editor_protocol::viewport::{GizmoIconComponent, GizmoKind, ToolShape};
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

/// The theme's info color: the near distance and the cone's inner angle at
/// 0.9 opacity, the far distance and the outer angle at 0.45.
const MIN_COLOR: Color = super::geometry::srgb(0x5e, 0xb1, 0xff, 0.9);
const MAX_COLOR: Color = super::geometry::srgb(0x5e, 0xb1, 0xff, 0.45);
const INNER_COLOR: Color = MIN_COLOR;
const OUTER_COLOR: Color = MAX_COLOR;
/// A listener's forward and up axes, in the theme's Z and Y axis colors.
const FORWARD_COLOR: Color = super::geometry::srgb(0x6c, 0xb6, 0xff, 1.0);
const UP_COLOR: Color = super::geometry::srgb(0x7b, 0xd8, 0x8f, 1.0);

/// The length of a listener's axes, and of a source's cone with no range.
const AXIS_LENGTH: f32 = 1.0;
/// The least a source's near distance drags to: the runtime divides by it.
const NEAREST: f32 = 0.01;
/// The largest full angle a cone covers.
const FULL_CIRCLE: f32 = 360.0;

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
    gizmo.shapes.push(ToolShape::WireSphere {
        center: pose.position.to_array(),
        rotation: Some(pose.rotation.to_array()),
        radius: min,
        color: MIN_COLOR,
        overlay: true,
    });
    gizmo.shapes.push(ToolShape::WireSphere {
        center: pose.position.to_array(),
        rotation: Some(pose.rotation.to_array()),
        radius: max,
        color: MAX_COLOR,
        overlay: true,
    });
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
    let length = fields.scalar("MaxDistance").max(AXIS_LENGTH);
    let forward = pose.direction(Vec3::Z);
    let side = pose.direction(Vec3::X);
    let up = pose.direction(Vec3::Y);
    let mut ring = |path: &str, angle: f32, min: f32, max: f32, color: Color| {
        let half = (angle * 0.5).to_radians();
        let center = pose.position + forward * (half.cos() * length);
        let radius = half.sin() * length;
        gizmo.shapes.push(ToolShape::WireDisc {
            center: center.to_array(),
            normal: forward.to_array(),
            radius,
            color,
            overlay: true,
        });
        for edge in [side, up, -side, -up] {
            gizmo.shapes.push(ToolShape::Line {
                from: pose.position.to_array(),
                to: (center + edge * radius).to_array(),
                color,
                overlay: true,
            });
        }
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
    ring("ConeInnerAngle", inner, 0.0, outer, INNER_COLOR);
    ring("ConeOuterAngle", outer, inner, FULL_CIRCLE, OUTER_COLOR);
}

/// A listener's forward and up. Its fields are a mix index, a weight and a
/// volume, with no place in the scene to drag.
pub(crate) fn listener(pose: Pose) -> Gizmo {
    let axis = |direction: Vec3, color: Color| ToolShape::Line {
        from: pose.position.to_array(),
        to: pose.point(direction * AXIS_LENGTH).to_array(),
        color,
        overlay: true,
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
    for (radius, color) in [(min, MIN_COLOR), (max, MAX_COLOR)] {
        gizmo.shapes.push(ToolShape::WireDisc {
            center: center.to_array(),
            normal: [0.0, 0.0, 1.0],
            radius,
            color,
            overlay: true,
        });
    }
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
        let length = max.max(AXIS_LENGTH);
        let forward = pose.direction(Vec2::Y).extend(0.0);
        let side = pose.direction(Vec2::X).extend(0.0);
        let mut wedge = |path: &str, angle: f32, lo: f32, hi: f32, color: Color| {
            let half = (angle * 0.5).to_radians();
            let tip_center = center + forward * (half.cos() * length);
            let span = half.sin() * length;
            for edge in [side, -side] {
                gizmo.shapes.push(ToolShape::Line {
                    from: center.to_array(),
                    to: (tip_center + edge * span).to_array(),
                    color,
                    overlay: true,
                });
            }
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
        wedge("ConeInnerAngle", inner, 0.0, outer, INNER_COLOR);
        wedge("ConeOuterAngle", outer, inner, FULL_CIRCLE, OUTER_COLOR);
    }
    gizmo
}

pub(crate) fn listener_2d(pose: Pose2D) -> Gizmo {
    let origin = pose.position.extend(0.0);
    let axis = |dir: Vec2, color: Color| ToolShape::Line {
        from: origin.to_array(),
        to: pose.point(dir * AXIS_LENGTH).extend(0.0).to_array(),
        color,
        overlay: true,
    };
    Gizmo {
        shapes: vec![axis(Vec2::Y, FORWARD_COLOR), axis(Vec2::X, UP_COLOR)],
        handles: Vec::new(),
    }
}
