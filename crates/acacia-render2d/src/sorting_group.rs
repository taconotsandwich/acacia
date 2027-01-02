//! Hierarchical 2D painter sorting groups ([`SortingGroup`]) and their
//! resolution into GPU and CPU painter-order keys.

use acacia_core::engine::EntityBits;
use acacia_core::engine::ToGlam;
use std::collections::HashMap;

use acacia_app::{SortLayer, SortOrder};
use acacia_core::{ComponentTypeId, Entity};
use acacia_ecs::engine::visual_world_transform_2d;
use acacia_ecs::transform2d::WorldTransform2D;
use acacia_ecs::{Active, Component, Parent, World};
use acacia_render::sort_key::{bias_order, decode_layer, decode_order};
use glam::Vec2;

use crate::gpu_table::{SORT_MODE_ISO, SORT_MODE_YSORT, sort_mode_for};
use crate::render_feature::RenderDrawRegistry2D;
use crate::renderer::SpriteRenderer;
use crate::sort::{IsometricProjection, IsometricSort, YSort, sort_depth};

/// Upper bound on ancestor walks when resolving [`SortingGroup`] chains so
/// malformed cyclic `Parent` graphs cannot loop forever.
pub(crate) const MAX_SORTING_GROUP_DEPTH: usize = 64;

/// Reserved `w1[7:0]` byte for sprites belonging to a [`SortingGroup`].
///
/// Bit 7 (`translucent = 1`) and bits 6..0 (`0x7E`, below `WorldUI`/`WorldText`
/// `0x7F` and far above real atlas indices) keep grouped sprites atomic
/// against ungrouped sprites and contributors at the same `(layer, order, depth)`
/// while still sorting strictly before `WorldUI`/`WorldText`.
pub(crate) const SORTING_GROUP_W1_TAG: u32 = 0xFE;

/// Groups descendant sprites, skeletons, tilemaps and 2D terrains so they sort
/// atomically against the rest of the 2D scene at this group's `(sort_layer,
/// sort_order, sort_depth)`, while sorting their own children recursively in
/// true painter order across atlases.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize, Component)]
#[component(enableable)]
pub struct SortingGroup {
    pub(crate) sort_layer: SortLayer,
    pub(crate) sort_order: SortOrder,
}

impl Default for SortingGroup {
    fn default() -> Self {
        Self::new()
    }
}

impl SortingGroup {
    /// Create a sorting group on sort layer 0 and sort order 0.
    #[inline]
    pub const fn new() -> Self {
        Self {
            sort_layer: SortLayer::new(0),
            sort_order: SortOrder::new(0),
        }
    }

    #[inline]
    pub const fn sort_layer(&self) -> SortLayer {
        self.sort_layer
    }

    pub fn set_sort_layer(&mut self, layer: SortLayer) {
        self.sort_layer = layer;
    }

    #[inline]
    pub const fn with_sort_layer(mut self, layer: SortLayer) -> Self {
        self.sort_layer = layer;
        self
    }

    #[inline]
    pub const fn sort_order(&self) -> SortOrder {
        self.sort_order
    }

    pub fn set_sort_order(&mut self, order: SortOrder) {
        self.sort_order = order;
    }

    #[inline]
    pub const fn with_sort_order(mut self, order: SortOrder) -> Self {
        self.sort_order = order;
        self
    }
}

/// Fast O(archetypes) check: true iff at least one entity in `world` holds a
/// [`SortingGroup`] component (enabled or disabled). When false, hot sprite
/// sync and collection paths skip all `Parent` walks and group map work.
#[inline]
pub(crate) fn world_has_sorting_groups(world: &World) -> bool {
    let tid = ComponentTypeId::of::<SortingGroup>();
    world
        .archetypes()
        .tables()
        .any(|table| table.has_component(tid) && !table.is_empty())
}

/// Walk `entity` and its `Parent` ancestors (bounded by
/// [`MAX_SORTING_GROUP_DEPTH`]) and return all active [`SortingGroup`]s ordered
/// outermost-first (`[G_0, G_1, ..., G_k]`).
pub(crate) fn active_sorting_group_chain(world: &World, entity: Entity) -> Vec<(Entity, SortingGroup)> {
    let mut chain = Vec::new();
    let mut current = Some(entity);
    let mut steps = 0usize;
    while let Some(cur) = current {
        if steps >= MAX_SORTING_GROUP_DEPTH {
            break;
        }
        steps += 1;
        if let Some(row) = world.query_one::<&SortingGroup, Active, ()>(cur) {
            chain.push((cur, *row.get()));
        }
        current = world.get_component::<Parent>(cur).map(|parent| parent.0);
    }
    chain.reverse();
    chain
}

/// Return the outermost active [`SortingGroup`] enclosing `entity` (including
/// `entity` itself), or `None` if no active group is in its ancestry.
pub(crate) fn root_sorting_group_for(world: &World, entity: Entity) -> Option<(Entity, SortingGroup)> {
    let mut outermost = None;
    let mut current = Some(entity);
    let mut steps = 0usize;
    while let Some(cur) = current {
        if steps >= MAX_SORTING_GROUP_DEPTH {
            break;
        }
        steps += 1;
        if let Some(row) = world.query_one::<&SortingGroup, Active, ()>(cur) {
            outermost = Some((cur, *row.get()));
        }
        current = world.get_component::<Parent>(cur).map(|parent| parent.0);
    }
    outermost
}

/// Map a sort depth float to unsigned-ordered bits matching
/// `acacia_render::sort_key::depth_bits` and `sprite_cull.wgsl::sort_key_f32`.
#[inline]
pub(crate) fn sort_depth_bits(depth: f32) -> u32 {
    const SIGN_BIT: u32 = 0x8000_0000;
    let depth = if depth.is_nan() { 0.0 } else { depth + 0.0 };
    let bits = depth.to_bits();
    if (bits & SIGN_BIT) != 0 { !bits } else { bits | SIGN_BIT }
}

/// One level of recursive intra-group painter order:
/// `(sort_layer, biased_sort_order, depth_bits, entity_gen, entity_index)`.
pub(crate) type IntraLevelKey = (u8, u16, u32, u32, u32);

/// Active outermost [`SortingGroup`] metadata resolved for one frame or collect
/// pass.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ResolvedGroupRoot {
    pub entity: Entity,
    pub group: SortingGroup,
    pub sort_mode: u32,
    pub sort_pos: Vec2,
    /// Dense 1-based rank ordered by `(entity.generation(), entity.index())`.
    pub group_rank: u32,
}

impl ResolvedGroupRoot {
    /// Compute the 4-word GPU/CPU sort key `[w0, w1, group_rank, intra_rank]`
    /// for a draw inside this root group given the active isometric axis.
    #[inline]
    pub(crate) fn boundary_words(&self, iso_axis: Vec2, intra_rank: u32) -> [u32; 4] {
        let depth = match self.sort_mode {
            SORT_MODE_YSORT => -self.sort_pos.y,
            SORT_MODE_ISO => -(self.sort_pos.x * iso_axis.x + self.sort_pos.y * iso_axis.y),
            _ => 0.0,
        };
        let depth_bits = sort_depth_bits(depth);
        let layer = u32::from(self.group.sort_layer.index());
        let order_biased = u32::from(bias_order(self.group.sort_order));
        let w0 = (layer << 24) | (order_biased << 8) | (depth_bits >> 24);
        let w1 = ((depth_bits & 0x00FF_FFFF) << 8) | SORTING_GROUP_W1_TAG;
        [w0, w1, self.group_rank, intra_rank]
    }
}

/// Snapshot of active [`SortingGroup`] entities in `world` used to detect
/// group changes without scanning every sprite entity on static frames.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SortingGroupSnapshotEntry {
    pub entity: Entity,
    pub sort_layer: u8,
    pub sort_order: i16,
    pub sort_mode: u32,
    pub pos_bits: [u32; 2],
    pub parent: Option<Entity>,
}

/// Collect a sorted snapshot of every active [`SortingGroup`] in `world`.
pub(crate) fn snapshot_active_sorting_groups(
    world: &World,
    any_previous: bool,
    visual_alpha: f32,
) -> Vec<SortingGroupSnapshotEntry> {
    let mut entries = Vec::new();
    world.query_each::<(
        Entity,
        &SortingGroup,
        Option<&WorldTransform2D>,
        Option<&YSort>,
        Option<&IsometricSort>,
        Option<&Parent>,
    ), Active, ()>(|(entity, group, transform, ysort, iso, parent)| {
        let pos = transform.map_or(Vec2::ZERO, |tx| {
            if any_previous {
                visual_world_transform_2d(world, entity, tx, visual_alpha)
                    .position()
                    .to_glam()
            } else {
                tx.position().to_glam()
            }
        });
        entries.push(SortingGroupSnapshotEntry {
            entity,
            sort_layer: group.sort_layer.index(),
            sort_order: group.sort_order.value(),
            sort_mode: sort_mode_for(ysort.is_some(), iso.is_some()),
            pos_bits: [pos.x.to_bits(), pos.y.to_bits()],
            parent: parent.map(|p| p.0),
        });
    });
    entries.sort_unstable_by_key(|e| (e.entity.generation(), e.entity.index()));
    entries
}

/// Per-frame index of active outermost [`SortingGroup`] roots and their dense
/// `group_rank`s.
#[derive(Default, Debug)]
pub(crate) struct SortingGroupIndex {
    roots: HashMap<Entity, ResolvedGroupRoot>,
}

impl SortingGroupIndex {
    /// Build an index of all active outermost [`SortingGroup`] roots in `world`.
    pub(crate) fn build(world: &World, any_previous: bool, visual_alpha: f32) -> Self {
        if !world_has_sorting_groups(world) {
            return Self::default();
        }
        let mut active_groups: HashMap<Entity, (SortingGroup, u32, Vec2)> = HashMap::new();
        world.query_each::<(
            Entity,
            &SortingGroup,
            Option<&WorldTransform2D>,
            Option<&YSort>,
            Option<&IsometricSort>,
        ), Active, ()>(|(entity, group, transform, ysort, iso)| {
            let pos = transform.map_or(Vec2::ZERO, |tx| {
                if any_previous {
                    visual_world_transform_2d(world, entity, tx, visual_alpha)
                        .position()
                        .to_glam()
                } else {
                    tx.position().to_glam()
                }
            });
            active_groups.insert(entity, (*group, sort_mode_for(ysort.is_some(), iso.is_some()), pos));
        });
        if active_groups.is_empty() {
            return Self::default();
        }

        // An active SortingGroup is an outermost root iff no ancestor up the
        // Parent chain is also an active SortingGroup.
        let mut root_entities: Vec<Entity> = active_groups
            .keys()
            .copied()
            .filter(|&entity| {
                let mut cur = world.get_component::<Parent>(entity).map(|p| p.0);
                let mut steps = 0usize;
                while let Some(ancestor) = cur {
                    if steps >= MAX_SORTING_GROUP_DEPTH {
                        break;
                    }
                    steps += 1;
                    if active_groups.contains_key(&ancestor) {
                        return false;
                    }
                    cur = world.get_component::<Parent>(ancestor).map(|p| p.0);
                }
                true
            })
            .collect();
        root_entities.sort_unstable_by_key(|e| (e.generation(), e.index()));

        let mut roots = HashMap::with_capacity(root_entities.len());
        for (idx, entity) in root_entities.into_iter().enumerate() {
            let (group, sort_mode, sort_pos) = active_groups[&entity];
            roots.insert(
                entity,
                ResolvedGroupRoot {
                    entity,
                    group,
                    sort_mode,
                    sort_pos,
                    group_rank: (idx as u32) + 1,
                },
            );
        }
        Self { roots }
    }

    #[inline]
    pub(crate) fn is_empty(&self) -> bool {
        self.roots.is_empty()
    }

    #[inline]
    pub(crate) fn get_root(&self, root_entity: Entity) -> Option<&ResolvedGroupRoot> {
        self.roots.get(&root_entity)
    }

    /// Resolve the outermost active [`SortingGroup`] root enclosing `entity`
    /// (including `entity` itself).
    pub(crate) fn root_for(&self, world: &World, entity: Entity) -> Option<&ResolvedGroupRoot> {
        if self.roots.is_empty() {
            return None;
        }
        let (root_entity, _) = root_sorting_group_for(world, entity)?;
        self.roots.get(&root_entity)
    }
}

/// The painter-order level of a sprite inside the innermost group around it.
pub(crate) fn sprite_level(
    world: &World,
    entity: Entity,
    renderer: &SpriteRenderer,
    position: Vec2,
    iso_axis: Vec2,
) -> IntraLevelKey {
    (
        renderer.sort_layer.index(),
        bias_order(renderer.sort_order),
        sort_depth_bits(group_sort_depth(world, entity, position, iso_axis)),
        entity.generation(),
        entity.index(),
    )
}

/// The painter-order level, inside the innermost group around it, of a
/// contributed draw of `entity` that sorts by `sort_key` outside a group.
pub(crate) fn contributed_level(entity: Entity, sort_key: u128) -> IntraLevelKey {
    (
        decode_layer(sort_key).index(),
        bias_order(decode_order(sort_key)),
        (sort_key >> 40) as u32,
        entity.generation(),
        entity.index(),
    )
}

/// Build the recursive intra-group painter-order key of a draw whose own level
/// is `own`, inside the outermost [`SortingGroup`] `chain[0]`.
pub(crate) fn intra_group_key(
    world: &World,
    chain: &[(Entity, SortingGroup)],
    own: IntraLevelKey,
    iso_axis: Vec2,
    visual_alpha: Option<f32>,
) -> Vec<IntraLevelKey> {
    let mut levels = Vec::with_capacity(chain.len());
    for &(group_entity, group) in chain.iter().skip(1) {
        let pos = world
            .get_component::<WorldTransform2D>(group_entity)
            .map_or(Vec2::ZERO, |tx| {
                if let Some(alpha) = visual_alpha {
                    visual_world_transform_2d(world, group_entity, &tx, alpha)
                        .position()
                        .to_glam()
                } else {
                    tx.position().to_glam()
                }
            });
        let depth = group_sort_depth(world, group_entity, pos, iso_axis);
        levels.push((
            group.sort_layer.index(),
            bias_order(group.sort_order),
            sort_depth_bits(depth),
            group_entity.generation(),
            group_entity.index(),
        ));
    }
    levels.push(own);
    levels
}

#[inline]
pub(crate) fn group_sort_depth(world: &World, entity: Entity, position: Vec2, iso_axis: Vec2) -> f32 {
    let ysort = world.get_component::<YSort>(entity).is_some();
    let iso = world.get_component::<IsometricSort>(entity).is_some();
    if ysort {
        if iso {
            tracing::error!("entity has both YSort and IsometricSort; preferring YSort");
        }
        return -position.y;
    }
    if iso {
        return -(position.x * iso_axis.x + position.y * iso_axis.y);
    }
    0.0
}

/// The sort layer 2D lights see `entity` on: the layer of the outermost active
/// [`SortingGroup`] around it, or `sort_layer`, its own, outside a group.
pub fn effective_sort_layer(world: &World, entity: Entity, sort_layer: SortLayer) -> SortLayer {
    if !world_has_sorting_groups(world) {
        return sort_layer;
    }
    root_sorting_group_for(world, entity).map_or(sort_layer, |(_, group)| group.sort_layer)
}

/// The key picking orders a contributed draw of `entity` by: `sort_key`, the
/// key it draws with outside a group, or its place in the [`SortingGroup`]
/// around it, which compares with [`crate::sort::sprite_sort_key`].
pub fn contributed_sort_key(world: &World, entity: Entity, sort_key: u128) -> u128 {
    if !world_has_sorting_groups(world) {
        return sort_key;
    }
    grouped_sort_key(world, entity, contributed_level(entity, sort_key)).unwrap_or(sort_key)
}

/// The key picking orders a sprite of an active [`SortingGroup`] by, or `None`
/// outside a group.
pub(crate) fn grouped_sprite_sort_key(
    world: &World,
    entity: Entity,
    renderer: &SpriteRenderer,
    position: Vec2,
) -> Option<u128> {
    if !world_has_sorting_groups(world) {
        return None;
    }
    let iso_axis = world
        .get_resource::<IsometricProjection>()
        .map(|proj| proj.axis)
        .unwrap_or(Vec2::ONE);
    grouped_sort_key(world, entity, sprite_level(world, entity, renderer, position, iso_axis))
}

/// Compute the `u128` sort key of a draw of `entity` whose own level is `own`
/// inside an active [`SortingGroup`], preserving group atomicity, root group
/// tie-breaking, and recursive intra-group painter order for CPU inspection
/// and editor World View picking. Its rank counts the group's sprites and
/// contributed draws painted before it.
fn grouped_sort_key(world: &World, entity: Entity, own: IntraLevelKey) -> Option<u128> {
    let chain = active_sorting_group_chain(world, entity);
    let &(root_entity, root_group) = chain.first()?;
    let iso_axis = world
        .get_resource::<IsometricProjection>()
        .map(|proj| proj.axis)
        .unwrap_or(Vec2::ONE);
    let root_pos = world
        .get_component::<WorldTransform2D>(root_entity)
        .map_or(Vec2::ZERO, |tx| tx.position().to_glam());
    let root_depth_bits = sort_depth_bits(sort_depth(world, root_entity, root_pos));
    let target_outer = (
        root_group.sort_layer.index(),
        bias_order(root_group.sort_order),
        root_depth_bits,
    );

    // Count active root groups tying with `root_entity` that sort strictly before it.
    let index = SortingGroupIndex::build(world, false, 1.0);
    let mut tied_group_slot = 0u32;
    let target_tie = (root_entity.generation(), root_entity.index());
    for root in index.roots.values() {
        let other_depth_bits = sort_depth_bits(sort_depth(world, root.entity, root.sort_pos));
        let other_outer = (
            root.group.sort_layer.index(),
            bias_order(root.group.sort_order),
            other_depth_bits,
        );
        if other_outer == target_outer && (root.entity.generation(), root.entity.index()) < target_tie {
            tied_group_slot = tied_group_slot.saturating_add(1);
        }
    }

    let target_intra = intra_group_key(world, &chain, own, iso_axis, None);
    let mut intra_rank = 0u32;
    world.query_each::<(Entity, &SpriteRenderer, &WorldTransform2D), Active, ()>(|(other, other_r, other_tx)| {
        if other == entity {
            return;
        }
        let other_chain = active_sorting_group_chain(world, other);
        if other_chain.first().map(|&(e, _)| e) != Some(root_entity) {
            return;
        }
        let other_own = sprite_level(world, other, other_r, other_tx.position().to_glam(), iso_axis);
        if intra_group_key(world, &other_chain, other_own, iso_axis, None) < target_intra {
            intra_rank = intra_rank.saturating_add(1);
        }
    });
    if let Some(registry) = world.get_resource::<RenderDrawRegistry2D>() {
        let mut contributed = Vec::new();
        for contributor in registry.iter() {
            contributor.collect(world, &mut contributed);
        }
        for draw in &contributed {
            let Some(other) = draw.entity else {
                continue;
            };
            let other_chain = active_sorting_group_chain(world, other);
            if other_chain.first().map(|&(e, _)| e) != Some(root_entity) {
                continue;
            }
            let other_own = contributed_level(other, draw.sort_key);
            if intra_group_key(world, &other_chain, other_own, iso_axis, None) < target_intra {
                intra_rank = intra_rank.saturating_add(1);
            }
        }
    }

    let layer_bits = (u128::from(root_group.sort_layer.index())) << 88;
    let order_bits = (u128::from(bias_order(root_group.sort_order))) << 72;
    let depth_field = (u128::from(root_depth_bits)) << 40;
    let tag_bits = (u128::from(SORTING_GROUP_W1_TAG)) << 32;
    let packed_ranks = (u128::from(tied_group_slot.min(0xFFF)) << 20) | u128::from(intra_rank.min(0xF_FFFF));
    Some(layer_bits | order_bits | depth_field | tag_bits | packed_ranks)
}

#[cfg(test)]
#[path = "tests/sorting_group/mod.rs"]
mod tests;
