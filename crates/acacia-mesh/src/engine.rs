//! Engine-facing mesh construction, LOD/vertex-format accessors, and GPU
//! vertex packing helpers that sit outside the game script API.

use acacia_core::Aabb3D;

use crate::Mesh;
use crate::lod::LodLevel;
use crate::vertex::{MeshVertexAttributes, SurfaceVertex};

/// Engine-side full mesh field bundle for constructing or unpacking a [`Mesh`].
#[derive(Clone, Debug)]
pub struct MeshData {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub uvs: Vec<[f32; 2]>,
    pub uv_sets: Vec<Vec<[f32; 2]>>,
    /// A linear factor per vertex, not an sRGB color.
    pub colors: Vec<[f32; 4]>,
    pub tangents: Vec<[f32; 4]>,
    pub indices: Vec<u32>,
    pub bounds: Aabb3D,
    pub vertex_format: MeshVertexAttributes,
    pub lods: Vec<LodLevel>,
}

impl Default for MeshData {
    fn default() -> Self {
        Self {
            positions: Vec::new(),
            normals: Vec::new(),
            uvs: Vec::new(),
            uv_sets: Vec::new(),
            colors: Vec::new(),
            tangents: Vec::new(),
            indices: Vec::new(),
            bounds: Aabb3D::ZERO,
            vertex_format: MeshVertexAttributes::Position,
            lods: Vec::new(),
        }
    }
}

/// Construct a [`Mesh`] from full engine [`MeshData`].
pub fn mesh_from_data(data: MeshData) -> Mesh {
    Mesh {
        positions: data.positions,
        normals: data.normals,
        uvs: data.uvs,
        uv_sets: data.uv_sets,
        colors: data.colors,
        tangents: data.tangents,
        indices: data.indices,
        bounds: data.bounds,
        vertex_format: data.vertex_format,
        lods: data.lods,
    }
}

/// Unpack a [`Mesh`] into its engine [`MeshData`].
pub fn mesh_into_data(mesh: Mesh) -> MeshData {
    MeshData {
        positions: mesh.positions,
        normals: mesh.normals,
        uvs: mesh.uvs,
        uv_sets: mesh.uv_sets,
        colors: mesh.colors,
        tangents: mesh.tangents,
        indices: mesh.indices,
        bounds: mesh.bounds,
        vertex_format: mesh.vertex_format,
        lods: mesh.lods,
    }
}

pub fn vertex_format(mesh: &Mesh) -> MeshVertexAttributes {
    mesh.vertex_format
}

pub fn set_vertex_format(mesh: &mut Mesh, format: MeshVertexAttributes) {
    mesh.vertex_format = format;
}

pub fn lods(mesh: &Mesh) -> &[LodLevel] {
    &mesh.lods
}

pub fn lods_mut(mesh: &mut Mesh) -> &mut Vec<LodLevel> {
    &mut mesh.lods
}

pub fn positions(mesh: &Mesh) -> &[[f32; 3]] {
    &mesh.positions
}

pub fn set_positions(mesh: &mut Mesh, positions: Vec<[f32; 3]>) {
    mesh.positions = positions;
}

pub fn positions_mut(mesh: &mut Mesh) -> &mut Vec<[f32; 3]> {
    &mut mesh.positions
}

pub fn normals(mesh: &Mesh) -> &[[f32; 3]] {
    &mesh.normals
}

pub fn set_normals(mesh: &mut Mesh, normals: Vec<[f32; 3]>) {
    mesh.normals = normals;
}

pub fn normals_mut(mesh: &mut Mesh) -> &mut Vec<[f32; 3]> {
    &mut mesh.normals
}

pub fn uvs(mesh: &Mesh) -> &[[f32; 2]] {
    &mesh.uvs
}

pub fn set_uvs(mesh: &mut Mesh, uvs: Vec<[f32; 2]>) {
    mesh.uvs = uvs;
}

pub fn uvs_mut(mesh: &mut Mesh) -> &mut Vec<[f32; 2]> {
    &mut mesh.uvs
}

pub fn uv_sets(mesh: &Mesh) -> &[Vec<[f32; 2]>] {
    &mesh.uv_sets
}

pub fn set_uv_sets(mesh: &mut Mesh, uv_sets: Vec<Vec<[f32; 2]>>) {
    mesh.uv_sets = uv_sets;
}

pub fn uv_sets_mut(mesh: &mut Mesh) -> &mut Vec<Vec<[f32; 2]>> {
    &mut mesh.uv_sets
}

/// The vertex colors: linear factors, not sRGB colors.
pub fn colors(mesh: &Mesh) -> &[[f32; 4]] {
    &mesh.colors
}

/// Set the vertex colors: linear factors, not sRGB colors.
pub fn set_colors(mesh: &mut Mesh, colors: Vec<[f32; 4]>) {
    mesh.colors = colors;
}

pub fn colors_mut(mesh: &mut Mesh) -> &mut Vec<[f32; 4]> {
    &mut mesh.colors
}

pub fn tangents(mesh: &Mesh) -> &[[f32; 4]] {
    &mesh.tangents
}

pub fn set_tangents(mesh: &mut Mesh, tangents: Vec<[f32; 4]>) {
    mesh.tangents = tangents;
}

pub fn tangents_mut(mesh: &mut Mesh) -> &mut Vec<[f32; 4]> {
    &mut mesh.tangents
}

pub fn indices(mesh: &Mesh) -> &[u32] {
    &mesh.indices
}

pub fn set_indices(mesh: &mut Mesh, indices: Vec<u32>) {
    mesh.indices = indices;
}

pub fn indices_mut(mesh: &mut Mesh) -> &mut Vec<u32> {
    &mut mesh.indices
}

pub fn set_bounds(mesh: &mut Mesh, bounds: Aabb3D) {
    mesh.bounds = bounds;
}

/// The lightmap UVs: the second UV set, when it covers every vertex.
///
/// A lightmap needs a parameterisation where no two triangles share
/// texels, which material UVs rarely are, so it reads its own set. A mesh
/// with no second set, or one that misses vertices, has none.
pub fn lightmap_uvs(mesh: &Mesh) -> Option<&[[f32; 2]]> {
    mesh.uv_sets
        .get(1)
        .filter(|set| !set.is_empty() && set.len() == mesh.vertex_count())
        .map(Vec::as_slice)
}

/// Interleave vertex data into canonical `SurfaceVertex` bytes for GPU upload.
pub fn interleaved_vertex_data(mesh: &Mesh) -> Vec<u8> {
    SurfaceVertex::encode(&surface_vertices(mesh))
}

/// Return the canonical GPU vertex buffer layout used for every mesh format.
#[cfg(feature = "render")]
pub fn vertex_buffer_layout(_mesh: &Mesh) -> acacia_rhi::VertexBufferLayout {
    SurfaceVertex::layout()
}

/// Expand `mesh` into canonical interleaved [`SurfaceVertex`] records.
pub fn surface_vertices(mesh: &Mesh) -> Vec<SurfaceVertex> {
    mesh.surface_vertices_internal()
}

/// Expand `mesh` into canonical [`SurfaceVertex`] records using overridden geometry.
pub fn surface_vertices_for_geometry(
    mesh: &Mesh,
    positions: &[[f32; 3]],
    authored_normals: &[[f32; 3]],
) -> Vec<SurfaceVertex> {
    mesh.surface_vertices_for_geometry_internal(positions, authored_normals)
}
