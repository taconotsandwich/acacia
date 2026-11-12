#![forbid(unsafe_code)]

mod loader;
pub mod lod;
pub mod primitives;
pub mod vertex;

use acacia_app::{App, Plugin};
use acacia_binary::typed_payload;
use acacia_core::{Asset, Resource};
use acacia_loader::server::AssetServer;
use serde::{Deserialize, Serialize};

pub use loader::MeshLoader;
pub use lod::{LodGenConfig, LodGenError, LodGroup, LodLevel, generate_lods};
pub use primitives::{capsule_mesh, cube_mesh, plane_mesh, sphere_mesh};
pub use vertex::{
    SURFACE_VERTEX_STRIDE, SurfaceVertex, VertexFormat, generate_normals, generate_tangents,
    orthonormalize_tangent,
};

// ---------------------------------------------------------------------------
// BoundingBox
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BoundingBox {
    pub min: [f32; 3],
    pub max: [f32; 3],
}

// ---------------------------------------------------------------------------
// Mesh
// ---------------------------------------------------------------------------

/// CPU-side mesh data. GPU upload is deferred to the render graph phase.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Mesh {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub uvs: Vec<[f32; 2]>,
    pub uv_sets: Vec<Vec<[f32; 2]>>,
    pub colors: Vec<[f32; 4]>,
    pub tangents: Vec<[f32; 4]>,
    pub indices: Vec<u32>,
    pub bounds: BoundingBox,
    pub vertex_format: VertexFormat,
    /// Decimated levels of detail, ordered highest detail first. Empty when no
    /// LODs were generated. A LOD level's own `mesh.lods` is always empty: LODs
    /// are never nested inside LODs.
    #[serde(default)]
    pub lods: Vec<LodLevel>,
}

impl Resource for Mesh {}
impl Asset for Mesh {
    const TYPE_NAME: &'static str = "acacia.mesh.mesh";
}

impl Mesh {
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

    /// Interleave vertex data into canonical `SurfaceVertex` bytes for GPU upload.
    pub fn interleaved_vertex_data(&self) -> Vec<u8> {
        SurfaceVertex::encode(&self.surface_vertices())
    }

    /// Return the canonical GPU vertex buffer layout used for every mesh format.
    pub fn vertex_buffer_layout(&self) -> acacia_gpu::api::VertexBufferLayout<'static> {
        SurfaceVertex::layout()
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
    attributes: MeshVertexAttributes,
    uv_sets: Vec<Vec<[f32; 2]>>,
    colors: Vec<[f32; 4]>,
    tangents: Vec<[f32; 4]>,
    indices: Vec<u32>,
    bounds: BoundingBox,
}

#[derive(Serialize, Deserialize)]
enum MeshVertexAttributes {
    Position,
    PositionNormal {
        normals: Vec<[f32; 3]>,
    },
    PositionNormalUv {
        normals: Vec<[f32; 3]>,
        uvs: Vec<[f32; 2]>,
    },
}

#[derive(Serialize, Deserialize)]
enum MeshLodPayload {
    None,
    Embedded(Vec<MeshLodLevelPayload>),
    Reference(Vec<f32>),
}

#[derive(Serialize, Deserialize)]
struct MeshLodLevelPayload {
    mesh: MeshBodyPayload,
    screen_threshold: f32,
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
            MeshLodPayload::Reference(thresholds) => {
                thresholds.into_iter().map(reference_lod).collect()
            }
        };
        mesh
    }
}

impl From<&Mesh> for MeshBodyPayload {
    fn from(mesh: &Mesh) -> Self {
        let attributes = match mesh.vertex_format {
            VertexFormat::Position => MeshVertexAttributes::Position,
            VertexFormat::PositionNormal => MeshVertexAttributes::PositionNormal {
                normals: mesh.normals.clone(),
            },
            VertexFormat::PositionNormalUv => MeshVertexAttributes::PositionNormalUv {
                normals: mesh.normals.clone(),
                uvs: mesh.uvs.clone(),
            },
        };
        Self {
            positions: mesh.positions.clone(),
            attributes,
            uv_sets: mesh.uv_sets.clone(),
            colors: mesh.colors.clone(),
            tangents: mesh.tangents.clone(),
            indices: mesh.indices.clone(),
            bounds: mesh.bounds.clone(),
        }
    }
}

impl From<MeshBodyPayload> for Mesh {
    fn from(payload: MeshBodyPayload) -> Self {
        let (vertex_format, normals, uvs) = match payload.attributes {
            MeshVertexAttributes::Position => (VertexFormat::Position, Vec::new(), Vec::new()),
            MeshVertexAttributes::PositionNormal { normals } => {
                (VertexFormat::PositionNormal, normals, Vec::new())
            }
            MeshVertexAttributes::PositionNormalUv { normals, uvs } => {
                (VertexFormat::PositionNormalUv, normals, uvs)
            }
        };
        Self {
            positions: payload.positions,
            normals,
            uvs,
            uv_sets: payload.uv_sets,
            colors: payload.colors,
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
        }
    }
}

impl From<MeshLodLevelPayload> for LodLevel {
    fn from(level: MeshLodLevelPayload) -> Self {
        Self {
            mesh: level.mesh.into(),
            screen_threshold: level.screen_threshold,
        }
    }
}

fn reference_lod(screen_threshold: f32) -> LodLevel {
    LodLevel {
        mesh: Mesh {
            positions: Vec::new(),
            normals: Vec::new(),
            uvs: Vec::new(),
            uv_sets: Vec::new(),
            colors: Vec::new(),
            tangents: Vec::new(),
            indices: Vec::new(),
            bounds: BoundingBox {
                min: [0.0; 3],
                max: [0.0; 3],
            },
            vertex_format: VertexFormat::Position,
            lods: Vec::new(),
        },
        screen_threshold,
    }
}

/// Serialize a mesh into the typed payload envelope that [`MeshLoader`] reads.
pub fn encode_mesh(mesh: &Mesh) -> Result<Vec<u8>, acacia_binary::BinaryError> {
    typed_payload::encode(Mesh::TYPE_NAME, &MeshPayload::from(mesh))
}

/// Serialize a base mesh plus a reference-only LOD table into a typed payload.
///
/// The base mesh's own geometry is written, but its `lods` field is ignored.
/// Each threshold represents geometry stored in a separate subasset.
pub fn encode_mesh_with_lod_refs(
    base: &Mesh,
    thresholds: &[f32],
) -> Result<Vec<u8>, acacia_binary::BinaryError> {
    let payload = MeshPayload {
        base: base.into(),
        lods: MeshLodPayload::Reference(thresholds.to_vec()),
    };
    typed_payload::encode(Mesh::TYPE_NAME, &payload)
}

// ---------------------------------------------------------------------------
// MeshPlugin
// ---------------------------------------------------------------------------

pub struct MeshPlugin;

impl Plugin for MeshPlugin {
    fn build(&self, app: &mut App) {
        let server = app.world.resource_mut::<AssetServer>();
        server.register_loader(MeshLoader);
    }
}

#[cfg(test)]
#[path = "tests/lib/mod.rs"]
mod tests;
