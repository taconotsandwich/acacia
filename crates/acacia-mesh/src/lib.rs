pub mod lod;
pub mod primitives;

use acacia_app::{App, Plugin};
use acacia_core::{Asset, Resource};
use acacia_loader::server::AssetServer;
use acacia_loader::{AssetError, AssetLoader, LoadContext};
use serde::{Deserialize, Serialize};

pub use lod::{LodGroup, LodLevel};
pub use primitives::{capsule_mesh, cube_mesh, plane_mesh, sphere_mesh};

// ---------------------------------------------------------------------------
// VertexFormat
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum VertexFormat {
    Position,
    PositionNormal,
    PositionNormalUv,
}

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
    /// - PositionNormalUv: [f32;3]+[f32;3]+[f32;2]+[f32;4] per vertex (48 bytes stride)
    pub fn interleaved_vertex_data(&self) -> Vec<u8> {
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
            if self.vertex_format == VertexFormat::PositionNormalUv {
                buf.extend_from_slice(bytemuck::bytes_of(&self.uvs[i]));
                let color = self.colors.get(i).copied().unwrap_or([1.0, 1.0, 1.0, 1.0]);
                buf.extend_from_slice(bytemuck::bytes_of(&color));
            }
        }
        buf
    }

    /// Return the wgpu vertex buffer layout matching this mesh's vertex format.
    pub fn vertex_buffer_layout(&self) -> wgpu::VertexBufferLayout<'static> {
        match self.vertex_format {
            VertexFormat::Position => wgpu::VertexBufferLayout {
                array_stride: 12,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &[wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x3,
                    offset: 0,
                    shader_location: 0,
                }],
            },
            VertexFormat::PositionNormal => wgpu::VertexBufferLayout {
                array_stride: 24,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &[
                    wgpu::VertexAttribute {
                        format: wgpu::VertexFormat::Float32x3,
                        offset: 0,
                        shader_location: 0,
                    },
                    wgpu::VertexAttribute {
                        format: wgpu::VertexFormat::Float32x3,
                        offset: 12,
                        shader_location: 1,
                    },
                ],
            },
            VertexFormat::PositionNormalUv => wgpu::VertexBufferLayout {
                array_stride: 48,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &[
                    wgpu::VertexAttribute {
                        format: wgpu::VertexFormat::Float32x3,
                        offset: 0,
                        shader_location: 0,
                    },
                    wgpu::VertexAttribute {
                        format: wgpu::VertexFormat::Float32x3,
                        offset: 12,
                        shader_location: 1,
                    },
                    wgpu::VertexAttribute {
                        format: wgpu::VertexFormat::Float32x2,
                        offset: 24,
                        shader_location: 2,
                    },
                    wgpu::VertexAttribute {
                        format: wgpu::VertexFormat::Float32x4,
                        offset: 32,
                        shader_location: 3,
                    },
                ],
            },
        }
    }

    fn vertex_buffer_stride(&self) -> usize {
        match self.vertex_format {
            VertexFormat::Position => 12,
            VertexFormat::PositionNormal => 24,
            VertexFormat::PositionNormalUv => 48,
        }
    }
}

pub fn generate_tangents(
    positions: &[[f32; 3]],
    normals: &[[f32; 3]],
    uvs: &[[f32; 2]],
    indices: &[u32],
) -> Vec<[f32; 4]> {
    if positions.is_empty()
        || normals.len() != positions.len()
        || uvs.len() != positions.len()
        || indices.len() < 3
    {
        return Vec::new();
    }

    let mut accum = vec![[0.0_f32; 3]; positions.len()];
    for triangle in indices.chunks(3) {
        if triangle.len() != 3 {
            continue;
        }
        let i0 = triangle[0] as usize;
        let i1 = triangle[1] as usize;
        let i2 = triangle[2] as usize;
        if i0 >= positions.len() || i1 >= positions.len() || i2 >= positions.len() {
            continue;
        }

        let p0 = positions[i0];
        let p1 = positions[i1];
        let p2 = positions[i2];
        let uv0 = uvs[i0];
        let uv1 = uvs[i1];
        let uv2 = uvs[i2];

        let e1 = sub3(p1, p0);
        let e2 = sub3(p2, p0);
        let duv1 = [uv1[0] - uv0[0], uv1[1] - uv0[1]];
        let duv2 = [uv2[0] - uv0[0], uv2[1] - uv0[1]];
        let det = duv1[0] * duv2[1] - duv1[1] * duv2[0];
        if det.abs() <= f32::EPSILON {
            continue;
        }
        let inv_det = 1.0 / det;
        let tangent = [
            (e1[0] * duv2[1] - e2[0] * duv1[1]) * inv_det,
            (e1[1] * duv2[1] - e2[1] * duv1[1]) * inv_det,
            (e1[2] * duv2[1] - e2[2] * duv1[1]) * inv_det,
        ];
        accum[i0] = add3(accum[i0], tangent);
        accum[i1] = add3(accum[i1], tangent);
        accum[i2] = add3(accum[i2], tangent);
    }

    accum
        .into_iter()
        .zip(normals.iter().copied())
        .map(|(tangent, normal)| {
            let projected = sub3(tangent, mul3(normal, dot3(normal, tangent)));
            let normalized = normalize3(projected).unwrap_or_else(|| fallback_tangent(normal));
            [normalized[0], normalized[1], normalized[2], 1.0]
        })
        .collect()
}

fn fallback_tangent(normal: [f32; 3]) -> [f32; 3] {
    let axis = if normal[1].abs() < 0.95 {
        [0.0, 1.0, 0.0]
    } else {
        [1.0, 0.0, 0.0]
    };
    normalize3(cross3(axis, normal)).unwrap_or([1.0, 0.0, 0.0])
}

fn add3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn sub3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn mul3(a: [f32; 3], scale: f32) -> [f32; 3] {
    [a[0] * scale, a[1] * scale, a[2] * scale]
}

fn dot3(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn normalize3(value: [f32; 3]) -> Option<[f32; 3]> {
    let length_squared = dot3(value, value);
    if !length_squared.is_finite() || length_squared <= f32::EPSILON {
        return None;
    }
    let inv_len = 1.0 / length_squared.sqrt();
    Some(mul3(value, inv_len))
}

// ---------------------------------------------------------------------------
// MeshLoader
// ---------------------------------------------------------------------------

const MESH_MAGIC: &[u8; 4] = b"ACM2";

/// Loads a `Mesh` from Acacia mesh binary data.
pub struct MeshLoader;

impl AssetLoader for MeshLoader {
    type Asset = Mesh;

    fn load(&self, bytes: &[u8], _ctx: &mut LoadContext) -> Result<Mesh, AssetError> {
        if bytes.len() < 32 {
            return Err(AssetError::Deserialize("mesh data too short".into()));
        }
        if &bytes[0..4] != MESH_MAGIC {
            return Err(AssetError::Deserialize(
                "mesh data has invalid Acacia mesh magic".into(),
            ));
        }

        let format_byte = bytes[4];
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

        let mut offset = 8;
        let vertex_count = read_u32(bytes, &mut offset)? as usize;
        let index_count = read_u32(bytes, &mut offset)? as usize;
        let tangent_count = read_u32(bytes, &mut offset)? as usize;
        let color_count = read_u32(bytes, &mut offset)? as usize;
        let uv_set_count = read_u32(bytes, &mut offset)? as usize;

        let positions = read_f32x3_array(bytes, &mut offset, vertex_count)?;

        let normals = if matches!(
            vertex_format,
            VertexFormat::PositionNormal | VertexFormat::PositionNormalUv
        ) {
            read_f32x3_array(bytes, &mut offset, vertex_count)?
        } else {
            Vec::new()
        };

        let uvs = if vertex_format == VertexFormat::PositionNormalUv {
            read_f32x2_array(bytes, &mut offset, vertex_count)?
        } else {
            Vec::new()
        };

        let tangents = read_f32x4_array(bytes, &mut offset, tangent_count)?;
        let colors = read_f32x4_array(bytes, &mut offset, color_count)?;
        let mut uv_sets = Vec::with_capacity(uv_set_count);
        for _ in 0..uv_set_count {
            let count = read_u32(bytes, &mut offset)? as usize;
            uv_sets.push(read_f32x2_array(bytes, &mut offset, count)?);
        }
        let indices = read_u32_array(bytes, &mut offset, index_count)?;

        if offset + 24 > bytes.len() {
            return Err(AssetError::Deserialize("missing bounds data".into()));
        }
        let min = read_f32x3(bytes, &mut offset);
        let max = read_f32x3(bytes, &mut offset);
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
        })
    }

    fn extensions(&self) -> &[&str] {
        &["mesh"]
    }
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
pub fn encode_mesh(mesh: &Mesh) -> Vec<u8> {
    let mut buf = Vec::new();
    buf.extend_from_slice(MESH_MAGIC);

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

    buf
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

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_core::AssetId;

    fn sample_mesh() -> Mesh {
        let uvs = vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]];
        Mesh {
            positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
            normals: vec![[0.0, 0.0, 1.0], [0.0, 0.0, 1.0], [0.0, 0.0, 1.0]],
            uvs: uvs.clone(),
            uv_sets: vec![uvs],
            colors: vec![[1.0, 0.0, 0.0, 1.0]; 3],
            tangents: vec![[1.0, 0.0, 0.0, 1.0]; 3],
            indices: vec![0, 1, 2],
            bounds: BoundingBox {
                min: [0.0, 0.0, 0.0],
                max: [1.0, 1.0, 0.0],
            },
            vertex_format: VertexFormat::PositionNormalUv,
        }
    }

    #[test]
    fn mesh_loader_round_trip() {
        let mesh = sample_mesh();
        let bytes = encode_mesh(&mesh);
        let loader = MeshLoader;
        let mut ctx = LoadContext::new(AssetId::new());
        let loaded = loader.load(&bytes, &mut ctx).expect("should load");
        assert_eq!(loaded.positions, mesh.positions);
        assert_eq!(loaded.normals, mesh.normals);
        assert_eq!(loaded.uvs, mesh.uvs);
        assert_eq!(loaded.uv_sets, mesh.uv_sets);
        assert_eq!(loaded.colors, mesh.colors);
        assert_eq!(loaded.tangents, mesh.tangents);
        assert_eq!(loaded.indices, mesh.indices);
        assert_eq!(loaded.vertex_format, mesh.vertex_format);
    }

    #[test]
    fn mesh_loader_position_only() {
        let mesh = Mesh {
            positions: vec![[1.0, 2.0, 3.0]],
            normals: vec![],
            uvs: vec![],
            uv_sets: Vec::new(),
            colors: Vec::new(),
            tangents: Vec::new(),
            indices: vec![0],
            bounds: BoundingBox {
                min: [1.0, 2.0, 3.0],
                max: [1.0, 2.0, 3.0],
            },
            vertex_format: VertexFormat::Position,
        };
        let bytes = encode_mesh(&mesh);
        let loader = MeshLoader;
        let mut ctx = LoadContext::new(AssetId::new());
        let loaded = loader.load(&bytes, &mut ctx).expect("should load");
        assert_eq!(loaded.positions.len(), 1);
        assert!(loaded.normals.is_empty());
        assert!(loaded.uvs.is_empty());
    }

    #[test]
    fn mesh_loader_rejects_corrupt_data() {
        let loader = MeshLoader;
        let mut ctx = LoadContext::new(AssetId::new());
        let result = loader.load(&[0, 1, 2], &mut ctx);
        assert!(result.is_err());
    }

    #[test]
    fn mesh_loader_rejects_truncated_data() {
        let mesh = sample_mesh();
        let bytes = encode_mesh(&mesh);
        let truncated = &bytes[..bytes.len() / 2];
        let loader = MeshLoader;
        let mut ctx = LoadContext::new(AssetId::new());
        let result = loader.load(truncated, &mut ctx);
        assert!(result.is_err());
    }

    #[test]
    fn mesh_vertex_and_index_count() {
        let mesh = sample_mesh();
        assert_eq!(mesh.vertex_count(), 3);
        assert_eq!(mesh.index_count(), 3);
    }

    #[test]
    fn mesh_loader_extensions() {
        let loader = MeshLoader;
        assert_eq!(loader.extensions(), &["mesh"]);
    }

    #[test]
    fn interleaved_data_position_only() {
        let mesh = Mesh {
            positions: vec![[1.0, 2.0, 3.0], [4.0, 5.0, 6.0]],
            normals: vec![],
            uvs: vec![],
            uv_sets: Vec::new(),
            colors: Vec::new(),
            tangents: Vec::new(),
            indices: vec![0, 1],
            bounds: BoundingBox {
                min: [1.0, 2.0, 3.0],
                max: [4.0, 5.0, 6.0],
            },
            vertex_format: VertexFormat::Position,
        };
        let data = mesh.interleaved_vertex_data();
        assert_eq!(data.len(), 2 * 12);
        let floats: &[f32] = bytemuck::cast_slice(&data);
        assert_eq!(floats, &[1.0, 2.0, 3.0, 4.0, 5.0, 6.0]);
    }

    #[test]
    fn interleaved_data_position_normal() {
        let mesh = Mesh {
            positions: vec![[1.0, 0.0, 0.0]],
            normals: vec![[0.0, 1.0, 0.0]],
            uvs: vec![],
            uv_sets: Vec::new(),
            colors: Vec::new(),
            tangents: Vec::new(),
            indices: vec![0],
            bounds: BoundingBox {
                min: [0.0; 3],
                max: [1.0; 3],
            },
            vertex_format: VertexFormat::PositionNormal,
        };
        let data = mesh.interleaved_vertex_data();
        assert_eq!(data.len(), 24);
        let floats: &[f32] = bytemuck::cast_slice(&data);
        assert_eq!(floats, &[1.0, 0.0, 0.0, 0.0, 1.0, 0.0]);
    }

    #[test]
    fn interleaved_data_position_normal_uv() {
        let mesh = sample_mesh();
        let data = mesh.interleaved_vertex_data();
        assert_eq!(data.len(), 3 * 48);
        let floats: &[f32] = bytemuck::cast_slice(&data);
        // First vertex: pos(0,0,0) + normal(0,0,1) + uv(0,0) + color(1,0,0,1)
        assert_eq!(
            &floats[0..12],
            &[0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0]
        );
    }

    #[test]
    fn interleaved_data_position_normal_uv_defaults_missing_color_to_white() {
        let mut mesh = sample_mesh();
        mesh.colors.clear();
        let data = mesh.interleaved_vertex_data();
        let floats: &[f32] = bytemuck::cast_slice(&data);
        assert_eq!(&floats[8..12], &[1.0, 1.0, 1.0, 1.0]);
    }

    #[test]
    fn vertex_buffer_layout_position_stride() {
        let mesh = Mesh {
            positions: vec![[0.0; 3]],
            normals: vec![],
            uvs: vec![],
            uv_sets: Vec::new(),
            colors: Vec::new(),
            tangents: Vec::new(),
            indices: vec![0],
            bounds: BoundingBox {
                min: [0.0; 3],
                max: [0.0; 3],
            },
            vertex_format: VertexFormat::Position,
        };
        let layout = mesh.vertex_buffer_layout();
        assert_eq!(layout.array_stride, 12);
        assert_eq!(layout.attributes.len(), 1);
        assert_eq!(layout.attributes[0].offset, 0);
    }

    #[test]
    fn vertex_buffer_layout_position_normal_stride() {
        let mesh = Mesh {
            positions: vec![[0.0; 3]],
            normals: vec![[0.0; 3]],
            uvs: vec![],
            uv_sets: Vec::new(),
            colors: Vec::new(),
            tangents: Vec::new(),
            indices: vec![0],
            bounds: BoundingBox {
                min: [0.0; 3],
                max: [0.0; 3],
            },
            vertex_format: VertexFormat::PositionNormal,
        };
        let layout = mesh.vertex_buffer_layout();
        assert_eq!(layout.array_stride, 24);
        assert_eq!(layout.attributes.len(), 2);
        assert_eq!(layout.attributes[0].offset, 0);
        assert_eq!(layout.attributes[1].offset, 12);
    }

    #[test]
    fn vertex_buffer_layout_position_normal_uv_stride() {
        let mesh = sample_mesh();
        let layout = mesh.vertex_buffer_layout();
        assert_eq!(layout.array_stride, 48);
        assert_eq!(layout.attributes.len(), 4);
        assert_eq!(layout.attributes[0].offset, 0);
        assert_eq!(layout.attributes[1].offset, 12);
        assert_eq!(layout.attributes[2].offset, 24);
        assert_eq!(layout.attributes[3].offset, 32);
        assert_eq!(layout.attributes[3].shader_location, 3);
    }

    #[test]
    fn integration_load_through_server() {
        let mut server = AssetServer::new();
        server.register_loader(MeshLoader);

        let mesh = sample_mesh();
        let bytes = encode_mesh(&mesh);
        let id = AssetId::new();
        let handle = server.load_from_bytes::<Mesh>(id, &bytes);

        assert_eq!(handle.state(), acacia_loader::HandleState::Loaded);
        assert_eq!(handle.get().unwrap().vertex_count(), 3);
    }
}
