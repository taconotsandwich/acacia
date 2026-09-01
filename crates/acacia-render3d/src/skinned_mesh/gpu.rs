use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use acacia_core::{Entity, Resource};
use acacia_gpu::{BufferHandle, BufferStore, BufferUsages, FrameUploadBatch, GpuDevice};
use acacia_mesh::Mesh;

use super::{SkinInfluence, SkinnedMeshRenderer3D};

const INFLUENCE_WORDS_PER_VERTEX: usize = 6;
const MORPH_WORDS_PER_VERTEX: usize = 3;
const MATRIX_WORDS: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct DeformationInputLayout {
    pub(super) influence_words: usize,
    pub(super) morph_position_words: usize,
    pub(super) morph_normal_words: usize,
    pub(super) matrix_words: usize,
    pub(super) total_words: usize,
}

impl DeformationInputLayout {
    pub(super) fn new(vertex_count: usize, matrix_count: usize) -> Self {
        let influence_words = 0;
        let morph_position_words = vertex_count * INFLUENCE_WORDS_PER_VERTEX;
        let morph_normal_words = morph_position_words + vertex_count * MORPH_WORDS_PER_VERTEX;
        let matrix_words = morph_normal_words + vertex_count * MORPH_WORDS_PER_VERTEX;
        let total_words = matrix_words + matrix_count * MATRIX_WORDS;
        Self {
            influence_words,
            morph_position_words,
            morph_normal_words,
            matrix_words,
            total_words,
        }
    }

    fn total_bytes(self) -> usize {
        self.total_words * std::mem::size_of::<u32>()
    }
}

#[derive(Clone, Debug)]
pub(super) struct SkinnedMeshGpuBuffer {
    pub(super) output: BufferHandle,
    pub(super) output_capacity: usize,
    pub(super) deformation_inputs: BufferHandle,
    pub(super) deformation_capacity: usize,
    pub(super) base_vertices: BufferHandle,
    pub(super) layout: DeformationInputLayout,
    pub(super) vertex_count: u32,
    pub(super) matrix_count: u32,
    pub(super) mesh: Arc<Mesh>,
    pub(super) geometry_revision: u64,
    pub(super) skin_matrices_revision: u64,
    pub(super) influences_revision: u64,
    pub(super) morph_revision: u64,
}

/// Per-entity GPU buffers for skinned and morphed mesh rendering.
pub struct SkinnedMeshGpuStore {
    pub(super) buffers: HashMap<Entity, SkinnedMeshGpuBuffer>,
}

impl Resource for SkinnedMeshGpuStore {}

impl SkinnedMeshGpuStore {
    pub fn new() -> Self {
        Self {
            buffers: HashMap::new(),
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn upload(
        &mut self,
        entity: Entity,
        mesh: Arc<Mesh>,
        renderer: &SkinnedMeshRenderer3D,
        base_vertices: BufferHandle,
        vertex_bytes: &[u8],
        gpu: &GpuDevice,
        buffers: &mut BufferStore,
        uploads: &mut FrameUploadBatch,
    ) -> Option<BufferHandle> {
        if vertex_bytes.is_empty() || !valid_deformation_inputs(mesh.as_ref(), renderer) {
            self.remove(entity, buffers);
            return None;
        }

        let layout =
            DeformationInputLayout::new(mesh.positions.len(), renderer.skin_matrices().len());
        let needs_recreate = self.buffers.get(&entity).is_none_or(|entry| {
            entry.output_capacity < vertex_bytes.len()
                || entry.deformation_capacity < layout.total_bytes()
                || entry.base_vertices != base_vertices
                || !Arc::ptr_eq(&entry.mesh, &mesh)
        });

        if needs_recreate {
            self.remove(entity, buffers);
            let entry = create_entry(
                mesh,
                renderer,
                base_vertices,
                vertex_bytes,
                layout,
                gpu,
                buffers,
            );
            let output = entry.output;
            self.buffers.insert(entity, entry);
            return Some(output);
        }

        let entry = self
            .buffers
            .get_mut(&entity)
            .expect("checked skinned GPU entry disappeared");
        if uploads
            .write(buffers, entry.output, 0, vertex_bytes)
            .is_err()
        {
            self.remove(entity, buffers);
            return None;
        }

        if entry.influences_revision != renderer.influences_revision() {
            let words = pack_influences(renderer.influences());
            if queue_words(
                uploads,
                buffers,
                entry.deformation_inputs,
                entry.layout.influence_words,
                &words,
            )
            .is_err()
            {
                self.remove(entity, buffers);
                return None;
            }
            entry.influences_revision = renderer.influences_revision();
        }
        if entry.morph_revision != renderer.morph_revision() {
            let positions = pack_deltas(
                renderer.morph_position_deltas(),
                entry.vertex_count as usize,
            );
            let normals = pack_deltas(renderer.morph_normal_deltas(), entry.vertex_count as usize);
            if queue_words(
                uploads,
                buffers,
                entry.deformation_inputs,
                entry.layout.morph_position_words,
                &positions,
            )
            .and_then(|()| {
                queue_words(
                    uploads,
                    buffers,
                    entry.deformation_inputs,
                    entry.layout.morph_normal_words,
                    &normals,
                )
            })
            .is_err()
            {
                self.remove(entity, buffers);
                return None;
            }
            entry.morph_revision = renderer.morph_revision();
        }
        if entry.skin_matrices_revision != renderer.skin_matrices_revision() {
            let matrices = pack_matrices(renderer.skin_matrices());
            if queue_words(
                uploads,
                buffers,
                entry.deformation_inputs,
                entry.layout.matrix_words,
                &matrices,
            )
            .is_err()
            {
                self.remove(entity, buffers);
                return None;
            }
            entry.skin_matrices_revision = renderer.skin_matrices_revision();
        }
        entry.geometry_revision = renderer.geometry_revision();
        entry.matrix_count = renderer.skin_matrices().len() as u32;
        Some(entry.output)
    }

    pub fn remove(&mut self, entity: Entity, buffers: &mut BufferStore) -> bool {
        let Some(entry) = self.buffers.remove(&entity) else {
            return false;
        };
        let _ = buffers.destroy(entry.output);
        let _ = buffers.destroy(entry.deformation_inputs);
        true
    }

    pub fn cleanup_stale(
        &mut self,
        live_entities: &HashSet<Entity>,
        buffers: &mut BufferStore,
    ) -> usize {
        let stale = self
            .buffers
            .keys()
            .copied()
            .filter(|entity| !live_entities.contains(entity))
            .collect::<Vec<_>>();
        let count = stale.len();
        for entity in stale {
            self.remove(entity, buffers);
        }
        count
    }

    pub fn get(&self, entity: Entity) -> Option<BufferHandle> {
        self.buffers.get(&entity).map(|entry| entry.output)
    }

    pub fn get_current(
        &self,
        entity: Entity,
        mesh: &Arc<Mesh>,
        geometry_revision: u64,
    ) -> Option<BufferHandle> {
        self.buffers.get(&entity).and_then(|entry| {
            (entry.geometry_revision == geometry_revision && Arc::ptr_eq(&entry.mesh, mesh))
                .then_some(entry.output)
        })
    }

    pub fn len(&self) -> usize {
        self.buffers.len()
    }

    pub fn is_empty(&self) -> bool {
        self.buffers.is_empty()
    }
}

impl Default for SkinnedMeshGpuStore {
    fn default() -> Self {
        Self::new()
    }
}

#[allow(clippy::too_many_arguments)]
fn create_entry(
    mesh: Arc<Mesh>,
    renderer: &SkinnedMeshRenderer3D,
    base_vertices: BufferHandle,
    vertex_bytes: &[u8],
    layout: DeformationInputLayout,
    gpu: &GpuDevice,
    buffers: &mut BufferStore,
) -> SkinnedMeshGpuBuffer {
    let output = buffers.create_init(
        gpu,
        "skinned_mesh_vertices",
        vertex_bytes,
        BufferUsages::VERTEX
            | BufferUsages::STORAGE
            | BufferUsages::COPY_SRC
            | BufferUsages::COPY_DST,
    );
    let deformation_words = pack_deformation_inputs(renderer, mesh.positions.len(), layout);
    let deformation_inputs = buffers.create_init(
        gpu,
        "skinned_mesh_deformation_inputs",
        bytemuck::cast_slice(&deformation_words),
        BufferUsages::STORAGE | BufferUsages::COPY_DST,
    );
    SkinnedMeshGpuBuffer {
        output,
        output_capacity: vertex_bytes.len(),
        deformation_inputs,
        deformation_capacity: layout.total_bytes(),
        base_vertices,
        layout,
        vertex_count: mesh.positions.len() as u32,
        matrix_count: renderer.skin_matrices().len() as u32,
        mesh,
        geometry_revision: renderer.geometry_revision(),
        skin_matrices_revision: renderer.skin_matrices_revision(),
        influences_revision: renderer.influences_revision(),
        morph_revision: renderer.morph_revision(),
    }
}

fn valid_deformation_inputs(mesh: &Mesh, renderer: &SkinnedMeshRenderer3D) -> bool {
    let matrix_count = renderer.skin_matrices().len();
    matrix_count > 0
        && renderer.influences().len() == mesh.positions.len()
        && renderer.influences().iter().all(|influence| {
            let mut total = 0.0;
            for slot in 0..4 {
                let weight = influence.weights[slot];
                if !weight.is_finite() {
                    return false;
                }
                if weight > 0.0 {
                    if influence.joints[slot] as usize >= matrix_count {
                        return false;
                    }
                    total += weight;
                }
            }
            total.is_finite() && total > f32::EPSILON
        })
}

fn pack_deformation_inputs(
    renderer: &SkinnedMeshRenderer3D,
    vertex_count: usize,
    layout: DeformationInputLayout,
) -> Vec<u32> {
    let mut words = vec![0; layout.total_words];
    let influences = pack_influences(renderer.influences());
    words[layout.influence_words..layout.morph_position_words].copy_from_slice(&influences);
    let positions = pack_deltas(renderer.morph_position_deltas(), vertex_count);
    words[layout.morph_position_words..layout.morph_normal_words].copy_from_slice(&positions);
    let normals = pack_deltas(renderer.morph_normal_deltas(), vertex_count);
    words[layout.morph_normal_words..layout.matrix_words].copy_from_slice(&normals);
    let matrices = pack_matrices(renderer.skin_matrices());
    words[layout.matrix_words..].copy_from_slice(&matrices);
    words
}

fn pack_influences(influences: &[SkinInfluence]) -> Vec<u32> {
    let mut words = Vec::with_capacity(influences.len() * INFLUENCE_WORDS_PER_VERTEX);
    for influence in influences {
        words.push(u32::from(influence.joints[0]) | (u32::from(influence.joints[1]) << 16));
        words.push(u32::from(influence.joints[2]) | (u32::from(influence.joints[3]) << 16));
        words.extend(influence.weights.map(f32::to_bits));
    }
    words
}

fn pack_deltas(deltas: &[[f32; 3]], vertex_count: usize) -> Vec<u32> {
    let mut words = vec![0; vertex_count * MORPH_WORDS_PER_VERTEX];
    for (index, delta) in deltas.iter().take(vertex_count).enumerate() {
        let offset = index * MORPH_WORDS_PER_VERTEX;
        words[offset] = delta[0].to_bits();
        words[offset + 1] = delta[1].to_bits();
        words[offset + 2] = delta[2].to_bits();
    }
    words
}

fn pack_matrices(matrices: &[glam::Mat4]) -> Vec<u32> {
    let mut words = Vec::with_capacity(matrices.len() * MATRIX_WORDS);
    for matrix in matrices {
        words.extend(matrix.to_cols_array().map(f32::to_bits));
    }
    words
}

fn queue_words(
    uploads: &mut FrameUploadBatch,
    buffers: &BufferStore,
    handle: BufferHandle,
    word_offset: usize,
    words: &[u32],
) -> Result<(), acacia_gpu::GpuError> {
    uploads.write(
        buffers,
        handle,
        (word_offset * std::mem::size_of::<u32>()) as u64,
        bytemuck::cast_slice(words),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packed_layout_is_tightly_partitioned() {
        let layout = DeformationInputLayout::new(2, 3);
        assert_eq!(layout.influence_words, 0);
        assert_eq!(layout.morph_position_words, 12);
        assert_eq!(layout.morph_normal_words, 18);
        assert_eq!(layout.matrix_words, 24);
        assert_eq!(layout.total_words, 72);
    }

    #[test]
    fn influence_packing_preserves_joint_and_weight_bits() {
        let influence = SkinInfluence {
            joints: [1, 2, 65_534, 65_535],
            weights: [0.1, 0.2, 0.3, 0.4],
        };
        let words = pack_influences(&[influence]);
        assert_eq!(words[0], 1 | (2 << 16));
        assert_eq!(words[1], 65_534 | (65_535 << 16));
        assert_eq!(&words[2..], &influence.weights.map(f32::to_bits));
    }

    #[test]
    fn short_morph_inputs_are_zero_padded() {
        let words = pack_deltas(&[[1.0, 2.0, 3.0]], 2);
        assert_eq!(
            &words[..3],
            &[1.0f32.to_bits(), 2.0f32.to_bits(), 3.0f32.to_bits()]
        );
        assert_eq!(&words[3..], &[0, 0, 0]);
    }
}
