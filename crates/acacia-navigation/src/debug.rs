//! Engine-layer debug-draw scaffolding for the navigation overlay. Mirrors
//! the `acacia-physics3d` debug convention (`PhysicsDebugConfig3D` +
//! `DebugDrawBuffer3D` + `physics_debug_draw` system) so the Slint editor can
//! render both overlays through the same pattern.
//!
//! The editor host itself is intentionally not built here. This module exposes:
//!
//! * [`NavDebugConfig`] -- bitfield of which layers to draw, plus per-area
//!   colors and overlay alpha. Inserted as a resource by the navigation
//!   runtime.
//! * [`NavDebugDrawBuffer`] -- per-frame immediate-mode primitive buffer
//!   populated by the 2D and 3D debug-draw systems and consumed by the
//!   editor's renderer.
//! * [`clear_nav_debug_draw`] -- empties the buffer at the start of the
//!   debug-draw set, before any producer runs.

use acacia_ecs::Resource;
use acacia_ecs::system::param::ResMut;
use bitflags::bitflags;
use glam::Vec3;

bitflags! {
    /// Bitfield selecting which navigation debug layers to draw. The default
    /// for [`NavDebugConfig`] enables walkable polygons + polygon edges,
    /// matching the editor overlay we want visible the first time a user
    /// opens the Navigation window.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct NavDebugFlags: u32 {
        /// Fill walkable polygons with semi-transparent area-colored triangles.
        const WALKABLE_POLYGONS    = 1 << 0;
        /// Stroke polygon edges in white.
        const POLYGON_EDGES        = 1 << 1;
        /// Apply per-area colors when filling polygons. When unset, all
        /// walkable polygons use the index-0 color.
        const AREA_COLORS          = 1 << 2;
        /// Draw off-mesh link arcs (start -> end, with arrowheads).
        const OFF_MESH_LINKS       = 1 << 3;
        /// Draw each agent's current path as a polyline.
        const AGENT_PATHS          = 1 << 4;
        /// Draw each agent's actual velocity arrow.
        const AGENT_VELOCITIES     = 1 << 5;
        /// Draw each agent's radius as an XZ-plane circle.
        const AGENT_RADII          = 1 << 6;
        /// Draw each navigation obstacle's carved footprint.
        const OBSTACLE_CARVE       = 1 << 7;
        /// Draw the agent's preferred velocity (blue) alongside its actual
        /// velocity (green) for RVO debugging.
        const PREFERRED_VS_ACTUAL  = 1 << 8;
        /// Highlight the next waypoint each agent is steering toward.
        const NEXT_WAYPOINT        = 1 << 9;
        /// Draw the navmesh as a wireframe (debug-only, very busy).
        const NAVMESH_WIREFRAME    = 1 << 10;
    }
}

/// Debug-draw configuration for the navigation overlay. Inserted as a
/// resource by the navigation runtime with defaults that enable the
/// minimal "walkable polygons + edges" view.
#[derive(Debug, Clone)]
pub struct NavDebugConfig {
    /// Master enable. When `false`, the debug-draw system early-outs and
    /// leaves the buffer empty.
    pub enabled: bool,
    /// Which layers to draw.
    pub flags: NavDebugFlags,
    /// Per-area RGBA colors (`area` indexes 0..63). Defaults seed five
    /// well-known areas (walkable=blue, not-walkable=gray, jump=orange,
    /// road=green, grass=yellow, water=blue) and leave the remaining
    /// 58 slots at the walkable color. The editor's area-table inspector
    /// keys off the area definitions registered with the navigation world.
    pub area_colors: [[f32; 4]; 64],
    /// Alpha multiplier applied to the polygon fill. Edges and other line
    /// primitives are unaffected.
    pub overlay_alpha: f32,
}

impl Default for NavDebugConfig {
    fn default() -> Self {
        // Default to a semi-transparent walkable-blue everywhere so unknown
        // area types still render.
        let mut area_colors = [[0.2, 0.4, 1.0, 0.5]; 64];
        // Mirror crate::area's built-in area indices (see `area::AREA_*`).
        // Walkable = 0 (default blue, kept).
        // Not-walkable = 1: dim gray.
        area_colors[1] = [0.5, 0.5, 0.5, 0.5];
        // Jump = 2: orange (matches off-mesh link color).
        area_colors[2] = [1.0, 0.6, 0.2, 0.7];
        // Road = 3: green.
        area_colors[3] = [0.3, 0.8, 0.3, 0.5];
        // Grass = 4: yellow.
        area_colors[4] = [1.0, 1.0, 0.3, 0.4];
        // Water = 5: deeper blue.
        area_colors[5] = [0.3, 0.3, 1.0, 0.5];
        Self {
            enabled: false,
            flags: NavDebugFlags::WALKABLE_POLYGONS | NavDebugFlags::POLYGON_EDGES,
            area_colors,
            overlay_alpha: 0.5,
        }
    }
}

impl Resource for NavDebugConfig {}

/// One filled triangle in the debug overlay.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DebugTri {
    pub a: Vec3,
    pub b: Vec3,
    pub c: Vec3,
    pub color: [f32; 4],
}

/// One line segment in the debug overlay.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DebugLine {
    pub a: Vec3,
    pub b: Vec3,
    pub color: [f32; 4],
}

/// One point marker in the debug overlay.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DebugPoint {
    pub p: Vec3,
    pub radius: f32,
    pub color: [f32; 4],
}

/// One off-mesh-link arc in the debug overlay.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DebugArc {
    pub start: Vec3,
    pub end: Vec3,
    pub bidirectional: bool,
    pub color: [f32; 4],
}

/// Per-frame buffer of debug primitives produced by the navigation debug-draw
/// systems and consumed by the editor's renderer. [`clear_nav_debug_draw`]
/// clears the buffer at the start of every tick, so the editor sees only the
/// current frame's primitives.
#[derive(Debug, Default)]
pub struct NavDebugDrawBuffer {
    pub triangles: Vec<DebugTri>,
    pub lines: Vec<DebugLine>,
    pub points: Vec<DebugPoint>,
    pub arcs: Vec<DebugArc>,
}

impl NavDebugDrawBuffer {
    /// Construct an empty buffer.
    pub fn new() -> Self {
        Self::default()
    }

    /// Drop all primitives from every list. Called at the start of every
    /// debug-draw tick so consumers see only the current frame's data.
    pub fn clear(&mut self) {
        self.triangles.clear();
        self.lines.clear();
        self.points.clear();
        self.arcs.clear();
    }

    /// Total primitive count across all lists.
    pub fn len(&self) -> usize {
        self.triangles.len() + self.lines.len() + self.points.len() + self.arcs.len()
    }

    /// Whether the buffer contains no primitives.
    pub fn is_empty(&self) -> bool {
        self.triangles.is_empty() && self.lines.is_empty() && self.points.is_empty() && self.arcs.is_empty()
    }
}

impl Resource for NavDebugDrawBuffer {}

/// Empty the debug buffer. Runs first in the debug-draw set, so every
/// producer after it appends to an empty buffer.
pub fn clear_nav_debug_draw(mut buffer: ResMut<NavDebugDrawBuffer>) {
    buffer.clear();
}

/// Default agent radius used to expand obstacle carve outlines in debug draw.
pub const DEFAULT_OBSTACLE_AGENT_RADIUS: f32 = 0.5;
/// Wireframe edge color.
pub const COLOR_EDGE: [f32; 4] = [1.0, 1.0, 1.0, 0.8];
/// Agent path line color.
pub const COLOR_AGENT_PATH: [f32; 4] = [0.0, 1.0, 1.0, 0.9];
/// Agent actual velocity vector color.
pub const COLOR_AGENT_VELOCITY: [f32; 4] = [0.2, 0.9, 0.2, 1.0];
/// Agent preferred (pre-RVO) velocity vector color.
pub const COLOR_AGENT_PREFERRED: [f32; 4] = [0.2, 0.4, 1.0, 1.0];
/// Agent avoidance radius ring color.
pub const COLOR_AGENT_RADIUS: [f32; 4] = [0.8, 0.8, 1.0, 0.6];
/// Next waypoint marker color.
pub const COLOR_NEXT_WAYPOINT: [f32; 4] = [1.0, 0.2, 1.0, 1.0];
/// Carved obstacle outline color.
pub const COLOR_OBSTACLE_CARVE: [f32; 4] = [1.0, 0.2, 0.2, 0.4];
/// Segment count for agent radius rings.
pub const AGENT_RADIUS_SEGMENTS: usize = 16;
/// Segment count for circular/cylindrical obstacle carve rings.
pub const OBSTACLE_RING_SEGMENTS: usize = 16;

/// Ground plane orientation in which 2D/3D navigation circles and boxes draw.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NavDebugPlane {
    /// 2D world XY plane at `z = 0`.
    Xy,
    /// 3D world horizontal XZ plane at `center.y`.
    Xz,
}

impl NavDebugPlane {
    fn offset(self, center: Vec3, u: f32, v: f32) -> Vec3 {
        match self {
            Self::Xy => center + Vec3::new(u, v, 0.0),
            Self::Xz => center + Vec3::new(u, 0.0, v),
        }
    }
}

/// Selects the area color multiplied by [`NavDebugConfig::overlay_alpha`].
pub fn polygon_fill_color(config: &NavDebugConfig, area: u8, flags: NavDebugFlags) -> [f32; 4] {
    let index = if flags.contains(NavDebugFlags::AREA_COLORS) {
        area as usize
    } else {
        0
    };
    let mut color = config.area_colors[index.min(63)];
    color[3] = (color[3] * config.overlay_alpha).clamp(0.0, 1.0);
    color
}

/// Triangle-fan triangulates a convex CCW polygon outline into `output`.
pub fn fan_triangulate(vertices: &[Vec3], color: [f32; 4], output: &mut Vec<DebugTri>) {
    let Some((anchor, rest)) = vertices.split_first() else {
        return;
    };
    for window in rest.windows(2) {
        output.push(DebugTri {
            a: *anchor,
            b: window[0],
            c: window[1],
            color,
        });
    }
}

/// Emits a closed line loop across `points`.
pub fn push_loop_lines(points: &[Vec3], color: [f32; 4], output: &mut Vec<DebugLine>) {
    for (index, start) in points.iter().enumerate() {
        output.push(DebugLine {
            a: *start,
            b: points[(index + 1) % points.len()],
            color,
        });
    }
}

/// Emits a planar segmented circle in `plane` around `center`.
pub fn push_circle_in_plane(
    plane: NavDebugPlane,
    center: Vec3,
    radius: f32,
    segments: usize,
    color: [f32; 4],
    output: &mut Vec<DebugLine>,
) {
    if segments < 3 || radius <= 0.0 {
        return;
    }
    let step = std::f32::consts::TAU / segments as f32;
    for index in 0..segments {
        let start_angle = index as f32 * step;
        let end_angle = (index + 1) as f32 * step;
        output.push(DebugLine {
            a: plane.offset(center, start_angle.cos() * radius, start_angle.sin() * radius),
            b: plane.offset(center, end_angle.cos() * radius, end_angle.sin() * radius),
            color,
        });
    }
}

/// Emits an axis-aligned rectangular outline in `plane` around `center`.
pub fn push_box_outline_in_plane(
    plane: NavDebugPlane,
    center: Vec3,
    half_u: f32,
    half_v: f32,
    color: [f32; 4],
    output: &mut Vec<DebugLine>,
) {
    let corners = [
        plane.offset(center, half_u, half_v),
        plane.offset(center, -half_u, half_v),
        plane.offset(center, -half_u, -half_v),
        plane.offset(center, half_u, -half_v),
    ];
    push_loop_lines(&corners, color, output);
}

/// Selects the next waypoint ahead of `position`, falling back to destination.
pub fn next_waypoint_point<V: crate::path::NavPoint>(state: &crate::agent::NavAgentState<V>, position: V) -> Option<V> {
    let waypoints = state.path().waypoints();
    if waypoints.is_empty() {
        return state.destination();
    }
    waypoints
        .iter()
        .copied()
        .find(|waypoint| waypoint.distance_squared(position) > 0.04)
        .or_else(|| waypoints.last().copied())
}

fn push_velocity_arrow(origin: Vec3, velocity: Vec3, color: [f32; 4], output: &mut Vec<DebugLine>) {
    if velocity.length_squared() > 1e-6 {
        output.push(DebugLine {
            a: origin,
            b: origin + velocity * 0.5,
            color,
        });
    }
}

/// Appends agent debug primitives (paths, actual/preferred velocities, next
/// waypoint, and avoidance radius) shared by 2D and 3D overlays.
#[allow(clippy::too_many_arguments)]
pub fn push_agent_debug<V: crate::path::NavPoint>(
    plane: NavDebugPlane,
    flags: NavDebugFlags,
    position: V,
    state: &crate::agent::NavAgentState<V>,
    radius: f32,
    preferred: V,
    buffer: &mut NavDebugDrawBuffer,
) {
    let origin = position.to_debug_vec3();

    if flags.contains(NavDebugFlags::AGENT_PATHS) {
        let waypoints = state.path().waypoints();
        if let Some(first) = waypoints.first() {
            buffer.lines.push(DebugLine {
                a: origin,
                b: first.to_debug_vec3(),
                color: COLOR_AGENT_PATH,
            });
            for window in waypoints.windows(2) {
                buffer.lines.push(DebugLine {
                    a: window[0].to_debug_vec3(),
                    b: window[1].to_debug_vec3(),
                    color: COLOR_AGENT_PATH,
                });
            }
        }
    }

    if flags.intersects(NavDebugFlags::AGENT_VELOCITIES | NavDebugFlags::PREFERRED_VS_ACTUAL) {
        push_velocity_arrow(
            origin,
            state.velocity().to_debug_vec3(),
            COLOR_AGENT_VELOCITY,
            &mut buffer.lines,
        );
    }

    if flags.contains(NavDebugFlags::PREFERRED_VS_ACTUAL) {
        push_velocity_arrow(
            origin,
            preferred.to_debug_vec3(),
            COLOR_AGENT_PREFERRED,
            &mut buffer.lines,
        );
    }

    if flags.contains(NavDebugFlags::NEXT_WAYPOINT)
        && let Some(next) = next_waypoint_point(state, position)
    {
        buffer.points.push(DebugPoint {
            p: next.to_debug_vec3(),
            radius: 0.2,
            color: COLOR_NEXT_WAYPOINT,
        });
    }

    if flags.contains(NavDebugFlags::AGENT_RADII) {
        push_circle_in_plane(
            plane,
            origin,
            radius.max(0.0),
            AGENT_RADIUS_SEGMENTS,
            COLOR_AGENT_RADIUS,
            &mut buffer.lines,
        );
    }
}

#[cfg(test)]
#[path = "tests/debug/mod.rs"]
mod tests;
