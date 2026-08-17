//! Engine-layer debug-draw scaffolding for the navigation overlay. Mirrors
//! the `acacia-physics3d` debug convention (`PhysicsDebugConfig3D` +
//! `DebugDrawBuffer3D` + `physics_debug_draw` system) so the future editor
//! framework can render both overlays through the same pattern.
//!
//! The editor host itself is intentionally not built here -- the editor
//! framework (Tauri / Qt / Slint) is still in flux. This module exposes:
//!
//! * [`NavDebugConfig`] -- bitfield of which layers to draw, plus per-area
//!   colors and overlay alpha. Inserted as a resource by
//!   [`crate::install_navigation_runtime`].
//! * [`NavDebugDrawBuffer`] -- per-frame immediate-mode primitive buffer
//!   populated by [`crate::systems::debug::nav_debug_draw`] and consumed by
//!   the editor's renderer.
//! * [`NavMeshStats3D`] -- bake metadata exposed via
//!   [`crate::NavigationWorld::navmesh_stats`] for the editor's
//!   Navigation window.

use acacia_ecs::Resource;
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
/// resource by [`crate::install_navigation_runtime`] with defaults that enable the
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
    /// keys off the area definitions registered with
    /// [`crate::NavigationWorld::area_definitions`].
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

/// Per-frame buffer of debug primitives produced by
/// [`crate::systems::debug::nav_debug_draw`] and consumed by the editor's
/// renderer. The system clears the buffer at the start of every tick, so
/// the editor sees only the current frame's primitives.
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
        self.triangles.is_empty()
            && self.lines.is_empty()
            && self.points.is_empty()
            && self.arcs.is_empty()
    }
}

impl Resource for NavDebugDrawBuffer {}

/// Bake-time statistics for a loaded navmesh. Returned by
/// [`crate::NavigationWorld::navmesh_stats`] for the editor's Navigation
/// window to display "X vertices, Y polygons, Z bytes".
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NavMeshStats3D {
    pub vertex_count: u32,
    pub polygon_count: u32,
    pub off_mesh_link_count: u32,
    /// Approximate in-memory size of the navmesh in bytes. Sums the size of
    /// each vector backing the mesh; does not include `Arc` overhead or
    /// the BVH internal allocation.
    pub estimated_bytes: u64,
    pub bounds_min: Vec3,
    pub bounds_max: Vec3,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nav_debug_config_default_has_walkable_and_edges_enabled() {
        let cfg = NavDebugConfig::default();
        assert!(!cfg.enabled);
        assert!(cfg.flags.contains(NavDebugFlags::WALKABLE_POLYGONS));
        assert!(cfg.flags.contains(NavDebugFlags::POLYGON_EDGES));
        assert!(!cfg.flags.contains(NavDebugFlags::AREA_COLORS));
        assert!(!cfg.flags.contains(NavDebugFlags::AGENT_PATHS));
    }

    #[test]
    fn nav_debug_config_default_seeds_known_area_colors() {
        let cfg = NavDebugConfig::default();
        // Walkable (0) and dimmed not-walkable (1) differ from the default
        // blue seed.
        assert_eq!(cfg.area_colors[1][0], 0.5);
        assert_eq!(cfg.area_colors[2][0], 1.0);
        assert_eq!(cfg.area_colors[3][1], 0.8);
        assert_eq!(cfg.area_colors[4][0], 1.0);
        assert_eq!(cfg.area_colors[5][2], 1.0);
    }

    #[test]
    fn nav_debug_flags_bitwise_or_combines() {
        let flags = NavDebugFlags::WALKABLE_POLYGONS | NavDebugFlags::AGENT_PATHS;
        assert!(flags.contains(NavDebugFlags::WALKABLE_POLYGONS));
        assert!(flags.contains(NavDebugFlags::AGENT_PATHS));
        assert!(!flags.contains(NavDebugFlags::OFF_MESH_LINKS));
    }

    #[test]
    fn nav_debug_flags_from_bits_truncate_round_trips() {
        let original = NavDebugFlags::WALKABLE_POLYGONS
            | NavDebugFlags::POLYGON_EDGES
            | NavDebugFlags::AGENT_VELOCITIES;
        let restored = NavDebugFlags::from_bits_truncate(original.bits());
        assert_eq!(original, restored);
    }

    #[test]
    fn nav_debug_draw_buffer_clear_empties_all_lists() {
        let mut buf = NavDebugDrawBuffer::new();
        buf.triangles.push(DebugTri {
            a: Vec3::ZERO,
            b: Vec3::ONE,
            c: Vec3::splat(2.0),
            color: [0.0; 4],
        });
        buf.lines.push(DebugLine {
            a: Vec3::ZERO,
            b: Vec3::ONE,
            color: [0.0; 4],
        });
        buf.points.push(DebugPoint {
            p: Vec3::ZERO,
            radius: 1.0,
            color: [0.0; 4],
        });
        buf.arcs.push(DebugArc {
            start: Vec3::ZERO,
            end: Vec3::ONE,
            bidirectional: false,
            color: [0.0; 4],
        });
        assert!(!buf.is_empty());
        assert_eq!(buf.len(), 4);
        buf.clear();
        assert!(buf.is_empty());
        assert_eq!(buf.len(), 0);
    }

    #[test]
    fn nav_debug_draw_buffer_default_is_empty() {
        let buf = NavDebugDrawBuffer::default();
        assert!(buf.is_empty());
    }

    #[test]
    fn nav_mesh_stats_fields_round_trip() {
        let stats = NavMeshStats3D {
            vertex_count: 10,
            polygon_count: 4,
            off_mesh_link_count: 1,
            estimated_bytes: 1024,
            bounds_min: Vec3::new(-5.0, 0.0, -5.0),
            bounds_max: Vec3::new(5.0, 1.0, 5.0),
        };
        assert_eq!(stats.vertex_count, 10);
        assert_eq!(stats.polygon_count, 4);
        assert_eq!(stats.off_mesh_link_count, 1);
        assert_eq!(stats.estimated_bytes, 1024);
        assert_eq!(stats.bounds_min, Vec3::new(-5.0, 0.0, -5.0));
        assert_eq!(stats.bounds_max, Vec3::new(5.0, 1.0, 5.0));
    }
}
