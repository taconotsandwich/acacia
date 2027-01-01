use acacia_core::engine::{ToGlam, ToScript};
use acacia_core::{Frustum, Matrix4x4};
use std::num::NonZeroU64;

use acacia_ecs::World;
use acacia_render::RenderViewSpace;
use acacia_render::camera::{CurrentRenderCamera, CurrentRenderView};
use acacia_render::keyed_sort::KeyedSortPass;
#[cfg(test)]
use acacia_render3d::InstanceData;
use acacia_render3d::{INDIRECT_ARGS_STRIDE, render_camera_3d};
use glam::{Mat4, Vec3};

use super::super::CompactCullMode;
use super::super::OpaqueBatches;
use super::super::builder::{frustum_planes_from_frustum, instance_slice_alignment};
#[cfg(test)]
use super::TransparentCandidatePlan;
use super::{
    CANDIDATE_WORDS, CompactCopyKind, CompactWriteKind, INSTANCE_DATA_BYTES, MAX_INTERLEAVED_SLOTS,
    TransparentDispatchMode, TransparentGroupPlan, ViewCullParams, WORKGROUP_SIZE,
};
use crate::camera_uniforms::CameraUniformBuffer;
use crate::sort_key::SortKey;

#[cfg(test)]
const EXP_INFINITY_BITS: u32 = 0x7F80_0000;

/// Host mirror of `sort_key_f32` in `shaders/render/sort_key.wgsl`, mapping
/// IEEE-754 `f32` values into unsigned `u32` words matching `f32::total_cmp`.
#[cfg(test)]
pub(crate) fn sort_key_f32_bits(value: f32) -> u32 {
    let bits = value.to_bits();
    if (bits & 0x8000_0000) != 0 {
        !bits
    } else {
        bits | 0x8000_0000
    }
}

/// Pack `(sort_layer, sort_order)` into key word 0 (`<= 0x00FF_FFFF`, strictly
/// below `SORT_PADDING`).
pub(crate) fn layer_order_word(sort_layer: u8, sort_order: u16) -> u32 {
    (u32::from(sort_layer) << 16) | u32::from(sort_order)
}

/// Extract `(sort_layer, sort_order)` from a command [`SortKey`] into key word 0.
pub(crate) fn layer_order_from_sort_key(sort_key: SortKey) -> u32 {
    layer_order_word(sort_key.sort_layer(), sort_key.sort_order())
}

/// Squared-distance key word inverted (`!`) so farther transparent draws sort
/// earlier (back-to-front).
#[cfg(test)]
pub(crate) fn distance_key_word(world_pos: Vec3, camera_pos: Vec3) -> u32 {
    let delta = world_pos - camera_pos;
    let dist_sq = delta.x * delta.x + delta.y * delta.y + delta.z * delta.z;
    !sort_key_f32_bits(dist_sq)
}

/// Pack all three `KeyedSort` key words for one transparent candidate, matching
/// `cs_cull_and_keys` in `shaders/cull/transparent_cull_sort.wgsl`.
#[cfg(test)]
pub(crate) fn pack_transparent_sort_key(
    sort_layer: u8,
    sort_order: u16,
    world_pos: Vec3,
    camera_pos: Vec3,
    entity_index: u32,
) -> [u32; 3] {
    [
        layer_order_word(sort_layer, sort_order),
        distance_key_word(world_pos, camera_pos),
        entity_index,
    ]
}

/// Host mirror of `has_finite_positive_radius` in `transparent_cull_sort.wgsl`:
/// zero, negative, infinite, and NaN radii mark uncullable bounds.
#[cfg(test)]
pub(crate) fn has_finite_positive_radius(radius: f32) -> bool {
    let bits = radius.to_bits();
    bits > 0 && bits < EXP_INFINITY_BITS
}

/// Host mirror of `frustum_cull` in `transparent_cull_sort.wgsl`.
#[cfg(test)]
pub(crate) fn sphere_outside_frustum(center: [f32; 3], radius: f32, planes: &[[f32; 4]; 6]) -> bool {
    let c = Vec3::from_array(center);
    planes
        .iter()
        .any(|plane| Vec3::new(plane[0], plane[1], plane[2]).dot(c) + plane[3] < -radius)
}

/// Host reference cull and sort over `candidates` and `instances`, returning
/// surviving candidate indices in exact GPU back-to-front draw order.
#[cfg(test)]
pub(crate) fn cpu_cull_and_sort_candidates(
    candidates: &[TransparentCandidatePlan],
    instances: &[InstanceData],
    view: &ViewCullParams,
) -> Vec<usize> {
    let camera_pos = Vec3::new(
        view.camera_position[0],
        view.camera_position[1],
        view.camera_position[2],
    );
    let mut keyed: Vec<([u32; 3], usize)> = candidates
        .iter()
        .enumerate()
        .filter_map(|(cand_idx, cand)| {
            let inst = instances.get(cand.instance_slot as usize)?;
            if (inst.layer_mask & view.culling_mask) == 0 {
                return None;
            }
            if has_finite_positive_radius(inst.bounds_radius)
                && sphere_outside_frustum(inst.bounds_center, inst.bounds_radius, &view.frustum_planes)
            {
                return None;
            }
            let world_pos = Vec3::from_slice(&inst.model_matrix[3][..3]);
            let key = [
                cand.layer_order,
                distance_key_word(world_pos, camera_pos),
                cand.entity_index,
            ];
            Some((key, cand_idx))
        })
        .collect();
    keyed.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    keyed.into_iter().map(|(_, idx)| idx).collect()
}

/// Slot stride needed when sub-binding individual `InstanceData` slices instead
/// of using `first_instance` in indirect arguments.
pub(crate) fn effective_slice_alignment(indirect_first_instance: bool, min_storage_offset_alignment: u32) -> u32 {
    if indirect_first_instance {
        1
    } else {
        instance_slice_alignment(min_storage_offset_alignment)
    }
}

pub(crate) fn align_up_u32(value: u32, alignment: u32) -> u32 {
    let align = alignment.max(1);
    value.div_ceil(align) * align
}

pub(crate) fn workgroup_count(items: u32) -> u32 {
    items.div_ceil(WORKGROUP_SIZE)
}

pub(crate) fn groups_word_offset(candidate_count: usize) -> u32 {
    u32::try_from(candidate_count * CANDIDATE_WORDS).expect("candidate word offset fits in u32")
}

pub(crate) fn indirect_args_bytes(indirect_arg_count: u32) -> u64 {
    u64::from(indirect_arg_count) * INDIRECT_ARGS_STRIDE
}

pub(crate) fn compacted_instances_bytes(compacted_slots: u32) -> u64 {
    u64::from(compacted_slots) * INSTANCE_DATA_BYTES as u64
}

pub(crate) fn choose_dispatch_mode(
    candidate_count: usize,
    group_count: usize,
    single_uniform_mesh: bool,
) -> TransparentDispatchMode {
    if group_count == 1 && single_uniform_mesh {
        TransparentDispatchMode::SingleGroupUniform
    } else if group_count == 1 {
        TransparentDispatchMode::SingleGroupMultiMesh
    } else if candidate_count.saturating_mul(group_count) <= MAX_INTERLEAVED_SLOTS {
        TransparentDispatchMode::Interleaved
    } else {
        TransparentDispatchMode::Grouped
    }
}

/// Assign per-group `compact_offset`, `indirect_offset`, and `compact_stride`
/// and return `(plan_compact_stride, compacted_instance_slots, indirect_arg_count)`.
pub(crate) fn layout_transparent_groups(
    mode: TransparentDispatchMode,
    groups: &mut [TransparentGroupPlan],
    candidate_count: u32,
    indirect_first_instance: bool,
    slice_align: u32,
) -> (u32, u32, u32) {
    match mode {
        TransparentDispatchMode::SingleGroupUniform => {
            groups[0].compact_offset = 0;
            groups[0].indirect_offset = 0;
            groups[0].compact_stride = 1;
            (1, candidate_count, 1)
        }
        TransparentDispatchMode::SingleGroupMultiMesh => {
            groups[0].compact_offset = 0;
            groups[0].indirect_offset = 0;
            groups[0].compact_stride = slice_align;
            (slice_align, candidate_count * slice_align, candidate_count)
        }
        TransparentDispatchMode::Interleaved => {
            for group in groups.iter_mut() {
                group.compact_offset = 0;
                group.indirect_offset = 0;
                group.compact_stride = slice_align;
            }
            let group_count = groups.len() as u32;
            (
                slice_align,
                candidate_count * slice_align,
                candidate_count * group_count,
            )
        }
        TransparentDispatchMode::Grouped => {
            let mut compact_cursor: u32 = 0;
            let mut indirect_cursor: u32 = 0;
            for group in groups {
                if !indirect_first_instance {
                    compact_cursor = align_up_u32(compact_cursor, slice_align);
                }
                let group_stride = if indirect_first_instance || group.uniform_mesh {
                    1
                } else {
                    slice_align
                };
                group.compact_offset = compact_cursor;
                group.indirect_offset = indirect_cursor;
                group.compact_stride = group_stride;
                compact_cursor += group.candidate_count * group_stride;
                indirect_cursor += if group.uniform_mesh { 1 } else { group.candidate_count };
            }
            (1, compact_cursor, indirect_cursor)
        }
    }
}

/// Encode frustum planes (`normal.dot(p) + w >= 0`), camera world position, and
/// layer culling mask for the active 3D camera view.
pub(crate) fn extract_view_cull_params(world: &World) -> Option<ViewCullParams> {
    if let Some(view) = world.get_resource::<CurrentRenderView>() {
        if view.space != RenderViewSpace::World3D {
            return None;
        }
        let frustum = Frustum::from_view_proj(view.unjittered_view_projection.to_script());
        if let Some((entity, camera, transform)) = render_camera_3d(world)
            && view.entity == Some(entity)
        {
            return Some(view_params_from_frustum(
                &frustum,
                transform.position().to_glam(),
                camera.culling_mask().value(),
            ));
        }
        let pos = world
            .get_resource::<CameraUniformBuffer>()
            .and_then(|camera| camera.snapshot())
            .map(|uniforms| Vec3::from_array(uniforms.camera_position))
            .unwrap_or(Vec3::ZERO);
        let mask = world
            .get_resource::<CurrentRenderCamera>()
            .map_or(u32::MAX, |camera| camera.culling_mask);
        return Some(view_params_from_frustum(&frustum, pos, mask));
    }

    let (_, camera, transform) = render_camera_3d(world)?;
    Some(view_params_from_frustum(
        &camera.frustum(&transform),
        transform.position().to_glam(),
        camera.culling_mask().value(),
    ))
}

pub(crate) fn view_params_from_frustum(frustum: &Frustum, camera_position: Vec3, culling_mask: u32) -> ViewCullParams {
    ViewCullParams {
        frustum_planes: frustum_planes_from_frustum(frustum),
        camera_position: [camera_position.x, camera_position.y, camera_position.z, 1.0],
        culling_mask,
    }
}

/// Resolve per-view culling and distance-sort parameters, preferring
/// [`OpaqueBatches`]'s `CompactCullMode::FrustumAndLayer` for extra cameras and
/// probe captures so opaque and transparent passes share one culling definition.
pub(crate) fn resolve_transparent_view_params(world: &World) -> ViewCullParams {
    if let Some(batches) = world.get_resource::<OpaqueBatches>()
        && let CompactCullMode::FrustumAndLayer {
            frustum_planes,
            culling_mask,
        } = batches.cull_mode()
    {
        let pos = batches
            .view_camera_position()
            .or_else(|| {
                extract_view_cull_params(world)
                    .map(|v| Vec3::new(v.camera_position[0], v.camera_position[1], v.camera_position[2]))
            })
            .unwrap_or(Vec3::ZERO);
        return ViewCullParams {
            frustum_planes,
            camera_position: [pos.x, pos.y, pos.z, 1.0],
            culling_mask,
        };
    }

    if let Some(view) = extract_view_cull_params(world) {
        return view;
    }
    if let Some(uniforms) = world
        .get_resource::<CameraUniformBuffer>()
        .and_then(|camera| camera.snapshot())
    {
        let frustum = Frustum::from_view_proj(Mat4::from_cols_array_2d(&uniforms.unjittered_view_proj).to_script());
        let mask = world
            .get_resource::<CurrentRenderCamera>()
            .map_or(u32::MAX, |camera| camera.culling_mask);
        return view_params_from_frustum(&frustum, Vec3::from_array(uniforms.camera_position), mask);
    }
    view_params_from_frustum(&Frustum::from_view_proj(Matrix4x4::IDENTITY), Vec3::ZERO, u32::MAX)
}

/// Pack `KeyedSortPass` uniforms respecting the device uniform-buffer offset
/// alignment, returning `(bytes, dynamic_offsets)`.
pub(crate) fn encode_sort_passes(passes: &[KeyedSortPass], min_uniform_offset_alignment: u32) -> (Vec<u8>, Vec<u32>) {
    if passes.is_empty() {
        return (Vec::new(), Vec::new());
    }
    let pass_bytes = std::mem::size_of::<KeyedSortPass>();
    let stride = align_up_u32(pass_bytes as u32, min_uniform_offset_alignment.max(1)) as usize;
    let mut bytes = vec![0u8; passes.len() * stride];
    let mut offsets = Vec::with_capacity(passes.len());
    for (index, pass) in passes.iter().enumerate() {
        let offset = index * stride;
        bytes[offset..offset + pass_bytes].copy_from_slice(bytemuck::bytes_of(pass));
        offsets.push(offset as u32);
    }
    (bytes, offsets)
}

pub(crate) fn compact_write_kind(mode: TransparentDispatchMode) -> CompactWriteKind {
    match mode {
        TransparentDispatchMode::SingleGroupUniform => CompactWriteKind::Single,
        TransparentDispatchMode::SingleGroupMultiMesh => CompactWriteKind::MultiMesh,
        TransparentDispatchMode::Interleaved => CompactWriteKind::Interleaved,
        TransparentDispatchMode::Grouped => CompactWriteKind::Grouped,
    }
}

pub(crate) fn compact_copy_kind(mode: TransparentDispatchMode) -> CompactCopyKind {
    match mode {
        TransparentDispatchMode::Grouped => CompactCopyKind::MultiGroup,
        TransparentDispatchMode::SingleGroupUniform
        | TransparentDispatchMode::SingleGroupMultiMesh
        | TransparentDispatchMode::Interleaved => CompactCopyKind::Single,
    }
}

pub(crate) fn slice_byte_range(slot_offset: u32, max_slots: u32) -> (u64, NonZeroU64) {
    let byte_offset = u64::from(slot_offset) * INSTANCE_DATA_BYTES as u64;
    let byte_size = NonZeroU64::new(u64::from(max_slots.max(1)) * INSTANCE_DATA_BYTES as u64)
        .expect("non-zero instance slice size");
    (byte_offset, byte_size)
}
