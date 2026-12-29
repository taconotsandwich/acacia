use std::sync::Arc;

use acacia_core::Entity;
use acacia_gpu::api::BindGroup;
use acacia_gpu::{BufferStore, FrameUploadBatch, GpuBufferId, GpuDevice};
use acacia_mesh::{Mesh, MeshVertexAttributes, SURFACE_VERTEX_STRIDE};
use acacia_rhi::{BufferDescriptor, BufferUsages};

use super::gpu::{DispatchOwner, SkinnedMeshDispatch, collect_unkept_entities};
use super::inputs::{
    DeformationParams, VERTEX_WORDS, deform_input_usages, deform_output_usages, deform_params_usages, pack_weights,
    queue_words,
};
use super::pipeline::{DeformBindings, SurfaceBindings};
use super::topology::{FLAG_REGENERATE_NORMALS, SurfaceFrameParams};
use super::{MorphTargetSet, MorphWeight, SkinnedMeshGpuStore};

/// A morphed mesh without a skinned renderer: the deformation kernel with
/// skinning off writes a persistent vertex buffer, and the surface-frame
/// kernel rebuilds the normals and tangents the mesh does not author.
///
/// The bind-pose vertices are the store's own copy, shared per mesh, so an
/// asset reload that releases the drawn mesh's buffers mid-frame cannot leave
/// a queued dispatch reading a destroyed buffer.
pub(super) struct StaticMorphEntry {
    mesh: Arc<Mesh>,
    targets: Arc<MorphTargetSet>,
    weights: Vec<MorphWeight>,
    output: GpuBufferId,
    inputs: GpuBufferId,
    params: GpuBufferId,
    /// The kernel's history binding, unused without the history flag. Each
    /// entry owns one so no writable buffer is shared between dispatches.
    history: GpuBufferId,
    bind_group: BindGroup,
    surface: Option<SurfaceBinding>,
    deformer_generation: u64,
    vertex_count: u32,
    queued_batch: Option<u64>,
}

struct SurfaceBinding {
    params: GpuBufferId,
    bind_group: BindGroup,
}

impl SkinnedMeshGpuStore {
    /// The persistent vertex buffer of `entity`'s static mesh morphed by
    /// `weights`. Deformation runs only when the mesh, targets or weights
    /// change. None, and no buffer, when the targets do not match the mesh,
    /// a weight is invalid, or no deformer is installed.
    #[allow(clippy::too_many_arguments)]
    pub fn prepare_static_morph(
        &mut self,
        entity: Entity,
        mesh: Arc<Mesh>,
        targets: &Arc<MorphTargetSet>,
        weights: &[MorphWeight],
        gpu: &GpuDevice,
        buffers: &mut BufferStore,
        uploads: &mut FrameUploadBatch,
    ) -> Option<GpuBufferId> {
        self.accept_static_morph_inputs(entity, mesh.as_ref(), targets, weights, buffers)?;
        let Some(deformer) = self.deformer.clone() else {
            self.remove_static_morph(entity, buffers);
            return None;
        };
        let needs_recreate = self.static_morphs.get(&entity).is_none_or(|entry| {
            needs_static_morph_recreate(
                entry.deformer_generation,
                self.deformer_generation,
                Arc::ptr_eq(&entry.mesh, &mesh),
                Arc::ptr_eq(&entry.targets, targets),
            )
        });
        let mut entry = if needs_recreate {
            self.remove_static_morph(entity, buffers);
            self.create_static_entry(&mesh, targets, weights, &deformer, gpu, buffers)?
        } else {
            let entry = self
                .static_morphs
                .get_mut(&entity)
                .expect("checked static morph entry disappeared");
            let Some(plan) = plan_static_weight_update(&entry.weights, weights, &entry.targets, entry.vertex_count)
            else {
                return Some(entry.output);
            };
            if apply_static_weight_update(
                entry.inputs,
                entry.params,
                &mut entry.weights,
                &plan,
                weights,
                buffers,
                uploads,
            )
            .is_err()
            {
                self.remove_static_morph(entity, buffers);
                return None;
            }
            self.static_morphs
                .remove(&entity)
                .expect("checked static morph entry disappeared")
        };
        let output = entry.output;
        let deform = SkinnedMeshDispatch {
            bind_group: entry.bind_group.clone(),
            vertex_count: entry.vertex_count,
        };
        let surface = entry.surface.as_ref().map(|surface| SkinnedMeshDispatch {
            bind_group: surface.bind_group.clone(),
            vertex_count: entry.vertex_count,
        });
        self.queue_dispatch(
            DispatchOwner::StaticMorph(entity),
            &mut entry.queued_batch,
            Some(deform),
            surface,
        );
        self.static_morphs.insert(entity, entry);
        Some(output)
    }

    /// The current static morph output of `entity`.
    pub fn static_morph(&self, entity: Entity) -> Option<GpuBufferId> {
        self.static_morphs.get(&entity).map(|entry| entry.output)
    }

    /// Releases `entity`'s static morph buffers and returns the output they
    /// held.
    pub fn remove_static_morph(&mut self, entity: Entity, buffers: &mut BufferStore) -> Option<GpuBufferId> {
        let entry = self.static_morphs.remove(&entity)?;
        for handle in [entry.output, entry.inputs, entry.params, entry.history] {
            let _ = buffers.destroy(handle);
        }
        if let Some(surface) = &entry.surface {
            let _ = buffers.destroy(surface.params);
            self.topologies.release(&entry.mesh, buffers);
        }
        self.static_bases.release(&entry.mesh, buffers);
        self.morph_deltas.release(&entry.targets, buffers);
        self.drop_pending(DispatchOwner::StaticMorph(entity));
        Some(entry.output)
    }

    /// A new entry holding its shared buffers, or None holding none.
    fn create_static_entry(
        &mut self,
        mesh: &Arc<Mesh>,
        targets: &Arc<MorphTargetSet>,
        weights: &[MorphWeight],
        deformer: &super::SkinnedMeshDeformerGpu,
        gpu: &GpuDevice,
        buffers: &mut BufferStore,
    ) -> Option<StaticMorphEntry> {
        let limit = gpu.limits().max_storage_buffer_binding_size;
        let base_vertices = self
            .static_bases
            .acquire(mesh, |mesh| {
                let bytes = static_base_vertex_bytes(mesh, limit)?;
                let usage = BufferUsages::STORAGE;
                Some((
                    buffers.create_init(gpu, "morphed_mesh_base_vertices", &bytes, usage),
                    (),
                ))
            })
            .map(|(handle, ())| handle);
        let morph_deltas = self.acquire_morph_deltas(targets, gpu, buffers);
        let surface = surface_frame(mesh);
        let topology = match surface {
            Some(_) => self.acquire_topology(mesh, gpu, buffers),
            None => None,
        };
        let entry = resolve_static_entry_buffers(base_vertices, morph_deltas, surface, topology).and_then(|resolved| {
            build_static_entry(
                StaticMorphSource {
                    mesh: Arc::clone(mesh),
                    base_vertices: resolved.base_vertices,
                    targets: Arc::clone(targets),
                    weights,
                    morph_deltas: resolved.morph_deltas,
                    surface: resolved.surface,
                },
                self.deformer_generation,
                deformer,
                gpu,
                buffers,
            )
        });
        if entry.is_none() {
            if base_vertices.is_some() {
                self.static_bases.release(mesh, buffers);
            }
            if morph_deltas.is_some() {
                self.morph_deltas.release(targets, buffers);
            }
            if topology.is_some() {
                self.topologies.release(mesh, buffers);
            }
        }
        entry
    }

    pub(super) fn accept_static_morph_inputs(
        &mut self,
        entity: Entity,
        mesh: &Mesh,
        targets: &MorphTargetSet,
        weights: &[MorphWeight],
        buffers: &mut BufferStore,
    ) -> Option<()> {
        if !valid_static_morph_inputs(mesh, targets, weights) {
            self.remove_static_morph(entity, buffers);
            return None;
        }
        Some(())
    }

    /// Keeps the static morphs `keep` accepts, given each entity and its
    /// output, and releases the rest. Returns how many were released.
    pub fn retain_static_morphs(
        &mut self,
        buffers: &mut BufferStore,
        keep: impl FnMut(Entity, GpuBufferId) -> bool,
    ) -> usize {
        let released = collect_unkept_entities(
            self.static_morphs.iter().map(|(entity, entry)| (*entity, entry.output)),
            keep,
        );
        for entity in &released {
            self.remove_static_morph(*entity, buffers);
        }
        released.len()
    }
}

/// What a static morph entry deforms.
struct StaticMorphSource<'a> {
    mesh: Arc<Mesh>,
    base_vertices: GpuBufferId,
    targets: Arc<MorphTargetSet>,
    weights: &'a [MorphWeight],
    morph_deltas: GpuBufferId,
    surface: Option<(GpuBufferId, SurfaceFrameParams)>,
}

/// The surface-frame pass a morphed static mesh needs, as the CPU vertex
/// builder rebuilds them: normals for a position-only mesh and tangents past
/// the authored ones. None when the mesh authors both.
fn surface_frame(mesh: &Mesh) -> Option<SurfaceFrameParams> {
    let vertex_count = mesh.vertex_count();
    let regenerate = matches!(acacia_mesh::engine::vertex_format(mesh), MeshVertexAttributes::Position);
    let generated_start = acacia_mesh::engine::tangents(mesh).len().min(vertex_count);
    (regenerate || generated_start < vertex_count).then_some(SurfaceFrameParams {
        vertex_count: vertex_count as u32,
        vertex_words: VERTEX_WORDS,
        flags: if regenerate { FLAG_REGENERATE_NORMALS } else { 0 },
        generated_start: generated_start as u32,
        triangle_offset: 0,
        padding: [0; 3],
    })
}

fn static_params(targets: &MorphTargetSet, vertex_count: u32, weights: usize) -> DeformationParams {
    DeformationParams {
        vertex_count,
        matrix_count: 0,
        matrix_offset: 0,
        vertex_words: VERTEX_WORDS,
        morph_offset: 0,
        morph_count: weights as u32,
        morph_vertex_count: targets.vertex_count(),
        flags: 0,
    }
}

fn valid_static_morph_inputs(mesh: &Mesh, targets: &MorphTargetSet, weights: &[MorphWeight]) -> bool {
    let vertex_count = mesh.vertex_count();
    vertex_count > 0
        && vertex_count == targets.vertex_count() as usize
        && !weights.is_empty()
        && weights.len() <= targets.target_count()
        && targets.delta_bounds(weights).is_some()
}

fn needs_static_morph_recreate(
    entry_generation: u64,
    deformer_generation: u64,
    same_mesh: bool,
    same_targets: bool,
) -> bool {
    entry_generation != deformer_generation || !same_mesh || !same_targets
}

fn static_base_vertex_bytes(mesh: &Mesh, max_binding_bytes: u64) -> Option<Vec<u8>> {
    let bytes = acacia_mesh::engine::interleaved_vertex_data(mesh);
    ((bytes.len() as u64) <= max_binding_bytes).then_some(bytes)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct StaticEntryBuffers {
    base_vertices: GpuBufferId,
    morph_deltas: GpuBufferId,
    surface: Option<(GpuBufferId, SurfaceFrameParams)>,
}

fn resolve_static_entry_buffers(
    base_vertices: Option<GpuBufferId>,
    morph_deltas: Option<GpuBufferId>,
    surface: Option<SurfaceFrameParams>,
    topology: Option<(GpuBufferId, u32)>,
) -> Option<StaticEntryBuffers> {
    match (base_vertices, morph_deltas, surface, topology) {
        (Some(base_vertices), Some(morph_deltas), None, None) => Some(StaticEntryBuffers {
            base_vertices,
            morph_deltas,
            surface: None,
        }),
        (Some(base_vertices), Some(morph_deltas), Some(params), Some((topology, triangle_offset))) => {
            Some(StaticEntryBuffers {
                base_vertices,
                morph_deltas,
                surface: Some((topology, surface_frame_with_topology(params, triangle_offset))),
            })
        }
        _ => None,
    }
}

fn surface_frame_with_topology(params: SurfaceFrameParams, triangle_offset: u32) -> SurfaceFrameParams {
    SurfaceFrameParams {
        triangle_offset,
        ..params
    }
}

fn static_morph_output_bytes(vertex_count: u32) -> u64 {
    u64::from(vertex_count) * SURFACE_VERTEX_STRIDE
}

fn pack_static_weight_words(target_count: usize, weights: &[MorphWeight]) -> Vec<u32> {
    let mut weight_words = vec![0; (target_count * 2).max(1)];
    let packed = pack_weights(weights);
    weight_words[..packed.len()].copy_from_slice(&packed);
    weight_words
}

fn build_static_entry(
    source: StaticMorphSource<'_>,
    deformer_generation: u64,
    deformer: &super::SkinnedMeshDeformerGpu,
    gpu: &GpuDevice,
    buffers: &mut BufferStore,
) -> Option<StaticMorphEntry> {
    let vertex_count = source.mesh.vertex_count() as u32;
    let output = buffers.create(
        gpu,
        &BufferDescriptor::labeled(
            "morphed_mesh_vertices",
            static_morph_output_bytes(vertex_count),
            deform_output_usages(),
        ),
    );
    let weight_words = pack_static_weight_words(source.targets.target_count(), source.weights);
    let inputs = buffers.create_init(
        gpu,
        "morphed_mesh_weights",
        bytemuck::cast_slice(&weight_words),
        deform_input_usages(),
    );
    let params_value = static_params(&source.targets, vertex_count, source.weights.len());
    let params = buffers.create_init(
        gpu,
        "morphed_mesh_params",
        bytemuck::bytes_of(&params_value),
        deform_params_usages(),
    );
    let history = buffers.create(
        gpu,
        &BufferDescriptor::labeled("morphed_mesh_history", size_of::<u32>() as u64, BufferUsages::STORAGE),
    );
    let mut owned = vec![output, inputs, params, history];
    let bind_group = deformer.create_bind_group(
        gpu,
        buffers,
        &DeformBindings {
            base_vertices: source.base_vertices,
            inputs,
            output,
            previous: history,
            params,
            morph_deltas: source.morph_deltas,
        },
    );
    let surface = match (&bind_group, source.surface) {
        (Ok(_), Some((topology, surface_params))) => {
            let params = buffers.create_init(
                gpu,
                "morphed_mesh_surface_params",
                bytemuck::bytes_of(&surface_params),
                BufferUsages::UNIFORM,
            );
            owned.push(params);
            let bind_group = deformer.create_surface_bind_group(
                gpu,
                buffers,
                &SurfaceBindings {
                    topology,
                    output,
                    params,
                    // Unread without the position-stream flag.
                    positions: topology,
                },
            );
            Some(bind_group.map(|bind_group| SurfaceBinding { params, bind_group }))
        }
        _ => None,
    };
    let (Ok(bind_group), Ok(surface)) = (bind_group, surface.transpose()) else {
        for handle in owned {
            let _ = buffers.destroy(handle);
        }
        return None;
    };
    Some(StaticMorphEntry {
        mesh: source.mesh,
        targets: source.targets,
        weights: source.weights.to_vec(),
        output,
        inputs,
        params,
        history,
        bind_group,
        surface,
        deformer_generation,
        vertex_count,
        queued_batch: None,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct StaticWeightUpdatePlan {
    weight_words: Vec<u32>,
    params: Option<DeformationParams>,
}

fn plan_static_weight_update(
    existing: &[MorphWeight],
    next: &[MorphWeight],
    targets: &MorphTargetSet,
    vertex_count: u32,
) -> Option<StaticWeightUpdatePlan> {
    if existing == next {
        return None;
    }
    let weight_words = pack_weights(next);
    let params = (next.len() != existing.len()).then(|| static_params(targets, vertex_count, next.len()));
    Some(StaticWeightUpdatePlan { weight_words, params })
}

fn apply_static_weight_update(
    inputs: GpuBufferId,
    params: GpuBufferId,
    stored_weights: &mut Vec<MorphWeight>,
    plan: &StaticWeightUpdatePlan,
    weights: &[MorphWeight],
    buffers: &BufferStore,
    uploads: &mut FrameUploadBatch,
) -> Result<(), acacia_gpu::GpuError> {
    queue_words(uploads, buffers, inputs, 0, &plan.weight_words)?;
    if let Some(next_params) = &plan.params {
        uploads.write(buffers, params, 0, bytemuck::bytes_of(next_params))?;
    }
    stored_weights.clear();
    stored_weights.extend_from_slice(weights);
    Ok(())
}

#[cfg(test)]
#[path = "../tests/skinned_mesh/static_morph.rs"]
mod tests;
