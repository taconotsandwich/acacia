use std::cell::RefCell;

use crate::ffi::camera::FfiCamera;
use acacia_animation::root_motion::RootMotionMode;
use acacia_core::Entity;
use acacia_scripting_core::{FfiLight, FfiLight2D, FfiRigidbody};
use glam::Vec2;

/// Domain-specific deferred commands (physics, render).
#[derive(Debug)]
pub enum DomainCommand {
    SetCamera {
        entity: Entity,
        data: FfiCamera,
    },
    SetCameraOverlayStack {
        entity: Entity,
        overlays: Vec<Entity>,
    },
    AddCameraOverlay {
        entity: Entity,
        overlay: Entity,
    },
    RemoveCameraOverlay {
        entity: Entity,
        overlay: Entity,
    },
    ClearCameraOverlayStack {
        entity: Entity,
    },
    SetLight {
        entity: Entity,
        data: FfiLight,
    },
    SetLight2D {
        entity: Entity,
        data: FfiLight2D,
    },
    SetShadowCaster2D {
        entity: Entity,
        shape: Vec<Vec2>,
    },
    SetRigidbody {
        entity: Entity,
        data: FfiRigidbody,
    },
    SetVelocity {
        entity: Entity,
        velocity: [f32; 3],
    },
    SetAngularVelocity {
        entity: Entity,
        velocity: [f32; 3],
    },
    MovePosition {
        entity: Entity,
        target: [f32; 3],
    },
    MoveRotation {
        entity: Entity,
        target: [f32; 4],
    },
    AddForce {
        entity: Entity,
        force: [f32; 3],
    },
    AddImpulse {
        entity: Entity,
        impulse: [f32; 3],
    },
    AddTorque {
        entity: Entity,
        torque: [f32; 3],
    },
    AddTorqueImpulse {
        entity: Entity,
        impulse: [f32; 3],
    },
    // Animation
    SetAnimatorFloat {
        entity: Entity,
        name: String,
        value: f32,
    },
    SetAnimatorBool {
        entity: Entity,
        name: String,
        value: bool,
    },
    SetAnimatorInt {
        entity: Entity,
        name: String,
        value: i32,
    },
    SetAnimatorTrigger {
        entity: Entity,
        name: String,
    },
    SetAnimatorVec3 {
        entity: Entity,
        name: String,
        value: [f32; 3],
    },
    SetAnimatorSpeed {
        entity: Entity,
        speed: f32,
    },
    SetAnimatorEnabled {
        entity: Entity,
        enabled: bool,
    },
    SetAnimatorRootMotionMode {
        entity: Entity,
        mode: RootMotionMode,
    },
    PlayMontage {
        entity: Entity,
        montage_id: acacia_core::AssetId,
        speed: f32,
    },
    StopMontage {
        entity: Entity,
        handle: u64,
    },
    MontageJumpToSection {
        entity: Entity,
        handle: u64,
        section: String,
    },
}

fn ensure_camera_overlay_stack(
    world: &mut acacia_ecs::World,
) -> &mut acacia_render::CameraOverlayStack {
    if world
        .get_resource::<acacia_render::CameraOverlayStack>()
        .is_none()
    {
        world.insert_resource(acacia_render::CameraOverlayStack::default());
    }
    world.resource_mut::<acacia_render::CameraOverlayStack>()
}

thread_local! {
    static COMMANDS: RefCell<Vec<DomainCommand>> = const { RefCell::new(Vec::new()) };
}

/// Push a domain command into the buffer.
pub fn push_domain_command(cmd: DomainCommand) {
    COMMANDS.with(|c| c.borrow_mut().push(cmd));
}

/// Take all buffered domain commands.
pub fn take_domain_commands() -> Vec<DomainCommand> {
    COMMANDS.with(|c| std::mem::take(&mut *c.borrow_mut()))
}

/// Apply domain commands to the world.
pub fn apply_domain_commands(world: &mut acacia_ecs::World, commands: Vec<DomainCommand>) {
    for cmd in commands {
        match cmd {
            DomainCommand::SetCamera { entity, data } => {
                if world.is_alive(entity) {
                    let cam: acacia_render::Camera = data.into();
                    world.add_component(entity, cam);
                }
            }
            DomainCommand::SetCameraOverlayStack { entity, overlays } => {
                if world.is_alive(entity) {
                    ensure_camera_overlay_stack(world).set_overlays(entity, overlays);
                }
            }
            DomainCommand::AddCameraOverlay { entity, overlay } => {
                if world.is_alive(entity) && world.is_alive(overlay) {
                    ensure_camera_overlay_stack(world).add_overlay(entity, overlay);
                }
            }
            DomainCommand::RemoveCameraOverlay { entity, overlay } => {
                if world.is_alive(entity) {
                    ensure_camera_overlay_stack(world).remove_overlay(entity, overlay);
                }
            }
            DomainCommand::ClearCameraOverlayStack { entity } => {
                if world.is_alive(entity) {
                    ensure_camera_overlay_stack(world).clear(entity);
                }
            }
            DomainCommand::SetLight { entity, data } => {
                if world.is_alive(entity) {
                    crate::ffi::light::write_light(world, entity, &data);
                }
            }
            DomainCommand::SetLight2D { entity, data } => {
                if world.is_alive(entity) {
                    crate::ffi::light2d::write_light2d(world, entity, &data);
                }
            }
            DomainCommand::SetShadowCaster2D { entity, shape } => {
                if world.is_alive(entity) {
                    if let Some(sc) =
                        world.get_component_mut::<acacia_light2d::ShadowCaster2D>(entity)
                    {
                        sc.shape = shape;
                    }
                }
            }
            DomainCommand::SetRigidbody { entity, data } => {
                if world.is_alive(entity) {
                    if let Some(pw) = world.get_resource_mut::<acacia_physics::PhysicsWorld>() {
                        if pw.lookup_body(entity).is_some() {
                            pw.remove_body(entity);
                        }
                    }
                    let rb: acacia_physics::Rigidbody =
                        crate::conversions::rigidbody_from_ffi(data);
                    world.add_component(entity, rb);
                }
            }
            DomainCommand::SetVelocity { entity, velocity } => {
                if world.is_alive(entity) {
                    if let Some(pw) = world.get_resource_mut::<acacia_physics::PhysicsWorld>() {
                        pw.set_velocity(
                            entity,
                            glam::Vec3::new(velocity[0], velocity[1], velocity[2]),
                        );
                    }
                }
            }
            DomainCommand::SetAngularVelocity { entity, velocity } => {
                if world.is_alive(entity) {
                    if let Some(pw) = world.get_resource_mut::<acacia_physics::PhysicsWorld>() {
                        pw.set_angular_velocity(
                            entity,
                            glam::Vec3::new(velocity[0], velocity[1], velocity[2]),
                        );
                    }
                }
            }
            DomainCommand::MovePosition { entity, target } => {
                if world.is_alive(entity) {
                    if let Some(pw) = world.get_resource_mut::<acacia_physics::PhysicsWorld>() {
                        pw.move_position(entity, glam::Vec3::new(target[0], target[1], target[2]));
                    }
                }
            }
            DomainCommand::MoveRotation { entity, target } => {
                if world.is_alive(entity) {
                    if let Some(pw) = world.get_resource_mut::<acacia_physics::PhysicsWorld>() {
                        pw.move_rotation(
                            entity,
                            glam::Quat::from_xyzw(target[0], target[1], target[2], target[3]),
                        );
                    }
                }
            }
            DomainCommand::AddForce { entity, force } => {
                if world.is_alive(entity) {
                    if let Some(buf) = world.get_resource_mut::<acacia_physics::ForceBuffer>() {
                        buf.add_force(entity, glam::Vec3::new(force[0], force[1], force[2]));
                    }
                }
            }
            DomainCommand::AddImpulse { entity, impulse } => {
                if world.is_alive(entity) {
                    if let Some(buf) = world.get_resource_mut::<acacia_physics::ForceBuffer>() {
                        buf.add_impulse(
                            entity,
                            glam::Vec3::new(impulse[0], impulse[1], impulse[2]),
                        );
                    }
                }
            }
            DomainCommand::AddTorque { entity, torque } => {
                if world.is_alive(entity) {
                    if let Some(buf) = world.get_resource_mut::<acacia_physics::ForceBuffer>() {
                        buf.add_torque(entity, glam::Vec3::new(torque[0], torque[1], torque[2]));
                    }
                }
            }
            DomainCommand::AddTorqueImpulse { entity, impulse } => {
                if world.is_alive(entity) {
                    if let Some(buf) = world.get_resource_mut::<acacia_physics::ForceBuffer>() {
                        buf.add_torque_impulse(
                            entity,
                            glam::Vec3::new(impulse[0], impulse[1], impulse[2]),
                        );
                    }
                }
            }
            // --- Animation ---
            DomainCommand::SetAnimatorFloat {
                entity,
                name,
                value,
            } => {
                if world.is_alive(entity) {
                    if let Some(animator) =
                        world.get_component_mut::<acacia_animation::components::Animator>(entity)
                    {
                        let layout = animator.parameter_layout.clone();
                        animator.set_float(&layout, &name, value);
                    }
                }
            }
            DomainCommand::SetAnimatorBool {
                entity,
                name,
                value,
            } => {
                if world.is_alive(entity) {
                    if let Some(animator) =
                        world.get_component_mut::<acacia_animation::components::Animator>(entity)
                    {
                        let layout = animator.parameter_layout.clone();
                        animator.set_bool(&layout, &name, value);
                    }
                }
            }
            DomainCommand::SetAnimatorInt {
                entity,
                name,
                value,
            } => {
                if world.is_alive(entity) {
                    if let Some(animator) =
                        world.get_component_mut::<acacia_animation::components::Animator>(entity)
                    {
                        let layout = animator.parameter_layout.clone();
                        animator.set_int(&layout, &name, value);
                    }
                }
            }
            DomainCommand::SetAnimatorTrigger { entity, name } => {
                if world.is_alive(entity) {
                    if let Some(animator) =
                        world.get_component_mut::<acacia_animation::components::Animator>(entity)
                    {
                        let layout = animator.parameter_layout.clone();
                        animator.set_trigger(&layout, &name);
                    }
                }
            }
            DomainCommand::SetAnimatorVec3 {
                entity,
                name,
                value,
            } => {
                if world.is_alive(entity) {
                    if let Some(animator) =
                        world.get_component_mut::<acacia_animation::components::Animator>(entity)
                    {
                        let layout = animator.parameter_layout.clone();
                        animator
                            .parameters
                            .set_vec3(&layout, &name, glam::Vec3::from(value));
                    }
                }
            }
            DomainCommand::SetAnimatorSpeed { entity, speed } => {
                if world.is_alive(entity) {
                    if let Some(animator) =
                        world.get_component_mut::<acacia_animation::components::Animator>(entity)
                    {
                        animator.speed = speed;
                    }
                }
            }
            DomainCommand::SetAnimatorEnabled { entity, enabled } => {
                if world.is_alive(entity) {
                    if let Some(animator) =
                        world.get_component_mut::<acacia_animation::components::Animator>(entity)
                    {
                        animator.enabled = enabled;
                    }
                }
            }
            DomainCommand::SetAnimatorRootMotionMode { entity, mode } => {
                if world.is_alive(entity) {
                    if let Some(animator) =
                        world.get_component_mut::<acacia_animation::components::Animator>(entity)
                    {
                        animator.root_motion_mode = mode;
                    }
                }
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
                        world.get_component_mut::<acacia_animation::components::Animator>(entity),
                    ) {
                        animator.play_montage(&montage_arc, montage_id, speed);
                    }
                }
            }
            DomainCommand::StopMontage { entity, handle } => {
                if world.is_alive(entity) {
                    if let Some(animator) =
                        world.get_component_mut::<acacia_animation::components::Animator>(entity)
                    {
                        animator.montage_stop(acacia_animation::MontageHandle::from_raw(handle));
                    }
                }
            }
            DomainCommand::MontageJumpToSection {
                entity,
                handle,
                section,
            } => {
                if world.is_alive(entity) {
                    let mh = acacia_animation::MontageHandle::from_raw(handle);
                    // Look up the montage asset ID from the animator's instances.
                    let montage_id = world
                        .get_component::<acacia_animation::components::Animator>(entity)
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
                            world.get_component_mut::<acacia_animation::components::Animator>(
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
}

/// Flush all buffered domain commands.
pub fn flush_domain_commands(world: &mut acacia_ecs::World) {
    let commands = take_domain_commands();
    apply_domain_commands(world, commands);
}
