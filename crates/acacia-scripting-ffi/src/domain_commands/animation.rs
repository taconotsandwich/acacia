use super::DomainCommand;

#[allow(unreachable_patterns)]
pub(super) fn apply(world: &mut acacia_ecs::World, cmd: DomainCommand) -> Option<DomainCommand> {
    match cmd {
        DomainCommand::SetAnimator3DFloat {
            entity,
            name,
            value,
        } => {
            if world.is_alive(entity) {
                if let Some(animator) =
                    world.get_component_mut::<acacia_animation::components::Animator3D>(entity)
                {
                    let layout = animator.parameter_layout.clone();
                    animator.set_float(&layout, &name, value);
                }
            }
            None
        }
        DomainCommand::SetAnimator3DBool {
            entity,
            name,
            value,
        } => {
            if world.is_alive(entity) {
                if let Some(animator) =
                    world.get_component_mut::<acacia_animation::components::Animator3D>(entity)
                {
                    let layout = animator.parameter_layout.clone();
                    animator.set_bool(&layout, &name, value);
                }
            }
            None
        }
        DomainCommand::SetAnimator3DInt {
            entity,
            name,
            value,
        } => {
            if world.is_alive(entity) {
                if let Some(animator) =
                    world.get_component_mut::<acacia_animation::components::Animator3D>(entity)
                {
                    let layout = animator.parameter_layout.clone();
                    animator.set_int(&layout, &name, value);
                }
            }
            None
        }
        DomainCommand::SetAnimator3DTrigger { entity, name } => {
            if world.is_alive(entity) {
                if let Some(animator) =
                    world.get_component_mut::<acacia_animation::components::Animator3D>(entity)
                {
                    let layout = animator.parameter_layout.clone();
                    animator.set_trigger(&layout, &name);
                }
            }
            None
        }
        DomainCommand::SetAnimator3DVec3 {
            entity,
            name,
            value,
        } => {
            if world.is_alive(entity) {
                if let Some(animator) =
                    world.get_component_mut::<acacia_animation::components::Animator3D>(entity)
                {
                    let layout = animator.parameter_layout.clone();
                    animator
                        .parameters
                        .set_vec3(&layout, &name, glam::Vec3::from(value));
                }
            }
            None
        }
        DomainCommand::SetAnimator3DSpeed { entity, speed } => {
            if world.is_alive(entity) {
                if let Some(animator) =
                    world.get_component_mut::<acacia_animation::components::Animator3D>(entity)
                {
                    animator.speed = speed;
                }
            }
            None
        }
        DomainCommand::SetAnimator3DEnabled { entity, enabled } => {
            if world.is_alive(entity) {
                if let Some(animator) =
                    world.get_component_mut::<acacia_animation::components::Animator3D>(entity)
                {
                    animator.enabled = enabled;
                }
            }
            None
        }
        DomainCommand::SetAnimator3DRootMotionMode { entity, mode } => {
            if world.is_alive(entity) {
                if let Some(animator) =
                    world.get_component_mut::<acacia_animation::components::Animator3D>(entity)
                {
                    animator.root_motion_mode = mode;
                }
            }
            None
        }
        DomainCommand::PlayMontage {
            entity,
            montage_id,
            speed,
        } => {
            if world.is_alive(entity) {
                let montage_arc = world
                    .get_resource::<acacia_loader::AssetServer>()
                    .and_then(|srv| {
                        srv.get_handle::<acacia_animation::montage::Montage>(montage_id)
                    })
                    .and_then(|h| h.get());
                if let (Some(montage_arc), Some(animator)) = (
                    montage_arc,
                    world.get_component_mut::<acacia_animation::components::Animator3D>(entity),
                ) {
                    animator.play_montage(&montage_arc, montage_id, speed);
                }
            }
            None
        }
        DomainCommand::StopMontage { entity, handle } => {
            if world.is_alive(entity) {
                if let Some(animator) =
                    world.get_component_mut::<acacia_animation::components::Animator3D>(entity)
                {
                    animator.montage_stop(acacia_animation::MontageHandle::from_raw(handle));
                }
            }
            None
        }
        DomainCommand::MontageJumpToSection {
            entity,
            handle,
            section,
        } => {
            if world.is_alive(entity) {
                let mh = acacia_animation::MontageHandle::from_raw(handle);
                let montage_id = world
                    .get_component::<acacia_animation::components::Animator3D>(entity)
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
                            srv.get_handle::<acacia_animation::montage::Montage>(montage_id)
                        })
                        .and_then(|h| h.get());
                    if let (Some(montage_arc), Some(animator)) = (
                        montage_arc,
                        world.get_component_mut::<acacia_animation::components::Animator3D>(entity),
                    ) {
                        animator.montage_jump_to_section(mh, &montage_arc, &section);
                    }
                }
            }
            None
        }
        other => Some(other),
    }
}
