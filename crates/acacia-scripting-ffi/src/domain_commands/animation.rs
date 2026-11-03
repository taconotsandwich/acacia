use super::AnimationCommand;

pub(super) fn apply(world: &mut acacia_ecs::World, cmd: AnimationCommand) {
    match cmd {
        AnimationCommand::StreamingBudget(value) => {
            if let Some(budget) =
                world.get_resource_mut::<acacia_animation3d::ClipStreamingBudget>()
            {
                *budget = value;
            }
        }
        AnimationCommand::EvaluationCadence(value) => {
            if let Some(cadence) =
                world.get_resource_mut::<acacia_animation3d::AnimationEvaluationCadence>()
            {
                cadence.frame_intervals = value;
            }
        }
        AnimationCommand::Diagnostics { entity, candidates } => {
            crate::ffi::animation::runtime::configure_diagnostics(world, entity, candidates);
        }
        AnimationCommand::ConfigureRagdoll {
            entity,
            root,
            mapping,
        } => {
            let status = crate::ffi::animation::ragdoll::configure(world, entity, root, mapping);
            if status != acacia_scripting_core::StatusCode::Ok {
                tracing::error!(?entity, ?status, detail = %acacia_scripting_core::error_buffer::peek_last_error(), "deferred ragdoll configuration rejected");
            }
        }
        AnimationCommand::TransitionRagdoll {
            entity,
            simulate,
            seconds,
        } => {
            let status =
                crate::ffi::animation::ragdoll::transition(world, entity, simulate, seconds);
            if status != acacia_scripting_core::StatusCode::Ok {
                tracing::error!(?entity, ?status, detail = %acacia_scripting_core::error_buffer::peek_last_error(), "deferred ragdoll transition rejected");
            }
        }
        AnimationCommand::SetAnimator3DFloat {
            entity,
            name,
            value,
        } => {
            if world.is_alive(entity)
                && let Some(animator) =
                    world.get_component_mut::<acacia_animation3d::components::Animator3D>(entity)
            {
                let layout = animator.parameter_layout.clone();
                animator.set_float(&layout, &name, value);
            }
        }
        AnimationCommand::SetAnimator3DBool {
            entity,
            name,
            value,
        } => {
            if world.is_alive(entity)
                && let Some(animator) =
                    world.get_component_mut::<acacia_animation3d::components::Animator3D>(entity)
            {
                let layout = animator.parameter_layout.clone();
                animator.set_bool(&layout, &name, value);
            }
        }
        AnimationCommand::SetAnimator3DInt {
            entity,
            name,
            value,
        } => {
            if world.is_alive(entity)
                && let Some(animator) =
                    world.get_component_mut::<acacia_animation3d::components::Animator3D>(entity)
            {
                let layout = animator.parameter_layout.clone();
                animator.set_int(&layout, &name, value);
            }
        }
        AnimationCommand::SetAnimator3DTrigger { entity, name } => {
            if world.is_alive(entity)
                && let Some(animator) =
                    world.get_component_mut::<acacia_animation3d::components::Animator3D>(entity)
            {
                let layout = animator.parameter_layout.clone();
                animator.set_trigger(&layout, &name);
            }
        }
        AnimationCommand::SetAnimator3DVec3 {
            entity,
            name,
            value,
        } => {
            if world.is_alive(entity)
                && let Some(animator) =
                    world.get_component_mut::<acacia_animation3d::components::Animator3D>(entity)
            {
                let layout = animator.parameter_layout.clone();
                animator
                    .parameters
                    .set_vec3(&layout, &name, glam::Vec3::from(value));
            }
        }
        AnimationCommand::SetAnimator3DSpeed { entity, speed } => {
            if world.is_alive(entity)
                && let Some(animator) =
                    world.get_component_mut::<acacia_animation3d::components::Animator3D>(entity)
            {
                animator.speed = speed;
            }
        }
        AnimationCommand::SetAnimator3DUpdateMode { entity, mode } => {
            if let Some(animator) =
                world.get_component_mut::<acacia_animation3d::Animator3D>(entity)
            {
                animator.update_mode = mode;
            }
        }
        AnimationCommand::SetAnimator3DLodMode { entity, mode } => {
            if let Some(animator) =
                world.get_component_mut::<acacia_animation3d::Animator3D>(entity)
            {
                animator.lod_mode = mode;
            }
        }
        AnimationCommand::SetAnimator3DLodLevel { entity, level } => {
            if let Some(animator) =
                world.get_component_mut::<acacia_animation3d::Animator3D>(entity)
            {
                crate::ffi::animation::lod::pin_lod_level(animator, level);
            }
        }
        AnimationCommand::SetAnimator3DRootMotionMode { entity, mode } => {
            if world.is_alive(entity)
                && let Some(animator) =
                    world.get_component_mut::<acacia_animation3d::components::Animator3D>(entity)
            {
                animator.root_motion_mode = mode;
            }
        }
        AnimationCommand::SetAnimator3DGraph { entity, graph_id } => {
            if world.is_alive(entity) {
                crate::ffi::animation::write_graph(world, entity, graph_id);
            }
        }
        AnimationCommand::PlayMontage {
            entity,
            handle,
            montage,
            montage_id,
            options,
        } => with_animator(world, entity, |animator| {
            animator.play_montage_as(handle, &montage, montage_id, options);
        }),
        AnimationCommand::StopPlayback {
            entity,
            handle,
            stop,
        } => with_animator(world, entity, |animator| {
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
            animator.set_owned_parameter(owner, &name, value);
        }),
        AnimationCommand::MontageJumpToSection {
            entity,
            handle,
            section,
        } => {
            if world.is_alive(entity) {
                let _ = crate::ffi::animation::montage::jump_to_section(
                    world, entity, handle, &section,
                );
            }
        }
        AnimationCommand::PlayState {
            entity,
            handle,
            target,
            options,
        } => with_animator(world, entity, |animator| {
            animator.play_state_as(handle, target, options)
        }),
        AnimationCommand::ThenState {
            entity,
            handle,
            predecessor,
            target,
            options,
        } => with_animator(world, entity, |animator| {
            animator.then_state_as(handle, predecessor, target, options)
        }),
        AnimationCommand::SeekState {
            entity,
            target,
            normalized,
            events,
        } => with_animator(world, entity, |animator| {
            animator.seek_state(target, normalized, events)
        }),
    }
}

fn with_animator(
    world: &mut acacia_ecs::World,
    entity: acacia_core::Entity,
    f: impl FnOnce(&mut acacia_animation3d::components::Animator3D),
) {
    if world.is_alive(entity)
        && let Some(animator) = world.get_component_mut(entity)
    {
        f(animator);
    }
}
