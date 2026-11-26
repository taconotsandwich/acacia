//! Navmesh statistics shown by the editor's Navigation window. The debug-draw
//! configuration and buffer live in `acacia_navigation::debug`.

use glam::Vec3;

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
#[path = "tests/debug/mod.rs"]
mod tests;
