use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

use acacia_core::{Entity, Resource};
use acacia_gpu::api::{BindGroup, ComputePipeline};
use acacia_gpu::{BufferStore, FrameUploadBatch, GpuBufferId, GpuDevice};
use acacia_mesh::{Mesh, SURFACE_VERTEX_STRIDE};
use acacia_rhi::{BufferDescriptor, BufferUsages};

use super::inputs::{
    DeformInputs, DeformationInputLayout, DeformationParams, FLAG_HISTORY, FLAG_SKINNED, VERTEX_WORDS,
    deform_input_usages, deform_output_usages, deform_params_usages, is_skinned, pack_influences, pack_matrices,
    pack_weights, queue_words, reads_base_vertices, valid_deformation_inputs,
};
use super::morph::MorphTargetSet;
use super::pipeline::DeformBindings;
use super::position_stream::PositionStreamEntry;
use super::shared::SharedBuffers;
use super::static_morph::StaticMorphEntry;
use super::topology::MeshTopology;
use super::{SkinnedMeshDeformerGpu, SkinnedMeshRenderer};

#[derive(Clone, Debug)]
struct SkinnedInputState {
    deformation_inputs: GpuBufferId,
    deformation_capacity: usize,
    params: GpuBufferId,
    params_value: DeformationParams,
    layout: DeformationInputLayout,
    geometry_revision: u64,
    skin_matrices_revision: u64,
    influences_revision: u64,
    morph_revision: u64,
}

impl SkinnedInputState {
    fn new(
        deformation_inputs: GpuBufferId,
        params: GpuBufferId,
        params_value: DeformationParams,
        layout: DeformationInputLayout,
        renderer: &SkinnedMeshRenderer,
    ) -> Self {
        Self {
            deformation_inputs,
            deformation_capacity: layout.total_bytes(),
            params,
            params_value,
            layout,
            geometry_revision: renderer.geometry_revision_internal(),
            skin_matrices_revision: renderer.skin_matrices_revision(),
            influences_revision: renderer.influences_revision(),
            morph_revision: renderer.morph_revision_internal(),
        }
    }
}

#[derive(Clone, Debug)]
pub(super) struct SkinnedMeshGpuBuffer {
    pub(super) output: GpuBufferId,
    previous: GpuBufferId,
    seen_frame: u64,
    history_valid: bool,
    moving: bool,
    pub(super) output_capacity: usize,
    input_state: SkinnedInputState,
    pub(super) base_vertices: GpuBufferId,
    bind_group: BindGroup,
    deformer_generation: u64,
    pub(super) vertex_count: u32,
    level: EntryLevel,
    queued_batch: Option<u64>,
}

/// Which store entry a pending dispatch belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum DispatchOwner {
    Skinned(Entity),
    StaticMorph(Entity),
    PositionStream(Entity),
}

pub(super) struct SkinnedMeshDispatch {
    pub(super) bind_group: BindGroup,
    pub(super) vertex_count: u32,
}

/// One frame's dispatches: deformation first, then the surface frames that
/// read the deformed positions.
pub(super) struct DispatchBatch {
    pub(super) deform_pipeline: ComputePipeline,
    pub(super) surface_pipeline: ComputePipeline,
    pub(super) deform: Vec<SkinnedMeshDispatch>,
    pub(super) surface: Vec<SkinnedMeshDispatch>,
}

struct PendingDispatches<D> {
    batch: u64,
    deform: Vec<(DispatchOwner, D)>,
    surface: Vec<(DispatchOwner, D)>,
}

impl<D> Default for PendingDispatches<D> {
    fn default() -> Self {
        Self {
            batch: 0,
            deform: Vec::new(),
            surface: Vec::new(),
        }
    }
}

impl<D> PendingDispatches<D> {
    fn queue(&mut self, owner: DispatchOwner, queued_batch: &mut Option<u64>, deform: Option<D>, surface: Option<D>) {
        if *queued_batch == Some(self.batch) {
            return;
        }
        *queued_batch = Some(self.batch);
        if let Some(dispatch) = deform {
            self.deform.push((owner, dispatch));
        }
        if let Some(dispatch) = surface {
            self.surface.push((owner, dispatch));
        }
    }

    fn drop_owner(&mut self, owner: DispatchOwner) {
        self.deform.retain(|(queued, _)| *queued != owner);
        self.surface.retain(|(queued, _)| *queued != owner);
    }

    fn take_batch(&mut self) -> Option<(Vec<D>, Vec<D>)> {
        if self.deform.is_empty() && self.surface.is_empty() {
            return None;
        }
        self.batch = self.batch.wrapping_add(1);
        let take = |dispatches: &mut Vec<(DispatchOwner, D)>| {
            std::mem::take(dispatches)
                .into_iter()
                .map(|(_, dispatch)| dispatch)
                .collect()
        };
        Some((take(&mut self.deform), take(&mut self.surface)))
    }
}

/// GPU vertex outputs for deformed meshes: skinned and morphed renderers,
/// morphed static meshes and position streams such as cloth.
pub struct SkinnedMeshGpuStore {
    pub(super) buffers: HashMap<Entity, SkinnedMeshGpuBuffer>,
    pub(super) static_morphs: HashMap<Entity, StaticMorphEntry>,
    pub(super) position_streams: HashMap<Entity, PositionStreamEntry>,
    /// Every morph asset's deltas, uploaded once and shared by its entities.
    pub(super) morph_deltas: SharedBuffers<MorphTargetSet, ()>,
    /// Every mesh's triangle adjacency and the word its triangles start at.
    pub(super) topologies: SharedBuffers<Mesh, u32>,
    /// Every statically morphed mesh's bind-pose vertices.
    pub(super) static_bases: SharedBuffers<Mesh, ()>,
    pub(super) deformer: Option<SkinnedMeshDeformerGpu>,
    pub(super) deformer_generation: u64,
    pending: Mutex<PendingDispatches<SkinnedMeshDispatch>>,
    frame: u64,
}

impl Resource for SkinnedMeshGpuStore {}

impl SkinnedMeshGpuStore {
    pub fn new() -> Self {
        Self {
            buffers: HashMap::new(),
            static_morphs: HashMap::new(),
            position_streams: HashMap::new(),
            morph_deltas: SharedBuffers::new(),
            topologies: SharedBuffers::new(),
            static_bases: SharedBuffers::new(),
            deformer: None,
            deformer_generation: 0,
            pending: Mutex::new(PendingDispatches::default()),
            frame: 0,
        }
    }

    /// Advances deformation history once before any camera or shadow collection.
    pub fn begin_frame(&mut self) {
        self.frame = self.frame.wrapping_add(1);
        for entry in self.buffers.values_mut() {
            entry.history_valid = has_consecutive_frame_history(entry.seen_frame, self.frame);
            entry.moving = false;
        }
    }

    /// Previous vertices only when this frame changed a continuously visible mesh.
    pub fn previous_vertices(&self, entity: Entity) -> Option<GpuBufferId> {
        self.buffers
            .get(&entity)
            .and_then(|entry| entry.moving.then_some(entry.previous))
    }

    pub fn install_deformer(&mut self, deformer: SkinnedMeshDeformerGpu) {
        self.deformer = Some(deformer);
        self.deformer_generation = self.deformer_generation.wrapping_add(1);
    }

    /// Deforms `mesh` for `entity` with `renderer`'s inputs from
    /// `base_vertices`, `mesh`'s own vertices, and answers the buffer it
    /// draws with. The renderer's inputs follow `base_mesh`'s vertex order:
    /// `mesh` is `base_mesh` with no `source_vertices`, or a LOD level of it
    /// that [`Self::maps_level`] accepts. Another mesh or map rebuilds the
    /// entry, so the first frame at a new level has no previous vertices.
    #[allow(clippy::too_many_arguments)]
    pub fn prepare(
        &mut self,
        entity: Entity,
        base_mesh: &Mesh,
        mesh: Arc<Mesh>,
        source_vertices: Option<&[u32]>,
        renderer: &SkinnedMeshRenderer,
        base_vertices: GpuBufferId,
        gpu: &GpuDevice,
        buffers: &mut BufferStore,
        uploads: &mut FrameUploadBatch,
    ) -> Option<GpuBufferId> {
        if !valid_deformation_inputs(base_mesh, mesh.as_ref(), renderer, source_vertices) {
            self.remove(entity, buffers);
            return None;
        }
        let deformer = self.deformer.clone()?;

        let vertex_count = mesh.positions().len();
        let layout = renderer_layout(renderer, vertex_count, source_vertices);
        let output_size = skinned_output_bytes(vertex_count)?;
        let needs_recreate = self.buffers.get(&entity).is_none_or(|entry| {
            needs_skinned_recreate(
                entry.output_capacity,
                output_size,
                entry.base_vertices,
                base_vertices,
                entry.deformer_generation,
                self.deformer_generation,
                entry.level.is(&mesh, source_vertices),
            )
        });

        if needs_recreate {
            self.remove(entity, buffers);
            let level = EntryLevel::new(mesh, source_vertices, renderer, self.levels());
            let morph_targets = level.morph_targets.clone();
            let morph_deltas = match &morph_targets {
                Some(targets) => Some(self.acquire_morph_deltas(targets, gpu, buffers)?),
                None => None,
            };
            let Some(mut entry) = create_entry(
                level,
                renderer,
                base_vertices,
                morph_deltas,
                layout,
                output_size,
                self.deformer_generation,
                &deformer,
                gpu,
                buffers,
            ) else {
                if let Some(targets) = &morph_targets {
                    self.morph_deltas.release(targets, buffers);
                }
                return None;
            };
            entry.seen_frame = self.frame;
            let output = entry.output;
            self.queue_skinned(entity, &mut entry);
            self.buffers.insert(entity, entry);
            return Some(output);
        }

        let mut entry = self
            .buffers
            .remove(&entity)
            .expect("checked skinned GPU entry disappeared");
        entry.seen_frame = self.frame;
        entry.moving = entry.history_valid;
        let rebind = needs_skinned_rebind(
            entry.input_state.deformation_capacity,
            entry.input_state.layout,
            layout,
            same_targets(entry.level.morph_source.as_ref(), renderer.morph_targets_internal()),
        );
        let updated = if rebind {
            self.rebind_inputs(entity, &mut entry, renderer, layout, &deformer, gpu, buffers)
        } else {
            let inputs = entry.level.inputs(renderer, entry.vertex_count as usize);
            update_skinned_input_state(&mut entry.input_state, &inputs, buffers, uploads).ok()
        };
        match updated {
            Some(()) => {
                let output = entry.output;
                self.queue_skinned(entity, &mut entry);
                self.buffers.insert(entity, entry);
                Some(output)
            }
            None => {
                self.buffers.insert(entity, entry);
                self.remove(entity, buffers);
                None
            }
        }
    }

    /// Rebuilds `entry`'s inputs, parameters and bind group for a new input
    /// layout or morph target set. The output and previous vertices stay,
    /// so the mesh keeps its deformation history. `entry` is out of the
    /// store while it rebinds.
    #[allow(clippy::too_many_arguments)]
    fn rebind_inputs(
        &mut self,
        entity: Entity,
        entry: &mut SkinnedMeshGpuBuffer,
        renderer: &SkinnedMeshRenderer,
        layout: DeformationInputLayout,
        deformer: &SkinnedMeshDeformerGpu,
        gpu: &GpuDevice,
        buffers: &mut BufferStore,
    ) -> Option<()> {
        let level = entry.level.with_morphs(renderer, self.levels());
        let morph_targets = level.morph_targets.clone();
        let morph_deltas = match &morph_targets {
            Some(targets) => Some(self.acquire_morph_deltas(targets, gpu, buffers)?),
            None => None,
        };
        let targets = EntryTargets {
            output: entry.output,
            previous: entry.previous,
            base_vertices: entry.base_vertices,
            morph_deltas,
        };
        let deform = level.inputs(renderer, entry.vertex_count as usize);
        let Some(inputs) = create_inputs(&deform, layout, targets, deformer, gpu, buffers) else {
            if let Some(targets) = &morph_targets {
                self.morph_deltas.release(targets, buffers);
            }
            return None;
        };
        // A dispatch queued this batch binds the inputs about to be destroyed.
        self.drop_pending(DispatchOwner::Skinned(entity));
        entry.queued_batch = None;
        let _ = buffers.destroy(entry.input_state.deformation_inputs);
        let _ = buffers.destroy(entry.input_state.params);
        if let Some(targets) = &entry.level.morph_targets {
            self.morph_deltas.release(targets, buffers);
        }
        entry.set_inputs(inputs, renderer, level);
        Some(())
    }

    /// What every skinned entry deforms.
    fn levels(&self) -> impl Iterator<Item = &EntryLevel> {
        self.buffers.values().map(|entry| &entry.level)
    }

    /// Whether `prepare` deforms `level`, a LOD level of `base`, for
    /// `renderer`: `source_vertices` names a base vertex for each vertex of
    /// `level`, and a skin, if any, holds one influence per base vertex.
    pub fn maps_level(renderer: &SkinnedMeshRenderer, base: &Mesh, level: &Mesh, source_vertices: &[u32]) -> bool {
        reads_base_vertices(base, level, renderer, Some(source_vertices))
    }

    pub(super) fn take_dispatch_batch(&self) -> Option<DispatchBatch> {
        let deformer = self.deformer.as_ref()?;
        let mut pending = self.pending.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let (deform, surface) = pending.take_batch()?;
        Some(DispatchBatch {
            deform_pipeline: deformer.pipeline().clone(),
            surface_pipeline: deformer.surface_pipeline().clone(),
            deform,
            surface,
        })
    }

    /// Queues `dispatch` unless this batch already holds the owner's, which
    /// binds the same buffers.
    pub(super) fn queue_dispatch(
        &mut self,
        owner: DispatchOwner,
        queued_batch: &mut Option<u64>,
        deform: Option<SkinnedMeshDispatch>,
        surface: Option<SkinnedMeshDispatch>,
    ) {
        let pending = self.pending.get_mut().unwrap_or_else(|poisoned| poisoned.into_inner());
        pending.queue(owner, queued_batch, deform, surface);
    }

    pub(super) fn drop_pending(&mut self, owner: DispatchOwner) {
        let pending = self.pending.get_mut().unwrap_or_else(|poisoned| poisoned.into_inner());
        pending.drop_owner(owner);
    }

    fn queue_skinned(&mut self, entity: Entity, entry: &mut SkinnedMeshGpuBuffer) {
        let dispatch = SkinnedMeshDispatch {
            bind_group: entry.bind_group.clone(),
            vertex_count: entry.vertex_count,
        };
        self.queue_dispatch(
            DispatchOwner::Skinned(entity),
            &mut entry.queued_batch,
            Some(dispatch),
            None,
        );
    }

    /// The shared delta buffer of `targets`, uploaded for its first user.
    pub(super) fn acquire_morph_deltas(
        &mut self,
        targets: &Arc<MorphTargetSet>,
        gpu: &GpuDevice,
        buffers: &mut BufferStore,
    ) -> Option<GpuBufferId> {
        let limit = gpu.limits().max_storage_buffer_binding_size;
        self.morph_deltas
            .acquire(targets, |targets| {
                let words = morph_delta_upload_words(targets, limit)?;
                let handle = buffers.create_init(
                    gpu,
                    "morph_target_deltas",
                    bytemuck::cast_slice(&words),
                    BufferUsages::STORAGE,
                );
                Some((handle, ()))
            })
            .map(|(handle, ())| handle)
    }

    /// The shared adjacency buffer of `mesh` and its triangle offset.
    pub(super) fn acquire_topology(
        &mut self,
        mesh: &Arc<Mesh>,
        gpu: &GpuDevice,
        buffers: &mut BufferStore,
    ) -> Option<(GpuBufferId, u32)> {
        let limit = gpu.limits().max_storage_buffer_binding_size;
        self.topologies.acquire(mesh, |mesh| {
            let topology = mesh_topology_within_limit(mesh, limit)?;
            let handle = buffers.create_init(
                gpu,
                "mesh_surface_topology",
                bytemuck::cast_slice(&topology.words),
                BufferUsages::STORAGE,
            );
            Some((handle, topology.triangle_offset))
        })
    }

    pub fn remove(&mut self, entity: Entity, buffers: &mut BufferStore) -> bool {
        let Some(entry) = self.buffers.remove(&entity) else {
            return false;
        };
        let _ = buffers.destroy(entry.output);
        let _ = buffers.destroy(entry.previous);
        let _ = buffers.destroy(entry.input_state.deformation_inputs);
        let _ = buffers.destroy(entry.input_state.params);
        if let Some(targets) = &entry.level.morph_targets {
            self.morph_deltas.release(targets, buffers);
        }
        self.drop_pending(DispatchOwner::Skinned(entity));
        true
    }

    pub fn cleanup_stale(&mut self, live_entities: &HashSet<Entity>, buffers: &mut BufferStore) -> usize {
        let stale = self
            .buffers
            .iter()
            .filter(|(entity, entry)| is_stale_skinned_entry(**entity, entry.seen_frame, self.frame, live_entities))
            .map(|(entity, _)| *entity)
            .collect::<Vec<_>>();
        let count = stale.len();
        for entity in stale {
            self.remove(entity, buffers);
        }
        count
    }

    pub fn get(&self, entity: Entity) -> Option<GpuBufferId> {
        self.buffers.get(&entity).map(|entry| entry.output)
    }

    pub fn get_current(&mut self, entity: Entity, mesh: &Arc<Mesh>, geometry_revision: u64) -> Option<GpuBufferId> {
        self.buffers.get_mut(&entity).and_then(|entry| {
            matches_current_skinned_entry(
                entry.input_state.geometry_revision,
                geometry_revision,
                Arc::ptr_eq(&entry.level.mesh, mesh),
            )
            .then(|| {
                entry.seen_frame = self.frame;
                entry.output
            })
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

pub(super) fn collect_unkept_entities(
    entries: impl Iterator<Item = (Entity, GpuBufferId)>,
    mut keep: impl FnMut(Entity, GpuBufferId) -> bool,
) -> Vec<Entity> {
    entries
        .filter(|(entity, output)| !keep(*entity, *output))
        .map(|(entity, _)| entity)
        .collect()
}

fn skinned_output_bytes(vertex_count: usize) -> Option<usize> {
    vertex_count.checked_mul(SURFACE_VERTEX_STRIDE as usize)
}

fn skinned_previous_usages() -> BufferUsages {
    BufferUsages::VERTEX.union(BufferUsages::STORAGE)
}

fn has_consecutive_frame_history(seen_frame: u64, current_frame: u64) -> bool {
    seen_frame.wrapping_add(1) == current_frame
}

fn is_stale_skinned_entry(
    entity: Entity,
    seen_frame: u64,
    current_frame: u64,
    live_entities: &HashSet<Entity>,
) -> bool {
    !live_entities.contains(&entity) && seen_frame.wrapping_add(1) < current_frame
}

fn matches_current_skinned_entry(entry_revision: u64, geometry_revision: u64, same_mesh: bool) -> bool {
    entry_revision == geometry_revision && same_mesh
}

fn needs_skinned_recreate(
    output_capacity: usize,
    output_size: usize,
    entry_base: GpuBufferId,
    base_vertices: GpuBufferId,
    entry_generation: u64,
    deformer_generation: u64,
    same_mesh: bool,
) -> bool {
    output_capacity < output_size
        || entry_base != base_vertices
        || entry_generation != deformer_generation
        || !same_mesh
}

fn needs_skinned_rebind(
    deformation_capacity: usize,
    entry_layout: DeformationInputLayout,
    layout: DeformationInputLayout,
    same_morph_targets: bool,
) -> bool {
    deformation_capacity < layout.total_bytes()
        || entry_layout.morph_words != layout.morph_words
        || entry_layout.matrix_words != layout.matrix_words
        || !same_morph_targets
}

fn morph_delta_upload_words(targets: &MorphTargetSet, max_binding_bytes: u64) -> Option<Vec<u32>> {
    targets
        .delta_words()
        .filter(|words| !words.is_empty() && (words.len() * size_of::<u32>()) as u64 <= max_binding_bytes)
}

fn mesh_topology_within_limit(mesh: &Mesh, max_binding_bytes: u64) -> Option<MeshTopology> {
    let topology = MeshTopology::new(mesh)?;
    ((topology.words.len() * size_of::<u32>()) as u64 <= max_binding_bytes).then_some(topology)
}

fn same_targets(entry: Option<&Arc<MorphTargetSet>>, renderer: Option<&Arc<MorphTargetSet>>) -> bool {
    match (entry, renderer) {
        (Some(entry), Some(renderer)) => Arc::ptr_eq(entry, renderer),
        (None, None) => true,
        _ => false,
    }
}

/// The input layout of `renderer` deforming `vertex_count` vertices, which
/// read its inputs through `source_vertices`.
fn renderer_layout(
    renderer: &SkinnedMeshRenderer,
    vertex_count: usize,
    source_vertices: Option<&[u32]>,
) -> DeformationInputLayout {
    let influence_section = if is_skinned(renderer) {
        let deform = DeformInputs {
            renderer,
            vertex_count,
            source_vertices,
            morph_targets: None,
        };
        deform.influence_section_words()
    } else {
        0
    };
    DeformationInputLayout::new(
        influence_section,
        renderer
            .morph_targets_internal()
            .map_or(0, |targets| targets.target_count()),
        renderer.skin_matrices().len(),
    )
}

/// What an entry deforms: a mesh, the source vertices it reads the
/// renderer's inputs through, and the morph targets whose deltas it binds.
#[derive(Clone, Debug)]
struct EntryLevel {
    /// The base mesh or one of its LOD levels.
    mesh: Arc<Mesh>,
    /// For a LOD level, the base vertex each vertex of `mesh` reads the
    /// renderer's inputs from.
    source_vertices: Option<Vec<u32>>,
    /// The renderer's morph targets.
    morph_source: Option<Arc<MorphTargetSet>>,
    /// The targets whose shared deltas the entry binds: `morph_source`, or
    /// for a LOD level its gather onto the level.
    morph_targets: Option<Arc<MorphTargetSet>>,
}

impl EntryLevel {
    /// `mesh` through `source_vertices` with `renderer`'s morph targets. A
    /// LOD level takes the gather of one of `levels` at the same level from
    /// the same targets, so their entries share its deltas, or gathers them.
    fn new<'a>(
        mesh: Arc<Mesh>,
        source_vertices: Option<&[u32]>,
        renderer: &SkinnedMeshRenderer,
        levels: impl IntoIterator<Item = &'a EntryLevel>,
    ) -> Self {
        let morph_source = renderer.morph_targets_internal().cloned();
        let morph_targets = morph_source.as_ref().map(|targets| match source_vertices {
            None => Arc::clone(targets),
            Some(sources) => levels
                .into_iter()
                .find(|level| {
                    level.is(&mesh, source_vertices)
                        && level
                            .morph_source
                            .as_ref()
                            .is_some_and(|source| Arc::ptr_eq(source, targets))
                })
                .and_then(|level| level.morph_targets.clone())
                .unwrap_or_else(|| Arc::new(targets.for_level(sources))),
        });
        Self {
            mesh,
            source_vertices: source_vertices.map(<[u32]>::to_vec),
            morph_source,
            morph_targets,
        }
    }

    /// This level with `renderer`'s morph targets as they are now, sharing
    /// its own gather or one of `levels`'.
    fn with_morphs<'a>(
        &'a self,
        renderer: &SkinnedMeshRenderer,
        levels: impl IntoIterator<Item = &'a EntryLevel>,
    ) -> Self {
        let levels = std::iter::once(self).chain(levels);
        Self::new(
            Arc::clone(&self.mesh),
            self.source_vertices.as_deref(),
            renderer,
            levels,
        )
    }

    /// Whether this deforms `mesh` through `source_vertices`.
    fn is(&self, mesh: &Arc<Mesh>, source_vertices: Option<&[u32]>) -> bool {
        Arc::ptr_eq(&self.mesh, mesh) && self.source_vertices.as_deref() == source_vertices
    }

    /// What this level's `vertex_count` vertices read of `renderer`.
    fn inputs<'a>(&'a self, renderer: &'a SkinnedMeshRenderer, vertex_count: usize) -> DeformInputs<'a> {
        DeformInputs {
            renderer,
            vertex_count,
            source_vertices: self.source_vertices.as_deref(),
            morph_targets: self.morph_targets.as_deref(),
        }
    }
}

/// The buffers an entry's deformation reads and writes besides its own inputs.
struct EntryTargets {
    output: GpuBufferId,
    previous: GpuBufferId,
    base_vertices: GpuBufferId,
    morph_deltas: Option<GpuBufferId>,
}

/// An entry's packed inputs and parameters, and the bind group over them.
struct EntryInputs {
    deformation_inputs: GpuBufferId,
    params: GpuBufferId,
    params_value: DeformationParams,
    bind_group: BindGroup,
    layout: DeformationInputLayout,
}

impl SkinnedMeshGpuBuffer {
    /// Takes `inputs`, packed from `renderer` as it is now for `level`.
    fn set_inputs(&mut self, inputs: EntryInputs, renderer: &SkinnedMeshRenderer, level: EntryLevel) {
        self.input_state = SkinnedInputState::new(
            inputs.deformation_inputs,
            inputs.params,
            inputs.params_value,
            inputs.layout,
            renderer,
        );
        self.bind_group = inputs.bind_group;
        self.level = level;
    }
}

#[allow(clippy::too_many_arguments)]
fn create_entry(
    level: EntryLevel,
    renderer: &SkinnedMeshRenderer,
    base_vertices: GpuBufferId,
    morph_deltas: Option<GpuBufferId>,
    layout: DeformationInputLayout,
    output_size: usize,
    deformer_generation: u64,
    deformer: &SkinnedMeshDeformerGpu,
    gpu: &GpuDevice,
    buffers: &mut BufferStore,
) -> Option<SkinnedMeshGpuBuffer> {
    let output = buffers.create(
        gpu,
        &BufferDescriptor::labeled("skinned_mesh_vertices", output_size as u64, deform_output_usages()),
    );
    let previous = buffers.create(
        gpu,
        &BufferDescriptor::labeled(
            "skinned_mesh_previous_vertices",
            output_size as u64,
            skinned_previous_usages(),
        ),
    );
    let vertex_count = level.mesh.positions().len() as u32;
    let targets = EntryTargets {
        output,
        previous,
        base_vertices,
        morph_deltas,
    };
    let deform = level.inputs(renderer, vertex_count as usize);
    let Some(inputs) = create_inputs(&deform, layout, targets, deformer, gpu, buffers) else {
        let _ = buffers.destroy(output);
        let _ = buffers.destroy(previous);
        return None;
    };
    Some(SkinnedMeshGpuBuffer {
        output,
        previous,
        seen_frame: 0,
        history_valid: false,
        moving: false,
        output_capacity: output_size,
        input_state: SkinnedInputState::new(
            inputs.deformation_inputs,
            inputs.params,
            inputs.params_value,
            inputs.layout,
            renderer,
        ),
        base_vertices,
        bind_group: inputs.bind_group,
        deformer_generation,
        vertex_count,
        level,
        queued_batch: None,
    })
}

/// `deform`'s inputs packed in `layout`, its parameters, and the bind group
/// over them and `targets`. None, holding no buffer, when binding fails.
fn create_inputs(
    deform: &DeformInputs<'_>,
    layout: DeformationInputLayout,
    targets: EntryTargets,
    deformer: &SkinnedMeshDeformerGpu,
    gpu: &GpuDevice,
    buffers: &mut BufferStore,
) -> Option<EntryInputs> {
    let deformation_words = pack_deformation_inputs(deform, layout);
    let deformation_inputs = buffers.create_init(
        gpu,
        "skinned_mesh_deformation_inputs",
        bytemuck::cast_slice(&deformation_words),
        deform_input_usages(),
    );
    let params_value = deformation_params(deform, layout);
    let params = buffers.create_init(
        gpu,
        "skinned_mesh_deformation_params",
        bytemuck::bytes_of(&params_value),
        deform_params_usages(),
    );
    let bindings = DeformBindings {
        base_vertices: targets.base_vertices,
        inputs: deformation_inputs,
        output: targets.output,
        previous: targets.previous,
        params,
        morph_deltas: targets.morph_deltas.unwrap_or(targets.base_vertices),
    };
    let Ok(bind_group) = deformer.create_bind_group(gpu, buffers, &bindings) else {
        let _ = buffers.destroy(deformation_inputs);
        let _ = buffers.destroy(params);
        return None;
    };
    Some(EntryInputs {
        deformation_inputs,
        params,
        params_value,
        bind_group,
        layout,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct SkinnedUpdatePlan {
    upload_influences: bool,
    upload_morph_weights: bool,
    upload_skin_matrices: bool,
    upload_params: bool,
    params: DeformationParams,
}

fn plan_skinned_update(
    influences_revision: u64,
    morph_revision: u64,
    skin_matrices_revision: u64,
    current_params: DeformationParams,
    deform: &DeformInputs<'_>,
    layout: DeformationInputLayout,
) -> SkinnedUpdatePlan {
    let renderer = deform.renderer;
    let params = deformation_params(deform, layout);
    SkinnedUpdatePlan {
        upload_influences: influences_revision != renderer.influences_revision(),
        upload_morph_weights: morph_revision != renderer.morph_revision_internal(),
        upload_skin_matrices: skin_matrices_revision != renderer.skin_matrices_revision(),
        upload_params: current_params != params,
        params,
    }
}

fn update_skinned_input_state(
    state: &mut SkinnedInputState,
    deform: &DeformInputs<'_>,
    buffers: &BufferStore,
    uploads: &mut FrameUploadBatch,
) -> Result<(), acacia_gpu::GpuError> {
    let renderer = deform.renderer;
    let plan = plan_skinned_update(
        state.influences_revision,
        state.morph_revision,
        state.skin_matrices_revision,
        state.params_value,
        deform,
        state.layout,
    );
    if plan.upload_influences {
        queue_words(
            uploads,
            buffers,
            state.deformation_inputs,
            state.layout.influence_words,
            &pack_influences(deform),
        )?;
        state.influences_revision = renderer.influences_revision();
    }
    if plan.upload_morph_weights {
        queue_words(
            uploads,
            buffers,
            state.deformation_inputs,
            state.layout.morph_words,
            &pack_weights(renderer.morph_weights_internal()),
        )?;
        state.morph_revision = renderer.morph_revision_internal();
    }
    if plan.upload_skin_matrices {
        queue_words(
            uploads,
            buffers,
            state.deformation_inputs,
            state.layout.matrix_words,
            &pack_matrices(renderer.skin_matrices()),
        )?;
        state.skin_matrices_revision = renderer.skin_matrices_revision();
    }

    if plan.upload_params {
        uploads.write(buffers, state.params, 0, bytemuck::bytes_of(&plan.params))?;
        state.params_value = plan.params;
    }
    state.geometry_revision = renderer.geometry_revision_internal();
    Ok(())
}

fn deformation_params(deform: &DeformInputs<'_>, layout: DeformationInputLayout) -> DeformationParams {
    let renderer = deform.renderer;
    let skinned = if is_skinned(renderer) { FLAG_SKINNED } else { 0 };
    DeformationParams {
        vertex_count: deform.vertex_count as u32,
        matrix_count: renderer.skin_matrices().len() as u32,
        matrix_offset: layout.matrix_words as u32,
        vertex_words: VERTEX_WORDS,
        morph_offset: layout.morph_words as u32,
        morph_count: renderer.morph_weights_internal().len() as u32,
        morph_vertex_count: deform.morph_targets.map_or(0, MorphTargetSet::vertex_count),
        flags: FLAG_HISTORY + skinned,
    }
}

fn pack_deformation_inputs(deform: &DeformInputs<'_>, layout: DeformationInputLayout) -> Vec<u32> {
    let renderer = deform.renderer;
    let mut words = vec![0; layout.total_words];
    if is_skinned(renderer) {
        let influences = pack_influences(deform);
        words[layout.influence_words..layout.morph_words].copy_from_slice(&influences);
    }
    let weights = pack_weights(renderer.morph_weights_internal());
    words[layout.morph_words..layout.morph_words + weights.len()].copy_from_slice(&weights);
    let matrices = pack_matrices(renderer.skin_matrices());
    words[layout.matrix_words..layout.matrix_words + matrices.len()].copy_from_slice(&matrices);
    words
}

#[cfg(test)]
#[path = "../tests/skinned_mesh/gpu.rs"]
mod tests;
