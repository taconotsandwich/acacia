use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use acacia_core::{AssetId, ComponentTypeId, Entity, FilterMode};
use acacia_ecs::engine::{
    PreviousPoseReader2D, has_any_previous_pose_2d, has_interpolated_pose_2d_in_ancestry, visual_world_transform_2d,
    world_interpolation_alpha,
};
use acacia_ecs::transform2d::WorldTransform2D;
use acacia_ecs::world::{ComponentHook, World};
use acacia_ecs::{Active, Added, Changed, Deactivated, IncludeInactive, RenderLayers};
use acacia_gpu::{GpuDevice, GpuError, GpuTextureId};
use acacia_loader::{AssetEvent, AssetServer};
use acacia_rhi::{BufferDescriptor, BufferUsages};
use bytemuck::cast_slice;
use glam::Vec2;

use crate::atlas_index::{SpriteAtlasIndex, SpriteNormalIndex};
use crate::atlas_upload::SpriteAtlasTextures;
use crate::effective_sprite::{resolve_effective_sprite, snapshot_into};
use crate::frame_prep::SpriteNormalMapBindings;
use crate::instance::pack_flags_atlas;
use crate::parallax::{ParallaxOffset, ParallaxPhase};
use crate::render_feature::{resolve_atlas_asset, resolve_sprite_asset};
use crate::renderer::SpriteRenderer;
use crate::sort::{IsometricSort, YSort};
use crate::sprite_asset::{Sprite, SpriteAlphaEncoding, TextureAtlas};

use super::{
    ALPHA_STRAIGHT_BIT, FILTER_LINEAR_BIT, FLAG_ATLAS_READY, GpuSpriteRecord, NOT_INTERPOLATED_POS, SpriteGpuTable,
    build_gpu_sprite_record, coalesce_dirty_ranges, next_table_capacity, sort_mode_for,
};

impl SpriteGpuTable {
    /// Incrementally synchronize `self` against ECS changes, removal hooks,
    /// effective-sprite overrides, and late-loaded assets.
    ///
    /// Pass `advance_motion_history = true` once per frame in `PreRender` so
    /// sprites that moved last frame settle their `prev_*` transform to their
    /// current transform; pass `false` for extra views within the same frame.
    pub(crate) fn sync_cpu(
        &mut self,
        world: &mut World,
        atlas_index: &mut SpriteAtlasIndex,
        normal_index: &mut SpriteNormalIndex,
        advance_motion_history: bool,
    ) {
        self.ensure_hooks(world);

        if advance_motion_history && !self.prev_moved_slots.is_empty() {
            for slot in self.prev_moved_slots.drain(..) {
                let idx = slot as usize;
                if let Some(rec) = self.records.get_mut(idx)
                    && rec.layer_mask != 0
                {
                    rec.prev_r0 = rec.r0;
                    rec.prev_r1 = rec.r1;
                    rec.prev_pivot_packed = rec.pivot_packed;
                    self.dirty_slots.push(slot);
                }
            }
        }

        // Refresh any atlas whose GPU texture finished uploading or whose
        // loaded asset metadata (filter_mode, alpha_mode, texture) changed.
        {
            let atlas_textures = world.get_resource::<SpriteAtlasTextures>();
            if let Some(ref textures) = atlas_textures {
                atlas_index.refresh_placeholder_textures(textures);
            }
            if let Some(server) = world.get_resource::<AssetServer>() {
                atlas_index.refresh_loaded_atlases(&server, atlas_textures.as_deref());
            }
        }

        self.dirty_entities.clear();
        self.dirty_entity_set.clear();

        // 1. Drain removal hooks.
        let removed_core: Vec<Entity> = {
            let mut guard = self.removed_core.lock().expect("sprite core hook poisoned");
            std::mem::take(&mut *guard)
        };
        for entity in removed_core {
            self.remove_entity(entity);
        }
        let removed_aux: Vec<Entity> = {
            let mut guard = self.removed_aux.lock().expect("sprite aux hook poisoned");
            std::mem::take(&mut *guard)
        };
        for entity in removed_aux {
            if self.entity_to_slot.contains_key(&entity) || self.pending_assets.contains(&entity) {
                self.queue_dirty_entity(entity);
            }
        }

        // 2. Deactivated sprites leave the table cleanly.
        {
            let mut deactivated = Vec::new();
            world.query_each_tracked::<Entity, IncludeInactive, Deactivated<SpriteRenderer>>(
                &mut self.deactivated_renderer,
                |(_, entity)| deactivated.push(entity),
            );
            world.query_each_tracked::<Entity, IncludeInactive, Deactivated<WorldTransform2D>>(
                &mut self.deactivated_transform,
                |(_, entity)| deactivated.push(entity),
            );
            for entity in deactivated {
                self.remove_entity(entity);
            }
        }

        // 3. Change-tracked ECS queries (chunk-skipped when nothing changed).
        self.collect_changed_entities(world);

        // 3b. Fixed-step visual pose interpolation: asks has_any_previous_pose_2d
        // once per frame so scenes without interpolated bodies do zero extra work.
        let any_previous = has_any_previous_pose_2d(world);
        let visual_alpha = if any_previous || !self.interpolated_slots.is_empty() {
            world_interpolation_alpha(world)
        } else {
            1.0
        };
        if any_previous {
            self.ensure_previous_pose_hooks(world);
        }
        self.collect_visual_pose_changes(world, any_previous, visual_alpha);
        self.last_visual_alpha = visual_alpha;

        // 4. Retry entities whose Sprite/TextureAtlas wasn't loaded on an
        // earlier frame.
        if !self.pending_assets.is_empty() {
            let pending: Vec<Entity> = self.pending_assets.iter().copied().collect();
            for entity in pending {
                self.queue_dirty_entity(entity);
            }
        }

        // 4b. Reloaded, unloaded, or removed sprite or atlas assets mark
        // referencing slots dirty even when no component changed.
        self.collect_stale_asset_entities(world);

        // 5. Effective-sprite contributors (e.g. SpriteAnimator): inspect only
        // archetypes that actually hold a contributor's component.
        snapshot_into(world, &mut self.contributors_scratch);
        self.ensure_contributor_hooks(world);
        if !self.contributors_scratch.is_empty() {
            self.collect_effective_sprite_changes(world);
        }

        // 6. If normal-map bindings changed, refresh live slots with authored
        // normal maps.
        let normal_bindings_fp = world
            .get_resource::<SpriteNormalMapBindings>()
            .map_or(0, |b| normal_bindings_fingerprint(&b.map));
        if normal_bindings_fp != self.seen_normal_bindings_fp {
            self.seen_normal_bindings_fp = normal_bindings_fp;
            for slot in 0..self.slot_to_entity.len() {
                if let Some(entity) = self.slot_to_entity[slot]
                    && self.slot_normal_asset[slot].is_some()
                {
                    self.queue_dirty_entity(entity);
                }
            }
        }

        // 7. Rebuild records for all dirty entities.
        let dirty_entities = std::mem::take(&mut self.dirty_entities);
        for entity in dirty_entities {
            self.update_entity(world, entity, atlas_index, normal_index, any_previous, visual_alpha);
        }

        // 8. If an atlas index shifted or atlas metadata (ready/alpha_mode)
        // changed, patch every live slot's `flags_atlas` and `sort_meta`.
        let idx_rev = atlas_index.index_revision();
        let meta_rev = atlas_index.metadata_revision();
        if idx_rev != self.seen_atlas_index_rev || meta_rev != self.seen_atlas_meta_rev {
            self.seen_atlas_index_rev = idx_rev;
            self.seen_atlas_meta_rev = meta_rev;
            self.refresh_atlas_metadata(atlas_index);
        }
    }

    /// Upload all pending dirty ranges to `gpu_buffer`, growing the buffer
    /// when `high_water()` exceeds capacity or when the device changed.
    pub(crate) fn upload(&mut self, gpu: &GpuDevice) -> Result<(), GpuError> {
        let count = self.records.len();
        if count == 0 {
            self.dirty_slots.clear();
            self.needs_full_upload = false;
            return Ok(());
        }
        let device_changed = self.gpu_device != Some(gpu.id());
        let need_alloc = device_changed || self.gpu_buffer.is_none() || count > self.gpu_capacity;
        if need_alloc {
            let new_capacity = next_table_capacity(if device_changed { 0 } else { self.gpu_capacity }, count);
            let byte_len = (new_capacity * std::mem::size_of::<GpuSpriteRecord>()) as u64;
            let buffer = gpu.create_buffer(&BufferDescriptor::labeled(
                "acacia.render2d.sprite_gpu_table",
                byte_len,
                BufferUsages::STORAGE | BufferUsages::COPY_DST,
            ))?;
            self.gpu_buffer = Some(buffer);
            self.gpu_capacity = new_capacity;
            self.gpu_device = Some(gpu.id());
            self.gpu_buffer_generation += 1;
            self.needs_full_upload = true;
        }
        let Some(buffer) = self.gpu_buffer.as_ref() else {
            return Ok(());
        };
        if self.needs_full_upload {
            gpu.write_buffer(buffer, 0, cast_slice(&self.records))?;
            self.needs_full_upload = false;
            self.dirty_slots.clear();
            return Ok(());
        }
        if self.dirty_slots.is_empty() {
            return Ok(());
        }
        coalesce_dirty_ranges(&mut self.dirty_slots, &mut self.dirty_ranges);
        self.dirty_slots.clear();
        let stride = std::mem::size_of::<GpuSpriteRecord>();
        for &(start, end) in &self.dirty_ranges {
            let end = end.min(self.records.len());
            if start < end {
                let offset = (start * stride) as u64;
                gpu.write_buffer(buffer, offset, cast_slice(&self.records[start..end]))?;
            }
        }
        Ok(())
    }

    fn ensure_hooks(&mut self, world: &mut World) {
        if self.hooks_installed {
            return;
        }
        self.hooks_installed = true;
        let push = |queue: &Arc<Mutex<Vec<Entity>>>, label: &'static str| ComponentHook {
            label,
            callback: {
                let queue = Arc::clone(queue);
                Arc::new(move |_world, entity| {
                    queue.lock().expect("sprite hook queue poisoned").push(entity);
                })
            },
        };
        world.on_remove(
            ComponentTypeId::of::<SpriteRenderer>(),
            push(&self.removed_core, "sprite_table_remove_renderer"),
        );
        world.on_remove(
            ComponentTypeId::of::<WorldTransform2D>(),
            push(&self.removed_core, "sprite_table_remove_transform"),
        );
        world.on_remove(
            ComponentTypeId::of::<ParallaxOffset>(),
            push(&self.removed_aux, "sprite_table_remove_parallax"),
        );
        world.on_remove(
            ComponentTypeId::of::<RenderLayers>(),
            push(&self.removed_aux, "sprite_table_remove_layers"),
        );
        world.on_remove(
            ComponentTypeId::of::<YSort>(),
            push(&self.removed_aux, "sprite_table_remove_ysort"),
        );
        world.on_remove(
            ComponentTypeId::of::<IsometricSort>(),
            push(&self.removed_aux, "sprite_table_remove_iso"),
        );
    }

    fn ensure_previous_pose_hooks(&mut self, world: &mut World) {
        let Some(reader) = world.get_resource::<PreviousPoseReader2D>().map(|r| *r) else {
            return;
        };
        for comp in [reader.driver_component(), reader.previous_component()] {
            if self.installed_contributor_hooks.insert(comp) {
                let queue = Arc::clone(&self.removed_aux);
                world.on_remove(
                    comp,
                    ComponentHook {
                        label: "sprite_table_remove_previous_pose",
                        callback: Arc::new(move |_world, entity| {
                            queue.lock().expect("sprite hook queue poisoned").push(entity);
                        }),
                    },
                );
            }
        }
    }

    fn ensure_contributor_hooks(&mut self, world: &mut World) {
        for contributor in &self.contributors_scratch {
            let comp = contributor.component();
            if self.installed_contributor_hooks.insert(comp) {
                let queue = Arc::clone(&self.removed_aux);
                world.on_remove(
                    comp,
                    ComponentHook {
                        label: "sprite_table_remove_effective_sprite",
                        callback: Arc::new(move |_world, entity| {
                            queue.lock().expect("sprite hook queue poisoned").push(entity);
                        }),
                    },
                );
            }
        }
    }

    fn queue_dirty_entity(&mut self, entity: Entity) {
        if self.dirty_entity_set.insert(entity) {
            self.dirty_entities.push(entity);
        }
    }

    fn collect_changed_entities(&mut self, world: &World) {
        let mut collected = Vec::new();
        world.query_each_tracked::<(Entity, &SpriteRenderer, &WorldTransform2D), Active, Added<SpriteRenderer>>(
            &mut self.added_renderer,
            |(entity, _, _)| collected.push(entity),
        );
        world.query_each_tracked::<(Entity, &SpriteRenderer, &WorldTransform2D), Active, Added<WorldTransform2D>>(
            &mut self.added_transform,
            |(entity, _, _)| collected.push(entity),
        );
        world.query_each_tracked::<
            (Entity, &SpriteRenderer, &WorldTransform2D, &ParallaxOffset),
            Active,
            Added<ParallaxOffset>,
        >(&mut self.added_parallax, |(entity, _, _, _)| collected.push(entity));
        world.query_each_tracked::<
            (Entity, &SpriteRenderer, &WorldTransform2D, &RenderLayers),
            Active,
            Added<RenderLayers>,
        >(&mut self.added_layers, |(entity, _, _, _)| collected.push(entity));
        world.query_each_tracked::<(Entity, &SpriteRenderer, &WorldTransform2D, &YSort), Active, Added<YSort>>(
            &mut self.added_ysort,
            |(entity, _, _, _)| collected.push(entity),
        );
        world.query_each_tracked::<
            (Entity, &SpriteRenderer, &WorldTransform2D, &IsometricSort),
            Active,
            Added<IsometricSort>,
        >(&mut self.added_iso, |(entity, _, _, _)| collected.push(entity));
        world.query_each_tracked::<(Entity, &SpriteRenderer, &WorldTransform2D), Active, Changed<SpriteRenderer>>(
            &mut self.changed_renderer,
            |(entity, _, _)| collected.push(entity),
        );
        world.query_each_tracked::<(Entity, &SpriteRenderer, &WorldTransform2D), Active, Changed<WorldTransform2D>>(
            &mut self.changed_transform,
            |(entity, _, _)| collected.push(entity),
        );
        world.query_each_tracked::<
            (Entity, &SpriteRenderer, &WorldTransform2D, &ParallaxOffset),
            Active,
            Changed<ParallaxOffset>,
        >(&mut self.changed_parallax, |(entity, _, _, _)| collected.push(entity));
        world.query_each_tracked::<
            (Entity, &SpriteRenderer, &WorldTransform2D, &RenderLayers),
            Active,
            Changed<RenderLayers>,
        >(&mut self.changed_layers, |(entity, _, _, _)| collected.push(entity));
        world.query_each_tracked::<(Entity, &SpriteRenderer, &WorldTransform2D, &YSort), Active, Changed<YSort>>(
            &mut self.changed_ysort,
            |(entity, _, _, _)| collected.push(entity),
        );
        world.query_each_tracked::<
            (Entity, &SpriteRenderer, &WorldTransform2D, &IsometricSort),
            Active,
            Changed<IsometricSort>,
        >(&mut self.changed_iso, |(entity, _, _, _)| collected.push(entity));
        for entity in collected {
            self.queue_dirty_entity(entity);
        }
    }

    fn collect_visual_pose_changes(&mut self, world: &World, any_previous: bool, visual_alpha: f32) {
        if !any_previous && self.interpolated_slots.is_empty() {
            return;
        }
        let reader = world.get_resource::<PreviousPoseReader2D>().map(|r| *r);
        let pose_mutated = reader.is_some_and(|r| r.poll_changes(world, &mut self.previous_pose_watch));
        let alpha_changed = visual_alpha.to_bits() != self.last_visual_alpha.to_bits();

        self.interpolated_now_scratch.clear();
        if any_previous && let Some(reader) = reader {
            reader.for_each_interpolated_entity(world, |entity| {
                if let Some(slot) = self.entity_to_slot.get(&entity).copied() {
                    let idx = slot as usize;
                    if !self.slot_seen_interpolated[idx] {
                        self.slot_seen_interpolated[idx] = true;
                        self.interpolated_now_scratch.push(slot);
                    }
                    if pose_mutated || alpha_changed || self.slot_interpolated_pos[idx] == NOT_INTERPOLATED_POS {
                        self.queue_dirty_entity(entity);
                    }
                }
            });
        }

        for i in 0..self.interpolated_slots.len() {
            let idx = self.interpolated_slots[i] as usize;
            if !self.slot_seen_interpolated[idx]
                && let Some(entity) = self.slot_to_entity.get(idx).copied().flatten()
            {
                self.queue_dirty_entity(entity);
            }
        }

        for &slot in &self.interpolated_now_scratch {
            self.slot_seen_interpolated[slot as usize] = false;
        }
    }

    fn set_slot_interpolated(&mut self, slot: u32, interpolated: bool) {
        let idx = slot as usize;
        let pos = self.slot_interpolated_pos[idx];
        if interpolated {
            if pos == NOT_INTERPOLATED_POS {
                self.slot_interpolated_pos[idx] = self.interpolated_slots.len() as u32;
                self.interpolated_slots.push(slot);
            }
        } else if pos != NOT_INTERPOLATED_POS {
            self.slot_interpolated_pos[idx] = NOT_INTERPOLATED_POS;
            let removed_pos = pos as usize;
            self.interpolated_slots.swap_remove(removed_pos);
            if let Some(&moved_slot) = self.interpolated_slots.get(removed_pos) {
                self.slot_interpolated_pos[moved_slot as usize] = pos;
            }
        }
    }

    fn collect_stale_asset_entities(&mut self, world: &World) {
        let Some(events) = world.read_events::<AssetEvent>() else {
            return;
        };
        let mut stale = std::collections::HashSet::new();
        for event in events.iter() {
            if let AssetEvent::Reloaded { id } | AssetEvent::Unloaded { id } | AssetEvent::Removed { id } = event {
                stale.insert(*id);
            }
        }
        if stale.is_empty() {
            return;
        }
        for slot in 0..self.slot_to_entity.len() {
            let Some(entity) = self.slot_to_entity[slot] else {
                continue;
            };
            let matches_sprite = self.slot_effective_sprite[slot].is_some_and(|id| stale.contains(&id));
            let matches_atlas = self.slot_atlas_id[slot].is_some_and(|id| stale.contains(&id));
            if matches_sprite || matches_atlas {
                self.queue_dirty_entity(entity);
            }
        }
    }

    fn collect_effective_sprite_changes(&mut self, world: &World) {
        let renderer_id = ComponentTypeId::of::<SpriteRenderer>();
        let transform_id = ComponentTypeId::of::<WorldTransform2D>();
        let mut active_contributors = Vec::new();
        let mut seen_overridden = Vec::new();
        for table in world.archetypes().tables() {
            if !table.has_component(renderer_id) || !table.has_component(transform_id) {
                continue;
            }
            crate::effective_sprite::select_for_table(&self.contributors_scratch, table, &mut active_contributors);
            if active_contributors.is_empty() {
                continue;
            }
            for (_, entity) in table.rows() {
                let resolved = resolve_effective_sprite(&active_contributors, world, entity);
                if let Some(handle) = resolved {
                    seen_overridden.push(entity);
                    let id = handle.id();
                    let changed = self
                        .entity_to_slot
                        .get(&entity)
                        .is_none_or(|&slot| self.slot_effective_sprite[slot as usize] != Some(id));
                    if changed {
                        self.queue_dirty_entity(entity);
                    }
                } else if self.overridden_entities.contains(&entity) {
                    self.queue_dirty_entity(entity);
                }
            }
        }
        self.overridden_entities.clear();
        self.overridden_entities.extend(seen_overridden);
    }

    fn record_slot_stats(&mut self, idx: usize, new_visible: bool, new_mask: u32, new_atlas: Option<AssetId>) {
        if self.slot_was_visible[idx] {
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
        }
        if new_visible {
            self.live_count += 1;
            *self.layer_mask_counts.entry(new_mask).or_insert(0) += 1;
            if let Some(atlas_id) = new_atlas {
                *self.atlas_layer_counts.entry((atlas_id, new_mask)).or_insert(0) += 1;
            }
        }
        self.slot_was_visible[idx] = new_visible;
        self.slot_layer_mask[idx] = if new_visible { new_mask } else { 0 };
        self.slot_atlas_id[idx] = new_atlas;
    }

    fn free_raw_slot(&mut self, slot: u32) {
        let idx = slot as usize;
        self.set_slot_interpolated(slot, false);
        self.record_slot_stats(idx, false, 0, None);
        self.records[idx] = GpuSpriteRecord::default();
        self.slot_to_entity[idx] = None;
        self.slot_normal_asset[idx] = None;
        self.slot_effective_sprite[idx] = None;
        self.slot_was_drawable[idx] = false;
        self.slot_copy_coord[idx] = [0, 0];
        self.free_slots.push(slot);
        self.dirty_slots.push(slot);
    }

    fn free_entity_extra_slots(&mut self, entity: Entity) {
        if let Some(extra) = self.entity_extra_slots.remove(&entity) {
            for slot in extra {
                self.free_raw_slot(slot);
            }
        }
    }

    fn remove_entity(&mut self, entity: Entity) {
        self.pending_assets.remove(&entity);
        self.overridden_entities.remove(&entity);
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
        self.slot_was_visible.push(false);
        self.slot_was_drawable.push(false);
        self.slot_interpolated_pos.push(NOT_INTERPOLATED_POS);
        self.slot_seen_interpolated.push(false);
        self.slot_layer_mask.push(0);
        self.slot_copy_coord.push([0, 0]);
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

    #[allow(clippy::too_many_arguments)]
    fn write_copy_slot(
        &mut self,
        slot: u32,
        entity: Entity,
        coord: [i32; 2],
        copy_offset: Vec2,
        renderer: &SpriteRenderer,
        transform: &WorldTransform2D,
        layer_mask: u32,
        sort_mode: u32,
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
        let same_coord = self.slot_copy_coord[idx] == coord;

        let previous = if !wrapped_this_frame && same_coord && was_drawable && now_drawable {
            let old = self.records[idx];
            Some((old.prev_r0, old.prev_r1, old.prev_pivot_packed))
        } else {
            None
        };

        let new_record = build_gpu_sprite_record(
            entity,
            renderer,
            transform,
            copy_offset,
            layer_mask,
            sort_mode,
            sprite,
            atlas,
            atlas_idx,
            atlas_ready,
            normal_idx,
            previous,
        );

        let transform_changed = !wrapped_this_frame
            && same_coord
            && was_drawable
            && now_drawable
            && (new_record.r0 != self.records[idx].r0
                || new_record.r1 != self.records[idx].r1
                || new_record.pivot_packed != self.records[idx].pivot_packed);
        if transform_changed {
            self.prev_moved_slots.push(slot);
        }

        self.record_slot_stats(idx, now_visible, layer_mask, Some(atlas_id));
        self.records[idx] = new_record;
        self.slot_copy_coord[idx] = coord;
        self.slot_normal_asset[idx] = normal_asset;
        self.slot_effective_sprite[idx] = Some(effective_sprite_id);
        self.slot_was_drawable[idx] = now_drawable;
        self.dirty_slots.push(slot);
    }

    fn update_entity(
        &mut self,
        world: &World,
        entity: Entity,
        atlas_index: &mut SpriteAtlasIndex,
        normal_index: &mut SpriteNormalIndex,
        any_previous: bool,
        visual_alpha: f32,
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
        let wrapped_this_frame = world
            .get_component::<ParallaxPhase>(entity)
            .is_some_and(|phase| phase.wrapped_this_frame);
        let is_interpolated = any_previous && has_interpolated_pose_2d_in_ancestry(world, entity);
        let transform = if is_interpolated {
            visual_world_transform_2d(world, entity, &raw_transform, visual_alpha)
        } else {
            raw_transform
        };

        let effective_handle = resolve_effective_sprite(&self.contributors_scratch, world, entity)
            .unwrap_or_else(|| renderer.sprite.clone());
        let asset_server = world.get_resource::<AssetServer>();
        let Some(sprite) = resolve_sprite_asset(&effective_handle, asset_server.as_deref()) else {
            self.pending_assets.insert(entity);
            return;
        };
        let Some(atlas) = resolve_atlas_asset(&sprite.atlas, asset_server.as_deref()) else {
            self.pending_assets.insert(entity);
            return;
        };
        drop(asset_server);
        self.pending_assets.remove(&entity);

        let atlas_id = sprite.atlas.id();
        let atlas_textures = world.get_resource::<SpriteAtlasTextures>();
        let atlas_texture = atlas
            .gpu_texture
            .or_else(|| atlas_textures.as_ref().and_then(|cache| cache.get(atlas_id)));
        drop(atlas_textures);
        let atlas_idx = atlas_index.register(atlas_id, atlas_texture, atlas.alpha_mode, atlas.filter_mode);
        let atlas_ready = atlas_texture.is_some_and(|tex| tex != GpuTextureId::PLACEHOLDER);

        let normal_asset = sprite.normal_map.as_ref().map(|h| h.id());
        let normal_idx = match normal_asset {
            Some(normal_id) => world
                .get_resource::<SpriteNormalMapBindings>()
                .and_then(|bindings| bindings.get(normal_id))
                .map_or(SpriteNormalIndex::DEFAULT_SLOT, |tex| {
                    normal_index.register(normal_id, tex)
                }),
            None => SpriteNormalIndex::DEFAULT_SLOT,
        };

        let repeating_active = parallax_opt.is_some_and(|p| p.copies.period != Vec2::ZERO);
        if !repeating_active {
            self.free_entity_extra_slots(entity);
        }

        let parallax_val = parallax_opt.unwrap_or_default();
        let total_copies = parallax_val.copies.total_copies().max(1);
        let effective_sprite_id = effective_handle.id();

        let primary_slot = self.alloc_slot(entity);
        self.set_slot_interpolated(primary_slot, is_interpolated);

        if total_copies > 1 {
            let needed_extra = total_copies - 1;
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

        parallax_val.for_each_copy_with_coord(|copy_idx, coord, copy_offset| {
            let slot = if copy_idx == 0 {
                primary_slot
            } else {
                self.entity_extra_slots[&entity][copy_idx - 1]
            };
            self.write_copy_slot(
                slot,
                entity,
                coord,
                copy_offset,
                &renderer,
                &transform,
                layer_mask,
                sort_mode,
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
        });

        if repeating_active {
            let active_extra = total_copies.saturating_sub(1);
            let trailing_slots: Vec<u32> = self
                .entity_extra_slots
                .get(&entity)
                .map_or_else(Vec::new, |extra| extra[active_extra..].to_vec());
            for slot in trailing_slots {
                let idx = slot as usize;
                let was_live = self.slot_was_visible[idx]
                    || self.records[idx].layer_mask != 0
                    || (self.records[idx].sort_meta & super::FLAG_VISIBLE) != 0;
                if was_live {
                    self.record_slot_stats(idx, false, 0, None);
                    self.records[idx].layer_mask = 0;
                    self.records[idx].sort_meta &= !super::FLAG_VISIBLE;
                    self.slot_was_drawable[idx] = false;
                    self.dirty_slots.push(slot);
                }
            }
        }
    }

    fn refresh_atlas_metadata(&mut self, atlas_index: &SpriteAtlasIndex) {
        let entries = atlas_index.entries();
        for (slot, maybe_atlas_id) in self.slot_atlas_id.iter().enumerate() {
            let Some(atlas_id) = *maybe_atlas_id else {
                continue;
            };
            let Some(new_idx) = atlas_index.index_of(atlas_id) else {
                continue;
            };
            let Some(entry) = entries.get(new_idx as usize) else {
                continue;
            };
            let rec = &mut self.records[slot];
            let flip_x = (rec.flags_atlas & 1) != 0;
            let flip_y = (rec.flags_atlas & 2) != 0;
            let new_flags_atlas = pack_flags_atlas(flip_x, flip_y, new_idx);
            let ready = entry.texture != GpuTextureId::PLACEHOLDER;
            let alpha_straight = entry.alpha_mode == SpriteAlphaEncoding::Straight;
            let filter_linear = entry.filter_mode == FilterMode::Linear;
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
    }
}

fn normal_bindings_fingerprint(map: &HashMap<AssetId, GpuTextureId>) -> u64 {
    let mut fp = (map.len() as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    for (id, tex) in map {
        let (hi, lo) = id.value().as_u64_pair();
        let entry = hi ^ lo.rotate_left(17) ^ u64::from(tex.index()).rotate_left(33) ^ u64::from(tex.generation());
        fp ^= entry.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    }
    fp
}
