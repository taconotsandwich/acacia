use acacia_animation2d::SpriteAnimator;

use super::Animation2dCommand;

fn with_animator(world: &mut acacia_ecs::World, entity: acacia_core::Entity, f: impl FnOnce(&mut SpriteAnimator)) {
    if world.is_alive(entity)
        && let Some(mut animator) = world.get_component_mut::<SpriteAnimator>(entity)
    {
        f(&mut animator);
    }
}

pub(super) fn apply(world: &mut acacia_ecs::World, cmd: Animation2dCommand) {
    match cmd {
        Animation2dCommand::PlayOwned {
            entity,
            handle,
            animation,
            options,
        } => {
            if world.is_alive(entity) {
                crate::write_play_owned(world, entity, handle, animation, options);
            }
        }
        Animation2dCommand::StopPlayback { entity, handle } => {
            with_animator(world, entity, |animator| animator.stop_playback(handle));
        }
        Animation2dCommand::ReleasePlayback { entity, handle } => {
            with_animator(world, entity, |animator| animator.release_playback(handle));
        }
        Animation2dCommand::ReleaseOwner { entity, owner } => {
            with_animator(world, entity, |animator| animator.release_owner(owner));
        }
    }
}
