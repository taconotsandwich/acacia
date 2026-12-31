use std::collections::HashMap;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

use acacia_core::{AssetId, ComponentTypeId, Entity};
use acacia_ecs::engine::{PreviousPoseReader2D, has_any_previous_pose_2d, world_interpolation_alpha};
use acacia_ecs::transform2d::WorldTransform2D;
use acacia_ecs::world::{ComponentHook, World};
use acacia_ecs::{Active, Added, Changed, Deactivated, IncludeInactive, Parent, RenderLayers};
use acacia_gpu::{GpuDevice, GpuError, GpuTextureId};
use acacia_loader::{AssetEvent, AssetServer};
use acacia_rhi::{BufferDescriptor, BufferUsages};
use bytemuck::cast_slice;
use glam::Vec2;

use crate::atlas_index::{SpriteAtlasIndex, SpriteNormalIndex};
use crate::atlas_upload::SpriteAtlasTextures;
use crate::effective_sprite::{resolve_effective_sprite, snapshot_into};
use crate::frame_prep::SpriteNormalMapBindings;
use crate::parallax::ParallaxOffset;
use crate::renderer::SpriteRenderer;
use crate::sort::{IsometricProjection, IsometricSort, YSort};
use crate::sorting_group::{
    SortingGroup, SortingGroupIndex, root_sorting_group_for, snapshot_active_sorting_groups, world_has_sorting_groups,
};
use crate::sprite_mask::register_sprite_mask_atlases;

use super::groups::compute_group_assignments;
use super::{GpuSpriteRecord, NOT_INTERPOLATED_POS, SpriteGpuTable, coalesce_dirty_ranges, next_table_capacity};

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
        if advance_motion_history && !self.polygon_moved.is_empty() {
            for entity in self.polygon_moved.drain(..) {
                if let Some(copies) = self.polygon_records.get_mut(&entity) {
                    for rec in copies {
                        rec.previous = rec.instance;
                    }
                }
            }
        }
        if advance_motion_history && !self.material_moved.is_empty() {
            for entity in self.material_moved.drain(..) {
                if let Some(copies) = self.custom_material_records.get_mut(&entity) {
                    for rec in copies {
                        rec.previous = rec.instance;
                    }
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

        // 6b. Register atlases referenced by active SpriteMasks (zero-cost
        // when no SpriteMask archetype exists).
        register_sprite_mask_atlases(world, atlas_index);

        // 6c. SortingGroup resolution with zero-cost fast path when absent.
        self.sync_sorting_groups(world, any_previous, visual_alpha);

        // 7. Rebuild records for all dirty entities.
        let dirty_entities = std::mem::take(&mut self.dirty_entities);
        if !dirty_entities.is_empty() {
            let asset_server = world.get_resource::<AssetServer>();
            let atlas_textures = world.get_resource::<SpriteAtlasTextures>();
            let normal_bindings = world.get_resource::<SpriteNormalMapBindings>();
            let update_ctx = super::slots::EntityUpdateContext {
                asset_server: asset_server.as_deref(),
                atlas_textures: atlas_textures.as_deref(),
                normal_bindings: normal_bindings.as_deref(),
                any_previous,
                visual_alpha,
            };
            for entity in dirty_entities {
                self.update_entity(world, entity, &update_ctx, atlas_index, normal_index);
            }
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

    fn ensure_sorting_group_hooks(&mut self, world: &mut World) {
        if self.group_hooks_installed {
            return;
        }
        self.group_hooks_installed = true;
        let mark = |flag: &Arc<std::sync::atomic::AtomicBool>, label: &'static str| ComponentHook {
            label,
            callback: {
                let flag = Arc::clone(flag);
                Arc::new(move |_world, _entity| {
                    flag.store(true, Ordering::Release);
                })
            },
        };
        world.on_remove(
            ComponentTypeId::of::<SortingGroup>(),
            mark(&self.group_topology_removed, "sprite_table_remove_sorting_group"),
        );
        world.on_remove(
            ComponentTypeId::of::<Parent>(),
            mark(&self.group_topology_removed, "sprite_table_remove_parent"),
        );
    }

    fn sync_sorting_groups(&mut self, world: &mut World, any_previous: bool, visual_alpha: f32) {
        let has_groups = world_has_sorting_groups(world);
        if !has_groups && !self.had_sorting_groups {
            return;
        }
        if !has_groups {
            let previous: Vec<Entity> = self.group_assignments.keys().copied().collect();
            self.group_assignments.clear();
            self.group_ranks.clear();
            self.last_group_snapshot.clear();
            self.sorting_group_index = SortingGroupIndex::default();
            self.had_sorting_groups = false;
            for entity in previous {
                self.queue_dirty_entity(entity);
            }
            return;
        }

        self.ensure_sorting_group_hooks(world);
        let topology_removed = self.group_topology_removed.swap(false, Ordering::AcqRel);
        let mut parent_changed = false;
        world.query_each_tracked::<Entity, Active, Added<Parent>>(&mut self.added_parent, |_| parent_changed = true);
        world.query_each_tracked::<Entity, Active, Changed<Parent>>(&mut self.changed_parent, |_| {
            parent_changed = true;
        });

        let snapshot = snapshot_active_sorting_groups(world, any_previous, visual_alpha);
        let iso_axis = world
            .get_resource::<IsometricProjection>()
            .map(|proj| proj.axis)
            .unwrap_or(Vec2::ONE);
        let iso_axis_bits = [iso_axis.x.to_bits(), iso_axis.y.to_bits()];

        let any_dirty_in_group = self.dirty_entities.iter().any(|&entity| {
            self.group_assignments.contains_key(&entity) || root_sorting_group_for(world, entity).is_some()
        });

        let needs_rebuild = !self.had_sorting_groups
            || topology_removed
            || parent_changed
            || snapshot != self.last_group_snapshot
            || iso_axis_bits != self.last_group_iso_axis
            || any_dirty_in_group;
        if !needs_rebuild {
            return;
        }

        let new_index = SortingGroupIndex::build(world, any_previous, visual_alpha);
        let (new_assignments, new_ranks) = compute_group_assignments(world, &new_index, any_previous, visual_alpha);

        let mut changed_members = Vec::new();
        for (&entity, old) in &self.group_assignments {
            match new_assignments.get(&entity) {
                Some(new) if old.bits_eq(new) => {}
                _ => changed_members.push(entity),
            }
        }
        for &entity in new_assignments.keys() {
            if !self.group_assignments.contains_key(&entity) {
                changed_members.push(entity);
            }
        }
        self.sorting_group_index = new_index;
        self.group_assignments = new_assignments;
        self.group_ranks = new_ranks;
        self.last_group_snapshot = snapshot;
        self.last_group_iso_axis = iso_axis_bits;
        self.had_sorting_groups = true;
        for entity in changed_members {
            self.queue_dirty_entity(entity);
        }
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

    pub(super) fn set_slot_interpolated(&mut self, slot: u32, interpolated: bool) {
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
