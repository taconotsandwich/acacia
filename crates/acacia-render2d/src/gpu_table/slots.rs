//! Per-entity slot allocation, quad/patch/polygon record updates, and atlas
//! metadata refresh for [`SpriteGpuTable`].

use acacia_core::engine::ToGlam;
use acacia_core::{AssetId, Entity, FilterMode};
use acacia_ecs::Active;
use acacia_ecs::RenderLayers;
use acacia_ecs::engine::{has_interpolated_pose_2d_in_ancestry, visual_world_transform_2d};
use acacia_ecs::transform2d::WorldTransform2D;
use acacia_ecs::world::World;
use acacia_gpu::GpuTextureId;
use acacia_loader::AssetServer;
use glam::Vec2;

use crate::atlas_index::{SpriteAtlasIndex, SpriteNormalIndex};
use crate::atlas_upload::SpriteAtlasTextures;
use crate::effective_sprite::resolve_effective_sprite;
use crate::frame_prep::SpriteNormalMapBindings;
use crate::instance::pack_flags_atlas_with_layer;
use crate::parallax::{ParallaxOffset, ParallaxPhase};
use crate::polygon_mesh::valid_sprite_mesh;
use crate::render_feature::{resolve_atlas_asset, resolve_sprite_asset};
use crate::renderer::{SpriteDrawMode, SpriteFilterMode, SpriteRenderer};
use crate::sort::{IsometricSort, YSort};
use crate::sprite_asset::{Sprite, SpriteAlphaEncoding, TextureAtlas};
use crate::sprite_mask::SpriteMaskInteraction;
use crate::sprite_patches::{
    MAX_TILED_SPRITE_QUADS, SpritePatch, build_sprite_patches, effective_filter_mode, resolve_slot_filter_mode,
};

use super::groups::GroupedSlotAssignment;
use super::masked::{MaskedSpriteRecord, build_masked_sprite_record};
use super::material::{build_material_sprite_records, refresh_material_records_atlas_metadata};
use super::polygon::{PolygonSpriteRecord, build_polygon_sprite_record};
use super::{
    ALPHA_STRAIGHT_BIT, FILTER_LINEAR_BIT, FLAG_ATLAS_READY, GpuSpriteRecord, NOT_INTERPOLATED_POS, SpriteGpuTable,
    build_gpu_sprite_patch_record, build_gpu_sprite_record_grouped, sort_mode_for,
};

pub(super) struct EntityUpdateContext<'a> {
    pub(super) asset_server: Option<&'a AssetServer>,
    pub(super) atlas_textures: Option<&'a SpriteAtlasTextures>,
    pub(super) normal_bindings: Option<&'a SpriteNormalMapBindings>,
    pub(super) any_previous: bool,
    pub(super) visual_alpha: f32,
}

impl SpriteGpuTable {
    pub(super) fn record_slot_stats(
        &mut self,
        idx: usize,
        new_visible: bool,
        new_mask: u32,
        new_atlas: Option<AssetId>,
        new_filter: FilterMode,
    ) {
        let was_visible = self.slot_was_visible[idx];
        let effective_mask = if new_visible { new_mask } else { 0 };
        if was_visible == new_visible
            && (!new_visible
                || (self.slot_layer_mask[idx] == effective_mask
                    && self.slot_atlas_id[idx] == new_atlas
                    && self.slot_effective_filter[idx] == new_filter))
        {
            self.slot_atlas_id[idx] = new_atlas;
            self.slot_effective_filter[idx] = new_filter;
            return;
        }
        if was_visible {
            self.live_count = self.live_count.saturating_sub(1);
            let old_mask = self.slot_layer_mask[idx];
            if let Some(count) = self.layer_mask_counts.get_mut(&old_mask) {
                *count = count.saturating_sub(1);
                if *count == 0 {
                    self.layer_mask_counts.remove(&old_mask);
                }
            }
            if let Some(old_atlas) = self.slot_atlas_id[idx]
                && let Some(count) = self.atlas_layer_counts.get_mut(&(old_atlas, old_mask))
            {
                *count = count.saturating_sub(1);
                if *count == 0 {
                    self.atlas_layer_counts.remove(&(old_atlas, old_mask));
                }
            }
            let old_filter = self.slot_effective_filter[idx];
            if let Some(count) = self.filter_layer_counts.get_mut(&(old_filter, old_mask)) {
                *count = count.saturating_sub(1);
                if *count == 0 {
                    self.filter_layer_counts.remove(&(old_filter, old_mask));
                }
            }
        }
        if new_visible {
            self.live_count += 1;
            *self.layer_mask_counts.entry(new_mask).or_insert(0) += 1;
            if let Some(atlas_id) = new_atlas {
                *self.atlas_layer_counts.entry((atlas_id, new_mask)).or_insert(0) += 1;
            }
            *self.filter_layer_counts.entry((new_filter, new_mask)).or_insert(0) += 1;
        }
        self.slot_was_visible[idx] = new_visible;
        self.slot_layer_mask[idx] = if new_visible { new_mask } else { 0 };
        self.slot_atlas_id[idx] = new_atlas;
        self.slot_effective_filter[idx] = new_filter;
    }

    pub(super) fn free_raw_slot(&mut self, slot: u32) {
        let idx = slot as usize;
        self.set_slot_interpolated(slot, false);
        self.record_slot_stats(idx, false, 0, None, FilterMode::Nearest);
        self.records[idx] = GpuSpriteRecord::default();
        self.slot_to_entity[idx] = None;
        self.slot_normal_asset[idx] = None;
        self.slot_effective_sprite[idx] = None;
        self.slot_filter_mode[idx] = SpriteFilterMode::Atlas;
        self.slot_was_drawable[idx] = false;
        self.slot_sub_key[idx] = [0, 0, 0];
        self.free_slots.push(slot);
        self.dirty_slots.push(slot);
    }

    pub(super) fn free_entity_extra_slots(&mut self, entity: Entity) {
        if self.entity_extra_slots.is_empty() {
            return;
        }
        if let Some(extra) = self.entity_extra_slots.remove(&entity) {
            for slot in extra {
                self.free_raw_slot(slot);
            }
        }
    }

    fn shrink_entity_extra_slots(&mut self, entity: Entity, keep: usize) {
        if keep == 0 {
            self.free_entity_extra_slots(entity);
            return;
        }
        if let Some(extra) = self.entity_extra_slots.get_mut(&entity)
            && extra.len() > keep
        {
            let excess: Vec<u32> = extra.drain(keep..).collect();
            for slot in excess {
                self.free_raw_slot(slot);
            }
        }
    }

    pub(super) fn remove_entity(&mut self, entity: Entity) {
        self.pending_assets.remove(&entity);
        self.overridden_entities.remove(&entity);
        self.polygon_records.remove(&entity);
        self.masked_records.remove(&entity);
        self.custom_material_records.remove(&entity);
        if self.had_sorting_groups && self.group_assignments.remove(&entity).is_some() {
            self.group_topology_removed
                .store(true, std::sync::atomic::Ordering::Release);
        }
        self.warned_tiled_cap.remove(&entity);
        self.free_entity_extra_slots(entity);
        if let Some(slot) = self.entity_to_slot.remove(&entity) {
            self.free_raw_slot(slot);
        }
    }

    fn alloc_raw_slot(&mut self, entity: Entity) -> u32 {
        if let Some(slot) = self.free_slots.pop() {
            self.slot_to_entity[slot as usize] = Some(entity);
            return slot;
        }
        let slot = self.records.len() as u32;
        self.records.push(GpuSpriteRecord::default());
        self.slot_to_entity.push(Some(entity));
        self.slot_atlas_id.push(None);
        self.slot_normal_asset.push(None);
        self.slot_effective_sprite.push(None);
        self.slot_filter_mode.push(SpriteFilterMode::Atlas);
        self.slot_effective_filter.push(FilterMode::Nearest);
        self.slot_was_visible.push(false);
        self.slot_was_drawable.push(false);
        self.slot_interpolated_pos.push(NOT_INTERPOLATED_POS);
        self.slot_seen_interpolated.push(false);
        self.slot_layer_mask.push(0);
        self.slot_sub_key.push([0, 0, 0]);
        slot
    }

    fn alloc_slot(&mut self, entity: Entity) -> u32 {
        if let Some(&slot) = self.entity_to_slot.get(&entity) {
            return slot;
        }
        let slot = self.alloc_raw_slot(entity);
        self.entity_to_slot.insert(entity, slot);
        slot
    }

    fn ensure_extra_slots(&mut self, entity: Entity, needed_extra: usize, retain_excess: bool) {
        if !retain_excess {
            self.shrink_entity_extra_slots(entity, needed_extra);
        }
        if needed_extra == 0 {
            return;
        }
        let current_extra_len = self.entity_extra_slots.get(&entity).map_or(0, Vec::len);
        if current_extra_len < needed_extra {
            let mut newly_allocated = Vec::with_capacity(needed_extra - current_extra_len);
            for _ in current_extra_len..needed_extra {
                newly_allocated.push(self.alloc_raw_slot(entity));
            }
            self.entity_extra_slots
                .entry(entity)
                .or_default()
                .extend(newly_allocated);
        }
    }

    fn mask_off_slot(
        &mut self,
        slot: u32,
        atlas_id: Option<AssetId>,
        normal_asset: Option<AssetId>,
        effective_sprite_id: Option<AssetId>,
        filter_mode: SpriteFilterMode,
        effective_filter: FilterMode,
    ) {
        let idx = slot as usize;
        let was_live = self.slot_was_visible[idx]
            || self.records[idx].layer_mask != 0
            || (self.records[idx].sort_meta & super::FLAG_VISIBLE) != 0;
        self.record_slot_stats(idx, false, 0, atlas_id, effective_filter);
        self.slot_normal_asset[idx] = normal_asset;
        self.slot_effective_sprite[idx] = effective_sprite_id;
        self.slot_filter_mode[idx] = filter_mode;
        self.slot_was_drawable[idx] = false;
        if was_live {
            self.records[idx].layer_mask = 0;
            self.records[idx].sort_meta &= !super::FLAG_VISIBLE;
            self.dirty_slots.push(slot);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn write_quad_slot(
        &mut self,
        slot: u32,
        slot_cursor: u32,
        entity: Entity,
        sub_key: [i32; 3],
        copy_offset: Vec2,
        patch: Option<SpritePatch>,
        renderer: &SpriteRenderer,
        transform: &WorldTransform2D,
        layer_mask: u32,
        sort_mode: u32,
        group: Option<GroupedSlotAssignment>,
        sprite: &Sprite,
        atlas: &TextureAtlas,
        atlas_id: AssetId,
        atlas_idx: u32,
        atlas_ready: bool,
        normal_asset: Option<AssetId>,
        normal_idx: u32,
        effective_sprite_id: AssetId,
        wrapped_this_frame: bool,
    ) {
        let idx = slot as usize;
        let was_drawable = self.slot_was_drawable[idx];
        let now_visible = renderer.is_visible();
        let now_drawable = now_visible && atlas_ready;
        let same_key = self.slot_sub_key[idx] == sub_key;

        let previous = if !wrapped_this_frame && same_key && was_drawable && now_drawable {
            let old = self.records[idx];
            Some((old.prev_r0, old.prev_r1, old.prev_pivot_packed))
        } else {
            None
        };

        let new_record = match patch {
            Some(patch) => build_gpu_sprite_patch_record(
                entity,
                slot_cursor,
                renderer,
                transform,
                copy_offset,
                layer_mask,
                sort_mode,
                group,
                sprite,
                atlas,
                atlas_idx,
                atlas_ready,
                normal_idx,
                patch,
                previous,
            ),
            None => build_gpu_sprite_record_grouped(
                entity,
                slot_cursor,
                renderer,
                transform,
                copy_offset,
                layer_mask,
                sort_mode,
                group,
                sprite,
                atlas,
                atlas_idx,
                atlas_ready,
                normal_idx,
                previous,
            ),
        };

        let transform_changed = !wrapped_this_frame
            && same_key
            && was_drawable
            && now_drawable
            && (new_record.r0 != self.records[idx].r0
                || new_record.r1 != self.records[idx].r1
                || new_record.pivot_packed != self.records[idx].pivot_packed);
        if transform_changed {
            self.prev_moved_slots.push(slot);
        }

        let eff_filter = effective_filter_mode(renderer, atlas);
        self.record_slot_stats(idx, now_visible, layer_mask, Some(atlas_id), eff_filter);
        self.records[idx] = new_record;
        self.slot_sub_key[idx] = sub_key;
        self.slot_normal_asset[idx] = normal_asset;
        self.slot_effective_sprite[idx] = Some(effective_sprite_id);
        self.slot_filter_mode[idx] = renderer.filter_mode();
        self.slot_was_drawable[idx] = now_drawable;
        self.dirty_slots.push(slot);
    }

    pub(super) fn update_entity(
        &mut self,
        world: &World,
        entity: Entity,
        ctx: &EntityUpdateContext<'_>,
        atlas_index: &mut SpriteAtlasIndex,
        normal_index: &mut SpriteNormalIndex,
    ) {
        let Some(row) = world.query_one::<(
            &SpriteRenderer,
            &WorldTransform2D,
            Option<&ParallaxOffset>,
            Option<&RenderLayers>,
            Option<&YSort>,
            Option<&IsometricSort>,
        ), Active, ()>(entity) else {
            self.remove_entity(entity);
            return;
        };
        let (renderer, transform, parallax, layers, ysort, iso) = row.get();
        let renderer = renderer.clone();
        let raw_transform = *transform;
        let parallax_opt = parallax.copied();
        let layer_mask = layers.copied().unwrap_or_default().0;
        let sort_mode = sort_mode_for(ysort.is_some(), iso.is_some());
        drop(row);
        let wrapped_this_frame = parallax_opt.is_some()
            && world
                .get_component::<ParallaxPhase>(entity)
                .is_some_and(|phase| phase.wrapped_this_frame);
        let is_interpolated = ctx.any_previous && has_interpolated_pose_2d_in_ancestry(world, entity);
        let transform = if is_interpolated {
            visual_world_transform_2d(world, entity, &raw_transform, ctx.visual_alpha)
        } else {
            raw_transform
        };

        let effective_handle = resolve_effective_sprite(&self.contributors_scratch, world, entity)
            .unwrap_or_else(|| renderer.sprite.clone());
        let Some(sprite) = resolve_sprite_asset(&effective_handle, ctx.asset_server) else {
            self.pending_assets.insert(entity);
            return;
        };
        let Some(atlas) = resolve_atlas_asset(&sprite.atlas, ctx.asset_server) else {
            self.pending_assets.insert(entity);
            return;
        };
        if !self.pending_assets.is_empty() {
            self.pending_assets.remove(&entity);
        }

        let atlas_id = sprite.atlas.id();
        let atlas_texture = atlas
            .gpu_texture
            .or_else(|| ctx.atlas_textures.and_then(|cache| cache.get(atlas_id)));
        let atlas_idx = atlas_index.register(atlas_id, atlas_texture, atlas.alpha_mode, atlas.filter_mode);
        let atlas_ready = atlas_texture.is_some_and(|tex| tex != GpuTextureId::PLACEHOLDER);

        let normal_asset = sprite.normal_map.as_ref().map(|h| h.id());
        let normal_idx = match normal_asset {
            Some(normal_id) => ctx
                .normal_bindings
                .and_then(|bindings| bindings.get(normal_id))
                .map_or(SpriteNormalIndex::DEFAULT_SLOT, |tex| {
                    normal_index.register(normal_id, tex)
                }),
            None => SpriteNormalIndex::DEFAULT_SLOT,
        };

        let repeating_active = parallax_opt.is_some_and(|p| p.copies.period != Vec2::ZERO);
        let parallax_val = parallax_opt.unwrap_or_default();
        let total_copies = parallax_val.copies.total_copies().max(1);
        let effective_sprite_id = effective_handle.id();
        let eff_filter = effective_filter_mode(&renderer, &atlas);

        let primary_slot = self.alloc_slot(entity);
        self.set_slot_interpolated(primary_slot, is_interpolated);
        let group = if self.had_sorting_groups {
            self.group_assignments.get(&entity).copied()
        } else {
            None
        };

        if let Some(material_handle) = renderer.material().cloned() {
            if !self.polygon_records.is_empty() {
                self.polygon_records.remove(&entity);
            }
            if !self.masked_records.is_empty() {
                self.masked_records.remove(&entity);
            }
            self.free_entity_extra_slots(entity);
            self.mask_off_slot(
                primary_slot,
                Some(atlas_id),
                normal_asset,
                Some(effective_sprite_id),
                renderer.filter_mode(),
                eff_filter,
            );
            let is_polygon_mesh =
                renderer.draw_mode() == SpriteDrawMode::Simple && valid_sprite_mesh(&sprite).is_some();
            let mut patches = std::mem::take(&mut self.patches_scratch);
            let use_patches = !is_polygon_mesh && renderer.draw_mode() != SpriteDrawMode::Simple;
            if use_patches {
                let clamped = build_sprite_patches(
                    &sprite,
                    &atlas,
                    renderer.draw_mode(),
                    renderer.size().to_glam(),
                    renderer.flip_x(),
                    renderer.flip_y(),
                    &mut patches,
                );
                if clamped && self.warned_tiled_cap.insert(entity) {
                    tracing::warn!(
                        target: "acacia_render2d",
                        ?entity,
                        size = ?renderer.size(),
                        max_quads = MAX_TILED_SPRITE_QUADS,
                        "Tiled SpriteRenderer exceeds per-copy quad cap; truncating tiles"
                    );
                } else if !clamped && !self.warned_tiled_cap.is_empty() {
                    self.warned_tiled_cap.remove(&entity);
                }
            } else {
                if !self.warned_tiled_cap.is_empty() {
                    self.warned_tiled_cap.remove(&entity);
                }
                patches.clear();
            }

            let old_copies = self.custom_material_records.remove(&entity).unwrap_or_default();
            let (new_copies, any_moved) = build_material_sprite_records(
                entity,
                material_handle,
                effective_handle,
                is_polygon_mesh,
                &patches,
                use_patches,
                &parallax_val,
                &renderer,
                &transform,
                layer_mask,
                sort_mode,
                group,
                &sprite,
                &atlas,
                atlas_id,
                atlas_idx,
                atlas_ready,
                wrapped_this_frame,
                &old_copies,
            );
            self.patches_scratch = patches;
            if any_moved {
                self.material_moved.push(entity);
            }
            if !new_copies.is_empty() {
                self.custom_material_records.insert(entity, new_copies);
            }
            return;
        }

        if !self.custom_material_records.is_empty() {
            self.custom_material_records.remove(&entity);
        }

        if renderer.mask_interaction() != SpriteMaskInteraction::None {
            if !self.polygon_records.is_empty() {
                self.polygon_records.remove(&entity);
            }
            self.free_entity_extra_slots(entity);
            self.mask_off_slot(
                primary_slot,
                Some(atlas_id),
                normal_asset,
                Some(effective_sprite_id),
                renderer.filter_mode(),
                eff_filter,
            );
            let is_polygon_mesh =
                renderer.draw_mode() == SpriteDrawMode::Simple && valid_sprite_mesh(&sprite).is_some();
            let mut patches = std::mem::take(&mut self.patches_scratch);
            let use_patches = !is_polygon_mesh && renderer.draw_mode() != SpriteDrawMode::Simple;
            if use_patches {
                let clamped = build_sprite_patches(
                    &sprite,
                    &atlas,
                    renderer.draw_mode(),
                    renderer.size().to_glam(),
                    renderer.flip_x(),
                    renderer.flip_y(),
                    &mut patches,
                );
                if clamped && self.warned_tiled_cap.insert(entity) {
                    tracing::warn!(
                        target: "acacia_render2d",
                        ?entity,
                        size = ?renderer.size(),
                        max_quads = MAX_TILED_SPRITE_QUADS,
                        "Tiled SpriteRenderer exceeds per-copy quad cap; truncating tiles"
                    );
                } else if !clamped && !self.warned_tiled_cap.is_empty() {
                    self.warned_tiled_cap.remove(&entity);
                }
            } else {
                if !self.warned_tiled_cap.is_empty() {
                    self.warned_tiled_cap.remove(&entity);
                }
                patches.clear();
            }

            self.masked_records.remove(&entity);
            let mut new_copies: Vec<MaskedSpriteRecord> = Vec::new();
            let mut cursor = 0u32;
            parallax_val.for_each_copy_with_coord(|_, _coord, copy_offset| {
                if use_patches {
                    for &patch in &patches {
                        let rec = build_masked_sprite_record(
                            entity,
                            cursor,
                            effective_handle.clone(),
                            false,
                            Some(patch),
                            &renderer,
                            &transform,
                            copy_offset,
                            layer_mask,
                            sort_mode,
                            group,
                            &sprite,
                            &atlas,
                            atlas_id,
                            atlas_idx,
                            atlas_ready,
                            normal_idx,
                        );
                        new_copies.push(rec);
                        cursor = cursor.saturating_add(1);
                    }
                } else {
                    let rec = build_masked_sprite_record(
                        entity,
                        cursor,
                        effective_handle.clone(),
                        is_polygon_mesh,
                        None,
                        &renderer,
                        &transform,
                        copy_offset,
                        layer_mask,
                        sort_mode,
                        group,
                        &sprite,
                        &atlas,
                        atlas_id,
                        atlas_idx,
                        atlas_ready,
                        normal_idx,
                    );
                    new_copies.push(rec);
                    cursor = cursor.saturating_add(1);
                }
            });
            self.patches_scratch = patches;
            if !new_copies.is_empty() {
                self.masked_records.insert(entity, new_copies);
            }
            return;
        }

        if !self.masked_records.is_empty() {
            self.masked_records.remove(&entity);
        }

        if renderer.draw_mode() == SpriteDrawMode::Simple && valid_sprite_mesh(&sprite).is_some() {
            if !self.warned_tiled_cap.is_empty() {
                self.warned_tiled_cap.remove(&entity);
            }
            self.free_entity_extra_slots(entity);
            self.mask_off_slot(
                primary_slot,
                Some(atlas_id),
                normal_asset,
                Some(effective_sprite_id),
                renderer.filter_mode(),
                eff_filter,
            );
            let old_copies = self.polygon_records.remove(&entity).unwrap_or_default();
            let mut new_copies: Vec<PolygonSpriteRecord> = Vec::with_capacity(total_copies);
            let mut any_moved = false;
            let mut copy_cursor = 0u32;
            parallax_val.for_each_copy_with_coord(|_, coord, copy_offset| {
                let prev_copy = old_copies.iter().find(|r| r.copy_coord == coord);
                let now_drawable = renderer.is_visible() && atlas_ready;
                let was_drawable = prev_copy.is_some_and(|r| r.visible && r.atlas_ready);
                let previous = if !wrapped_this_frame && was_drawable && now_drawable {
                    prev_copy.map(|r| r.previous)
                } else {
                    None
                };
                let rec = build_polygon_sprite_record(
                    entity,
                    coord,
                    copy_cursor,
                    effective_handle.clone(),
                    &renderer,
                    &transform,
                    copy_offset,
                    layer_mask,
                    sort_mode,
                    group,
                    &sprite,
                    &atlas,
                    atlas_id,
                    atlas_idx,
                    atlas_ready,
                    normal_idx,
                    previous,
                );
                if let Some(old) = prev_copy
                    && !wrapped_this_frame
                    && was_drawable
                    && now_drawable
                    && (rec.instance.affine2_row0 != old.instance.affine2_row0
                        || rec.instance.affine2_row1 != old.instance.affine2_row1
                        || rec.instance.pivot != old.instance.pivot)
                {
                    any_moved = true;
                }
                new_copies.push(rec);
                copy_cursor = copy_cursor.saturating_add(1);
            });
            if any_moved {
                self.polygon_moved.push(entity);
            }
            self.polygon_records.insert(entity, new_copies);
            return;
        }

        if !self.polygon_records.is_empty() {
            self.polygon_records.remove(&entity);
        }

        let mut patches = std::mem::take(&mut self.patches_scratch);
        let use_patches = renderer.draw_mode() != SpriteDrawMode::Simple;
        if use_patches {
            let clamped = build_sprite_patches(
                &sprite,
                &atlas,
                renderer.draw_mode(),
                renderer.size().to_glam(),
                renderer.flip_x(),
                renderer.flip_y(),
                &mut patches,
            );
            if clamped && self.warned_tiled_cap.insert(entity) {
                tracing::warn!(
                    target: "acacia_render2d",
                    ?entity,
                    size = ?renderer.size(),
                    max_quads = MAX_TILED_SPRITE_QUADS,
                    "Tiled SpriteRenderer exceeds per-copy quad cap; truncating tiles"
                );
            } else if !clamped && !self.warned_tiled_cap.is_empty() {
                self.warned_tiled_cap.remove(&entity);
            }
        } else {
            if !self.warned_tiled_cap.is_empty() {
                self.warned_tiled_cap.remove(&entity);
            }
            patches.clear();
        }

        let patches_per_copy = if use_patches { patches.len() } else { 1 };
        let total_slots = total_copies * patches_per_copy;

        if total_slots == 0 {
            if !repeating_active {
                self.free_entity_extra_slots(entity);
            }
            self.mask_off_slot(
                primary_slot,
                Some(atlas_id),
                normal_asset,
                Some(effective_sprite_id),
                renderer.filter_mode(),
                eff_filter,
            );
            if repeating_active {
                let trailing: Vec<u32> = self.entity_extra_slots.get(&entity).cloned().unwrap_or_default();
                for slot in trailing {
                    self.mask_off_slot(slot, None, None, None, SpriteFilterMode::Atlas, FilterMode::Nearest);
                }
            }
            self.patches_scratch = patches;
            return;
        }

        let needed_extra = total_slots - 1;
        self.ensure_extra_slots(entity, needed_extra, repeating_active);

        let mut slot_cursor = 0usize;
        parallax_val.for_each_copy_with_coord(|_, coord, copy_offset| {
            if use_patches {
                for (patch_idx, &patch) in patches.iter().enumerate() {
                    let slot = if slot_cursor == 0 {
                        primary_slot
                    } else {
                        self.entity_extra_slots[&entity][slot_cursor - 1]
                    };
                    self.write_quad_slot(
                        slot,
                        slot_cursor as u32,
                        entity,
                        [coord[0], coord[1], patch_idx as i32],
                        copy_offset,
                        Some(patch),
                        &renderer,
                        &transform,
                        layer_mask,
                        sort_mode,
                        group,
                        &sprite,
                        &atlas,
                        atlas_id,
                        atlas_idx,
                        atlas_ready,
                        normal_asset,
                        normal_idx,
                        effective_sprite_id,
                        wrapped_this_frame,
                    );
                    slot_cursor += 1;
                }
            } else {
                let slot = if slot_cursor == 0 {
                    primary_slot
                } else {
                    self.entity_extra_slots[&entity][slot_cursor - 1]
                };
                self.write_quad_slot(
                    slot,
                    slot_cursor as u32,
                    entity,
                    [coord[0], coord[1], 0],
                    copy_offset,
                    None,
                    &renderer,
                    &transform,
                    layer_mask,
                    sort_mode,
                    group,
                    &sprite,
                    &atlas,
                    atlas_id,
                    atlas_idx,
                    atlas_ready,
                    normal_asset,
                    normal_idx,
                    effective_sprite_id,
                    wrapped_this_frame,
                );
                slot_cursor += 1;
            }
        });

        self.patches_scratch = patches;

        if repeating_active {
            let trailing_slots: Vec<u32> = self
                .entity_extra_slots
                .get(&entity)
                .map_or_else(Vec::new, |extra| extra[needed_extra..].to_vec());
            for slot in trailing_slots {
                self.mask_off_slot(slot, None, None, None, SpriteFilterMode::Atlas, FilterMode::Nearest);
            }
        }
    }

    pub(super) fn refresh_atlas_metadata(&mut self, atlas_index: &SpriteAtlasIndex) {
        let entries = atlas_index.entries();
        for slot in 0..self.slot_atlas_id.len() {
            let Some(atlas_id) = self.slot_atlas_id[slot] else {
                continue;
            };
            let Some(new_idx) = atlas_index.index_of(atlas_id) else {
                continue;
            };
            let Some(entry) = entries.get(new_idx as usize) else {
                continue;
            };
            let new_effective_filter = resolve_slot_filter_mode(self.slot_filter_mode[slot], entry.filter_mode);
            if self.slot_was_visible[slot] && self.slot_effective_filter[slot] != new_effective_filter {
                let mask = self.slot_layer_mask[slot];
                let old_filter = self.slot_effective_filter[slot];
                if let Some(count) = self.filter_layer_counts.get_mut(&(old_filter, mask)) {
                    *count = count.saturating_sub(1);
                    if *count == 0 {
                        self.filter_layer_counts.remove(&(old_filter, mask));
                    }
                }
                *self
                    .filter_layer_counts
                    .entry((new_effective_filter, mask))
                    .or_insert(0) += 1;
            }
            self.slot_effective_filter[slot] = new_effective_filter;

            let rec = &mut self.records[slot];
            let flip_x = (rec.flags_atlas & 1) != 0;
            let flip_y = (rec.flags_atlas & 2) != 0;
            let sort_layer = (rec.sort_meta & 0xFF) as u8;
            let new_flags_atlas = pack_flags_atlas_with_layer(flip_x, flip_y, new_idx, sort_layer);
            let ready = entry.texture != GpuTextureId::PLACEHOLDER;
            let alpha_straight = entry.alpha_mode == SpriteAlphaEncoding::Straight;
            let filter_linear = new_effective_filter == FilterMode::Linear;
            let mut new_sort_meta =
                rec.sort_meta & !(FLAG_ATLAS_READY | (1 << ALPHA_STRAIGHT_BIT) | (1 << FILTER_LINEAR_BIT));
            if ready {
                new_sort_meta |= FLAG_ATLAS_READY;
            }
            if alpha_straight {
                new_sort_meta |= 1 << ALPHA_STRAIGHT_BIT;
            }
            if filter_linear {
                new_sort_meta |= 1 << FILTER_LINEAR_BIT;
            }
            let now_drawable = self.slot_was_visible[slot] && ready;
            let became_drawable = !self.slot_was_drawable[slot] && now_drawable;
            if became_drawable {
                rec.prev_r0 = rec.r0;
                rec.prev_r1 = rec.r1;
                rec.prev_pivot_packed = rec.pivot_packed;
            }
            self.slot_was_drawable[slot] = now_drawable;
            if rec.flags_atlas != new_flags_atlas || rec.sort_meta != new_sort_meta || became_drawable {
                rec.flags_atlas = new_flags_atlas;
                rec.sort_meta = new_sort_meta;
                self.dirty_slots.push(slot as u32);
            }
        }

        for copies in self.polygon_records.values_mut() {
            for rec in copies {
                let Some(new_idx) = atlas_index.index_of(rec.atlas_id) else {
                    continue;
                };
                let Some(entry) = entries.get(new_idx as usize) else {
                    continue;
                };
                let ready = entry.texture != GpuTextureId::PLACEHOLDER;
                let became_drawable = !rec.atlas_ready && ready;
                rec.atlas_index = new_idx;
                rec.atlas_ready = ready;
                rec.alpha_mode = entry.alpha_mode;
                rec.effective_filter = resolve_slot_filter_mode(rec.filter_override, entry.filter_mode);
                rec.instance.flags_atlas = pack_flags_atlas_with_layer(false, false, new_idx, rec.sort_layer.index());
                if became_drawable {
                    rec.previous = rec.instance;
                }
            }
        }

        for copies in self.masked_records.values_mut() {
            for rec in copies {
                let Some(new_idx) = atlas_index.index_of(rec.atlas_id) else {
                    continue;
                };
                let Some(entry) = entries.get(new_idx as usize) else {
                    continue;
                };
                let ready = entry.texture != GpuTextureId::PLACEHOLDER;
                rec.atlas_index = new_idx;
                rec.atlas_ready = ready;
                rec.alpha_mode = entry.alpha_mode;
                rec.effective_filter = resolve_slot_filter_mode(rec.filter_override, entry.filter_mode);
                let flip_x = (rec.instance.flags_atlas & 1) != 0;
                let flip_y = (rec.instance.flags_atlas & 2) != 0;
                rec.instance.flags_atlas = pack_flags_atlas_with_layer(flip_x, flip_y, new_idx, rec.sort_layer.index());
            }
        }

        if !self.custom_material_records.is_empty() {
            refresh_material_records_atlas_metadata(self.custom_material_records.values_mut(), atlas_index);
        }
    }
}
