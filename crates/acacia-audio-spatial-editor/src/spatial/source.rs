//! The gizmos of a 3D source and listener. A source's attenuation is two
//! spheres and its cone two rings around its forward axis, the node's Z, the
//! same axis the runtime's cone reads.

use glam::Vec3;

use super::{
    fields::Fields,
    geometry::{Color, Pose, Segment, circle, wire_sphere},
    gizmo::Gizmo,
    handle::{Drag, Handle},
};

pub(crate) const SOURCE: &str = "acacia.audio.AudioSource3D";
pub(crate) const LISTENER: &str = "acacia.audio.AudioListener3D";

const MIN_COLOR: Color = [0.45, 0.8, 1.0, 1.0];
const MAX_COLOR: Color = [0.2, 0.45, 0.9, 1.0];
const INNER_COLOR: Color = [1.0, 0.85, 0.35, 1.0];
const OUTER_COLOR: Color = [1.0, 0.55, 0.2, 1.0];
const FORWARD_COLOR: Color = [0.3, 0.5, 1.0, 1.0];
const UP_COLOR: Color = [0.35, 0.9, 0.35, 1.0];

/// The length of a listener's axes, and of a source's cone with no range.
const AXIS_LENGTH: f32 = 1.0;
/// The least a source's near distance drags to: the runtime divides by it.
const NEAREST: f32 = 0.01;
/// The largest full angle a cone covers.
const FULL_CIRCLE: f32 = 360.0;

pub(crate) fn source(fields: &Fields, pose: Pose) -> Gizmo {
    let mut gizmo = Gizmo::default();
    let min = fields.scalar("MinDistance");
    let max = fields.scalar("MaxDistance");
    wire_sphere(pose.position, pose, min, MIN_COLOR, &mut gizmo.segments);
    wire_sphere(pose.position, pose, max, MAX_COLOR, &mut gizmo.segments);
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
    gizmo
        .handles
        .push(distance("MinDistance", min, NEAREST, max));
    gizmo
        .handles
        .push(distance("MaxDistance", max, min, f32::MAX));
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
        circle(center, side, up, radius, color, &mut gizmo.segments);
        for edge in [side, up, -side, -up] {
            gizmo.segments.push(Segment {
                from: pose.position,
                to: center + edge * radius,
                color,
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
    let axis = |direction: Vec3, color: Color| Segment {
        from: pose.position,
        to: pose.point(direction * AXIS_LENGTH),
        color,
    };
    Gizmo {
        segments: vec![axis(Vec3::Z, FORWARD_COLOR), axis(Vec3::Y, UP_COLOR)],
        handles: Vec::new(),
    }
}
