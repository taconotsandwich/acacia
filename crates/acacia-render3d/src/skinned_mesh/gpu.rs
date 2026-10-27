use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

use acacia_core::{Entity, Resource};
use acacia_gpu::api::BindGroup;
use acacia_gpu::{
    BufferDescriptor, BufferHandle, BufferStore, BufferUsages, FrameUploadBatch, GpuDevice,
};
use acacia_mesh::{Mesh, SURFACE_VERTEX_STRIDE};

use super::{SkinInfluence, SkinnedMeshDeformerGpu, SkinnedMeshRenderer3D};

const INFLUENCE_WORDS_PER_VERTEX: usize = 6;
const MORPH_WORDS_PER_VERTEX: usize = 3;
const MATRIX_WORDS: usize = 16;

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, bytemuck::Pod, bytemuck::Zeroable)]
struct DeformationParams {
    vertex_count: u32,
    matrix_count: u32,
    morph_position_offset: u32,
    morph_normal_offset: u32,
    matrix_offset: u32,
    vertex_words: u32,
    padding: [u32; 2],
}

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
    previous: BufferHandle,
    seen_frame: u64,
    history_valid: bool,
    moving: bool,
    pub(super) output_capacity: usize,
    pub(super) deformation_inputs: BufferHandle,
    pub(super) deformation_capacity: usize,
    pub(super) params: BufferHandle,
    pub(super) base_vertices: BufferHandle,
    bind_group: BindGroup,
    deformer_generation: u64,
    pub(super) layout: DeformationInputLayout,
    pub(super) vertex_count: u32,
    pub(super) matrix_count: u32,
    pub(super) mesh: Arc<Mesh>,
    pub(super) geometry_revision: u64,
    pub(super) skin_matrices_revision: u64,
    pub(super) influences_revision: u64,
    pub(super) morph_revision: u64,
}

pub(super) struct SkinnedMeshDispatch {
    pub(super) bind_group: BindGroup,
    pub(super) vertex_count: u32,
}

/// Per-entity GPU buffers for skinned and morphed mesh rendering.
pub struct SkinnedMeshGpuStore {
    pub(super) buffers: HashMap<Entity, SkinnedMeshGpuBuffer>,
    deformer: Option<SkinnedMeshDeformerGpu>,
    deformer_generation: u64,
    pending_dispatches: Mutex<Vec<(Entity, SkinnedMeshDispatch)>>,
    frame: u64,
}

impl Resource for SkinnedMeshGpuStore {}

impl SkinnedMeshGpuStore {
    pub fn new() -> Self {
        Self {
            buffers: HashMap::new(),
            deformer: None,
            deformer_generation: 0,
            pending_dispatches: Mutex::new(Vec::new()),
            frame: 0,
        }
    }

    /// Advances deformation history once before any camera or shadow collection.
    pub fn begin_frame(&mut self) {
        self.frame = self.frame.wrapping_add(1);
        for entry in self.buffers.values_mut() {
            entry.history_valid = entry.seen_frame.wrapping_add(1) == self.frame;
            entry.moving = false;
        }
    }

    /// Previous vertices only when this frame changed a continuously visible mesh.
    pub fn previous_vertices(&self, entity: Entity) -> Option<BufferHandle> {
        self.buffers
            .get(&entity)
            .and_then(|entry| entry.moving.then_some(entry.previous))
    }

    pub fn install_deformer(&mut self, deformer: SkinnedMeshDeformerGpu) {
        self.deformer = Some(deformer);
        self.deformer_generation = self.deformer_generation.wrapping_add(1);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn prepare(
        &mut self,
        entity: Entity,
        mesh: Arc<Mesh>,
        renderer: &SkinnedMeshRenderer3D,
        base_vertices: BufferHandle,
        gpu: &GpuDevice,
        buffers: &mut BufferStore,
        uploads: &mut FrameUploadBatch,
    ) -> Option<BufferHandle> {
        if !valid_deformation_inputs(mesh.as_ref(), renderer) {
            self.remove(entity, buffers);
            return None;
        }
        let deformer = self.deformer.clone()?;

        let layout =
            DeformationInputLayout::new(mesh.positions.len(), renderer.skin_matrices().len());
        let output_size = mesh
            .positions
            .len()
            .checked_mul(SURFACE_VERTEX_STRIDE as usize)?;
        let needs_recreate = self.buffers.get(&entity).is_none_or(|entry| {
            entry.output_capacity < output_size
                || entry.deformation_capacity < layout.total_bytes()
                || entry.base_vertices != base_vertices
                || entry.deformer_generation != self.deformer_generation
                || !Arc::ptr_eq(&entry.mesh, &mesh)
        });

        if needs_recreate {
            self.remove(entity, buffers);
            let mut entry = create_entry(
                mesh,
                renderer,
                base_vertices,
                layout,
                output_size,
                self.deformer_generation,
                &deformer,
                gpu,
                buffers,
            )?;
            entry.seen_frame = self.frame;
            let output = entry.output;
            let dispatch = dispatch_for(&entry);
            self.buffers.insert(entity, entry);
            self.queue_dispatch(entity, dispatch);
            return Some(output);
        }

        let updated = {
            let entry = self
                .buffers
                .get_mut(&entity)
                .expect("checked skinned GPU entry disappeared");
            entry.seen_frame = self.frame;
            entry.moving = entry.history_valid;
            update_entry(entry, renderer, buffers, uploads)
                .map(|()| (entry.output, dispatch_for(entry)))
        };
        match updated {
            Ok((output, dispatch)) => {
                self.queue_dispatch(entity, dispatch);
                Some(output)
            }
            Err(_) => {
                self.remove(entity, buffers);
                None
            }
        }
    }

    pub(super) fn take_dispatch_batch(
        &self,
    ) -> Option<(acacia_gpu::api::ComputePipeline, Vec<SkinnedMeshDispatch>)> {
        let pipeline = self.deformer.as_ref()?.pipeline().clone();
        let mut pending = self
            .pending_dispatches
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if pending.is_empty() {
            return None;
        }
        let dispatches = std::mem::take(&mut *pending)
            .into_iter()
            .map(|(_, dispatch)| dispatch)
            .collect();
        Some((pipeline, dispatches))
    }

    fn queue_dispatch(&self, entity: Entity, dispatch: SkinnedMeshDispatch) {
        let mut pending = self
            .pending_dispatches
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        pending.retain(|(pending_entity, _)| *pending_entity != entity);
        pending.push((entity, dispatch));
    }

    pub fn remove(&mut self, entity: Entity, buffers: &mut BufferStore) -> bool {
        let Some(entry) = self.buffers.remove(&entity) else {
            return false;
        };
        let _ = buffers.destroy(entry.output);
        let _ = buffers.destroy(entry.previous);
        let _ = buffers.destroy(entry.deformation_inputs);
        let _ = buffers.destroy(entry.params);
        self.pending_dispatches
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .retain(|(pending_entity, _)| *pending_entity != entity);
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
            .filter(|entity| {
                !live_entities.contains(entity)
                    && self.buffers[entity].seen_frame.wrapping_add(1) < self.frame
            })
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
        &mut self,
        entity: Entity,
        mesh: &Arc<Mesh>,
        geometry_revision: u64,
    ) -> Option<BufferHandle> {
        self.buffers.get_mut(&entity).and_then(|entry| {
            if entry.geometry_revision != geometry_revision || !Arc::ptr_eq(&entry.mesh, mesh) {
                return None;
            }
            entry.seen_frame = self.frame;
            Some(entry.output)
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
    layout: DeformationInputLayout,
    output_size: usize,
    deformer_generation: u64,
    deformer: &SkinnedMeshDeformerGpu,
    gpu: &GpuDevice,
    buffers: &mut BufferStore,
) -> Option<SkinnedMeshGpuBuffer> {
    let output = buffers.create(
        gpu,
        &BufferDescriptor {
            label: "skinned_mesh_vertices",
            size: output_size as u64,
            usage: BufferUsages::VERTEX | BufferUsages::STORAGE | BufferUsages::COPY_SRC,
        },
    );
    let previous = buffers.create(
        gpu,
        &BufferDescriptor {
            label: "skinned_mesh_previous_vertices",
            size: output_size as u64,
            usage: BufferUsages::VERTEX | BufferUsages::STORAGE,
        },
    );
    let deformation_words = pack_deformation_inputs(renderer, mesh.positions.len(), layout);
    let deformation_inputs = buffers.create_init(
        gpu,
        "skinned_mesh_deformation_inputs",
        bytemuck::cast_slice(&deformation_words),
        BufferUsages::STORAGE | BufferUsages::COPY_DST,
    );
    let params_value = deformation_params(mesh.positions.len(), renderer, layout);
    let params = buffers.create_init(
        gpu,
        "skinned_mesh_deformation_params",
        bytemuck::bytes_of(&params_value),
        BufferUsages::UNIFORM | BufferUsages::COPY_DST,
    );
    let bind_group = match deformer.create_bind_group(
        gpu,
        buffers,
        base_vertices,
        deformation_inputs,
        output,
        previous,
        params,
    ) {
        Ok(bind_group) => bind_group,
        Err(_) => {
            let _ = buffers.destroy(output);
            let _ = buffers.destroy(previous);
            let _ = buffers.destroy(deformation_inputs);
            let _ = buffers.destroy(params);
            return None;
        }
    };
    Some(SkinnedMeshGpuBuffer {
        output,
        previous,
        seen_frame: 0,
        history_valid: false,
        moving: false,
        output_capacity: output_size,
        deformation_inputs,
        deformation_capacity: layout.total_bytes(),
        params,
        base_vertices,
        bind_group,
        deformer_generation,
        layout,
        vertex_count: mesh.positions.len() as u32,
        matrix_count: renderer.skin_matrices().len() as u32,
        mesh,
        geometry_revision: renderer.geometry_revision(),
        skin_matrices_revision: renderer.skin_matrices_revision(),
        influences_revision: renderer.influences_revision(),
        morph_revision: renderer.morph_revision(),
    })
}

fn update_entry(
    entry: &mut SkinnedMeshGpuBuffer,
    renderer: &SkinnedMeshRenderer3D,
    buffers: &BufferStore,
    uploads: &mut FrameUploadBatch,
) -> Result<(), acacia_gpu::GpuError> {
    if entry.influences_revision != renderer.influences_revision() {
        queue_words(
            uploads,
            buffers,
            entry.deformation_inputs,
            entry.layout.influence_words,
            &pack_influences(renderer.influences()),
        )?;
        entry.influences_revision = renderer.influences_revision();
    }
    if entry.morph_revision != renderer.morph_revision() {
        queue_words(
            uploads,
            buffers,
            entry.deformation_inputs,
            entry.layout.morph_position_words,
            &pack_deltas(
                renderer.morph_position_deltas(),
                entry.vertex_count as usize,
            ),
        )?;
        queue_words(
            uploads,
            buffers,
            entry.deformation_inputs,
            entry.layout.morph_normal_words,
            &pack_deltas(renderer.morph_normal_deltas(), entry.vertex_count as usize),
        )?;
        entry.morph_revision = renderer.morph_revision();
    }
    if entry.skin_matrices_revision != renderer.skin_matrices_revision() {
        queue_words(
            uploads,
            buffers,
            entry.deformation_inputs,
            entry.layout.matrix_words,
            &pack_matrices(renderer.skin_matrices()),
        )?;
        entry.skin_matrices_revision = renderer.skin_matrices_revision();
    }

    let matrix_count = renderer.skin_matrices().len() as u32;
    if entry.matrix_count != matrix_count {
        let params = deformation_params(entry.vertex_count as usize, renderer, entry.layout);
        uploads.write(buffers, entry.params, 0, bytemuck::bytes_of(&params))?;
        entry.matrix_count = matrix_count;
    }
    entry.geometry_revision = renderer.geometry_revision();
    Ok(())
}

fn dispatch_for(entry: &SkinnedMeshGpuBuffer) -> SkinnedMeshDispatch {
    SkinnedMeshDispatch {
        bind_group: entry.bind_group.clone(),
        vertex_count: entry.vertex_count,
    }
}

fn deformation_params(
    vertex_count: usize,
    renderer: &SkinnedMeshRenderer3D,
    layout: DeformationInputLayout,
) -> DeformationParams {
    DeformationParams {
        vertex_count: vertex_count as u32,
        matrix_count: renderer.skin_matrices().len() as u32,
        morph_position_offset: layout.morph_position_words as u32,
        morph_normal_offset: layout.morph_normal_words as u32,
        matrix_offset: layout.matrix_words as u32,
        vertex_words: (SURFACE_VERTEX_STRIDE / std::mem::size_of::<u32>() as u64) as u32,
        padding: [0; 2],
    }
}

pub(super) fn valid_deformation_inputs(mesh: &Mesh, renderer: &SkinnedMeshRenderer3D) -> bool {
    let matrix_count = renderer.skin_matrices().len();
    !mesh.positions.is_empty()
        && matrix_count > 0
        && renderer
            .skin_matrices()
            .iter()
            .all(|matrix| matrix.to_cols_array().iter().all(|value| value.is_finite()))
        && renderer
            .morph_position_deltas()
            .iter()
            .take(mesh.positions.len())
            .chain(
                renderer
                    .morph_normal_deltas()
                    .iter()
                    .take(mesh.positions.len()),
            )
            .flatten()
            .all(|value| value.is_finite())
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
#[path = "../tests/skinned_mesh/gpu.rs"]
mod tests;
