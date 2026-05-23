//! Detail mesh generation: sample the heightfield to add subdivision detail
//! to the polygon mesh for accurate height queries. Foundation stub; filled
//! in by the baking fan-out branch.

#![allow(dead_code)] // foundation stub wired by the baking branch

use super::voxelize::Heightfield;
use super::NavMeshBakeSettings;
use crate::navmesh::NavMesh;

/// Augment a polygon-only navmesh with detail mesh vertices and triangles
/// sampled from the heightfield.
///
/// Foundation stub: returns the input navmesh unchanged.
pub(crate) fn build_detail_mesh(
    navmesh: NavMesh,
    _heightfield: &Heightfield,
    _settings: &NavMeshBakeSettings,
) -> NavMesh {
    navmesh
}
