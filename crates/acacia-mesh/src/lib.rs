#![forbid(unsafe_code)]

pub mod engine;
mod loader;
pub mod lod;
pub mod primitives;
pub mod vertex;

use acacia_app::{App, Plugin};
use acacia_binary::typed_payload;
use acacia_core::{Aabb3D, Asset, Resource};
use acacia_loader::server::AssetServer;
use serde::{Deserialize, Serialize};

pub use loader::MeshLoader;
pub use lod::{LodGenConfig, LodGenError, LodGroup, LodLevel, generate_lods};
pub use primitives::{capsule_mesh, cube_mesh, plane_mesh, sphere_mesh};
pub use vertex::{
    MeshVertexAttributes, SURFACE_VERTEX_STRIDE, SurfaceVertex, generate_normals, generate_tangents,
    orthonormalize_tangent,
};

/// Computes the axis-aligned bounding box of `positions`, or [`Aabb3D::ZERO`] when empty.
pub fn bounds_from_positions(positions: &[[f32; 3]]) -> Aabb3D {
    let Some(&first) = positions.first() else {
        return Aabb3D::ZERO;
    };
    let mut min = first;
    let mut max = first;
    for &p in &positions[1..] {
        for axis in 0..3 {
            min[axis] = min[axis].min(p[axis]);
            max[axis] = max[axis].max(p[axis]);
        }
    }
    Aabb3D::new(glam::Vec3::from_array(min), glam::Vec3::from_array(max))
}

/// CPU-side mesh data. GPU upload is deferred to the render graph phase.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Mesh {
    pub(crate) positions: Vec<[f32; 3]>,
    pub(crate) normals: Vec<[f32; 3]>,
    pub(crate) uvs: Vec<[f32; 2]>,
    pub(crate) uv_sets: Vec<Vec<[f32; 2]>>,
    /// A linear factor per vertex, not an sRGB color.
    pub(crate) colors: Vec<acacia_core::Color>,
    pub(crate) tangents: Vec<[f32; 4]>,
    pub(crate) indices: Vec<u32>,
    pub(crate) bounds: Aabb3D,
    pub(crate) vertex_format: MeshVertexAttributes,
    /// Decimated levels of detail, ordered highest detail first. Empty when no
    /// LODs were generated. A LOD level's own `mesh.lods` is always empty: LODs
    /// are never nested inside LODs.
    #[serde(default)]
    pub(crate) lods: Vec<LodLevel>,
}

impl Default for Mesh {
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

impl Resource for Mesh {}
impl Asset for Mesh {
    const TYPE_NAME: &'static str = "acacia.mesh.mesh";
}

impl Mesh {
    pub fn positions(&self) -> &[[f32; 3]] {
        &self.positions
    }

    pub fn set_positions(&mut self, positions: Vec<[f32; 3]>) {
        self.positions = positions;
    }

    #[must_use]
    pub fn with_positions(mut self, positions: Vec<[f32; 3]>) -> Self {
        self.positions = positions;
        self
    }

    pub fn normals(&self) -> &[[f32; 3]] {
        &self.normals
    }

    pub fn set_normals(&mut self, normals: Vec<[f32; 3]>) {
        self.normals = normals;
    }

    #[must_use]
    pub fn with_normals(mut self, normals: Vec<[f32; 3]>) -> Self {
        self.normals = normals;
        self
    }

    pub fn uvs(&self) -> &[[f32; 2]] {
        &self.uvs
    }

    pub fn set_uvs(&mut self, uvs: Vec<[f32; 2]>) {
        self.uvs = uvs;
    }

    #[must_use]
    pub fn with_uvs(mut self, uvs: Vec<[f32; 2]>) -> Self {
        self.uvs = uvs;
        self
    }

    pub fn uv_sets(&self) -> &[Vec<[f32; 2]>] {
        &self.uv_sets
    }

    pub fn set_uv_sets(&mut self, uv_sets: Vec<Vec<[f32; 2]>>) {
        self.uv_sets = uv_sets;
    }

    #[must_use]
    pub fn with_uv_sets(mut self, uv_sets: Vec<Vec<[f32; 2]>>) -> Self {
        self.uv_sets = uv_sets;
        self
    }

    /// The vertex colors: linear factors, not sRGB colors.
    pub fn colors(&self) -> &[acacia_core::Color] {
        &self.colors
    }

    /// Set the vertex colors: linear factors, not sRGB colors.
    pub fn set_colors(&mut self, colors: Vec<acacia_core::Color>) {
        self.colors = colors;
    }

    #[must_use]
    pub fn with_colors(mut self, colors: Vec<acacia_core::Color>) -> Self {
        self.colors = colors;
        self
    }

    pub fn tangents(&self) -> &[[f32; 4]] {
        &self.tangents
    }

    pub fn set_tangents(&mut self, tangents: Vec<[f32; 4]>) {
        self.tangents = tangents;
    }

    #[must_use]
    pub fn with_tangents(mut self, tangents: Vec<[f32; 4]>) -> Self {
        self.tangents = tangents;
        self
    }

    pub fn indices(&self) -> &[u32] {
        &self.indices
    }

    pub fn set_indices(&mut self, indices: Vec<u32>) {
        self.indices = indices;
    }

    #[must_use]
    pub fn with_indices(mut self, indices: Vec<u32>) -> Self {
        self.indices = indices;
        self
    }

    pub fn bounds(&self) -> Aabb3D {
        self.bounds
    }

    pub fn set_bounds(&mut self, bounds: Aabb3D) {
        self.bounds = bounds;
    }

    #[must_use]
    pub fn with_bounds(mut self, bounds: Aabb3D) -> Self {
        self.bounds = bounds;
        self
    }

    pub fn vertex_count(&self) -> usize {
        self.positions.len()
    }

    pub fn index_count(&self) -> usize {
        self.indices.len()
    }

    /// The lightmap UVs: the second UV set, when it covers every vertex.
    ///
    /// A lightmap needs a parameterisation where no two triangles share
    /// texels, which material UVs rarely are, so it reads its own set. A mesh
    /// with no second set, or one that misses vertices, has none.
    pub fn lightmap_uvs(&self) -> Option<&[[f32; 2]]> {
        self.uv_sets
            .get(1)
            .filter(|set| !set.is_empty() && set.len() == self.vertex_count())
            .map(Vec::as_slice)
    }

    #[cfg(test)]
    pub(crate) fn interleaved_vertex_data(&self) -> Vec<u8> {
        crate::engine::interleaved_vertex_data(self)
    }

    #[cfg(all(test, feature = "render"))]
    pub(crate) fn vertex_buffer_layout(&self) -> acacia_rhi::VertexBufferLayout {
        crate::engine::vertex_buffer_layout(self)
    }
}

#[derive(Serialize, Deserialize)]
struct MeshPayload {
    base: MeshBodyPayload,
    lods: MeshLodPayload,
}

#[derive(Serialize, Deserialize)]
struct MeshBodyPayload {
    positions: Vec<[f32; 3]>,
    attributes: MeshVertexPayload,
    uv_sets: Vec<Vec<[f32; 2]>>,
    colors: Vec<[f32; 4]>,
    tangents: Vec<[f32; 4]>,
    indices: Vec<u32>,
    bounds: Aabb3D,
}

#[derive(Serialize, Deserialize)]
enum MeshVertexPayload {
    Position,
    PositionNormal { normals: Vec<[f32; 3]> },
    PositionNormalUV { normals: Vec<[f32; 3]>, uvs: Vec<[f32; 2]> },
}

#[derive(Serialize, Deserialize)]
enum MeshLodPayload {
    None,
    Embedded(Vec<MeshLodLevelPayload>),
    Reference(Vec<MeshLodReferencePayload>),
}

#[derive(Serialize, Deserialize)]
struct MeshLodLevelPayload {
    mesh: MeshBodyPayload,
    screen_threshold: f32,
    source_vertices: Vec<u32>,
}

/// A level whose geometry lives in its own subasset.
#[derive(Serialize, Deserialize)]
struct MeshLodReferencePayload {
    screen_threshold: f32,
    source_vertices: Vec<u32>,
}

impl From<&Mesh> for MeshPayload {
    fn from(mesh: &Mesh) -> Self {
        let lods = if mesh.lods.is_empty() {
            MeshLodPayload::None
        } else {
            MeshLodPayload::Embedded(mesh.lods.iter().map(Into::into).collect())
        };
        Self {
            base: mesh.into(),
            lods,
        }
    }
}

impl From<MeshPayload> for Mesh {
    fn from(payload: MeshPayload) -> Self {
        let mut mesh = Mesh::from(payload.base);
        mesh.lods = match payload.lods {
            MeshLodPayload::None => Vec::new(),
            MeshLodPayload::Embedded(levels) => levels.into_iter().map(Into::into).collect(),
            MeshLodPayload::Reference(levels) => levels.into_iter().map(reference_lod).collect(),
        };
        mesh
    }
}

impl From<&Mesh> for MeshBodyPayload {
    fn from(mesh: &Mesh) -> Self {
        let attributes = match mesh.vertex_format {
            MeshVertexAttributes::Position => MeshVertexPayload::Position,
            MeshVertexAttributes::PositionNormal => MeshVertexPayload::PositionNormal {
                normals: mesh.normals.clone(),
            },
            MeshVertexAttributes::PositionNormalUV => MeshVertexPayload::PositionNormalUV {
                normals: mesh.normals.clone(),
                uvs: mesh.uvs.clone(),
            },
        };
        Self {
            positions: mesh.positions.clone(),
            attributes,
            uv_sets: mesh.uv_sets.clone(),
            colors: mesh.colors.iter().map(|c| [c.r, c.g, c.b, c.a]).collect(),
            tangents: mesh.tangents.clone(),
            indices: mesh.indices.clone(),
            bounds: mesh.bounds,
        }
    }
}

impl From<MeshBodyPayload> for Mesh {
    fn from(payload: MeshBodyPayload) -> Self {
        let (vertex_format, normals, uvs) = match payload.attributes {
            MeshVertexPayload::Position => (MeshVertexAttributes::Position, Vec::new(), Vec::new()),
            MeshVertexPayload::PositionNormal { normals } => {
                (MeshVertexAttributes::PositionNormal, normals, Vec::new())
            }
            MeshVertexPayload::PositionNormalUV { normals, uvs } => {
                (MeshVertexAttributes::PositionNormalUV, normals, uvs)
            }
        };
        Self {
            positions: payload.positions,
            normals,
            uvs,
            uv_sets: payload.uv_sets,
            colors: payload
                .colors
                .into_iter()
                .map(|[r, g, b, a]| acacia_core::Color::new(r, g, b, a))
                .collect(),
            tangents: payload.tangents,
            indices: payload.indices,
            bounds: payload.bounds,
            vertex_format,
            lods: Vec::new(),
        }
    }
}

impl From<&LodLevel> for MeshLodLevelPayload {
    fn from(level: &LodLevel) -> Self {
        Self {
            mesh: (&level.mesh).into(),
            screen_threshold: level.screen_threshold,
            source_vertices: level.source_vertices.clone(),
        }
    }
}

impl From<MeshLodLevelPayload> for LodLevel {
    fn from(level: MeshLodLevelPayload) -> Self {
        Self {
            mesh: level.mesh.into(),
            screen_threshold: level.screen_threshold,
            source_vertices: level.source_vertices,
        }
    }
}

impl From<&LodLevel> for MeshLodReferencePayload {
    fn from(level: &LodLevel) -> Self {
        Self {
            screen_threshold: level.screen_threshold,
            source_vertices: level.source_vertices.clone(),
        }
    }
}

fn reference_lod(level: MeshLodReferencePayload) -> LodLevel {
    LodLevel {
        mesh: Mesh {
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
        },
        screen_threshold: level.screen_threshold,
        source_vertices: level.source_vertices,
    }
}

/// Serialize a mesh into the typed payload envelope that [`MeshLoader`] reads.
pub fn encode_mesh(mesh: &Mesh) -> Result<Vec<u8>, acacia_binary::BinaryError> {
    typed_payload::encode(Mesh::TYPE_NAME, &MeshPayload::from(mesh))
}

/// Serialize a base mesh plus a reference-only LOD table into a typed payload.
///
/// The base mesh's own geometry is written, but its `lods` field is ignored.
/// Each of `levels` is written as its threshold and source vertices only: its
/// geometry is stored in a separate subasset.
pub fn encode_mesh_with_lod_refs(base: &Mesh, levels: &[LodLevel]) -> Result<Vec<u8>, acacia_binary::BinaryError> {
    let payload = MeshPayload {
        base: base.into(),
        lods: MeshLodPayload::Reference(levels.iter().map(Into::into).collect()),
    };
    typed_payload::encode(Mesh::TYPE_NAME, &payload)
}

// ---------------------------------------------------------------------------
// MeshPlugin
// ---------------------------------------------------------------------------

pub struct MeshPlugin;

impl Plugin for MeshPlugin {
    fn build(&self, app: &mut App) {
        let mut server = app.world.resource_mut::<AssetServer>();
        server.register_loader(MeshLoader);
    }
}

pub mod script;

#[cfg(test)]
#[path = "tests/lib/mod.rs"]
mod tests;
