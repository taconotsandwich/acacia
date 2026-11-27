use acacia_navigation::debug::{DebugLine, DebugTri, NavDebugConfig};
use acacia_navigation3d::NavigationWorld3D;
use acacia_node::NodeComponentRegistry;
use acacia_render::ImmediateDrawLayer;

use super::*;
use crate::viewport_world::build_editor_viewport_app;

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

    let mut queue = ImmediateDrawQueue::new();
    append_navigation_debug(&debug, &mut queue);

    let depth = queue.batch(ImmediateDrawLayer::DepthTested);
    assert_eq!(depth.triangle_count(), 1);
    assert_eq!(depth.line_count(), 24);
    assert!(queue.batch(ImmediateDrawLayer::Overlay).is_empty());
    assert_eq!(depth.triangle_vertices()[0].position[1], SURFACE_LIFT);
    assert_eq!(depth.triangle_vertices()[0].color, [0.2, 0.4, 1.0, 0.5]);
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

    let mut queue = ImmediateDrawQueue::new();
    append_navigation_debug(&debug, &mut queue);

    assert!(queue.is_empty());
}

#[test]
fn viewport_app_installs_navigation_overlay_resources() {
    let app = build_editor_viewport_app();

    assert!(app.world.get_resource::<NavigationWorld3D>().is_some());
    assert!(app.world.get_resource::<NavDebugConfig>().is_some());
    assert!(app.world.get_resource::<NavDebugDrawBuffer>().is_some());
    assert!(app.world.get_resource::<ImmediateDrawQueue>().is_some());
    let registry = app.world.resource::<NodeComponentRegistry>();
    assert!(registry.get_by_name("NavMeshSurface3D").is_some());
    assert!(registry.get_by_name("NavMeshAgent3D").is_some());
}
