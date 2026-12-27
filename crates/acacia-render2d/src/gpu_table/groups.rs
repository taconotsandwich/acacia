//! [`SortingGroup`] rank computation and change tracking for [`SpriteGpuTable`].

use std::collections::HashMap;

use acacia_core::Entity;
use acacia_ecs::engine::visual_world_transform_2d;
use acacia_ecs::transform2d::WorldTransform2D;
use acacia_ecs::{Active, World};
use glam::Vec2;

use crate::parallax::ParallaxOffset;
use crate::renderer::{SpriteDrawMode, SpriteRenderer};
use crate::sort::IsometricProjection;
use crate::sorting_group::{
    IntraLevelKey, SortingGroup, SortingGroupIndex, active_sorting_group_chain, intra_group_key,
};
use crate::sprite_patches::MAX_TILED_SPRITE_QUADS;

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

/// Compute [`GroupedSlotAssignment`]s for every active sprite entity inside an
/// active [`SortingGroup`] using `group_index`.
pub(crate) fn compute_group_assignments(
    world: &World,
    group_index: &SortingGroupIndex,
    any_previous: bool,
    visual_alpha: f32,
) -> HashMap<Entity, GroupedSlotAssignment> {
    if group_index.is_empty() {
        return HashMap::new();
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
                entity,
                renderer,
                pos,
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
    for (root_entity, mut members) in by_root {
        let Some(root) = group_index.get_root(root_entity) else {
            continue;
        };
        members.sort_unstable_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
        // Rank 0 is reserved for a group-scoped SpriteMask Increment and
        // u32::MAX for its Decrement, so sprite ranks start at 1.
        let mut cursor = 1u32;
        for (_, entity, span) in members {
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
    }
    assignments
}
