use acacia_core::AssetId;
use acacia_ecs::world::World;
use acacia_loader::AssetServer;
use acacia_mesh::Mesh;
use glam::Vec4;

use acacia_vfx::engine::component_kit::{SurfaceSamples, VfxGeometryVertex, VfxMeshSource};

pub(crate) const SOURCE: VfxMeshSource = VfxMeshSource {
    geometry: resolve_geometry,
    samples: resolve_samples,
};

fn resolve_samples(server: &AssetServer, mesh: AssetId) -> Option<Box<dyn SurfaceSamples>> {
    crate::shape::resolve_mesh_sample_data(server, mesh).map(|samples| Box::new(samples) as Box<dyn SurfaceSamples>)
}

/// Resolve `mesh` through the [`AssetServer`] and build its instanced geometry.
///
/// Returns `false` (leaving the buffers empty) when the mesh id is unknown or
/// still loading, so the emitter simply draws nothing this frame and the upload
/// is retried next — the same "wait for the asset" behaviour the particle
/// texture path has. Mirrors the texture resolver's resolution chain:
/// prefer an existing handle, else start a load that lands on a later frame.
fn resolve_geometry(
    world: &World,
    mesh: AssetId,
    vertices: &mut Vec<VfxGeometryVertex>,
    indices: &mut Vec<u32>,
) -> bool {
    vertices.clear();
    indices.clear();
    let Some(server) = world.get_resource::<AssetServer>() else {
        return false;
    };
    let Some(handle) = server
        .get_handle::<Mesh>(mesh)
        .or_else(|| server.has_catalog_entry(mesh).then(|| server.load::<Mesh>(mesh)))
    else {
        return false;
    };
    let Some(asset) = handle.get() else {
        return false;
    };
    build_mesh_geometry(&asset, vertices, indices);
    !indices.is_empty()
}

/// Copy an authored [`Mesh`] into the geometry vertex form the instanced
/// `Mesh` render mode draws.
///
/// Positions are kept in mesh-local space: the vertex stage places each copy
/// using the per-particle instance (position, size, rotation), which is what
/// makes this instancing rather than a per-particle CPU expansion. Missing UVs
/// default to the origin of the texture rect and missing vertex colors to
/// opaque white, so an untextured/uncolored mesh takes the emitter's own tint.
///
/// A mesh with no index buffer is drawn as a sequential triangle list. An index
/// buffer that references vertices the mesh does not have is discarded in
/// favour of that sequential list rather than handed to the GPU. The index
/// count is truncated to a whole number of triangles.
///
/// `vertices` / `indices` are cleared first.
pub fn build_mesh_geometry(mesh: &Mesh, vertices: &mut Vec<VfxGeometryVertex>, indices: &mut Vec<u32>) {
    vertices.clear();
    indices.clear();
    let positions = acacia_mesh::engine::positions(mesh);
    let uvs = acacia_mesh::engine::uvs(mesh);
    let colors = acacia_mesh::engine::colors(mesh);
    let mesh_indices = acacia_mesh::engine::indices(mesh);
    vertices.reserve(positions.len());
    for (i, position) in positions.iter().enumerate() {
        vertices.push(VfxGeometryVertex {
            position: *position,
            uv: uvs.get(i).copied().unwrap_or([0.0, 0.0]),
            color: colors
                .get(i)
                .map(|c| [c.r(), c.g(), c.b(), c.a()])
                .unwrap_or(Vec4::ONE.to_array()),
        });
    }
    let count = vertices.len() as u32;
    // An index that names a vertex the mesh does not have would make the GPU
    // read past the uploaded buffer, so a mesh with any such index is drawn as
    // a plain sequential list instead of being trusted.
    if mesh_indices.is_empty() || mesh_indices.iter().any(|index| *index >= count) {
        indices.extend(0..count);
    } else {
        indices.extend_from_slice(mesh_indices);
    }
    indices.truncate(indices.len() - indices.len() % 3);
}

#[cfg(test)]
#[path = "tests/geometry/mesh_tests/mod.rs"]
mod tests;
