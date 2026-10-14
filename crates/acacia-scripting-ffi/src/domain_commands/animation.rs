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
            montage_id,
            speed,
        } => {
            if world.is_alive(entity) {
                let montage_arc = world
                    .get_resource::<acacia_loader::AssetServer>()
                    .and_then(|srv| {
                        srv.get_handle::<acacia_animation3d::montage::Montage>(montage_id)
                    })
                    .and_then(|h| h.get());
                if let (Some(montage_arc), Some(animator)) = (
                    montage_arc,
                    world.get_component_mut::<acacia_animation3d::components::Animator3D>(entity),
                ) {
                    animator.play_montage(&montage_arc, montage_id, speed);
                }
            }
        }
        AnimationCommand::StopMontage { entity, handle } => {
            if world.is_alive(entity)
                && let Some(animator) =
                    world.get_component_mut::<acacia_animation3d::components::Animator3D>(entity)
            {
                animator.montage_stop(acacia_animation3d::MontageHandle::from_raw(handle));
            }
        }
        AnimationCommand::MontageJumpToSection {
            entity,
            handle,
            section,
        } => {
            if world.is_alive(entity) {
                let mh = acacia_animation3d::MontageHandle::from_raw(handle);
                let montage_id = world
                    .get_component::<acacia_animation3d::components::Animator3D>(entity)
                    .and_then(|a| {
                        a.montage_instances()
                            .values()
                            .find(|inst| inst.handle == mh)
                            .map(|inst| inst.montage_id)
                    });
                if let Some(montage_id) = montage_id {
                    let montage_arc = world
                        .get_resource::<acacia_loader::AssetServer>()
                        .and_then(|srv| {
                            srv.get_handle::<acacia_animation3d::montage::Montage>(montage_id)
                        })
                        .and_then(|h| h.get());
                    if let (Some(montage_arc), Some(animator)) = (
                        montage_arc,
                        world.get_component_mut::<acacia_animation3d::components::Animator3D>(
                            entity,
                        ),
                    ) {
                        animator.montage_jump_to_section(mh, &montage_arc, &section);
                    }
                }
            }
        }
    }
}
