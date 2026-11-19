use serde::{Deserialize, Serialize};

/// Agent + voxel parameters for a navmesh bake. Every field is optional; the
/// backend fills unset fields with Recast-style defaults. Kept as plain
/// `Option<f32>`s so the authoring host stays free of any navigation dependency.
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
pub struct NavBakeParams {
    /// Horizontal voxel size. Smaller = more accurate, slower.
    pub cell_size: Option<f32>,
    /// Vertical voxel size.
    pub cell_height: Option<f32>,
    /// Agent radius (navmesh erosion distance from walls).
    pub agent_radius: Option<f32>,
    /// Agent height (minimum walkable clearance).
    pub agent_height: Option<f32>,
    /// Maximum step height the agent can climb without a ramp.
    pub agent_step_height: Option<f32>,
    /// Maximum walkable slope, in degrees (converted to radians by the backend).
    pub agent_max_slope_degrees: Option<f32>,
    /// When set, both upward- and downward-facing triangles are eligible to
    /// become walkable. Useful for agent-supplied geometry whose winding is
    /// inconsistent. Defaults to `false` (only upward faces) in the backend.
    pub two_sided_surfaces: Option<bool>,
}

/// Result of baking a navmesh from input geometry: enough for an agent to
/// confirm the bake produced a usable mesh without reading the binary blob.
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
pub struct NavBakeReport {
    /// Number of convex polygons in the baked navmesh.
    pub polygon_count: usize,
    /// Number of polygon-mesh vertices.
    pub vertex_count: usize,
    /// Axis-aligned bounds of the navmesh (min corner).
    pub bounds_min: [f32; 3],
    /// Axis-aligned bounds of the navmesh (max corner).
    pub bounds_max: [f32; 3],
}
