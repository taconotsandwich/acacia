use acacia_animation3d::engine;

use super::AnimationCommand;

pub(super) fn apply(world: &mut acacia_ecs::World, cmd: AnimationCommand) {
    match cmd {
        AnimationCommand::StreamingBudget(value) => {
            if let Some(budget) = world.get_resource_mut::<acacia_animation3d::ClipStreamingBudget>() {
                *budget = value;
            }
        }
        AnimationCommand::EvaluationCadence(value) => {
            if let Some(cadence) = world.get_resource_mut::<acacia_animation3d::AnimationEvaluationCadence>() {
                cadence.frame_intervals = value;
            }
        }
        AnimationCommand::Diagnostics { entity, candidates } => {
            crate::runtime::configure_diagnostics(world, entity, candidates);
        }
        AnimationCommand::ConfigureRagdoll { entity, root, mapping } => {
            let status = crate::ragdoll::configure(world, entity, root, mapping);
            if status != acacia_scripting_core::StatusCode::Ok {
                tracing::error!(?entity, ?status, detail = %acacia_scripting_core::error_buffer::peek_last_error(), "deferred ragdoll configuration rejected");
            }
        }
        AnimationCommand::TransitionRagdoll {
            entity,
            simulate,
            seconds,
        } => {
            let status = crate::ragdoll::transition(world, entity, simulate, seconds);
            if status != acacia_scripting_core::StatusCode::Ok {
                tracing::error!(?entity, ?status, detail = %acacia_scripting_core::error_buffer::peek_last_error(), "deferred ragdoll transition rejected");
            }
        }
        AnimationCommand::SetAnimator3DGraph { entity, graph_id } => {
            if world.is_alive(entity) {
                crate::write_graph(world, entity, graph_id);
            }
        }
        AnimationCommand::PlayMontage {
            entity,
            handle,
            montage,
            montage_id,
            options,
        } => with_animator(world, entity, |animator| {
            engine::animator_play_montage_as(animator, handle, &montage, montage_id, options);
        }),
        AnimationCommand::StopPlayback { entity, handle, stop } => with_animator(world, entity, |animator| {
            animator.stop_playback(handle, stop);
        }),
        AnimationCommand::ReleasePlayback { entity, handle } => {
            with_animator(world, entity, |animator| animator.release_playback(handle));
        }
        AnimationCommand::ReleasePlaybackOwner { entity, owner } => {
            with_animator(world, entity, |animator| animator.release_owner(owner));
        }
        AnimationCommand::SetOwnedParameter {
            entity,
            owner,
            name,
            value,
        } => with_animator(world, entity, |animator| {
            engine::animator_set_owned_parameter(animator, owner, &name, value);
        }),
        AnimationCommand::MontageJumpToSection {
            entity,
            handle,
            section,
        } => {
            if world.is_alive(entity) {
                let _ = crate::montage::jump_to_section(world, entity, handle, &section);
            }
        }
        AnimationCommand::PlayState {
            entity,
            handle,
            target,
            options,
        } => with_animator(world, entity, |animator| {
            engine::animator_play_state_as(animator, handle, target, options)
        }),
        AnimationCommand::ThenState {
            entity,
            handle,
            predecessor,
            target,
            options,
        } => with_animator(world, entity, |animator| {
            engine::animator_then_state_as(animator, handle, predecessor, target, options)
        }),
        AnimationCommand::SeekState {
            entity,
            target,
            normalized,
            events,
        } => with_animator(world, entity, |animator| {
            engine::animator_seek_state(animator, target, normalized, events)
        }),
    }
}

fn with_animator(
    world: &mut acacia_ecs::World,
    entity: acacia_core::Entity,
    f: impl FnOnce(&mut acacia_animation3d::components::Animator3D),
) {
    if world.is_alive(entity)
        && let Some(mut animator) = world.get_component_mut(entity)
    {
        f(&mut animator);
    }
}

#[cfg(test)]
#[path = "../tests/commands/apply.rs"]
mod tests;
