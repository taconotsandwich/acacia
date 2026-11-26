//! How Play bakes a navmesh from triangle geometry. A navigation package's
//! editor crate adds its baker to [`NAVMESH_BAKERS`], so a build without one
//! refuses the bake.

use acacia_editor_play::{NavBakeParams, NavBakeReport, PlayError};

/// Bakes flat x, y, z vertex triples and triangle indices into a navmesh,
/// and reports what it built or why the geometry was refused.
pub type NavMeshBaker = fn(&[f32], &[u32], &NavBakeParams) -> Result<NavBakeReport, PlayError>;

/// The linked navigation packages' bakers. The first one bakes.
#[linkme::distributed_slice]
pub static NAVMESH_BAKERS: [NavMeshBaker];

pub(super) fn bake(
    vertices: &[f32],
    indices: &[u32],
    params: &NavBakeParams,
) -> Result<NavBakeReport, PlayError> {
    let Some(baker) = NAVMESH_BAKERS.first() else {
        return Err(PlayError::backend(
            "navmesh baking is not available in this editor build profile",
        ));
    };
    baker(vertices, indices, params)
}
