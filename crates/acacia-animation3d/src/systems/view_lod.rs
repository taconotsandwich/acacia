use acacia_core::engine::EntityBits;
use std::collections::HashMap;

use acacia_core::Entity;
use acacia_ecs::Active;
use acacia_ecs::system::param::{Query, Res, ResMut};
use acacia_render3d::{LodIndex, VisibilityBitset3D};

use crate::components::Animator3D;
use acacia_animation_core::AnimationLodMode;

use super::evaluation::AnimationControllerOutputCache;

/// The lowest render LOD each animation controller's visible meshes drew at.
#[derive(Default)]
pub struct AnimationViewLodVotes {
    levels: HashMap<Entity, u8>,
}

impl acacia_core::Resource for AnimationViewLodVotes {}

/// Sets each [`AnimationLodMode::View`] animator's bone LOD level to the lowest
/// [`LodIndex`] among the visible entities it owns: the entities whose nearest
/// animation controller, the entity itself included, is that animator.
///
/// Runs once per frame before either simulation clock evaluates. The render
/// LOD and the hierarchy it reads were written by the previous frame's
/// render, so the level lags the view by one frame. An animator none of whose
/// entities is visible keeps its level, so shadows it still casts keep their
/// bones.
pub fn select_animation_view_lod(
    voters: Query<(Entity, &LodIndex), Active>,
    mut animators: Query<(Entity, &mut Animator3D), Active>,
    controllers: Res<AnimationControllerOutputCache>,
    visibility: Option<Res<VisibilityBitset3D>>,
    mut votes: ResMut<AnimationViewLodVotes>,
) {
    votes.levels.clear();
    for (entity, lod) in voters.iter() {
        if visibility
            .as_deref()
            .is_some_and(|visibility| !visibility.test(entity.index()))
        {
            continue;
        }
        let Some(controller) = owning_animation_controller(entity, &controllers) else {
            continue;
        };
        votes
            .levels
            .entry(controller)
            .and_modify(|level| *level = (*level).min(lod.0))
            .or_insert(lod.0);
    }
    if votes.levels.is_empty() {
        return;
    }
    for (entity, mut animator) in animators.iter_mut() {
        if animator.lod_mode != AnimationLodMode::View {
            continue;
        }
        if let Some(&level) = votes.levels.get(&entity)
            && animator.lod_level != level
        {
            animator.lod_level = level;
        }
    }
}

/// The nearest animation controller at or above `entity`.
fn owning_animation_controller(entity: Entity, cache: &AnimationControllerOutputCache) -> Option<Entity> {
    let mut current = entity;
    for _ in 0..=cache.parents.len() {
        if cache.controller_boundaries.contains(&current) {
            return Some(current);
        }
        current = *cache.parents.get(&current)?;
    }
    None
}
