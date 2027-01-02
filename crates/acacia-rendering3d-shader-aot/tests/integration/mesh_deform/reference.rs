use acacia_core::{Aabb3D, SkinInfluence, SkinInfluences, Vector3};
use std::sync::Arc;

use acacia_mesh::{Mesh, MeshVertexAttributes, SurfaceVertex};
use acacia_render3d::{MorphTargetDeltas, MorphTargetSet, MorphTargetSource, MorphWeight};
use glam::{Mat4, Vec3};

/// Largest per-component difference allowed between a kernel and the CPU
/// maths, for unit-scale values: about 80 ulps at 1.0. The GPU may fuse
/// multiply-adds and order dot products and the skin blend differently.
pub(crate) const TOLERANCE: f32 = 1e-5;

/// Morph targets held as per-target delta lists.
pub(crate) struct DeltaTargets {
    pub(crate) vertex_count: u32,
    pub(crate) positions: Vec<Vec<[f32; 3]>>,
    pub(crate) normals: Vec<Vec<[f32; 3]>>,
}

impl MorphTargetSource for DeltaTargets {
    fn vertex_count(&self) -> u32 {
        self.vertex_count
    }

    fn target_count(&self) -> usize {
        self.positions.len()
    }

    fn target(&self, index: usize) -> MorphTargetDeltas<'_> {
        MorphTargetDeltas {
            positions: &self.positions[index],
            normals: &self.normals[index],
        }
    }
}

/// `count` targets over `vertex_count` vertices with deterministic deltas:
/// positions within `scale` and normals within twice that per component.
pub(crate) fn wave_targets(vertex_count: usize, count: usize, scale: f32) -> Arc<MorphTargetSet> {
    let deltas = |scale: f32, seed: usize| -> Vec<[f32; 3]> {
        (0..vertex_count)
            .map(|vertex| {
                std::array::from_fn(|axis| {
                    let step = (vertex * 7 + seed * 13 + axis * 5) % 11;
                    scale * (step as f32 / 5.0 - 1.0)
                })
            })
            .collect()
    };
    Arc::new(MorphTargetSet::new(Arc::new(DeltaTargets {
        vertex_count: vertex_count as u32,
        positions: (0..count).map(|target| deltas(scale, target)).collect(),
        normals: (0..count).map(|target| deltas(2.0 * scale, target + count)).collect(),
    })))
}

/// A `side` by `side` vertex grid over the unit square of the XZ plane, UVs
/// following X and Z, two up-facing triangles per cell.
pub(crate) fn grid_mesh(side: usize, vertex_format: MeshVertexAttributes) -> Mesh {
    let last = (side - 1) as f32;
    let positions = (0..side * side)
        .map(|vertex| [(vertex % side) as f32 / last, 0.0, (vertex / side) as f32 / last])
        .collect::<Vec<[f32; 3]>>();
    let mut indices = Vec::new();
    let stride = side as u32;
    for row in 0..stride - 1 {
        for column in 0..stride - 1 {
            let corner = row * stride + column;
            indices.extend([corner, corner + stride, corner + 1]);
            indices.extend([corner + 1, corner + stride, corner + stride + 1]);
        }
    }
    acacia_mesh::engine::mesh_from_data(acacia_mesh::engine::MeshData {
        normals: vec![[0.0, 1.0, 0.0]; positions.len()],
        uvs: positions.iter().map(|position| [position[0], position[2]]).collect(),
        positions,
        uv_sets: Vec::new(),
        colors: Vec::new(),
        tangents: Vec::new(),
        indices,
        bounds: Aabb3D::new(Vector3::ZERO, Vector3::new(1.0, 0.0, 1.0)),
        vertex_format,
        lods: Vec::new(),
    })
}

/// Each vertex's position and normal plus its weighted deltas, the deltas
/// summed from zero in list order as the kernel does.
pub(crate) fn morphed_geometry(
    base: &[SurfaceVertex],
    targets: &MorphTargetSet,
    weights: &[MorphWeight],
) -> (Vec<[f32; 3]>, Vec<[f32; 3]>) {
    base.iter()
        .enumerate()
        .map(|(vertex, base)| {
            let (position, normal) = morph_deltas(vertex, targets, weights);
            (
                (Vec3::from_array(base.position) + position).to_array(),
                (Vec3::from_array(base.normal) + normal).to_array(),
            )
        })
        .unzip()
}

fn morph_deltas(vertex: usize, targets: &MorphTargetSet, weights: &[MorphWeight]) -> (Vec3, Vec3) {
    let mut position = Vec3::ZERO;
    let mut normal = Vec3::ZERO;
    for weight in weights {
        let deltas = targets.target(weight.target as usize);
        position += Vec3::from_array(deltas.positions[vertex]) * weight.weight;
        if let Some(delta) = deltas.normals.get(vertex) {
            normal += Vec3::from_array(*delta) * weight.weight;
        }
    }
    (position, normal)
}

/// The vertices the deformation kernel writes: morphed, then blended through
/// the skin matrices when there are influences, the normal normalized and the
/// tangent projected onto it.
pub(crate) fn reference_vertices(
    base: &[SurfaceVertex],
    targets: &MorphTargetSet,
    weights: &[MorphWeight],
    skin: Option<(&[Mat4], &SkinInfluences)>,
) -> Vec<SurfaceVertex> {
    let (positions, normals) = morphed_geometry(base, targets, weights);
    base.iter()
        .enumerate()
        .map(|(vertex, base)| {
            let mut position = Vec3::from_array(positions[vertex]);
            let mut normal = Vec3::from_array(normals[vertex]);
            let mut tangent = Vec3::from_slice(&base.tangent[..3]);
            if let Some((matrices, influences)) = skin {
                let influences = influences.vertex(vertex).expect("an influence list per vertex");
                [position, normal, tangent] = blend(matrices, influences, [position, normal, tangent]);
            }
            let normal = safe_normalize(normal, Vec3::Y);
            let projected = tangent - normal * normal.dot(tangent);
            let tangent = safe_normalize(projected, fallback_tangent(normal));
            let handedness = if base.tangent[3] < 0.0 { -1.0 } else { 1.0 };
            SurfaceVertex {
                position: position.to_array(),
                normal: normal.to_array(),
                tangent: tangent.extend(handedness).to_array(),
                ..*base
            }
        })
        .collect()
}

/// One vertex blended through its influences in their stored order, as the
/// kernel walks them.
fn blend(matrices: &[Mat4], influences: &[SkinInfluence], [position, normal, tangent]: [Vec3; 3]) -> [Vec3; 3] {
    let mut blended = [Vec3::ZERO; 3];
    let mut total = 0.0;
    for &SkinInfluence { joint, weight, .. } in influences {
        let Some(matrix) = matrices.get(usize::from(joint)).filter(|_| weight > 0.0) else {
            continue;
        };
        blended[0] += (*matrix * position.extend(1.0)).truncate() * weight;
        blended[1] += (*matrix * normal.extend(0.0)).truncate() * weight;
        blended[2] += (*matrix * tangent.extend(0.0)).truncate() * weight;
        total += weight;
    }
    let inverse = 1.0 / total;
    blended.map(|value| value * inverse)
}

/// The kernels' normalize: lengths at or below `f32::EPSILON`, or not
/// finite, take the fallback.
fn safe_normalize(value: Vec3, fallback: Vec3) -> Vec3 {
    let length_squared = value.dot(value);
    if !length_squared.is_finite() || length_squared <= f32::EPSILON {
        return fallback;
    }
    value * (1.0 / length_squared.sqrt())
}

fn fallback_tangent(normal: Vec3) -> Vec3 {
    let axis = if normal.y.abs() >= 0.95 { Vec3::X } else { Vec3::Y };
    safe_normalize(axis.cross(normal), Vec3::X)
}

/// Positions, normals and tangent directions within [`TOLERANCE`]; every
/// other attribute, and the handedness, exact.
pub(crate) fn assert_vertices_close(actual: &[SurfaceVertex], expected: &[SurfaceVertex], what: &str) {
    assert_eq!(actual.len(), expected.len(), "{what}: vertex count");
    for (vertex, (actual, expected)) in actual.iter().zip(expected).enumerate() {
        let close = |name: &str, actual: &[f32], expected: &[f32]| {
            let within = actual
                .iter()
                .zip(expected)
                .all(|(actual, expected)| (actual - expected).abs() <= TOLERANCE);
            assert!(
                within,
                "{what}: vertex {vertex} {name} {actual:?}, expected {expected:?}"
            );
        };
        close("position", &actual.position, &expected.position);
        close("normal", &actual.normal, &expected.normal);
        close("tangent", &actual.tangent[..3], &expected.tangent[..3]);
        assert_eq!(
            actual.tangent[3], expected.tangent[3],
            "{what}: vertex {vertex} handedness"
        );
        assert_eq!(actual.uv, expected.uv, "{what}: vertex {vertex} uv");
        assert_eq!(actual.color, expected.color, "{what}: vertex {vertex} color");
        assert_eq!(
            actual.lightmap_uv, expected.lightmap_uv,
            "{what}: vertex {vertex} lightmap uv"
        );
    }
}
