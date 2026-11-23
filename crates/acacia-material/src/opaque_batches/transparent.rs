//! Pure host planning, key packing, and CPU reference sorting for GPU-culled
//! and GPU-sorted transparent draws inside [`super::OpaqueBatches`].

pub(crate) mod keys;

use std::collections::HashMap;
use std::sync::Arc;

use acacia_core::MaterialPipelineKind;
use acacia_gpu::{BufferStore, GpuBindGroupId, GpuBufferId};
use acacia_render::keyed_sort::KeyedSortLayout;
use acacia_render3d::{INDIRECT_ARGS_STRIDE, InstanceData, MeshPool};
use bytemuck::{Pod, Zeroable};

use super::builder::{MeshBinding, resolve_mesh_binding, resolved_gi_override};
use super::{AlphaVariant, BatchPipelineSpec, KEEP_GI_SENTINEL};
use crate::draw::{AuthoredDrawCommand, DrawCommand, DrawLists};
use crate::material::MaterialPassMask;

use keys::layer_order_from_sort_key;

pub(crate) const CANDIDATE_WORDS: usize = 8;
pub(crate) const GROUP_WORDS: usize = 8;
pub(crate) const SORT_KEY_WORDS: u32 = 3;
pub(crate) const SORT_META_BYTES: u64 = 16;
pub(crate) const MAX_INTERLEAVED_SLOTS: usize = 512;
pub(crate) const WORKGROUP_SIZE: u32 = 64;
pub(crate) const INSTANCE_DATA_BYTES: usize = std::mem::size_of::<InstanceData>();

/// Strategy for emitting indirect draws and compacted instance data from the
/// sorted rank buffer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub(crate) enum TransparentDispatchMode {
    /// One group with identical mesh parameters: 1 indirect draw over a dense
    /// compacted range starting at slot 0.
    SingleGroupUniform = 0,
    /// One group whose draws reference distinct mesh spans in `MeshPool` or
    /// standalone buffers: 1 indirect argument per sorted rank.
    SingleGroupMultiMesh = 1,
    /// Multiple groups within `MAX_INTERLEAVED_SLOTS`: predicated rank-major
    /// indirect arguments preserve exact cross-group back-to-front ordering.
    Interleaved = 2,
    /// Multiple groups exceeding `MAX_INTERLEAVED_SLOTS`: each `(layer_order, group)`
    /// receives a contiguous, internally back-to-front sorted slice ordered by
    /// ascending `(sort_layer, sort_order)`.
    Grouped = 3,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ViewCullParams {
    pub frustum_planes: [[f32; 4]; 6],
    pub camera_position: [f32; 4],
    pub culling_mask: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct TransparentMeshArgs {
    pub index_count: u32,
    pub first_index: u32,
    pub base_vertex: i32,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct TransparentGroupKey {
    pub pipeline: BatchPipelineSpec,
    pub material_bind_group: GpuBindGroupId,
    pub vertex_buffer: GpuBufferId,
    pub index_buffer: GpuBufferId,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct TransparentGroupPlan {
    pub key: TransparentGroupKey,
    pub compact_offset: u32,
    pub indirect_offset: u32,
    pub uniform_mesh: bool,
    pub compact_stride: u32,
    pub candidate_count: u32,
    pub mesh_args: TransparentMeshArgs,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct TransparentCandidatePlan {
    pub instance_slot: u32,
    pub group_id: u32,
    pub layer_order: u32,
    pub entity_index: u32,
    pub gi_override: u32,
    pub mesh_args: TransparentMeshArgs,
}

#[derive(Clone, Debug)]
pub(crate) struct TransparentPlan {
    pub mode: TransparentDispatchMode,
    pub candidates: Vec<TransparentCandidatePlan>,
    pub groups: Vec<TransparentGroupPlan>,
    pub compact_stride: u32,
    pub indirect_first_instance: bool,
    pub compacted_instance_slots: u32,
    pub indirect_arg_count: u32,
    pub sort_layout: KeyedSortLayout,
}

#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub(crate) struct TransparentCullParamsGpu {
    pub frustum_planes: [[f32; 4]; 6],
    pub camera_position: [f32; 4],
    pub culling_mask: u32,
    pub candidate_count: u32,
    pub padded_count: u32,
    pub group_count: u32,
    pub groups_word_offset: u32,
    pub compact_stride: u32,
    pub indirect_first_instance: u32,
    pub mode: u32,
}

const _: () = assert!(std::mem::size_of::<TransparentCullParamsGpu>() == 144);

/// Which indirect-arg writer compute pipeline a dispatch mode runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CompactWriteKind {
    Single,
    MultiMesh,
    Interleaved,
    Grouped,
}

/// Which instance-compaction compute pipeline a dispatch mode runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CompactCopyKind {
    Single,
    MultiGroup,
}

/// One planned indirect draw step emitted by [`build_draw_steps`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct TransparentDrawStep {
    pub group_index: usize,
    pub slice: Option<(u32, u32)>,
    pub indirect_offset_bytes: u64,
    pub indirect_count: u32,
}

struct RawTransparentCommand {
    key: TransparentGroupKey,
    mesh_args: TransparentMeshArgs,
    layer_order: u32,
    entity_index: u32,
    gi_override: u32,
    first_slot: u32,
    instance_count: u32,
}

fn builtin_transparent_spec(cmd: &DrawCommand) -> BatchPipelineSpec {
    if let Some(pipeline) = cmd.pipeline_override {
        return BatchPipelineSpec::ShaderGraph {
            pipeline,
            double_sided: cmd.double_sided,
        };
    }
    let crossfade = cmd.crossfade && cmd.instances.is_none();
    match cmd.pipeline_kind {
        MaterialPipelineKind::Pbr => BatchPipelineSpec::Pbr {
            crossfade,
            double_sided: cmd.double_sided,
            shader: cmd.shader.clone(),
        },
        MaterialPipelineKind::Unlit => BatchPipelineSpec::Unlit {
            alpha: AlphaVariant::Blend,
            double_sided: cmd.double_sided,
            shader: cmd.shader.clone(),
        },
        MaterialPipelineKind::Lit => BatchPipelineSpec::Lit {
            alpha: AlphaVariant::Blend,
            crossfade,
        },
        MaterialPipelineKind::Stylized => BatchPipelineSpec::Stylized {
            alpha: AlphaVariant::Blend,
            crossfade,
        },
    }
}

/// Build the GPU transparent cull/sort/compaction plan resolving static geometry
/// through [`MeshPool`].
pub(crate) fn build_transparent_plan_pooled(
    draw_lists: &DrawLists,
    gi_indices: &HashMap<u32, u32>,
    pool: &mut MeshPool,
    buffers: &BufferStore,
    indirect_first_instance: bool,
    min_storage_offset_alignment: u32,
) -> Option<TransparentPlan> {
    build_transparent_plan_with_mesh_resolver(
        draw_lists,
        Some(gi_indices),
        indirect_first_instance,
        min_storage_offset_alignment,
        |override_vb, gpu_mesh| resolve_mesh_binding(pool, buffers, override_vb, gpu_mesh),
    )
}

/// Build the GPU transparent cull/sort/compaction plan directly from
/// [`DrawLists`] mesh buffers when [`MeshPool`] is unavailable.
pub(crate) fn build_transparent_plan_unpooled(
    draw_lists: &DrawLists,
    gi_indices: Option<&HashMap<u32, u32>>,
    indirect_first_instance: bool,
    min_storage_offset_alignment: u32,
) -> Option<TransparentPlan> {
    build_transparent_plan_with_mesh_resolver(
        draw_lists,
        gi_indices,
        indirect_first_instance,
        min_storage_offset_alignment,
        |override_vb, gpu_mesh| MeshBinding {
            mesh_kind: 1,
            vertex_buffer: override_vb.unwrap_or(gpu_mesh.vertex_buffer),
            index_buffer: gpu_mesh.index_buffer,
            first_index: 0,
            base_vertex: 0,
        },
    )
}

#[expect(
    clippy::mutable_key_type,
    reason = "a group key hashes its program by address, never by the pipelines behind it"
)]
fn build_transparent_plan_with_mesh_resolver(
    draw_lists: &DrawLists,
    gi_indices: Option<&HashMap<u32, u32>>,
    indirect_first_instance: bool,
    min_storage_offset_alignment: u32,
    mut resolve_mesh: impl FnMut(Option<GpuBufferId>, &acacia_render3d::GpuMesh) -> MeshBinding,
) -> Option<TransparentPlan> {
    let mut raw_commands: Vec<RawTransparentCommand> =
        Vec::with_capacity(draw_lists.authored_transparent.len() + draw_lists.transparent.len());

    for cmd in &draw_lists.authored_transparent {
        if let Some(raw) = collect_authored_command(cmd, &mut resolve_mesh) {
            raw_commands.push(raw);
        }
    }
    for cmd in &draw_lists.transparent {
        if let Some(raw) = collect_builtin_command(cmd, gi_indices, &mut resolve_mesh) {
            raw_commands.push(raw);
        }
    }

    let total_candidates: usize = raw_commands.iter().map(|c| c.instance_count as usize).sum();
    if total_candidates == 0 {
        return None;
    }

    let mut base_indices: HashMap<TransparentGroupKey, usize> = HashMap::new();
    let mut base_groups: Vec<TransparentGroupPlan> = Vec::new();
    let mut base_cmd_groups: Vec<u32> = Vec::with_capacity(raw_commands.len());
    for raw in &raw_commands {
        let group_id = push_group(
            &mut base_indices,
            &mut base_groups,
            raw.key.clone(),
            raw.mesh_args,
            raw.instance_count,
        );
        base_cmd_groups.push(group_id);
    }

    let mode = keys::choose_dispatch_mode(total_candidates, base_groups.len(), base_groups[0].uniform_mesh);
    let (mut groups, cmd_group_ids) = if mode == TransparentDispatchMode::Grouped {
        partition_grouped_by_layer_order(&raw_commands)
    } else {
        (base_groups, base_cmd_groups)
    };

    let mut candidates = Vec::with_capacity(total_candidates);
    for (raw, group_id) in raw_commands.iter().zip(cmd_group_ids) {
        for offset in 0..raw.instance_count {
            candidates.push(TransparentCandidatePlan {
                instance_slot: raw.first_slot + offset,
                group_id,
                layer_order: raw.layer_order,
                entity_index: raw.entity_index,
                gi_override: raw.gi_override,
                mesh_args: raw.mesh_args,
            });
        }
    }

    let slice_align = keys::effective_slice_alignment(indirect_first_instance, min_storage_offset_alignment);
    let (compact_stride, compacted_instance_slots, indirect_arg_count) = keys::layout_transparent_groups(
        mode,
        &mut groups,
        candidates.len() as u32,
        indirect_first_instance,
        slice_align,
    );
    let sort_layout = KeyedSortLayout::new(candidates.len() as u32, SORT_KEY_WORDS);

    Some(TransparentPlan {
        mode,
        candidates,
        groups,
        compact_stride,
        indirect_first_instance,
        compacted_instance_slots,
        indirect_arg_count,
        sort_layout,
    })
}

#[expect(
    clippy::mutable_key_type,
    reason = "a group key hashes its program by address, never by the pipelines behind it"
)]
fn partition_grouped_by_layer_order(raw_commands: &[RawTransparentCommand]) -> (Vec<TransparentGroupPlan>, Vec<u32>) {
    let mut keyed_indices: HashMap<(u32, TransparentGroupKey), usize> = HashMap::new();
    let mut unpermuted: Vec<(u32, TransparentGroupPlan)> = Vec::new();
    let mut raw_group_ids: Vec<usize> = Vec::with_capacity(raw_commands.len());

    for raw in raw_commands {
        let lookup = (raw.layer_order, raw.key.clone());
        let id = if let Some(&existing) = keyed_indices.get(&lookup) {
            let (_, group) = &mut unpermuted[existing];
            group.candidate_count += raw.instance_count;
            if group.mesh_args != raw.mesh_args {
                group.uniform_mesh = false;
            }
            existing
        } else {
            let next = unpermuted.len();
            keyed_indices.insert(lookup, next);
            unpermuted.push((
                raw.layer_order,
                TransparentGroupPlan {
                    key: raw.key.clone(),
                    compact_offset: 0,
                    indirect_offset: 0,
                    uniform_mesh: true,
                    compact_stride: 1,
                    candidate_count: raw.instance_count,
                    mesh_args: raw.mesh_args,
                },
            ));
            next
        };
        raw_group_ids.push(id);
    }

    let mut order: Vec<usize> = (0..unpermuted.len()).collect();
    order.sort_by_key(|&idx| (unpermuted[idx].0, idx));

    let mut remap = vec![0u32; unpermuted.len()];
    let mut groups = Vec::with_capacity(unpermuted.len());
    let mut slots: Vec<Option<TransparentGroupPlan>> = unpermuted.into_iter().map(|(_, g)| Some(g)).collect();
    for (sorted_pos, old_idx) in order.into_iter().enumerate() {
        remap[old_idx] = sorted_pos as u32;
        groups.push(slots[old_idx].take().expect("each group taken once"));
    }

    let cmd_groups = raw_group_ids.into_iter().map(|old| remap[old]).collect();
    (groups, cmd_groups)
}

fn collect_authored_command(
    cmd: &AuthoredDrawCommand,
    resolve_mesh: &mut impl FnMut(Option<GpuBufferId>, &acacia_render3d::GpuMesh) -> MeshBinding,
) -> Option<RawTransparentCommand> {
    if cmd.pipelines.is_empty() || cmd.gpu_mesh.index_count == 0 {
        return None;
    }
    let mesh = resolve_mesh(cmd.vertex_buffer_override, &cmd.gpu_mesh);
    Some(RawTransparentCommand {
        key: TransparentGroupKey {
            pipeline: BatchPipelineSpec::Authored {
                pipelines: Arc::clone(&cmd.pipelines),
            },
            material_bind_group: cmd.material_bind_group,
            vertex_buffer: mesh.vertex_buffer,
            index_buffer: mesh.index_buffer,
        },
        mesh_args: TransparentMeshArgs {
            index_count: cmd.gpu_mesh.index_count,
            first_index: mesh.first_index,
            base_vertex: mesh.base_vertex,
        },
        layer_order: layer_order_from_sort_key(cmd.sort_key),
        entity_index: cmd.entity.index(),
        gi_override: 0,
        first_slot: cmd.slot,
        instance_count: 1,
    })
}

fn collect_builtin_command(
    cmd: &DrawCommand,
    gi_indices: Option<&HashMap<u32, u32>>,
    resolve_mesh: &mut impl FnMut(Option<GpuBufferId>, &acacia_render3d::GpuMesh) -> MeshBinding,
) -> Option<RawTransparentCommand> {
    if !cmd.material_passes.contains(MaterialPassMask::TRANSPARENT) || cmd.gpu_mesh.index_count == 0 {
        return None;
    }
    let material_bind_group = cmd.material_bind_group_for(MaterialPassMask::TRANSPARENT)?;
    let range = cmd.instance_range();
    let instance_count = range.end.saturating_sub(range.start);
    if instance_count == 0 {
        return None;
    }
    let mesh = resolve_mesh(cmd.vertex_buffer_override, &cmd.gpu_mesh);
    let gi_override = if cmd.instances.is_some() {
        KEEP_GI_SENTINEL
    } else {
        resolved_gi_override(cmd.gpu_mesh.has_lightmap_uvs, cmd.entity_index, gi_indices)
    };
    Some(RawTransparentCommand {
        key: TransparentGroupKey {
            pipeline: builtin_transparent_spec(cmd),
            material_bind_group,
            vertex_buffer: mesh.vertex_buffer,
            index_buffer: mesh.index_buffer,
        },
        mesh_args: TransparentMeshArgs {
            index_count: cmd.gpu_mesh.index_count,
            first_index: mesh.first_index,
            base_vertex: mesh.base_vertex,
        },
        layer_order: layer_order_from_sort_key(cmd.sort_key),
        entity_index: cmd.entity_index,
        gi_override,
        first_slot: range.start,
        instance_count,
    })
}

#[expect(
    clippy::mutable_key_type,
    reason = "a group key hashes its program by address, never by the pipelines behind it"
)]
fn push_group(
    indices: &mut HashMap<TransparentGroupKey, usize>,
    groups: &mut Vec<TransparentGroupPlan>,
    key: TransparentGroupKey,
    mesh_args: TransparentMeshArgs,
    added_candidates: u32,
) -> u32 {
    if let Some(&existing) = indices.get(&key) {
        let group = &mut groups[existing];
        group.candidate_count += added_candidates;
        if group.mesh_args != mesh_args {
            group.uniform_mesh = false;
        }
        existing as u32
    } else {
        let group_id = groups.len();
        indices.insert(key.clone(), group_id);
        groups.push(TransparentGroupPlan {
            key,
            compact_offset: 0,
            indirect_offset: 0,
            uniform_mesh: true,
            compact_stride: 1,
            candidate_count: added_candidates,
            mesh_args,
        });
        group_id as u32
    }
}

impl TransparentPlan {
    pub(crate) fn cull_workgroups(&self) -> u32 {
        keys::workgroup_count(self.sort_layout.count())
    }

    pub(crate) fn candidate_workgroups(&self) -> u32 {
        keys::workgroup_count(self.candidates.len() as u32)
    }

    pub(crate) fn group_workgroups(&self) -> u32 {
        keys::workgroup_count(self.groups.len() as u32)
    }

    pub(crate) fn sort_entries_bytes(&self) -> u64 {
        self.sort_layout.bytes()
    }

    pub(crate) fn indirect_args_bytes(&self) -> u64 {
        keys::indirect_args_bytes(self.indirect_arg_count)
    }

    pub(crate) fn compacted_instances_bytes(&self) -> u64 {
        keys::compacted_instances_bytes(self.compacted_instance_slots)
    }

    pub(crate) fn packed_input_words(&self) -> Vec<u32> {
        let cand_words = self.candidates.len() * CANDIDATE_WORDS;
        let group_words = self.groups.len() * GROUP_WORDS;
        let mut words = Vec::with_capacity(cand_words + group_words);
        for cand in &self.candidates {
            words.extend_from_slice(&[
                cand.instance_slot,
                cand.group_id,
                cand.layer_order,
                cand.entity_index,
                cand.gi_override,
                cand.mesh_args.index_count,
                cand.mesh_args.first_index,
                cand.mesh_args.base_vertex as u32,
            ]);
        }
        for group in &self.groups {
            words.extend_from_slice(&[
                group.compact_offset,
                group.indirect_offset,
                u32::from(group.uniform_mesh),
                group.compact_stride,
                group.candidate_count,
                group.mesh_args.index_count,
                group.mesh_args.first_index,
                group.mesh_args.base_vertex as u32,
            ]);
        }
        words
    }

    pub(crate) fn build_params(&self, view: ViewCullParams) -> TransparentCullParamsGpu {
        TransparentCullParamsGpu {
            frustum_planes: view.frustum_planes,
            camera_position: view.camera_position,
            culling_mask: view.culling_mask,
            candidate_count: self.candidates.len() as u32,
            padded_count: self.sort_layout.count(),
            group_count: self.groups.len() as u32,
            groups_word_offset: keys::groups_word_offset(self.candidates.len()),
            compact_stride: self.compact_stride,
            indirect_first_instance: u32::from(self.indirect_first_instance),
            mode: self.mode as u32,
        }
    }
}

pub(crate) fn build_draw_steps(plan: &TransparentPlan) -> Vec<TransparentDrawStep> {
    let mut steps = Vec::new();
    match plan.mode {
        TransparentDispatchMode::SingleGroupUniform => {
            steps.push(TransparentDrawStep {
                group_index: 0,
                slice: None,
                indirect_offset_bytes: 0,
                indirect_count: 1,
            });
        }
        TransparentDispatchMode::SingleGroupMultiMesh => {
            let count = plan.candidates.len() as u32;
            if plan.indirect_first_instance {
                steps.push(TransparentDrawStep {
                    group_index: 0,
                    slice: None,
                    indirect_offset_bytes: 0,
                    indirect_count: count,
                });
            } else {
                for r in 0..count {
                    steps.push(TransparentDrawStep {
                        group_index: 0,
                        slice: Some((r * plan.compact_stride, 1)),
                        indirect_offset_bytes: u64::from(r) * INDIRECT_ARGS_STRIDE,
                        indirect_count: 1,
                    });
                }
            }
        }
        TransparentDispatchMode::Interleaved => {
            let count = plan.candidates.len() as u32;
            let group_count = plan.groups.len() as u32;
            for r in 0..count {
                let slice = (!plan.indirect_first_instance).then_some((r * plan.compact_stride, 1));
                for g in 0..plan.groups.len() {
                    let arg_idx = u64::from(r) * u64::from(group_count) + g as u64;
                    steps.push(TransparentDrawStep {
                        group_index: g,
                        slice: (g == 0).then_some(slice).flatten(),
                        indirect_offset_bytes: arg_idx * INDIRECT_ARGS_STRIDE,
                        indirect_count: 1,
                    });
                }
            }
        }
        TransparentDispatchMode::Grouped => {
            for (group_index, group) in plan.groups.iter().enumerate() {
                if plan.indirect_first_instance {
                    let arg_count = if group.uniform_mesh { 1 } else { group.candidate_count };
                    steps.push(TransparentDrawStep {
                        group_index,
                        slice: None,
                        indirect_offset_bytes: u64::from(group.indirect_offset) * INDIRECT_ARGS_STRIDE,
                        indirect_count: arg_count,
                    });
                } else if group.uniform_mesh {
                    steps.push(TransparentDrawStep {
                        group_index,
                        slice: Some((group.compact_offset, group.candidate_count)),
                        indirect_offset_bytes: u64::from(group.indirect_offset) * INDIRECT_ARGS_STRIDE,
                        indirect_count: 1,
                    });
                } else {
                    for k in 0..group.candidate_count {
                        let arg_idx = u64::from(group.indirect_offset) + u64::from(k);
                        steps.push(TransparentDrawStep {
                            group_index,
                            slice: Some((group.compact_offset + k * group.compact_stride, 1)),
                            indirect_offset_bytes: arg_idx * INDIRECT_ARGS_STRIDE,
                            indirect_count: 1,
                        });
                    }
                }
            }
        }
    }
    steps
}
