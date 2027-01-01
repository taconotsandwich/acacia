//! [`SortingGroup`] rank computation and change tracking for [`SpriteGpuTable`].

use acacia_core::engine::ToGlam;
use std::collections::HashMap;

use acacia_core::Entity;
use acacia_ecs::engine::{has_any_previous_pose_2d, visual_world_transform_2d, world_interpolation_alpha};
use acacia_ecs::transform2d::WorldTransform2D;
use acacia_ecs::{Active, World};
use glam::Vec2;

use crate::parallax::ParallaxOffset;
use crate::render_feature::RenderDraw2D;
use crate::renderer::{SpriteDrawMode, SpriteRenderer};
use crate::sort::IsometricProjection;
use crate::sorting_group::{
    IntraLevelKey, SortingGroup, SortingGroupIndex, active_sorting_group_chain, contributed_level, intra_group_key,
    sprite_level,
};
use crate::sprite_patches::MAX_TILED_SPRITE_QUADS;

use super::SpriteGpuTable;

/// Resolved outermost [`SortingGroup`] parameters and contiguous intra-group
/// painter rank range assigned to one sprite entity.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct GroupedSlotAssignment {
    pub root_group: SortingGroup,
    pub root_sort_mode: u32,
    pub root_sort_pos: Vec2,
    pub group_rank: u32,
    /// First intra-group painter rank (`>= 1`) assigned to this entity; multi-
    /// copy or multi-patch sprites occupy `base_intra_rank + slot_cursor`.
    pub base_intra_rank: u32,
}

impl GroupedSlotAssignment {
    #[inline]
    pub(crate) fn bits_eq(&self, other: &Self) -> bool {
        self.root_group == other.root_group
            && self.root_sort_mode == other.root_sort_mode
            && self.root_sort_pos.x.to_bits() == other.root_sort_pos.x.to_bits()
            && self.root_sort_pos.y.to_bits() == other.root_sort_pos.y.to_bits()
            && self.group_rank == other.group_rank
            && self.base_intra_rank == other.base_intra_rank
    }
}

/// The painter ranks one root [`SortingGroup`] gives its sprites.
#[derive(Debug, Default)]
pub(crate) struct GroupRanks {
    /// Each sprite's intra-group key and first rank, in painter order.
    starts: Vec<(Vec<IntraLevelKey>, u32)>,
    /// The rank after the last sprite's.
    end: u32,
}

impl GroupRanks {
    /// The rank a contributed draw takes to paint after every sprite whose key
    /// is less than `levels` and before the others.
    fn rank_of(&self, levels: &[IntraLevelKey]) -> u32 {
        let next = self.starts.partition_point(|(key, _)| key.as_slice() < levels);
        self.starts.get(next).map_or(self.end, |&(_, rank)| rank)
    }
}

/// Where a contributed draw sorts inside its root [`SortingGroup`].
pub(crate) struct GroupedDrawPlace {
    pub boundary_key: [u32; 4],
    /// Orders the contributed draws that share `boundary_key`.
    pub levels: Vec<IntraLevelKey>,
}

/// Places contributed draws among the sprites of their [`SortingGroup`]s.
pub(crate) struct GroupedDrawPlacer<'a> {
    world: &'a World,
    table: &'a SpriteGpuTable,
    iso_axis: Vec2,
    visual_alpha: Option<f32>,
}

impl<'a> GroupedDrawPlacer<'a> {
    /// `None` when `table` holds no active group.
    pub(crate) fn new(world: &'a World, table: &'a SpriteGpuTable) -> Option<Self> {
        table.sorting_group_index()?;
        Some(Self {
            world,
            table,
            iso_axis: world
                .get_resource::<IsometricProjection>()
                .map(|proj| proj.axis)
                .unwrap_or(Vec2::ONE),
            visual_alpha: has_any_previous_pose_2d(world).then(|| world_interpolation_alpha(world)),
        })
    }

    /// The place of `draw`, or `None` when its entity is in no active group.
    pub(crate) fn place(&self, draw: &RenderDraw2D) -> Option<GroupedDrawPlace> {
        let entity = draw.entity?;
        let chain = active_sorting_group_chain(self.world, entity);
        let &(root_entity, _) = chain.first()?;
        let root = self.table.sorting_group_index()?.get_root(root_entity)?;
        let own = contributed_level(entity, draw.sort_key);
        let levels = intra_group_key(self.world, &chain, own, self.iso_axis, self.visual_alpha);
        // Rank 0 is a mask Increment's, so a group without sprites starts at 1.
        let rank = self
            .table
            .group_ranks
            .get(&root_entity)
            .map_or(1, |ranks| ranks.rank_of(&levels));
        Some(GroupedDrawPlace {
            boundary_key: root.boundary_words(self.iso_axis, rank),
            levels,
        })
    }
}

/// Compute [`GroupedSlotAssignment`]s for every active sprite entity inside an
/// active [`SortingGroup`] using `group_index`, and the [`GroupRanks`] of each
/// root group that holds sprites.
pub(crate) fn compute_group_assignments(
    world: &World,
    group_index: &SortingGroupIndex,
    any_previous: bool,
    visual_alpha: f32,
) -> (HashMap<Entity, GroupedSlotAssignment>, HashMap<Entity, GroupRanks>) {
    if group_index.is_empty() {
        return (HashMap::new(), HashMap::new());
    }
    let iso_axis = world
        .get_resource::<IsometricProjection>()
        .map(|proj| proj.axis)
        .unwrap_or(Vec2::ONE);

    // Group active sprites by their outermost SortingGroup root entity.
    type GroupMember = (Vec<IntraLevelKey>, Entity, u32);
    let mut by_root: HashMap<Entity, Vec<GroupMember>> = HashMap::new();

    world.query_each::<(Entity, &SpriteRenderer, &WorldTransform2D, Option<&ParallaxOffset>), Active, ()>(
        |(entity, renderer, transform, parallax)| {
            let chain = active_sorting_group_chain(world, entity);
            let Some(&(root_entity, _)) = chain.first() else {
                return;
            };
            if group_index.get_root(root_entity).is_none() {
                return;
            }
            let pos = if any_previous {
                visual_world_transform_2d(world, entity, transform, visual_alpha).position()
            } else {
                transform.position()
            };
            let key = intra_group_key(
                world,
                &chain,
                sprite_level(world, entity, renderer, pos.to_glam(), iso_axis),
                iso_axis,
                any_previous.then_some(visual_alpha),
            );
            let copies = parallax.map_or(1, |p| p.copies.total_copies().max(1));
            let per_copy = match renderer.draw_mode() {
                SpriteDrawMode::Simple => 1,
                SpriteDrawMode::Sliced => 9,
                SpriteDrawMode::Tiled => MAX_TILED_SPRITE_QUADS,
            };
            let span = (copies.saturating_mul(per_copy)).min(u32::MAX as usize) as u32;
            by_root.entry(root_entity).or_default().push((key, entity, span.max(1)));
        },
    );

    let mut assignments = HashMap::new();
    let mut ranks = HashMap::new();
    for (root_entity, mut members) in by_root {
        let Some(root) = group_index.get_root(root_entity) else {
            continue;
        };
        members.sort_unstable_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
        // Rank 0 is reserved for a group-scoped SpriteMask Increment and
        // u32::MAX for its Decrement, so sprite ranks start at 1.
        let mut cursor = 1u32;
        let mut starts = Vec::with_capacity(members.len());
        for (key, entity, span) in members {
            starts.push((key, cursor));
            assignments.insert(
                entity,
                GroupedSlotAssignment {
                    root_group: root.group,
                    root_sort_mode: root.sort_mode,
                    root_sort_pos: root.sort_pos,
                    group_rank: root.group_rank,
                    base_intra_rank: cursor,
                },
            );
            cursor = cursor.saturating_add(span).min(u32::MAX - 1);
        }
        ranks.insert(root_entity, GroupRanks { starts, end: cursor });
    }
    (assignments, ranks)
}
