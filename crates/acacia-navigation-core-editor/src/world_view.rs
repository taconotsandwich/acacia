//! The navigation debug overlay the navigation packages add to the World
//! View's app: it draws what the 2D and 3D navigation debug systems collect.

use acacia_app::{App, Plugin};
use acacia_core::Color;
use acacia_core::engine::ToScript;
use acacia_ecs::{Phase, Res, ResMut};
use acacia_editor_host::world_view::stages::{WorldViewAppStage, WorldViewStage};
use acacia_editor_theme::viewport::{ViewportPalette, rgba_f32};
use acacia_gizmos::{COLLECT_GIZMOS_SET, GizmoDepthMode, GizmoGroup, Gizmos3D};
use acacia_navigation::debug::{
    COLOR_AGENT_PATH, COLOR_AGENT_VELOCITY, COLOR_EDGE, COLOR_OBSTACLE_CARVE, DebugArc, DebugPoint, NavDebugDrawBuffer,
};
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
        if !app.schedule.insert_marker::<NavigationEditorOverlayRegistered>() {
            return;
        }

        app.schedule
            .add_system_to_set(Phase::PreRender, "NavigationEditorOverlay", queue_navigation_overlay);
        app.schedule
            .configure_set_order(Phase::PreRender, "PropagateTransforms", "NavDebugDraw");
        app.schedule
            .configure_set_order(Phase::PreRender, "NavDebugDraw", "NavigationEditorOverlay");
        app.schedule
            .configure_set_order(Phase::PreRender, "NavigationEditorOverlay", COLLECT_GIZMOS_SET);
    }
}

fn queue_navigation_overlay(debug: Res<NavDebugDrawBuffer>, mut gizmos: ResMut<Gizmos3D>) {
    append_navigation_debug(&debug, &ViewportPalette::from_theme(), &mut gizmos);
}

fn append_navigation_debug(debug: &NavDebugDrawBuffer, palette: &ViewportPalette, gizmos: &mut Gizmos3D) {
    let mut scoped = gizmos.with_group(GizmoGroup::NAVIGATION);
    let mut scoped = scoped.with_depth_mode(GizmoDepthMode::Occluded(0.25));
    for triangle in &debug.triangles {
        scoped.triangle(
            lifted(triangle.a).to_script(),
            lifted(triangle.b).to_script(),
            lifted(triangle.c).to_script(),
            color_of(triangle.color),
        );
    }

    for line in &debug.lines {
        scoped.line(
            lifted(line.a).to_script(),
            lifted(line.b).to_script(),
            line_color(line.color, palette),
        );
    }

    for point in &debug.points {
        append_point(point, &mut scoped);
    }

    for arc in &debug.arcs {
        append_arc(arc, &mut scoped);
    }
}

/// The palette color of a line the navigation debug systems draw in one of
/// their semantic colors, at that color's opacity: edges in `--text-2`,
/// paths in the accent, velocities in `--info` and carved obstacles in
/// `--danger`. Any other line, such as an area's, keeps its own color.
fn line_color(rgba: [f32; 4], palette: &ViewportPalette) -> Color {
    let token = if rgba == COLOR_EDGE {
        palette.text_2
    } else if rgba == COLOR_AGENT_PATH {
        palette.accent
    } else if rgba == COLOR_AGENT_VELOCITY {
        palette.info
    } else if rgba == COLOR_OBSTACLE_CARVE {
        palette.danger
    } else {
        return color_of(rgba);
    };
    let [red, green, blue, _] = rgba_f32(token);
    acacia_core::engine::color(red, green, blue, rgba[3])
}

fn append_point(point: &DebugPoint, gizmos: &mut Gizmos3D) {
    let radius = point.radius.max(0.0);
    if radius <= f32::EPSILON {
        return;
    }
    let color = color_of(point.color);
    for axis in [Vec3::X, Vec3::Y, Vec3::Z] {
        gizmos.line(
            lifted(point.p - axis * radius).to_script(),
            lifted(point.p + axis * radius).to_script(),
            color,
        );
    }
}

fn append_arc(arc: &DebugArc, gizmos: &mut Gizmos3D) {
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

    let color = color_of(arc.color);
    for segment in points.windows(2) {
        gizmos.line(lifted(segment[0]).to_script(), lifted(segment[1]).to_script(), color);
    }

    let arrow_size = (distance * 0.08).clamp(MIN_ARROW_SIZE, MAX_ARROW_SIZE);
    append_arrowhead(points[ARC_SEGMENTS - 1], arc.end, arrow_size, color, gizmos);
    if arc.bidirectional {
        append_arrowhead(points[1], arc.start, arrow_size, color, gizmos);
    }
}

fn append_arrowhead(from: Vec3, tip: Vec3, size: f32, color: Color, gizmos: &mut Gizmos3D) {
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
    gizmos.line(
        lifted(tip).to_script(),
        lifted(base + side * half_width).to_script(),
        color,
    );
    gizmos.line(
        lifted(tip).to_script(),
        lifted(base - side * half_width).to_script(),
        color,
    );
}

fn color_of(rgba: [f32; 4]) -> Color {
    acacia_core::engine::color(rgba[0], rgba[1], rgba[2], rgba[3])
}

fn lifted(position: Vec3) -> Vec3 {
    position + Vec3::Y * SURFACE_LIFT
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
