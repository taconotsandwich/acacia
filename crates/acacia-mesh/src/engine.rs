//! Engine-facing mesh construction, LOD/vertex-format accessors, and GPU
//! vertex packing helpers that sit outside the game script API.

use acacia_core::{Aabb3D, Color};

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
    pub colors: Vec<Color>,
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

pub fn positions_mut(mesh: &mut Mesh) -> &mut Vec<[f32; 3]> {
    &mut mesh.positions
}

pub fn normals_mut(mesh: &mut Mesh) -> &mut Vec<[f32; 3]> {
    &mut mesh.normals
}

pub fn uvs_mut(mesh: &mut Mesh) -> &mut Vec<[f32; 2]> {
    &mut mesh.uvs
}

pub fn uv_sets_mut(mesh: &mut Mesh) -> &mut Vec<Vec<[f32; 2]>> {
    &mut mesh.uv_sets
}

pub fn colors_mut(mesh: &mut Mesh) -> &mut Vec<Color> {
    &mut mesh.colors
}

pub fn tangents_mut(mesh: &mut Mesh) -> &mut Vec<[f32; 4]> {
    &mut mesh.tangents
}

pub fn indices_mut(mesh: &mut Mesh) -> &mut Vec<u32> {
    &mut mesh.indices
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
