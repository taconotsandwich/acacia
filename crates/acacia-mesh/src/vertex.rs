use bytemuck::{Pod, Zeroable};
use serde::{Deserialize, Serialize};

use acacia_gpu::api::{
    VertexAttribute, VertexBufferLayout, VertexFormat as GpuVertexFormat, VertexStepMode,
};

use crate::Mesh;

pub const SURFACE_VERTEX_STRIDE: u64 = std::mem::size_of::<SurfaceVertex>() as u64;

const SURFACE_VERTEX_ATTRIBUTES: [VertexAttribute; 5] = [
    VertexAttribute {
        format: GpuVertexFormat::Float32x3,
        offset: 0,
        shader_location: 0,
    },
    VertexAttribute {
        format: GpuVertexFormat::Float32x3,
        offset: 12,
        shader_location: 1,
    },
    VertexAttribute {
        format: GpuVertexFormat::Float32x2,
        offset: 24,
        shader_location: 2,
    },
    VertexAttribute {
        format: GpuVertexFormat::Float32x4,
        offset: 32,
        shader_location: 3,
    },
    VertexAttribute {
        format: GpuVertexFormat::Float32x4,
        offset: 48,
        shader_location: 4,
    },
];

const SURFACE_POSITION_ATTRIBUTE: [VertexAttribute; 1] = [VertexAttribute {
    format: GpuVertexFormat::Float32x3,
    offset: 0,
    shader_location: 0,
}];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum VertexFormat {
    Position,
    PositionNormal,
    PositionNormalUv,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct SurfaceVertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
    pub color: [f32; 4],
    pub tangent: [f32; 4],
}

impl SurfaceVertex {
    pub fn encode(vertices: &[Self]) -> Vec<u8> {
        bytemuck::cast_slice(vertices).to_vec()
    }

    pub fn layout() -> VertexBufferLayout<'static> {
        VertexBufferLayout {
            array_stride: SURFACE_VERTEX_STRIDE,
            step_mode: VertexStepMode::Vertex,
            attributes: &SURFACE_VERTEX_ATTRIBUTES,
        }
    }

    pub fn position_only_layout() -> VertexBufferLayout<'static> {
        VertexBufferLayout {
            array_stride: SURFACE_VERTEX_STRIDE,
            step_mode: VertexStepMode::Vertex,
            attributes: &SURFACE_POSITION_ATTRIBUTE,
        }
    }
}

impl Mesh {
    pub fn surface_vertices(&self) -> Vec<SurfaceVertex> {
        self.surface_vertices_for_geometry(&self.positions, &self.normals)
    }

    pub fn surface_vertices_for_geometry(
        &self,
        positions: &[[f32; 3]],
        authored_normals: &[[f32; 3]],
    ) -> Vec<SurfaceVertex> {
        let vertex_count = positions.len();
        let normals = match self.vertex_format {
            VertexFormat::Position => generate_normals(positions, &self.indices),
            VertexFormat::PositionNormal | VertexFormat::PositionNormalUv => (0..vertex_count)
                .map(|index| {
                    authored_normals
                        .get(index)
                        .copied()
                        .and_then(normalize3)
                        .unwrap_or([0.0, 1.0, 0.0])
                })
                .collect(),
        };
        let uvs = match self.vertex_format {
            VertexFormat::Position | VertexFormat::PositionNormal => {
                vec![[0.0, 0.0]; vertex_count]
            }
            VertexFormat::PositionNormalUv => (0..vertex_count)
                .map(|index| self.uvs.get(index).copied().unwrap_or([0.0, 0.0]))
                .collect(),
        };
        let generated_tangents = generate_tangents(positions, &normals, &uvs, &self.indices);

        (0..vertex_count)
            .map(|index| {
                let tangent = self
                    .tangents
                    .get(index)
                    .copied()
                    .or_else(|| generated_tangents.get(index).copied())
                    .unwrap_or([0.0, 0.0, 0.0, 1.0]);
                SurfaceVertex {
                    position: positions[index],
                    normal: normals[index],
                    uv: uvs[index],
                    color: self
                        .colors
                        .get(index)
                        .copied()
                        .unwrap_or([1.0, 1.0, 1.0, 1.0]),
                    tangent: orthonormalize_tangent(normals[index], tangent),
                }
            })
            .collect()
    }

    pub fn resolved_tangents(&self) -> Vec<[f32; 4]> {
        if self.tangents.len() == self.positions.len() {
            return self
                .tangents
                .iter()
                .copied()
                .enumerate()
                .map(|(index, tangent)| {
                    let normal = self.normals.get(index).copied().unwrap_or([0.0, 1.0, 0.0]);
                    orthonormalize_tangent(normal, tangent)
                })
                .collect();
        }

        generate_tangents(&self.positions, &self.normals, &self.uvs, &self.indices)
    }
}

pub fn generate_normals(positions: &[[f32; 3]], indices: &[u32]) -> Vec<[f32; 3]> {
    if positions.is_empty() {
        return Vec::new();
    }

    let mut accum = vec![[0.0; 3]; positions.len()];
    if indices.is_empty() {
        for i0 in (0..positions.len().saturating_sub(2)).step_by(3) {
            accumulate_face_normal(&mut accum, positions, i0, i0 + 1, i0 + 2);
        }
    } else {
        for triangle in indices.chunks_exact(3) {
            accumulate_face_normal(
                &mut accum,
                positions,
                triangle[0] as usize,
                triangle[1] as usize,
                triangle[2] as usize,
            );
        }
    }

    accum
        .into_iter()
        .map(|normal| normalize3(normal).unwrap_or([0.0, 1.0, 0.0]))
        .collect()
}

fn accumulate_face_normal(
    accum: &mut [[f32; 3]],
    positions: &[[f32; 3]],
    i0: usize,
    i1: usize,
    i2: usize,
) {
    let (Some(p0), Some(p1), Some(p2)) = (positions.get(i0), positions.get(i1), positions.get(i2))
    else {
        return;
    };
    let face = cross3(sub3(*p1, *p0), sub3(*p2, *p0));
    accum[i0] = add3(accum[i0], face);
    accum[i1] = add3(accum[i1], face);
    accum[i2] = add3(accum[i2], face);
}

pub fn generate_tangents(
    positions: &[[f32; 3]],
    normals: &[[f32; 3]],
    uvs: &[[f32; 2]],
    indices: &[u32],
) -> Vec<[f32; 4]> {
    if positions.is_empty() || normals.len() != positions.len() || uvs.len() != positions.len() {
        return Vec::new();
    }

    let mut tangents = vec![[0.0_f32; 3]; positions.len()];
    let mut bitangents = vec![[0.0_f32; 3]; positions.len()];
    if indices.is_empty() {
        for i0 in (0..positions.len().saturating_sub(2)).step_by(3) {
            accumulate_tangent(
                &mut tangents,
                &mut bitangents,
                positions,
                uvs,
                i0,
                i0 + 1,
                i0 + 2,
            );
        }
    } else {
        for triangle in indices.chunks_exact(3) {
            accumulate_tangent(
                &mut tangents,
                &mut bitangents,
                positions,
                uvs,
                triangle[0] as usize,
                triangle[1] as usize,
                triangle[2] as usize,
            );
        }
    }

    tangents
        .into_iter()
        .zip(bitangents)
        .zip(normals.iter().copied())
        .map(|((tangent, bitangent), normal)| {
            let normal = normalize3(normal).unwrap_or([0.0, 1.0, 0.0]);
            let tangent = normalize3(sub3(tangent, mul3(normal, dot3(normal, tangent))))
                .unwrap_or_else(|| fallback_tangent(normal));
            let handedness = if dot3(cross3(normal, tangent), bitangent) < 0.0 {
                -1.0
            } else {
                1.0
            };
            [tangent[0], tangent[1], tangent[2], handedness]
        })
        .collect()
}

fn accumulate_tangent(
    tangents: &mut [[f32; 3]],
    bitangents: &mut [[f32; 3]],
    positions: &[[f32; 3]],
    uvs: &[[f32; 2]],
    i0: usize,
    i1: usize,
    i2: usize,
) {
    if i0 >= positions.len() || i1 >= positions.len() || i2 >= positions.len() {
        return;
    }

    let e1 = sub3(positions[i1], positions[i0]);
    let e2 = sub3(positions[i2], positions[i0]);
    let duv1 = [uvs[i1][0] - uvs[i0][0], uvs[i1][1] - uvs[i0][1]];
    let duv2 = [uvs[i2][0] - uvs[i0][0], uvs[i2][1] - uvs[i0][1]];
    let det = duv1[0] * duv2[1] - duv1[1] * duv2[0];
    if !det.is_finite() || det.abs() <= f32::EPSILON {
        return;
    }

    let inv_det = det.recip();
    let tangent = [
        (e1[0] * duv2[1] - e2[0] * duv1[1]) * inv_det,
        (e1[1] * duv2[1] - e2[1] * duv1[1]) * inv_det,
        (e1[2] * duv2[1] - e2[2] * duv1[1]) * inv_det,
    ];
    let bitangent = [
        (e2[0] * duv1[0] - e1[0] * duv2[0]) * inv_det,
        (e2[1] * duv1[0] - e1[1] * duv2[0]) * inv_det,
        (e2[2] * duv1[0] - e1[2] * duv2[0]) * inv_det,
    ];
    for index in [i0, i1, i2] {
        tangents[index] = add3(tangents[index], tangent);
        bitangents[index] = add3(bitangents[index], bitangent);
    }
}

pub fn orthonormalize_tangent(normal: [f32; 3], tangent: [f32; 4]) -> [f32; 4] {
    let normal = normalize3(normal).unwrap_or([0.0, 1.0, 0.0]);
    let handedness = if tangent[3].is_finite() && tangent[3].is_sign_negative() {
        -1.0
    } else {
        1.0
    };
    let projected = sub3(
        [tangent[0], tangent[1], tangent[2]],
        mul3(normal, dot3(normal, [tangent[0], tangent[1], tangent[2]])),
    );
    let tangent = normalize3(projected).unwrap_or_else(|| fallback_tangent(normal));
    [tangent[0], tangent[1], tangent[2], handedness]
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
    let inverse_length = length_squared.sqrt().recip();
    Some(mul3(value, inverse_length))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn surface_vertex_layout_is_canonical() {
        let layout = SurfaceVertex::layout();
        assert_eq!(SURFACE_VERTEX_STRIDE, 64);
        assert_eq!(layout.array_stride, 64);
        assert_eq!(layout.attributes.len(), 5);
        assert_eq!(layout.attributes[4].offset, 48);
        assert_eq!(layout.attributes[4].shader_location, 4);
    }

    #[test]
    fn generated_tangents_preserve_mirrored_handedness() {
        let tangents = generate_tangents(
            &[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
            &[[0.0, 0.0, 1.0]; 3],
            &[[0.0, 0.0], [0.0, 1.0], [1.0, 0.0]],
            &[0, 1, 2],
        );
        assert_eq!(tangents.len(), 3);
        assert!(tangents.iter().all(|tangent| tangent[3] < 0.0));
    }

    #[test]
    fn normals_follow_deformed_triangle() {
        let normals = generate_normals(
            &[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]],
            &[0, 1, 2],
        );
        assert!(normals.iter().all(|normal| *normal == [0.0, -1.0, 0.0]));
    }
}
