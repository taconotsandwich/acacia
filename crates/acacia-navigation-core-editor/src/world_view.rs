//! The navigation debug overlay the navigation packages add to the World
//! View's app: it draws what the 2D and 3D navigation debug systems collect.

use acacia_app::{App, Plugin};
use acacia_ecs::{Phase, Res, ResMut};
use acacia_editor_host::world_view::stages::{WorldViewAppStage, WorldViewStage};
use acacia_navigation::debug::{DebugArc, DebugPoint, NavDebugDrawBuffer};
use acacia_render::ImmediateDrawQueue;
use glam::Vec3;

const SURFACE_LIFT: f32 = 0.02;
const ARC_SEGMENTS: usize = 16;
const MIN_ARROW_SIZE: f32 = 0.08;
const MAX_ARROW_SIZE: f32 = 0.35;

struct NavigationEditorOverlayPlugin;
struct NavigationEditorOverlayRegistered;

fn add_plugin(app: &mut App) {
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
#[path = "tests/world_view.rs"]
mod tests;

/// After the 2D and 3D navigation plugins (orders 50 and 51), whose debug
/// systems fill the buffer this overlay draws.
const NAVIGATION_APP: WorldViewAppStage = WorldViewAppStage(WorldViewStage {
    package: "acacia-navigation",
    order: 52,
    apply: add_plugin,
});

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(NAVIGATION_APP);
}
