use acacia_gizmos::GizmoRenderFrame;
use acacia_navigation::debug::{DebugLine, DebugTri};

use super::*;

#[test]
fn adapter_submits_every_navigation_primitive() {
    let mut debug = NavDebugDrawBuffer::new();
    debug.triangles.push(DebugTri {
        a: Vec3::ZERO,
        b: Vec3::X,
        c: Vec3::Z,
        color: [0.2, 0.4, 1.0, 0.5],
    });
    debug.lines.push(DebugLine {
        a: Vec3::ZERO,
        b: Vec3::ONE,
        color: [1.0; 4],
    });
    debug.points.push(DebugPoint {
        p: Vec3::ZERO,
        radius: 0.25,
        color: [1.0, 0.0, 1.0, 1.0],
    });
    debug.arcs.push(DebugArc {
        start: Vec3::ZERO,
        end: Vec3::new(2.0, 0.0, 0.0),
        bidirectional: true,
        color: [1.0, 0.6, 0.2, 0.9],
    });

    let mut gizmos = Gizmos3D::new();
    append_navigation_debug(&debug, &mut gizmos);

    assert_eq!(gizmos.triangle_count(), 1);
    assert_eq!(gizmos.segment_count(), 24);
    let mut frame = GizmoRenderFrame::default();
    gizmos.collect_into(&Default::default(), &mut frame.batch_3d);
    assert_eq!(frame.batch_3d.triangles[0].p0[1], SURFACE_LIFT);
    assert_eq!(
        frame.batch_3d.triangles[0].color,
        Color::new(0.2, 0.4, 1.0, 0.5).to_linear().to_array()
    );
}

#[test]
fn zero_sized_markers_and_degenerate_arcs_emit_nothing() {
    let mut debug = NavDebugDrawBuffer::new();
    debug.points.push(DebugPoint {
        p: Vec3::ZERO,
        radius: 0.0,
        color: [1.0; 4],
    });
    debug.arcs.push(DebugArc {
        start: Vec3::ONE,
        end: Vec3::ONE,
        bidirectional: true,
        color: [1.0; 4],
    });

    let mut gizmos = Gizmos3D::new();
    append_navigation_debug(&debug, &mut gizmos);

    assert!(gizmos.is_empty());
}
