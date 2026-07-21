mod loader;
pub mod lod;
pub mod primitives;
pub mod vertex;

use acacia_app::{App, Plugin};
use acacia_core::{Asset, Resource};
use acacia_loader::server::AssetServer;
use acacia_loader::AssetError;
use serde::{Deserialize, Serialize};

pub use loader::MeshLoader;
pub use lod::{generate_lods, LodGenConfig, LodGroup, LodLevel};
pub use primitives::{capsule_mesh, cube_mesh, plane_mesh, sphere_mesh};
pub use vertex::{
    generate_normals, generate_tangents, orthonormalize_tangent, SurfaceVertex, VertexFormat,
    SURFACE_VERTEX_STRIDE,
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
impl Asset for Mesh {}

impl Mesh {
    pub fn vertex_count(&self) -> usize {
        self.positions.len()
    }

    pub fn index_count(&self) -> usize {
        self.indices.len()
    }

    /// Interleave vertex data into a contiguous byte buffer for GPU upload.
    /// Layout depends on `vertex_format`:
    /// - Position:         [f32;3] per vertex (12 bytes stride)
    /// - PositionNormal:   [f32;3]+[f32;3] per vertex (24 bytes stride)
    /// - PositionNormalUv: canonical `SurfaceVertex` data (64 bytes stride)
    pub fn interleaved_vertex_data(&self) -> Vec<u8> {
        if self.vertex_format == VertexFormat::PositionNormalUv {
            return self
                .surface_vertices()
                .map(|vertices| SurfaceVertex::encode(&vertices))
                .unwrap_or_default();
        }

        let stride = self.vertex_buffer_stride();
        let count = self.positions.len();
        let mut buf = Vec::with_capacity(count * stride);
        for i in 0..count {
            buf.extend_from_slice(bytemuck::bytes_of(&self.positions[i]));
            if matches!(
                self.vertex_format,
                VertexFormat::PositionNormal | VertexFormat::PositionNormalUv
            ) {
                buf.extend_from_slice(bytemuck::bytes_of(&self.normals[i]));
            }
        }
        buf
    }

    /// Return the GPU vertex buffer layout matching this mesh's vertex format.
    pub fn vertex_buffer_layout(&self) -> acacia_gpu::api::VertexBufferLayout<'static> {
        match self.vertex_format {
            VertexFormat::Position => acacia_gpu::api::VertexBufferLayout {
                array_stride: 12,
                step_mode: acacia_gpu::api::VertexStepMode::Vertex,
                attributes: &[acacia_gpu::api::VertexAttribute {
                    format: acacia_gpu::api::VertexFormat::Float32x3,
                    offset: 0,
                    shader_location: 0,
                }],
            },
            VertexFormat::PositionNormal => acacia_gpu::api::VertexBufferLayout {
                array_stride: 24,
                step_mode: acacia_gpu::api::VertexStepMode::Vertex,
                attributes: &[
                    acacia_gpu::api::VertexAttribute {
                        format: acacia_gpu::api::VertexFormat::Float32x3,
                        offset: 0,
                        shader_location: 0,
                    },
                    acacia_gpu::api::VertexAttribute {
                        format: acacia_gpu::api::VertexFormat::Float32x3,
                        offset: 12,
                        shader_location: 1,
                    },
                ],
            },
            VertexFormat::PositionNormalUv => SurfaceVertex::layout(),
        }
    }

    fn vertex_buffer_stride(&self) -> usize {
        match self.vertex_format {
            VertexFormat::Position => 12,
            VertexFormat::PositionNormal => 24,
            VertexFormat::PositionNormalUv => SURFACE_VERTEX_STRIDE as usize,
        }
    }
}

// ---------------------------------------------------------------------------
// MeshLoader
// ---------------------------------------------------------------------------

const MESH_MAGIC: &[u8; 4] = b"ACM1";
const MESH_ENVELOPE_SIZE: usize = 8;

/// Which trailing LOD section (if any) follows the base mesh body.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LodSection {
    None = 0,
    Embedded = 1,
    Reference = 2,
}

impl LodSection {
    fn from_byte(value: u8) -> Result<Self, AssetError> {
        match value {
            0 => Ok(Self::None),
            1 => Ok(Self::Embedded),
            2 => Ok(Self::Reference),
            _ => Err(AssetError::Deserialize(format!(
                "unknown mesh LOD storage mode: {value}"
            ))),
        }
    }
}

/// An empty mesh body used as a placeholder for reference-only LOD
/// levels, whose real geometry is loaded from a separate subasset.
fn empty_mesh() -> Mesh {
    Mesh {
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
    }
}

/// Decode a single mesh body (format byte through bounds) starting at
/// `*offset`, advancing it past the body. The returned mesh has an empty
/// `lods` field; callers populate LODs separately. This mirrors the bytes
/// written by `encode_mesh_body`.
fn decode_mesh_body(bytes: &[u8], offset: &mut usize) -> Result<Mesh, AssetError> {
    if *offset + 4 > bytes.len() {
        return Err(AssetError::Deserialize("truncated mesh body header".into()));
    }
    let format_byte = bytes[*offset];
    let vertex_format = match format_byte {
        0 => VertexFormat::Position,
        1 => VertexFormat::PositionNormal,
        2 => VertexFormat::PositionNormalUv,
        _ => {
            return Err(AssetError::Deserialize(format!(
                "unknown vertex format: {format_byte}"
            )))
        }
    };
    // Skip the format byte plus 3 bytes of alignment padding.
    *offset += 4;

    let vertex_count = read_u32(bytes, offset)? as usize;
    let index_count = read_u32(bytes, offset)? as usize;
    let tangent_count = read_u32(bytes, offset)? as usize;
    let color_count = read_u32(bytes, offset)? as usize;
    let uv_set_count = read_u32(bytes, offset)? as usize;

    let positions = read_f32x3_array(bytes, offset, vertex_count)?;

    let normals = if matches!(
        vertex_format,
        VertexFormat::PositionNormal | VertexFormat::PositionNormalUv
    ) {
        read_f32x3_array(bytes, offset, vertex_count)?
    } else {
        Vec::new()
    };

    let uvs = if vertex_format == VertexFormat::PositionNormalUv {
        read_f32x2_array(bytes, offset, vertex_count)?
    } else {
        Vec::new()
    };

    let tangents = read_f32x4_array(bytes, offset, tangent_count)?;
    let colors = read_f32x4_array(bytes, offset, color_count)?;
    let mut uv_sets = Vec::with_capacity(uv_set_count);
    for _ in 0..uv_set_count {
        let count = read_u32(bytes, offset)? as usize;
        uv_sets.push(read_f32x2_array(bytes, offset, count)?);
    }
    let indices = read_u32_array(bytes, offset, index_count)?;

    if *offset + 24 > bytes.len() {
        return Err(AssetError::Deserialize("missing bounds data".into()));
    }
    let min = read_f32x3(bytes, offset);
    let max = read_f32x3(bytes, offset);
    let bounds = BoundingBox { min, max };

    Ok(Mesh {
        positions,
        normals,
        uvs,
        uv_sets,
        colors,
        tangents,
        indices,
        bounds,
        vertex_format,
        lods: Vec::new(),
    })
}

fn read_f32x3(bytes: &[u8], offset: &mut usize) -> [f32; 3] {
    let x = f32::from_le_bytes([
        bytes[*offset],
        bytes[*offset + 1],
        bytes[*offset + 2],
        bytes[*offset + 3],
    ]);
    let y = f32::from_le_bytes([
        bytes[*offset + 4],
        bytes[*offset + 5],
        bytes[*offset + 6],
        bytes[*offset + 7],
    ]);
    let z = f32::from_le_bytes([
        bytes[*offset + 8],
        bytes[*offset + 9],
        bytes[*offset + 10],
        bytes[*offset + 11],
    ]);
    *offset += 12;
    [x, y, z]
}

fn read_u32(bytes: &[u8], offset: &mut usize) -> Result<u32, AssetError> {
    if *offset + 4 > bytes.len() {
        return Err(AssetError::Deserialize("truncated mesh header".into()));
    }
    let value = u32::from_le_bytes([
        bytes[*offset],
        bytes[*offset + 1],
        bytes[*offset + 2],
        bytes[*offset + 3],
    ]);
    *offset += 4;
    Ok(value)
}

/// Read a single little-endian `f32` at `*offset`, advancing past it.
/// `what` names the field for the truncation error message.
fn read_f32(bytes: &[u8], offset: &mut usize, what: &str) -> Result<f32, AssetError> {
    if *offset + 4 > bytes.len() {
        return Err(AssetError::Deserialize(what.into()));
    }
    let value = f32::from_le_bytes([
        bytes[*offset],
        bytes[*offset + 1],
        bytes[*offset + 2],
        bytes[*offset + 3],
    ]);
    *offset += 4;
    Ok(value)
}

fn read_f32x3_array(
    bytes: &[u8],
    offset: &mut usize,
    count: usize,
) -> Result<Vec<[f32; 3]>, AssetError> {
    let needed = count * 12;
    if *offset + needed > bytes.len() {
        return Err(AssetError::Deserialize(
            "truncated position/normal data".into(),
        ));
    }
    let mut result = Vec::with_capacity(count);
    for _ in 0..count {
        result.push(read_f32x3(bytes, offset));
    }
    Ok(result)
}

fn read_f32x4_array(
    bytes: &[u8],
    offset: &mut usize,
    count: usize,
) -> Result<Vec<[f32; 4]>, AssetError> {
    let needed = count * 16;
    if *offset + needed > bytes.len() {
        return Err(AssetError::Deserialize("truncated f32x4 data".into()));
    }
    let mut result = Vec::with_capacity(count);
    for _ in 0..count {
        let x = f32::from_le_bytes([
            bytes[*offset],
            bytes[*offset + 1],
            bytes[*offset + 2],
            bytes[*offset + 3],
        ]);
        let y = f32::from_le_bytes([
            bytes[*offset + 4],
            bytes[*offset + 5],
            bytes[*offset + 6],
            bytes[*offset + 7],
        ]);
        let z = f32::from_le_bytes([
            bytes[*offset + 8],
            bytes[*offset + 9],
            bytes[*offset + 10],
            bytes[*offset + 11],
        ]);
        let w = f32::from_le_bytes([
            bytes[*offset + 12],
            bytes[*offset + 13],
            bytes[*offset + 14],
            bytes[*offset + 15],
        ]);
        *offset += 16;
        result.push([x, y, z, w]);
    }
    Ok(result)
}

fn read_f32x2_array(
    bytes: &[u8],
    offset: &mut usize,
    count: usize,
) -> Result<Vec<[f32; 2]>, AssetError> {
    let needed = count * 8;
    if *offset + needed > bytes.len() {
        return Err(AssetError::Deserialize("truncated UV data".into()));
    }
    let mut result = Vec::with_capacity(count);
    for _ in 0..count {
        let u = f32::from_le_bytes([
            bytes[*offset],
            bytes[*offset + 1],
            bytes[*offset + 2],
            bytes[*offset + 3],
        ]);
        let v = f32::from_le_bytes([
            bytes[*offset + 4],
            bytes[*offset + 5],
            bytes[*offset + 6],
            bytes[*offset + 7],
        ]);
        *offset += 8;
        result.push([u, v]);
    }
    Ok(result)
}

fn read_u32_array(bytes: &[u8], offset: &mut usize, count: usize) -> Result<Vec<u32>, AssetError> {
    let needed = count * 4;
    if *offset + needed > bytes.len() {
        return Err(AssetError::Deserialize("truncated index data".into()));
    }
    let mut result = Vec::with_capacity(count);
    for _ in 0..count {
        let v = u32::from_le_bytes([
            bytes[*offset],
            bytes[*offset + 1],
            bytes[*offset + 2],
            bytes[*offset + 3],
        ]);
        *offset += 4;
        result.push(v);
    }
    Ok(result)
}

/// Serialize a Mesh into the binary format that MeshLoader can read.
///
/// The sole ACM1 envelope records whether the trailing LOD data is absent or
/// embeds complete level geometry.
pub fn encode_mesh(mesh: &Mesh) -> Vec<u8> {
    let mut buf = Vec::with_capacity(encoded_mesh_len(mesh));
    buf.extend_from_slice(MESH_MAGIC);
    let lod_section = if mesh.lods.is_empty() {
        LodSection::None
    } else {
        LodSection::Embedded
    };
    buf.push(lod_section as u8);
    buf.extend_from_slice(&[0, 0, 0]);
    encode_mesh_body(mesh, &mut buf);
    if matches!(lod_section, LodSection::Embedded) {
        buf.extend_from_slice(&(mesh.lods.len() as u32).to_le_bytes());
        for level in &mesh.lods {
            buf.extend_from_slice(&level.screen_threshold.to_le_bytes());
            encode_mesh_body(&level.mesh, &mut buf);
        }
    }
    buf
}

/// Serialize a base mesh plus a reference-only LOD table into ACM1.
///
/// The base mesh's own geometry is written, but its `lods` field is ignored:
/// instead, `thresholds` becomes a reference table of one `screen_threshold`
/// per LOD level with NO embedded geometry. The geometry for each level is
/// expected to live in a separate subasset; this keeps the base asset small
/// and avoids duplicating decimated meshes. Decoding repopulates
/// `Mesh::lods` with `thresholds.len()` threshold-only placeholder levels so
/// the runtime can read the LOD count from `mesh.lods.len()`.
pub fn encode_mesh_with_lod_refs(base: &Mesh, thresholds: &[f32]) -> Vec<u8> {
    let mut buf = Vec::with_capacity(encoded_mesh_with_lod_refs_len(base, thresholds.len()));
    buf.extend_from_slice(MESH_MAGIC);
    buf.push(LodSection::Reference as u8);
    buf.extend_from_slice(&[0, 0, 0]);
    encode_mesh_body(base, &mut buf);
    buf.extend_from_slice(&(thresholds.len() as u32).to_le_bytes());
    for threshold in thresholds {
        buf.extend_from_slice(&threshold.to_le_bytes());
    }
    buf
}

fn encoded_mesh_len(mesh: &Mesh) -> usize {
    let body_len = encoded_mesh_body_len(mesh);
    if mesh.lods.is_empty() {
        MESH_ENVELOPE_SIZE + body_len
    } else {
        MESH_ENVELOPE_SIZE
            + body_len
            + 4
            + mesh
                .lods
                .iter()
                .map(|level| 4 + encoded_mesh_body_len(&level.mesh))
                .sum::<usize>()
    }
}

fn encoded_mesh_with_lod_refs_len(base: &Mesh, threshold_count: usize) -> usize {
    MESH_ENVELOPE_SIZE + encoded_mesh_body_len(base) + 4 + threshold_count * 4
}

fn encoded_mesh_body_len(mesh: &Mesh) -> usize {
    let normal_bytes = if matches!(
        mesh.vertex_format,
        VertexFormat::PositionNormal | VertexFormat::PositionNormalUv
    ) {
        mesh.normals.len() * 12
    } else {
        0
    };
    let uv_bytes = if mesh.vertex_format == VertexFormat::PositionNormalUv {
        mesh.uvs.len() * 8
    } else {
        0
    };
    let uv_set_bytes = mesh
        .uv_sets
        .iter()
        .map(|uv_set| 4 + uv_set.len() * 8)
        .sum::<usize>();

    24 + mesh.positions.len() * 12
        + normal_bytes
        + uv_bytes
        + mesh.tangents.len() * 16
        + mesh.colors.len() * 16
        + uv_set_bytes
        + mesh.indices.len() * 4
        + 24
}

/// Append a mesh body (format byte through bounds, no magic, no LOD section)
/// to `buf`. This is the unit that `decode_mesh_body` reads back.
fn encode_mesh_body(mesh: &Mesh, buf: &mut Vec<u8>) {
    let format_byte: u8 = match mesh.vertex_format {
        VertexFormat::Position => 0,
        VertexFormat::PositionNormal => 1,
        VertexFormat::PositionNormalUv => 2,
    };
    buf.push(format_byte);
    buf.extend_from_slice(&[0, 0, 0]); // padding to align

    buf.extend_from_slice(&(mesh.positions.len() as u32).to_le_bytes());
    buf.extend_from_slice(&(mesh.indices.len() as u32).to_le_bytes());
    buf.extend_from_slice(&(mesh.tangents.len() as u32).to_le_bytes());
    buf.extend_from_slice(&(mesh.colors.len() as u32).to_le_bytes());
    buf.extend_from_slice(&(mesh.uv_sets.len() as u32).to_le_bytes());

    for p in &mesh.positions {
        for f in p {
            buf.extend_from_slice(&f.to_le_bytes());
        }
    }

    if matches!(
        mesh.vertex_format,
        VertexFormat::PositionNormal | VertexFormat::PositionNormalUv
    ) {
        for n in &mesh.normals {
            for f in n {
                buf.extend_from_slice(&f.to_le_bytes());
            }
        }
    }

    if mesh.vertex_format == VertexFormat::PositionNormalUv {
        for uv in &mesh.uvs {
            for f in uv {
                buf.extend_from_slice(&f.to_le_bytes());
            }
        }
    }

    for tangent in &mesh.tangents {
        for f in tangent {
            buf.extend_from_slice(&f.to_le_bytes());
        }
    }
    for color in &mesh.colors {
        for f in color {
            buf.extend_from_slice(&f.to_le_bytes());
        }
    }
    for uv_set in &mesh.uv_sets {
        buf.extend_from_slice(&(uv_set.len() as u32).to_le_bytes());
        for uv in uv_set {
            for f in uv {
                buf.extend_from_slice(&f.to_le_bytes());
            }
        }
    }

    for idx in &mesh.indices {
        buf.extend_from_slice(&idx.to_le_bytes());
    }

    for f in &mesh.bounds.min {
        buf.extend_from_slice(&f.to_le_bytes());
    }
    for f in &mesh.bounds.max {
        buf.extend_from_slice(&f.to_le_bytes());
    }
}

// ---------------------------------------------------------------------------
// MeshPlugin
// ---------------------------------------------------------------------------

pub struct MeshPlugin;

impl Plugin for MeshPlugin {
    fn build(&self, app: &mut App) {
        let server = app.world.resource_mut::<AssetServer>();
        server.register_loader(MeshLoader);
        server.register_fallback(primitives::cube_mesh());
    }
}

#[cfg(test)]
mod tests;
