//! Persistent GPU-resident sprite table updated incrementally from ECS changes.
//!
//! Each active, visible sprite with a loaded `Sprite` + `TextureAtlas` owns a
//! dense slot in `records` (mirrored into `gpu_buffer`). Panning a camera with
//! unchanged sprites performs zero ECS entity walks and zero GPU uploads;
//! moving a subset of sprites updates and uploads only the affected slots.

use acacia_core::engine::EntityBits;
use acacia_core::engine::ToGlam;
pub(crate) mod groups;
pub(crate) mod masked;
pub(crate) mod material;
pub(crate) mod polygon;
mod slots;
mod sync;

use std::collections::{HashMap, HashSet};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use acacia_app::{SortLayer, SortOrder};
use acacia_core::{AssetId, ComponentTypeId, Entity, FilterMode, Resource};
use acacia_ecs::ChangeReader;
use acacia_ecs::transform2d::WorldTransform2D;
use acacia_gpu::GpuDeviceId;
use acacia_loader::Handle;
use bytemuck::{Pod, Zeroable};
use glam::Vec2;

use crate::atlas_index::SpriteAtlasIndex;
use crate::effective_sprite::EffectiveSpriteContributor;
use crate::frame_prep::PreparedAtlas;
use crate::instance::{pack_flags_atlas_with_layer, pack_region_uv, quantize_color, quantize_unorm16};
use crate::render_feature::{compose_affine, effective_pivot, sprite_size_world};
use crate::renderer::{SpriteFilterMode, SpriteRenderer};
use crate::sorting_group::{SortingGroupIndex, SortingGroupSnapshotEntry};
use crate::sprite_asset::{Sprite, SpriteAlphaEncoding, TextureAtlas};
use crate::sprite_patches::{SpritePatch, compose_patch_affine, effective_filter_mode};

use groups::GroupRanks;
pub(crate) use groups::GroupedSlotAssignment;
pub(crate) use masked::{MaskedSpriteRecord, PreparedMaskedSpriteDraw, cull_and_sort_masked_records};
pub(crate) use material::{CustomMaterialSpriteRecord, PreparedMaterialSpriteDraw, cull_and_sort_material_records};
pub(crate) use polygon::{PolygonSpriteRecord, PreparedPolygonDraw, cull_and_sort_polygon_records};

pub(crate) const SORT_MODE_NONE: u32 = 0;
pub(crate) const SORT_MODE_YSORT: u32 = 1;
pub(crate) const SORT_MODE_ISO: u32 = 2;

pub(crate) const SORT_MODE_SHIFT: u32 = 25;
pub(crate) const ALPHA_STRAIGHT_BIT: u32 = 27;
pub(crate) const FLAG_VISIBLE: u32 = 1 << 28;
pub(crate) const FLAG_ATLAS_READY: u32 = 1 << 29;
pub(crate) const FILTER_LINEAR_BIT: u32 = 30;
pub(crate) const FLAG_IN_SORTING_GROUP: u32 = 1 << 31;
pub(crate) const NOT_INTERPOLATED_POS: u32 = u32::MAX;

/// Persistent per-sprite record read by `sprite_cull.wgsl` (112 bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub(crate) struct GpuSpriteRecord {
    pub r0: [f32; 3],
    pub layer_mask: u32,

    pub r1: [f32; 3],
    pub flags_atlas: u32,

    pub region_uv_lo: u32,
    pub region_uv_hi: u32,
    pub pivot_packed: u32,
    pub color_packed: u32,

    pub fill_packed: u32,
    pub sort_meta: u32,
    pub pivot_x: f32,
    pub pivot_y: f32,

    pub sort_pos_x: f32,
    pub sort_pos_y: f32,
    pub entity_gen: u32,
    pub entity_index: u32,

    pub prev_r0: [f32; 3],
    pub normal_index: u32,

    pub prev_r1: [f32; 3],
    pub prev_pivot_packed: u32,
}

const _: () = assert!(std::mem::size_of::<GpuSpriteRecord>() == 112);

/// Uniform parameters for `sprite_cull.wgsl` (48 bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub(crate) struct SpriteCullParams {
    pub viewport_min_x: f32,
    pub viewport_min_y: f32,
    pub viewport_max_x: f32,
    pub viewport_max_y: f32,

    pub iso_axis_x: f32,
    pub iso_axis_y: f32,
    pub cull_bounds: u32,
    pub culling_mask: u32,

    pub sprite_count: u32,
    pub sort_capacity: u32,
    pub slice_count: u32,
    pub use_first_instance: u32,
}

const _: () = assert!(std::mem::size_of::<SpriteCullParams>() == 48);

/// Indirect draw arguments matching wgpu / Vulkan `DrawIndexedIndirectArgs` (20 bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Pod, Zeroable)]
pub(crate) struct DrawIndexedIndirectArgs {
    pub index_count: u32,
    pub instance_count: u32,
    pub first_index: u32,
    pub base_vertex: i32,
    pub first_instance: u32,
}

const _: () = assert!(std::mem::size_of::<DrawIndexedIndirectArgs>() == 20);

/// Pack sort metadata and visibility flags into the `sort_meta` word read by
/// `sprite_cull.wgsl`.
#[inline]
pub(crate) fn encode_sort_meta(
    layer: SortLayer,
    order: SortOrder,
    translucent: bool,
    sort_mode: u32,
    alpha_straight: bool,
    visible: bool,
    atlas_ready: bool,
) -> u32 {
    let order_biased = u32::from(acacia_render::sort_key::bias_order(order));
    let mut meta = u32::from(layer.index()) | (order_biased << 8) | ((u32::from(translucent)) << 24);
    meta |= (sort_mode & 3) << SORT_MODE_SHIFT;
    if alpha_straight {
        meta |= 1 << ALPHA_STRAIGHT_BIT;
    }
    if visible {
        meta |= FLAG_VISIBLE;
    }
    if atlas_ready {
        meta |= FLAG_ATLAS_READY;
    }
    meta
}

/// Choose the GPU sort depth mode for an entity. `YSort` wins when both
/// markers are present, matching [`crate::sort::sort_depth`].
#[inline]
pub(crate) fn sort_mode_for(has_ysort: bool, has_iso: bool) -> u32 {
    if has_ysort {
        if has_iso {
            tracing::error!("entity has both YSort and IsometricSort; preferring YSort");
        }
        SORT_MODE_YSORT
    } else if has_iso {
        SORT_MODE_ISO
    } else {
        SORT_MODE_NONE
    }
}

/// Convert a CPU `acacia_render::sort_key` (`u128`) into the 4-word
/// `[w0, w1, w2, w3]` boundary vector compared lexicographically by
/// `cs_build_slices` and `submit_table_fallback`.
#[inline]
pub(crate) fn encode_slice_boundary_key(sort_key: u128) -> [u32; 4] {
    let w0 = ((sort_key >> 64) & 0xFFFF_FFFF) as u32;
    let w1 = ((sort_key >> 32) & 0xFFFF_FFFF) as u32;
    let atlas_lo = ((sort_key >> 15) & 0x1_FFFF) as u32;
    let tag = (sort_key & 0x7FFF) as u32;
    if tag == 0 {
        [w0, w1, atlas_lo << 15, 0]
    } else {
        [w0, w1, (atlas_lo << 15) | 0x7FFF, u32::MAX]
    }
}

/// Grow table capacity in powers of two with a 64-slot floor.
#[inline]
pub(crate) fn next_table_capacity(current: usize, required: usize) -> usize {
    acacia_gpu::grow_capacity_pow2(current, required, 64)
}

/// Sort, deduplicate, and merge adjacent dirty slot indices into inclusive
/// ranges `(start, end_exclusive)` so GPU uploads coalesce contiguous writes.
pub(crate) fn coalesce_dirty_ranges(dirty: &mut [u32], out: &mut Vec<(usize, usize)>) {
    out.clear();
    if dirty.is_empty() {
        return;
    }
    dirty.sort_unstable();
    let mut start = dirty[0] as usize;
    let mut end = start + 1;
    for &slot in &dirty[1..] {
        let s = slot as usize;
        if s < end {
            continue;
        }
        if s == end {
            end = s + 1;
        } else {
            out.push((start, end));
            start = s;
            end = s + 1;
        }
    }
    out.push((start, end));
}

#[inline]
fn pack_u16x2(lo: u16, hi: u16) -> u32 {
    u32::from(lo) | (u32::from(hi) << 16)
}

#[inline]
fn pack_u8x4(c: [u8; 4]) -> u32 {
    u32::from(c[0]) | (u32::from(c[1]) << 8) | (u32::from(c[2]) << 16) | (u32::from(c[3]) << 24)
}

/// Build a [`GpuSpriteRecord`] for one sprite entity.
#[cfg(test)]
#[allow(clippy::too_many_arguments)]
pub(crate) fn build_gpu_sprite_record(
    entity: Entity,
    renderer: &SpriteRenderer,
    transform: &WorldTransform2D,
    parallax: Vec2,
    layer_mask: u32,
    sort_mode: u32,
    sprite: &Sprite,
    atlas: &TextureAtlas,
    atlas_index: u32,
    atlas_ready: bool,
    normal_index: u32,
    previous: Option<([f32; 3], [f32; 3], u32)>,
) -> GpuSpriteRecord {
    build_gpu_sprite_record_grouped(
        entity,
        0,
        renderer,
        transform,
        parallax,
        layer_mask,
        sort_mode,
        None,
        sprite,
        atlas,
        atlas_index,
        atlas_ready,
        normal_index,
        previous,
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn build_gpu_sprite_record_grouped(
    entity: Entity,
    slot_cursor: u32,
    renderer: &SpriteRenderer,
    transform: &WorldTransform2D,
    parallax: Vec2,
    layer_mask: u32,
    sort_mode: u32,
    group: Option<GroupedSlotAssignment>,
    sprite: &Sprite,
    atlas: &TextureAtlas,
    atlas_index: u32,
    atlas_ready: bool,
    normal_index: u32,
    previous: Option<([f32; 3], [f32; 3], u32)>,
) -> GpuSpriteRecord {
    let effective_position = transform.position().to_glam() + parallax;
    let pivot = effective_pivot(renderer, sprite);
    let (r0, r1) = compose_affine(
        effective_position,
        transform.rotation(),
        transform.scale().to_glam(),
        sprite_size_world(sprite),
    );
    let aw = atlas.width.max(1) as f32;
    let ah = atlas.height.max(1) as f32;
    let region_uv = pack_region_uv(
        sprite.rect.min().x / aw,
        sprite.rect.min().y / ah,
        sprite.rect.max().x / aw,
        sprite.rect.max().y / ah,
    );
    let pivot_packed = pack_u16x2(quantize_unorm16(pivot.x), quantize_unorm16(pivot.y));
    let color_packed = pack_u8x4(quantize_color([
        renderer.color.r(),
        renderer.color.g(),
        renderer.color.b(),
        renderer.color.a(),
    ]));
    let fill_packed = pack_u8x4(quantize_color([
        renderer.fill.r(),
        renderer.fill.g(),
        renderer.fill.b(),
        renderer.fill.a(),
    ]));
    let alpha_straight = atlas.alpha_mode == SpriteAlphaEncoding::Straight;
    let (eff_layer, eff_order, eff_translucent, eff_sort_mode, eff_sort_pos, entity_gen, entity_index, in_group) =
        match group {
            Some(g) => (
                g.root_group.sort_layer,
                g.root_group.sort_order,
                true,
                g.root_sort_mode,
                g.root_sort_pos,
                g.group_rank,
                g.base_intra_rank.saturating_add(slot_cursor).min(u32::MAX - 1),
                true,
            ),
            None => (
                renderer.sort_layer,
                renderer.sort_order,
                renderer.color.a() < 1.0 - f32::EPSILON,
                sort_mode,
                transform.position().to_glam(),
                entity.generation(),
                entity.index(),
                false,
            ),
        };
    let flags_atlas = pack_flags_atlas_with_layer(renderer.flip_x(), renderer.flip_y(), atlas_index, eff_layer.index());
    let mut sort_meta = encode_sort_meta(
        eff_layer,
        eff_order,
        eff_translucent,
        eff_sort_mode,
        alpha_straight,
        renderer.is_visible(),
        atlas_ready,
    );
    if effective_filter_mode(renderer, atlas) == FilterMode::Linear {
        sort_meta |= 1 << FILTER_LINEAR_BIT;
    }
    if in_group {
        sort_meta |= FLAG_IN_SORTING_GROUP;
    }
    let (prev_r0, prev_r1, prev_pivot_packed) = previous.unwrap_or((r0, r1, pivot_packed));

    GpuSpriteRecord {
        r0,
        layer_mask,
        r1,
        flags_atlas,
        region_uv_lo: pack_u16x2(region_uv[0], region_uv[1]),
        region_uv_hi: pack_u16x2(region_uv[2], region_uv[3]),
        pivot_packed,
        color_packed,
        fill_packed,
        sort_meta,
        pivot_x: pivot.x,
        pivot_y: pivot.y,
        sort_pos_x: eff_sort_pos.x,
        sort_pos_y: eff_sort_pos.y,
        entity_gen,
        entity_index,
        prev_r0,
        normal_index,
        prev_r1,
        prev_pivot_packed,
    }
}

/// Build a [`GpuSpriteRecord`] for one sub-quad patch of a `Sliced` or `Tiled` sprite.
#[allow(clippy::too_many_arguments)]
pub(crate) fn build_gpu_sprite_patch_record(
    entity: Entity,
    slot_cursor: u32,
    renderer: &SpriteRenderer,
    transform: &WorldTransform2D,
    parallax: Vec2,
    layer_mask: u32,
    sort_mode: u32,
    group: Option<GroupedSlotAssignment>,
    sprite: &Sprite,
    atlas: &TextureAtlas,
    atlas_index: u32,
    atlas_ready: bool,
    normal_index: u32,
    patch: SpritePatch,
    previous: Option<([f32; 3], [f32; 3], u32)>,
) -> GpuSpriteRecord {
    let effective_position = transform.position().to_glam() + parallax;
    let pivot = effective_pivot(renderer, sprite);
    let (r0, r1) = compose_patch_affine(
        effective_position,
        transform.rotation(),
        transform.scale().to_glam(),
        renderer.size().to_glam(),
        pivot,
        patch.local_min,
        patch.local_max,
    );
    let region_uv = pack_region_uv(patch.uv_min.x, patch.uv_min.y, patch.uv_max.x, patch.uv_max.y);
    let pivot_packed = 0u32;
    let color_packed = pack_u8x4(quantize_color([
        renderer.color.r(),
        renderer.color.g(),
        renderer.color.b(),
        renderer.color.a(),
    ]));
    let fill_packed = pack_u8x4(quantize_color([
        renderer.fill.r(),
        renderer.fill.g(),
        renderer.fill.b(),
        renderer.fill.a(),
    ]));
    let alpha_straight = atlas.alpha_mode == SpriteAlphaEncoding::Straight;
    let (eff_layer, eff_order, eff_translucent, eff_sort_mode, eff_sort_pos, entity_gen, entity_index, in_group) =
        match group {
            Some(g) => (
                g.root_group.sort_layer,
                g.root_group.sort_order,
                true,
                g.root_sort_mode,
                g.root_sort_pos,
                g.group_rank,
                g.base_intra_rank.saturating_add(slot_cursor).min(u32::MAX - 1),
                true,
            ),
            None => (
                renderer.sort_layer,
                renderer.sort_order,
                renderer.color.a() < 1.0 - f32::EPSILON,
                sort_mode,
                transform.position().to_glam(),
                entity.generation(),
                entity.index(),
                false,
            ),
        };
    let flags_atlas = pack_flags_atlas_with_layer(renderer.flip_x(), renderer.flip_y(), atlas_index, eff_layer.index());
    let mut sort_meta = encode_sort_meta(
        eff_layer,
        eff_order,
        eff_translucent,
        eff_sort_mode,
        alpha_straight,
        renderer.is_visible(),
        atlas_ready,
    );
    if effective_filter_mode(renderer, atlas) == FilterMode::Linear {
        sort_meta |= 1 << FILTER_LINEAR_BIT;
    }
    if in_group {
        sort_meta |= FLAG_IN_SORTING_GROUP;
    }
    let (prev_r0, prev_r1, prev_pivot_packed) = previous.unwrap_or((r0, r1, pivot_packed));

    GpuSpriteRecord {
        r0,
        layer_mask,
        r1,
        flags_atlas,
        region_uv_lo: pack_u16x2(region_uv[0], region_uv[1]),
        region_uv_hi: pack_u16x2(region_uv[2], region_uv[3]),
        pivot_packed,
        color_packed,
        fill_packed,
        sort_meta,
        pivot_x: 0.0,
        pivot_y: 0.0,
        sort_pos_x: eff_sort_pos.x,
        sort_pos_y: eff_sort_pos.y,
        entity_gen,
        entity_index,
        prev_r0,
        normal_index,
        prev_r1,
        prev_pivot_packed,
    }
}

/// Persistent GPU-backed table of active 2D sprites maintained incrementally
/// from ECS change detection and removal hooks.
pub(crate) struct SpriteGpuTable {
    records: Vec<GpuSpriteRecord>,
    entity_to_slot: HashMap<Entity, u32>,
    entity_extra_slots: HashMap<Entity, Vec<u32>>,
    slot_to_entity: Vec<Option<Entity>>,
    slot_atlas_id: Vec<Option<AssetId>>,
    slot_normal_asset: Vec<Option<AssetId>>,
    slot_effective_sprite: Vec<Option<AssetId>>,
    slot_filter_mode: Vec<SpriteFilterMode>,
    slot_effective_filter: Vec<FilterMode>,
    slot_was_visible: Vec<bool>,
    slot_was_drawable: Vec<bool>,
    slot_interpolated_pos: Vec<u32>,
    slot_seen_interpolated: Vec<bool>,
    slot_layer_mask: Vec<u32>,
    slot_sub_key: Vec<[i32; 3]>,
    free_slots: Vec<u32>,
    interpolated_slots: Vec<u32>,
    interpolated_now_scratch: Vec<u32>,
    live_count: usize,
    last_visual_alpha: f32,
    layer_mask_counts: HashMap<u32, usize>,
    atlas_layer_counts: HashMap<(AssetId, u32), usize>,
    filter_layer_counts: HashMap<(FilterMode, u32), usize>,

    polygon_records: HashMap<Entity, Vec<PolygonSpriteRecord>>,
    polygon_moved: Vec<Entity>,
    masked_records: HashMap<Entity, Vec<MaskedSpriteRecord>>,
    custom_material_records: HashMap<Entity, Vec<CustomMaterialSpriteRecord>>,
    material_moved: Vec<Entity>,
    warned_tiled_cap: HashSet<Entity>,
    patches_scratch: Vec<SpritePatch>,

    had_sorting_groups: bool,
    group_hooks_installed: bool,
    group_topology_removed: Arc<AtomicBool>,
    added_parent: ChangeReader,
    changed_parent: ChangeReader,
    last_group_snapshot: Vec<SortingGroupSnapshotEntry>,
    last_group_iso_axis: [u32; 2],
    sorting_group_index: SortingGroupIndex,
    group_assignments: HashMap<Entity, GroupedSlotAssignment>,
    group_ranks: HashMap<Entity, GroupRanks>,

    prev_moved_slots: Vec<u32>,
    pending_assets: HashSet<Entity>,
    overridden_entities: HashSet<Entity>,

    hooks_installed: bool,
    installed_contributor_hooks: HashSet<ComponentTypeId>,
    removed_core: Arc<Mutex<Vec<Entity>>>,
    removed_aux: Arc<Mutex<Vec<Entity>>>,

    added_renderer: ChangeReader,
    added_transform: ChangeReader,
    added_parallax: ChangeReader,
    added_layers: ChangeReader,
    added_ysort: ChangeReader,
    added_iso: ChangeReader,
    changed_renderer: ChangeReader,
    changed_transform: ChangeReader,
    changed_parallax: ChangeReader,
    changed_layers: ChangeReader,
    changed_ysort: ChangeReader,
    changed_iso: ChangeReader,
    previous_pose_watch: acacia_ecs::engine::PreviousPoseWatch2D,
    deactivated_renderer: ChangeReader,
    deactivated_transform: ChangeReader,

    dirty_entities: Vec<Entity>,
    dirty_entity_set: HashSet<Entity>,
    dirty_slots: Vec<u32>,
    dirty_ranges: Vec<(usize, usize)>,
    contributors_scratch: Vec<EffectiveSpriteContributor>,

    seen_atlas_index_rev: u64,
    seen_atlas_meta_rev: u64,
    seen_normal_bindings_fp: u64,

    gpu_buffer: Option<acacia_gpu::api::Buffer>,
    gpu_capacity: usize,
    gpu_device: Option<GpuDeviceId>,
    gpu_buffer_generation: u64,
    needs_full_upload: bool,
}

impl Resource for SpriteGpuTable {}

impl Default for SpriteGpuTable {
    fn default() -> Self {
        Self::new()
    }
}

impl SpriteGpuTable {
    pub(crate) fn new() -> Self {
        Self {
            records: Vec::new(),
            entity_to_slot: HashMap::new(),
            entity_extra_slots: HashMap::new(),
            slot_to_entity: Vec::new(),
            slot_atlas_id: Vec::new(),
            slot_normal_asset: Vec::new(),
            slot_effective_sprite: Vec::new(),
            slot_filter_mode: Vec::new(),
            slot_effective_filter: Vec::new(),
            slot_was_visible: Vec::new(),
            slot_was_drawable: Vec::new(),
            slot_interpolated_pos: Vec::new(),
            slot_seen_interpolated: Vec::new(),
            slot_layer_mask: Vec::new(),
            slot_sub_key: Vec::new(),
            free_slots: Vec::new(),
            interpolated_slots: Vec::new(),
            interpolated_now_scratch: Vec::new(),
            live_count: 0,
            last_visual_alpha: 1.0,
            layer_mask_counts: HashMap::new(),
            atlas_layer_counts: HashMap::new(),
            filter_layer_counts: HashMap::new(),
            polygon_records: HashMap::new(),
            polygon_moved: Vec::new(),
            masked_records: HashMap::new(),
            custom_material_records: HashMap::new(),
            material_moved: Vec::new(),
            warned_tiled_cap: HashSet::new(),
            patches_scratch: Vec::new(),
            had_sorting_groups: false,
            group_hooks_installed: false,
            group_topology_removed: Arc::new(AtomicBool::new(false)),
            added_parent: ChangeReader::from_start(),
            changed_parent: ChangeReader::from_start(),
            last_group_snapshot: Vec::new(),
            last_group_iso_axis: [1.0_f32.to_bits(), 1.0_f32.to_bits()],
            sorting_group_index: SortingGroupIndex::default(),
            group_assignments: HashMap::new(),
            group_ranks: HashMap::new(),
            prev_moved_slots: Vec::new(),
            pending_assets: HashSet::new(),
            overridden_entities: HashSet::new(),
            hooks_installed: false,
            installed_contributor_hooks: HashSet::new(),
            removed_core: Arc::new(Mutex::new(Vec::new())),
            removed_aux: Arc::new(Mutex::new(Vec::new())),
            added_renderer: ChangeReader::from_start(),
            added_transform: ChangeReader::from_start(),
            added_parallax: ChangeReader::from_start(),
            added_layers: ChangeReader::from_start(),
            added_ysort: ChangeReader::from_start(),
            added_iso: ChangeReader::from_start(),
            changed_renderer: ChangeReader::from_start(),
            changed_transform: ChangeReader::from_start(),
            changed_parallax: ChangeReader::from_start(),
            changed_layers: ChangeReader::from_start(),
            changed_ysort: ChangeReader::from_start(),
            changed_iso: ChangeReader::from_start(),
            previous_pose_watch: acacia_ecs::engine::PreviousPoseWatch2D::new(),
            deactivated_renderer: ChangeReader::from_start(),
            deactivated_transform: ChangeReader::from_start(),
            dirty_entities: Vec::new(),
            dirty_entity_set: HashSet::new(),
            dirty_slots: Vec::new(),
            dirty_ranges: Vec::new(),
            contributors_scratch: Vec::new(),
            seen_atlas_index_rev: 0,
            seen_atlas_meta_rev: 0,
            seen_normal_bindings_fp: 0,
            gpu_buffer: None,
            gpu_capacity: 0,
            gpu_device: None,
            gpu_buffer_generation: 0,
            needs_full_upload: false,
        }
    }

    pub(crate) fn high_water(&self) -> usize {
        self.records.len()
    }

    pub(crate) fn live_count(&self) -> usize {
        self.live_count + self.polygon_live_count() + self.masked_live_count() + self.material_live_count()
    }

    pub(crate) fn has_polygon_records(&self) -> bool {
        !self.polygon_records.is_empty()
            || self
                .masked_records
                .values()
                .flat_map(|copies| copies.iter())
                .any(|rec| rec.mesh_sprite_id.is_some())
            || self
                .custom_material_records
                .values()
                .flat_map(|copies| copies.iter())
                .any(|rec| rec.mesh_sprite_id.is_some())
    }

    pub(crate) fn has_material_records(&self) -> bool {
        !self.custom_material_records.is_empty()
    }

    pub(crate) fn material_live_count(&self) -> usize {
        if self.custom_material_records.is_empty() {
            return 0;
        }
        self.custom_material_records
            .values()
            .flat_map(|copies| copies.iter())
            .filter(|rec| rec.visible && rec.layer_mask != 0)
            .count()
    }

    pub(crate) fn polygon_live_count(&self) -> usize {
        self.polygon_records
            .values()
            .flat_map(|copies| copies.iter())
            .filter(|rec| rec.visible && rec.layer_mask != 0)
            .count()
    }

    pub(crate) fn masked_live_count(&self) -> usize {
        if self.masked_records.is_empty() {
            return 0;
        }
        self.masked_records
            .values()
            .flat_map(|copies| copies.iter())
            .filter(|rec| rec.visible && rec.layer_mask != 0)
            .count()
    }

    /// Count of live visible unit-quad sprite slots intersecting `culling_mask`.
    pub(crate) fn quad_live_count_for_mask(&self, culling_mask: u32) -> usize {
        if culling_mask == 0 {
            return 0;
        }
        self.layer_mask_counts
            .iter()
            .filter(|&(&mask, _)| (mask & culling_mask) != 0)
            .map(|(_, &count)| count)
            .sum()
    }

    /// Count of live visible polygon sprite copies intersecting `culling_mask`.
    pub(crate) fn polygon_live_count_for_mask(&self, culling_mask: u32) -> usize {
        if culling_mask == 0 || self.polygon_records.is_empty() {
            return 0;
        }
        self.polygon_records
            .values()
            .flat_map(|copies| copies.iter())
            .filter(|rec| rec.visible && (rec.layer_mask & culling_mask) != 0)
            .count()
    }

    /// Count of live visible masked sprite copies/patches intersecting `culling_mask`.
    pub(crate) fn masked_live_count_for_mask(&self, culling_mask: u32) -> usize {
        if culling_mask == 0 || self.masked_records.is_empty() {
            return 0;
        }
        self.masked_records
            .values()
            .flat_map(|copies| copies.iter())
            .filter(|rec| rec.visible && (rec.layer_mask & culling_mask) != 0)
            .count()
    }

    /// Count of live visible custom-material sprite copies/patches intersecting `culling_mask`.
    pub(crate) fn material_live_count_for_mask(&self, culling_mask: u32) -> usize {
        if culling_mask == 0 || self.custom_material_records.is_empty() {
            return 0;
        }
        self.custom_material_records
            .values()
            .flat_map(|copies| copies.iter())
            .filter(|rec| rec.visible && (rec.layer_mask & culling_mask) != 0)
            .count()
    }

    /// True iff at least one visible masked sprite intersects `culling_mask`.
    pub(crate) fn has_masked_sprites_for_mask(&self, culling_mask: u32) -> bool {
        if culling_mask == 0 {
            return false;
        }
        self.masked_records
            .values()
            .flat_map(|copies| copies.iter())
            .any(|rec| rec.visible && (rec.layer_mask & culling_mask) != 0)
            || self
                .custom_material_records
                .values()
                .flat_map(|copies| copies.iter())
                .any(|rec| {
                    rec.mask_interaction != crate::sprite_mask::SpriteMaskInteraction::None
                        && rec.visible
                        && (rec.layer_mask & culling_mask) != 0
                })
    }

    /// Count of live visible sprites (quads + polygons + masked + custom materials)
    /// intersecting `culling_mask`.
    pub(crate) fn live_count_for_mask(&self, culling_mask: u32) -> usize {
        self.quad_live_count_for_mask(culling_mask)
            + self.polygon_live_count_for_mask(culling_mask)
            + self.masked_live_count_for_mask(culling_mask)
            + self.material_live_count_for_mask(culling_mask)
    }

    pub(crate) fn sorting_group_index(&self) -> Option<&SortingGroupIndex> {
        (!self.sorting_group_index.is_empty()).then_some(&self.sorting_group_index)
    }

    /// Effective sampler filter mode when all live quad slots in `culling_mask`
    /// agree on one [`FilterMode`], or `None` when both `Nearest` and `Linear`
    /// are present (requiring per-batch fallback when non-bindless).
    pub(crate) fn uniform_filter_mode_for_mask(&self, culling_mask: u32) -> Option<FilterMode> {
        if culling_mask == 0 {
            return Some(FilterMode::Nearest);
        }
        let mut has_nearest = false;
        let mut has_linear = false;
        for (&(mode, mask), &count) in &self.filter_layer_counts {
            if count > 0 && (mask & culling_mask) != 0 {
                match mode {
                    FilterMode::Nearest => has_nearest = true,
                    FilterMode::Linear => has_linear = true,
                }
            }
        }
        match (has_nearest, has_linear) {
            (true, true) => None,
            (false, true) => Some(FilterMode::Linear),
            _ => Some(FilterMode::Nearest),
        }
    }

    /// Collect one representative [`Handle<Sprite>`] for every sprite asset
    /// referenced by live polygon records so [`SpritePolygonMeshCache`] can
    /// populate and sweep cached GPU buffers.
    pub(crate) fn collect_polygon_sprite_handles(&self) -> HashMap<AssetId, Handle<Sprite>> {
        let mut handles = HashMap::new();
        for copies in self.polygon_records.values() {
            for rec in copies {
                handles
                    .entry(rec.sprite_id)
                    .or_insert_with(|| rec.sprite_handle.clone());
            }
        }
        for copies in self.masked_records.values() {
            for rec in copies {
                if let Some(sprite_id) = rec.mesh_sprite_id {
                    handles.entry(sprite_id).or_insert_with(|| rec.sprite_handle.clone());
                }
            }
        }
        for copies in self.custom_material_records.values() {
            for rec in copies {
                if let Some(sprite_id) = rec.mesh_sprite_id {
                    handles.entry(sprite_id).or_insert_with(|| rec.sprite_handle.clone());
                }
            }
        }
        handles
    }

    /// Collect one representative [`Handle<acacia_render::material::MaterialInstance>`]
    /// for every custom material referenced by active sprites.
    pub(crate) fn collect_material_handles(
        &self,
    ) -> HashMap<AssetId, Handle<acacia_render::material::MaterialInstance>> {
        let mut handles = HashMap::new();
        for copies in self.custom_material_records.values() {
            for rec in copies {
                handles
                    .entry(rec.material_id)
                    .or_insert_with(|| rec.material_handle.clone());
            }
        }
        handles
    }

    /// Cull and sort persistent polygon sprite records for `params`.
    pub(crate) fn cull_and_sort_polygons(&self, params: &SpriteCullParams) -> Vec<PreparedPolygonDraw> {
        if self.polygon_records.is_empty() {
            return Vec::new();
        }
        cull_and_sort_polygon_records(self.polygon_records.values(), params)
    }

    /// Cull and sort persistent masked sprite records for `params`.
    pub(crate) fn cull_and_sort_masked(&self, params: &SpriteCullParams) -> Vec<PreparedMaskedSpriteDraw> {
        if self.masked_records.is_empty() {
            return Vec::new();
        }
        cull_and_sort_masked_records(self.masked_records.values(), params)
    }

    /// Cull and sort persistent custom-material sprite records for `params`.
    pub(crate) fn cull_and_sort_materials(&self, params: &SpriteCullParams) -> Vec<PreparedMaterialSpriteDraw> {
        if self.custom_material_records.is_empty() {
            return Vec::new();
        }
        cull_and_sort_material_records(self.custom_material_records.values(), params)
    }

    /// Populate `out` with [`PreparedAtlas`] entries for atlases referenced by
    /// at least one live visible sprite intersecting `culling_mask`, in UUID order.
    pub(crate) fn write_prepared_atlases_for_mask(
        &self,
        atlas_index: &SpriteAtlasIndex,
        culling_mask: u32,
        out: &mut Vec<PreparedAtlas>,
    ) {
        out.clear();
        if culling_mask == 0 {
            return;
        }
        for entry in atlas_index.entries() {
            let referenced_quad = self.atlas_layer_counts.iter().any(|(&(atlas_id, mask), &count)| {
                atlas_id == entry.asset_id && count > 0 && (mask & culling_mask) != 0
            });
            let referenced_poly = !referenced_quad
                && self
                    .polygon_records
                    .values()
                    .flat_map(|copies| copies.iter())
                    .any(|rec| rec.visible && rec.atlas_id == entry.asset_id && (rec.layer_mask & culling_mask) != 0);
            let referenced_masked = !referenced_quad
                && !referenced_poly
                && self
                    .masked_records
                    .values()
                    .flat_map(|copies| copies.iter())
                    .any(|rec| rec.visible && rec.atlas_id == entry.asset_id && (rec.layer_mask & culling_mask) != 0);
            let referenced_material = !referenced_quad
                && !referenced_poly
                && !referenced_masked
                && self
                    .custom_material_records
                    .values()
                    .flat_map(|copies| copies.iter())
                    .any(|rec| rec.visible && rec.atlas_id == entry.asset_id && (rec.layer_mask & culling_mask) != 0);
            if referenced_quad || referenced_poly || referenced_masked || referenced_material {
                out.push(PreparedAtlas {
                    asset_id: entry.asset_id,
                    texture: entry.texture,
                    alpha_mode: entry.alpha_mode,
                    filter_mode: entry.filter_mode,
                });
            }
        }
    }

    pub(crate) fn records(&self) -> &[GpuSpriteRecord] {
        &self.records
    }

    pub(crate) fn gpu_buffer(&self) -> Option<&acacia_gpu::api::Buffer> {
        self.gpu_buffer.as_ref()
    }

    pub(crate) fn gpu_buffer_generation(&self) -> u64 {
        self.gpu_buffer_generation
    }

    #[cfg(test)]
    pub(crate) fn dirty_slot_count(&self) -> usize {
        self.dirty_slots.len()
    }

    #[cfg(test)]
    pub(crate) fn clear_dirty_slots(&mut self) {
        self.dirty_slots.clear();
    }

    #[cfg(test)]
    pub(crate) fn free_slot_count(&self) -> usize {
        self.free_slots.len()
    }

    #[cfg(test)]
    pub(crate) fn extra_slot_count(&self, entity: Entity) -> usize {
        self.entity_extra_slots.get(&entity).map_or(0, Vec::len)
    }
}

#[cfg(test)]
#[path = "tests/gpu_table/mod.rs"]
mod tests;
