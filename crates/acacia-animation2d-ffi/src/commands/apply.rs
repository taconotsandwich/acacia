use acacia_animation2d::{Animator2D, SpriteAnimator, engine};

use super::Animation2dCommand;

fn with_sprite_animator(
    world: &mut acacia_ecs::World,
    entity: acacia_core::Entity,
    f: impl FnOnce(&mut SpriteAnimator),
) {
    if world.is_alive(entity)
        && let Some(mut animator) = world.get_component_mut::<SpriteAnimator>(entity)
    {
        f(&mut animator);
    }
}

fn with_animator2d(world: &mut acacia_ecs::World, entity: acacia_core::Entity, f: impl FnOnce(&mut Animator2D)) {
    if world.is_alive(entity)
        && let Some(mut animator) = world.get_component_mut::<Animator2D>(entity)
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
            with_sprite_animator(world, entity, |animator| animator.stop_playback(handle));
        }
        Animation2dCommand::ReleasePlayback { entity, handle } => {
            with_sprite_animator(world, entity, |animator| animator.release_playback(handle));
        }
        Animation2dCommand::ReleaseOwner { entity, owner } => {
            with_sprite_animator(world, entity, |animator| animator.release_owner(owner));
        }
        Animation2dCommand::PlayTrack2D {
            entity,
            handle,
            track,
            clip,
            options,
        } => {
            if world.is_alive(entity) {
                crate::animator2d_tracks::write_play_track_2d(world, entity, handle, track, clip, options);
            }
        }
        Animation2dCommand::ThenTrack2D {
            entity,
            handle,
            predecessor,
            clip,
            options,
            delay,
        } => {
            if world.is_alive(entity) {
                let _ = crate::animator2d_tracks::write_then_track_2d(
                    world,
                    entity,
                    handle,
                    predecessor,
                    clip,
                    options,
                    delay,
                );
            }
        }
        Animation2dCommand::ThenEmptyTrack2D {
            entity,
            handle,
            predecessor,
            fade,
            delay,
        } => {
            if world.is_alive(entity) {
                let _ = crate::animator2d_tracks::write_then_empty_track_2d(
                    world,
                    entity,
                    handle,
                    predecessor,
                    fade,
                    delay,
                );
            }
        }
        Animation2dCommand::SetEmptyTrack2D { entity, track, fade } => {
            with_animator2d(world, entity, |animator| {
                let _ = engine::animator_2d_set_empty_track(animator, track, fade);
            });
        }
        Animation2dCommand::ClearTrack2D { entity, track } => {
            with_animator2d(world, entity, |animator| animator.clear_track(track));
        }
        Animation2dCommand::ClearTracks2D { entity } => {
            with_animator2d(world, entity, Animator2D::clear_tracks);
        }
        Animation2dCommand::StopPlayback2D { entity, handle, stop } => {
            with_animator2d(world, entity, |animator| animator.stop_playback(handle, stop));
        }
        Animation2dCommand::ReleasePlayback2D { entity, handle } => {
            with_animator2d(world, entity, |animator| animator.release_playback(handle));
        }
        Animation2dCommand::ReleaseOwner2D { entity, owner, stop } => {
            with_animator2d(world, entity, |animator| animator.release_owner(owner, stop));
        }
        Animation2dCommand::TransitionRagdoll2D {
            entity,
            simulate,
            seconds,
        } => {
            let _ = crate::animator2d::write_ragdoll_transition_2d(world, entity, simulate, seconds);
        }
        Animation2dCommand::SetGraph2D { entity, graph_id } => {
            if world.is_alive(entity) {
                crate::animator2d_graph::write_graph_2d(world, entity, graph_id);
            }
        }
        Animation2dCommand::SetOwnedParameter2D {
            entity,
            owner,
            name,
            value,
        } => {
            with_animator2d(world, entity, |animator| {
                let _ = engine::animator_2d_set_owned_parameter(animator, owner, &name, value);
            });
        }
        Animation2dCommand::PlayState2D {
            entity,
            handle,
            target,
            options,
        } => {
            with_animator2d(world, entity, |animator| {
                engine::animator_2d_play_state_as(animator, handle, target, options);
            });
        }
        Animation2dCommand::ThenState2D {
            entity,
            handle,
            predecessor,
            target,
            options,
        } => {
            with_animator2d(world, entity, |animator| {
                engine::animator_2d_then_state_as(animator, handle, predecessor, target, options);
            });
        }
        Animation2dCommand::SeekState2D {
            entity,
            target,
            normalized,
            events,
        } => {
            with_animator2d(world, entity, |animator| {
                engine::animator_2d_seek_state(animator, target, normalized, events);
            });
        }
        Animation2dCommand::PlayMontage2D {
            entity,
            handle,
            montage,
            montage_id,
            options,
        } => {
            with_animator2d(world, entity, |animator| {
                engine::animator_2d_play_montage_as(animator, handle, &montage, montage_id, options);
            });
        }
        Animation2dCommand::MontageJump2D {
            entity,
            handle,
            section,
        } => {
            if world.is_alive(entity) {
                let _ = crate::animator2d_montage::jump_to_section_2d(world, entity, handle, &section);
            }
        }
    }
}
