use acacia_app::{App, Plugin};
use acacia_ecs::{Phase, Res, ResMut};
#[cfg(feature = "editor-package-acacia-navigation2d")]
use acacia_navigation2d::NavigationPlugin2D;
#[cfg(feature = "editor-package-acacia-navigation3d")]
use acacia_navigation3d::NavigationPlugin3D;
use acacia_navigation_core::{DebugArc, DebugPoint, NavDebugDrawBuffer};
use acacia_render::ImmediateDrawQueue;
use glam::Vec3;

const SURFACE_LIFT: f32 = 0.02;
const ARC_SEGMENTS: usize = 16;
const MIN_ARROW_SIZE: f32 = 0.08;
const MAX_ARROW_SIZE: f32 = 0.35;

struct NavigationEditorOverlayPlugin;
struct NavigationEditorOverlayRegistered;

pub(super) fn add_plugin(app: &mut App) {
    app.add_plugin(NavigationEditorOverlayPlugin);
}

impl Plugin for NavigationEditorOverlayPlugin {
    fn build(&self, app: &mut App) {
        if !app
            .schedule
            .insert_marker::<NavigationEditorOverlayRegistered>()
        {
            return;
        }

        #[cfg(feature = "editor-package-acacia-navigation2d")]
        app.add_plugin(NavigationPlugin2D);
        #[cfg(feature = "editor-package-acacia-navigation3d")]
        app.add_plugin(NavigationPlugin3D);
        app.schedule.add_system_to_set(
            Phase::PreRender,
            "NavigationEditorOverlay",
            queue_navigation_overlay,
        );
        app.schedule
            .configure_set_order(Phase::PreRender, "PropagateTransforms", "NavDebugDraw");
        app.schedule.configure_set_order(
            Phase::PreRender,
            "NavDebugDraw",
            "NavigationEditorOverlay",
        );
    }
}

fn queue_navigation_overlay(debug: Res<NavDebugDrawBuffer>, mut queue: ResMut<ImmediateDrawQueue>) {
    append_navigation_debug(&debug, &mut queue);
}

fn append_navigation_debug(debug: &NavDebugDrawBuffer, queue: &mut ImmediateDrawQueue) {
    for triangle in &debug.triangles {
        queue.push_triangle(
            lifted(triangle.a),
            lifted(triangle.b),
            lifted(triangle.c),
            triangle.color,
        );
    }

    for line in &debug.lines {
        queue.push_line(lifted(line.a), lifted(line.b), line.color);
    }

    for point in &debug.points {
        append_point(point, queue);
    }

    for arc in &debug.arcs {
        append_arc(arc, queue);
    }
}

fn append_point(point: &DebugPoint, queue: &mut ImmediateDrawQueue) {
    let radius = point.radius.max(0.0);
    if radius <= f32::EPSILON {
        return;
    }
    for axis in [Vec3::X, Vec3::Y, Vec3::Z] {
        queue.push_line(
            lifted(point.p - axis * radius),
            lifted(point.p + axis * radius),
            point.color,
        );
    }
}

fn append_arc(arc: &DebugArc, queue: &mut ImmediateDrawQueue) {
    let displacement = arc.end - arc.start;
    let distance = displacement.length();
    if distance <= f32::EPSILON {
        return;
    }

    let height = (distance * 0.25).clamp(0.25, 2.0);
    let mut points = Vec::with_capacity(ARC_SEGMENTS + 1);
    for index in 0..=ARC_SEGMENTS {
        let t = index as f32 / ARC_SEGMENTS as f32;
        let point = arc.start.lerp(arc.end, t) + Vec3::Y * (4.0 * height * t * (1.0 - t));
        points.push(point);
    }

    for segment in points.windows(2) {
        queue.push_line(lifted(segment[0]), lifted(segment[1]), arc.color);
    }

    let arrow_size = (distance * 0.08).clamp(MIN_ARROW_SIZE, MAX_ARROW_SIZE);
    append_arrowhead(
        points[ARC_SEGMENTS - 1],
        arc.end,
        arrow_size,
        arc.color,
        queue,
    );
    if arc.bidirectional {
        append_arrowhead(points[1], arc.start, arrow_size, arc.color, queue);
    }
}

fn append_arrowhead(
    from: Vec3,
    tip: Vec3,
    size: f32,
    color: [f32; 4],
    queue: &mut ImmediateDrawQueue,
) {
    let direction = (tip - from).normalize_or_zero();
    if direction == Vec3::ZERO {
        return;
    }
    let reference = if direction.dot(Vec3::Y).abs() < 0.9 {
        Vec3::Y
    } else {
        Vec3::X
    };
    let side = direction.cross(reference).normalize_or_zero();
    if side == Vec3::ZERO {
        return;
    }
    let base = tip - direction * size;
    let half_width = size * 0.5;
    queue.push_line(lifted(tip), lifted(base + side * half_width), color);
    queue.push_line(lifted(tip), lifted(base - side * half_width), color);
}

fn lifted(position: Vec3) -> [f32; 3] {
    (position + Vec3::Y * SURFACE_LIFT).to_array()
}

#[cfg(test)]
mod tests {
    use acacia_navigation_core::{DebugLine, DebugTri, NavDebugConfig, NavigationWorld};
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

        assert!(app.world.get_resource::<NavigationWorld>().is_some());
        assert!(app.world.get_resource::<NavDebugConfig>().is_some());
        assert!(app.world.get_resource::<NavDebugDrawBuffer>().is_some());
        assert!(app.world.get_resource::<ImmediateDrawQueue>().is_some());
        let registry = app.world.resource::<NodeComponentRegistry>();
        assert!(registry.get_by_name("NavMeshSurface3D").is_some());
        assert!(registry.get_by_name("NavMeshAgent3D").is_some());
    }
}
