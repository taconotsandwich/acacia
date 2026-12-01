use acacia_animation2d::Animator2D;

use super::Animation2dCommand;

fn with_animator(world: &mut acacia_ecs::World, entity: acacia_core::Entity, f: impl FnOnce(&mut Animator2D)) {
    if world.is_alive(entity)
        && let Some(animator) = world.get_component_mut::<Animator2D>(entity)
    {
        f(animator);
    }
}

pub(super) fn apply(world: &mut acacia_ecs::World, cmd: Animation2dCommand) {
    match cmd {
        Animation2dCommand::Play { entity, animation } => {
            if world.is_alive(entity) {
                crate::write_play(world, entity, animation);
            }
        }
        Animation2dCommand::Pause { entity } => {
            if world.is_alive(entity) {
                crate::write_pause(world, entity);
            }
        }
        Animation2dCommand::Resume { entity } => {
            if world.is_alive(entity) {
                crate::write_resume(world, entity);
            }
        }
        Animation2dCommand::SetSpeed { entity, speed } => {
            if world.is_alive(entity) {
                crate::write_speed(world, entity, speed);
            }
        }
        Animation2dCommand::SetClock { entity, clock } => {
            if world.is_alive(entity) {
                crate::write_clock(world, entity, clock);
            }
        }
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
