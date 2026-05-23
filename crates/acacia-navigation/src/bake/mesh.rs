//! Polygon meshing: triangulate each contour and merge into convex polygons
//! up to `max_verts_per_poly`. Foundation stub; filled in by the baking
//! fan-out branch.

#![allow(dead_code)] // foundation stub wired by the baking branch

use super::contour::ContourSet;
use super::NavMeshBakeSettings;
use crate::navmesh::NavMesh;

/// Triangulate contours and merge into the navmesh polygon graph.
///
/// Foundation stub: returns an empty navmesh.
pub(crate) fn build_polygon_mesh(
    _contours: &ContourSet,
    _settings: &NavMeshBakeSettings,
    agent_type_id: u32,
) -> NavMesh {
    NavMesh::new(agent_type_id)
}
