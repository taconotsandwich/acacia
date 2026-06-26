use std::cell::RefCell;

use crate::ffi::camera::FfiCamera3D;
use crate::ffi::mesh_renderer::{FfiBillboardRenderer, FfiDecal, FfiMeshFilter, FfiMeshRenderer};
use acacia_animation::root_motion::RootMotionMode;
use acacia_core::{AssetId, Entity};
use acacia_physics2d::ForceMode2D;
use acacia_scripting_core::script_commands::PendingRigidbody2D;
use acacia_scripting_core::{FfiJoint, FfiLight, FfiLight2D, FfiRigidbody3D};
use glam::Vec2;

/// Domain-specific deferred commands (physics, render).
#[derive(Debug)]
pub enum DomainCommand {
    SetCamera3D {
        entity: Entity,
        data: FfiCamera3D,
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
    SetSpriteRendererSprite {
        entity: Entity,
        sprite: AssetId,
    },
    SetSpriteRendererFlipX {
        entity: Entity,
        flip: bool,
    },
    SetSpriteRendererFlipY {
        entity: Entity,
        flip: bool,
    },
    SetSpriteRendererVisible {
        entity: Entity,
        visible: bool,
    },
    SetSpriteRendererSortingOrder {
        entity: Entity,
        order: i16,
    },
    SetTilemapTile {
        entity: Entity,
        x: u32,
        y: u32,
        tile: Option<u16>,
    },
    PlayAnimator2D {
        entity: Entity,
        animation: AssetId,
    },
    PauseAnimator2D {
        entity: Entity,
    },
    ResumeAnimator2D {
        entity: Entity,
    },
    SetAnimator2DSpeed {
        entity: Entity,
        speed: f32,
    },
    SetMeshRenderer {
        entity: Entity,
        data: FfiMeshRenderer,
    },
    SetMeshFilter {
        entity: Entity,
        data: FfiMeshFilter,
    },
    SetBillboardRenderer {
        entity: Entity,
        data: FfiBillboardRenderer,
    },
    SetDecal {
        entity: Entity,
        data: FfiDecal,
    },
    SetRigidbody3D {
        entity: Entity,
        data: FfiRigidbody3D,
    },
    SetJoint {
        entity: Entity,
        data: FfiJoint,
    },
    RemoveJoint {
        entity: Entity,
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
    AddForceAtPoint {
        entity: Entity,
        force: [f32; 3],
        point: [f32; 3],
    },
    AddImpulseAtPoint {
        entity: Entity,
        impulse: [f32; 3],
        point: [f32; 3],
    },
    // --- 2D rigidbody (mirrors the 3D variants above; applied to the
    // entity's PhysicsWorlds2D world / ForceBuffer2D) ---
    SetRigidbody2D {
        entity: Entity,
        data: PendingRigidbody2D,
    },
    SetLinearVelocity2D {
        entity: Entity,
        velocity: [f32; 2],
    },
    SetAngularVelocity2D {
        entity: Entity,
        velocity: f32,
    },
    ApplyForce2D {
        entity: Entity,
        force: [f32; 2],
        mode: ForceMode2D,
    },
    ApplyTorque2D {
        entity: Entity,
        torque: f32,
    },
    ApplyTorqueImpulse2D {
        entity: Entity,
        impulse: f32,
    },
    // ApplyForceAtPoint2D and ApplyImpulseAtPoint2D are intentionally separate
    // variants (not unified under ApplyForce2D{mode}) because ForceBuffer2D
    // exposes add_force_at_point / add_impulse_at_point as distinct methods
    // and the at-point variants cannot be mode-unified without losing the point.
    ApplyForceAtPoint2D {
        entity: Entity,
        force: [f32; 2],
        point: [f32; 2],
    },
    ApplyImpulseAtPoint2D {
        entity: Entity,
        impulse: [f32; 2],
        point: [f32; 2],
    },
    WakeUp2D {
        entity: Entity,
    },
    // Animation
    SetAnimator3DFloat {
        entity: Entity,
        name: String,
        value: f32,
    },
    SetAnimator3DBool {
        entity: Entity,
        name: String,
        value: bool,
    },
    SetAnimator3DInt {
        entity: Entity,
        name: String,
        value: i32,
    },
    SetAnimator3DTrigger {
        entity: Entity,
        name: String,
    },
    SetAnimator3DVec3 {
        entity: Entity,
        name: String,
        value: [f32; 3],
    },
    SetAnimator3DSpeed {
        entity: Entity,
        speed: f32,
    },
    SetAnimator3DEnabled {
        entity: Entity,
        enabled: bool,
    },
    SetAnimator3DRootMotionMode {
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
    COMMANDS.with(|c| {
        let mut commands = c.borrow_mut();
        let mut drained = Vec::with_capacity(commands.len());
        drained.extend(commands.drain(..));
        drained
    })
}

/// Resolve the `World2DId` the entity's 2D body lives in, reading the live
/// `Rigidbody2D` component. Mirrors `ffi::rigidbody_2d::entity_world_id`;
/// during a flush a preceding `SetRigidbody2D` is already live, so a later
/// velocity/wake command resolves against the updated world id.
fn entity_world_id_2d(
    world: &acacia_ecs::World,
    entity: Entity,
) -> acacia_physics2d::components::World2DId {
    world
        .get_component::<acacia_physics2d::Rigidbody2D>(entity)
        .map(|rb| rb.world)
        .unwrap_or_default()
}

/// Apply domain commands to the world.
pub fn apply_domain_commands(world: &mut acacia_ecs::World, commands: Vec<DomainCommand>) {
    for cmd in commands {
        match cmd {
            DomainCommand::SetCamera3D { entity, data } => {
                if world.is_alive(entity) {
                    if let Ok(cam) = crate::ffi::camera::camera_from_ffi(data) {
                        world.add_component(entity, cam);
                    }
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
                    if crate::ffi::light::validate_light(&data).is_ok() {
                        crate::ffi::light::write_light(world, entity, &data);
                    }
                }
            }
            DomainCommand::SetLight2D { entity, data } => {
                if world.is_alive(entity) {
                    if crate::ffi::light2d::validate_light2d(&data).is_ok() {
                        crate::ffi::light2d::write_light2d(world, entity, &data);
                    }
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
            DomainCommand::SetSpriteRendererSprite { entity, sprite } => {
                if world.is_alive(entity) {
                    crate::ffi::sprite_renderer::write_sprite_renderer_sprite(
                        world, entity, sprite,
                    );
                }
            }
            DomainCommand::SetSpriteRendererFlipX { entity, flip } => {
                if world.is_alive(entity) {
                    if let Some(renderer) =
                        world.get_component_mut::<acacia_sprite::SpriteRenderer2D>(entity)
                    {
                        renderer.flags.set(acacia_sprite::FLAG_FLIP_X, flip);
                    }
                }
            }
            DomainCommand::SetSpriteRendererFlipY { entity, flip } => {
                if world.is_alive(entity) {
                    if let Some(renderer) =
                        world.get_component_mut::<acacia_sprite::SpriteRenderer2D>(entity)
                    {
                        renderer.flags.set(acacia_sprite::FLAG_FLIP_Y, flip);
                    }
                }
            }
            DomainCommand::SetSpriteRendererVisible { entity, visible } => {
                if world.is_alive(entity) {
                    if let Some(renderer) =
                        world.get_component_mut::<acacia_sprite::SpriteRenderer2D>(entity)
                    {
                        renderer.flags.set(acacia_sprite::FLAG_VISIBLE, visible);
                    }
                }
            }
            DomainCommand::SetSpriteRendererSortingOrder { entity, order } => {
                if world.is_alive(entity) {
                    if let Some(renderer) =
                        world.get_component_mut::<acacia_sprite::SpriteRenderer2D>(entity)
                    {
                        renderer.order_in_layer = order;
                    }
                }
            }
            DomainCommand::SetTilemapTile { entity, x, y, tile } => {
                if world.is_alive(entity) {
                    if let Some(tilemap) =
                        world.get_component_mut::<acacia_tilemap::Tilemap>(entity)
                    {
                        // Coordinates were bounds-checked when the command was
                        // recorded and the grid cannot be resized at runtime.
                        let _ = tilemap.set_tile(x, y, tile);
                    }
                }
            }
            DomainCommand::PlayAnimator2D { entity, animation } => {
                if world.is_alive(entity) {
                    crate::ffi::animator2d::write_play(world, entity, animation);
                }
            }
            DomainCommand::PauseAnimator2D { entity } => {
                if world.is_alive(entity) {
                    crate::ffi::animator2d::write_pause(world, entity);
                }
            }
            DomainCommand::ResumeAnimator2D { entity } => {
                if world.is_alive(entity) {
                    crate::ffi::animator2d::write_resume(world, entity);
                }
            }
            DomainCommand::SetAnimator2DSpeed { entity, speed } => {
                if world.is_alive(entity) {
                    crate::ffi::animator2d::write_speed(world, entity, speed);
                }
            }
            DomainCommand::SetMeshRenderer { entity, data } => {
                if world.is_alive(entity) {
                    crate::ffi::mesh_renderer::write_mesh_renderer(world, entity, &data);
                }
            }
            DomainCommand::SetMeshFilter { entity, data } => {
                if world.is_alive(entity) {
                    crate::ffi::mesh_renderer::write_mesh_filter(world, entity, &data);
                }
            }
            DomainCommand::SetBillboardRenderer { entity, data } => {
                if world.is_alive(entity) {
                    crate::ffi::mesh_renderer::write_billboard_renderer(world, entity, &data);
                }
            }
            DomainCommand::SetDecal { entity, data } => {
                if world.is_alive(entity) {
                    crate::ffi::mesh_renderer::write_decal(world, entity, &data);
                }
            }
            DomainCommand::SetRigidbody3D { entity, data } => {
                if world.is_alive(entity) {
                    let Ok(rb) = crate::conversions::rigidbody_from_ffi(data) else {
                        continue;
                    };
                    if let Some(pw) = world.get_resource_mut::<acacia_physics::PhysicsWorld>() {
                        if pw.lookup_body(entity).is_some() {
                            pw.remove_body(entity);
                        }
                    }
                    world.add_component(entity, rb);
                }
            }
            DomainCommand::SetJoint { entity, data } => {
                if world.is_alive(entity) {
                    crate::ffi::joints::write_joint(world, entity, data);
                }
            }
            DomainCommand::RemoveJoint { entity } => {
                if world.is_alive(entity) {
                    crate::ffi::joints::remove_joint(world, entity);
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
            DomainCommand::AddForceAtPoint {
                entity,
                force,
                point,
            } => {
                if world.is_alive(entity) {
                    if let Some(buf) = world.get_resource_mut::<acacia_physics::ForceBuffer>() {
                        buf.add_force_at_point(
                            entity,
                            glam::Vec3::new(force[0], force[1], force[2]),
                            glam::Vec3::new(point[0], point[1], point[2]),
                        );
                    }
                }
            }
            DomainCommand::AddImpulseAtPoint {
                entity,
                impulse,
                point,
            } => {
                if world.is_alive(entity) {
                    if let Some(buf) = world.get_resource_mut::<acacia_physics::ForceBuffer>() {
                        buf.add_impulse_at_point(
                            entity,
                            glam::Vec3::new(impulse[0], impulse[1], impulse[2]),
                            glam::Vec3::new(point[0], point[1], point[2]),
                        );
                    }
                }
            }
            // --- 2D rigidbody ---
            DomainCommand::SetRigidbody2D { entity, data } => {
                if world.is_alive(entity) {
                    let Ok(new_rb) = acacia_physics2d::ffi::rigidbody_from_ffi(
                        crate::ffi::rigidbody_2d::rigidbody_from_overlay(data),
                    ) else {
                        continue;
                    };
                    // Mirror the immediate path: if the body moved between
                    // worlds or changed body_type such that rapier must
                    // rebuild, drop the live rapier body so sync rebuilds it
                    // cleanly on the next step.
                    let prev_meta = world
                        .get_component::<acacia_physics2d::Rigidbody2D>(entity)
                        .map(|prev| (prev.world, prev.body_type));
                    let needs_rebuild = prev_meta
                        .map(|(prev_world, prev_body_type)| {
                            prev_world != new_rb.world || prev_body_type != new_rb.body_type
                        })
                        .unwrap_or(false);
                    if needs_rebuild {
                        let prev_world = prev_meta.map(|(w, _)| w).unwrap_or_default();
                        if let Some(worlds) =
                            world.get_resource_mut::<acacia_physics2d::resources::PhysicsWorlds2D>()
                        {
                            if let Some(pw) = worlds.get_mut(prev_world) {
                                if pw.lookup_body(entity).is_some() {
                                    pw.remove_body(entity);
                                }
                            }
                        }
                    }
                    world.add_component(entity, new_rb);
                }
            }
            DomainCommand::SetLinearVelocity2D { entity, velocity } => {
                if world.is_alive(entity) {
                    let world_id = entity_world_id_2d(world, entity);
                    if let Some(worlds) =
                        world.get_resource_mut::<acacia_physics2d::resources::PhysicsWorlds2D>()
                    {
                        if let Some(pw) = worlds.get_mut(world_id) {
                            if pw.lookup_body(entity).is_some() {
                                pw.set_linear_velocity(entity, Vec2::new(velocity[0], velocity[1]));
                            }
                        }
                    }
                }
            }
            DomainCommand::SetAngularVelocity2D { entity, velocity } => {
                if world.is_alive(entity) {
                    let world_id = entity_world_id_2d(world, entity);
                    if let Some(worlds) =
                        world.get_resource_mut::<acacia_physics2d::resources::PhysicsWorlds2D>()
                    {
                        if let Some(pw) = worlds.get_mut(world_id) {
                            if pw.lookup_body(entity).is_some() {
                                pw.set_angular_velocity(entity, velocity);
                            }
                        }
                    }
                }
            }
            DomainCommand::ApplyForce2D {
                entity,
                force,
                mode,
            } => {
                if world.is_alive(entity) {
                    if let Some(buf) =
                        world.get_resource_mut::<acacia_physics2d::resources::ForceBuffer2D>()
                    {
                        buf.add(entity, Vec2::new(force[0], force[1]), mode);
                    }
                }
            }
            DomainCommand::ApplyTorque2D { entity, torque } => {
                if world.is_alive(entity) {
                    if let Some(buf) =
                        world.get_resource_mut::<acacia_physics2d::resources::ForceBuffer2D>()
                    {
                        buf.add_torque(entity, torque);
                    }
                }
            }
            DomainCommand::ApplyTorqueImpulse2D { entity, impulse } => {
                if world.is_alive(entity) {
                    if let Some(buf) =
                        world.get_resource_mut::<acacia_physics2d::resources::ForceBuffer2D>()
                    {
                        buf.add_torque_impulse(entity, impulse);
                    }
                }
            }
            DomainCommand::ApplyForceAtPoint2D {
                entity,
                force,
                point,
            } => {
                if world.is_alive(entity) {
                    if let Some(buf) =
                        world.get_resource_mut::<acacia_physics2d::resources::ForceBuffer2D>()
                    {
                        buf.add_force_at_point(
                            entity,
                            Vec2::new(force[0], force[1]),
                            Vec2::new(point[0], point[1]),
                        );
                    }
                }
            }
            DomainCommand::ApplyImpulseAtPoint2D {
                entity,
                impulse,
                point,
            } => {
                if world.is_alive(entity) {
                    if let Some(buf) =
                        world.get_resource_mut::<acacia_physics2d::resources::ForceBuffer2D>()
                    {
                        buf.add_impulse_at_point(
                            entity,
                            Vec2::new(impulse[0], impulse[1]),
                            Vec2::new(point[0], point[1]),
                        );
                    }
                }
            }
            DomainCommand::WakeUp2D { entity } => {
                if world.is_alive(entity) {
                    let world_id = entity_world_id_2d(world, entity);
                    if let Some(worlds) =
                        world.get_resource_mut::<acacia_physics2d::resources::PhysicsWorlds2D>()
                    {
                        if let Some(pw) = worlds.get_mut(world_id) {
                            if pw.lookup_body(entity).is_some() {
                                pw.wake_up(entity);
                            }
                        }
                    }
                }
            }
            // --- Animation ---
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
            }
            DomainCommand::SetAnimator3DSpeed { entity, speed } => {
                if world.is_alive(entity) {
                    if let Some(animator) =
                        world.get_component_mut::<acacia_animation::components::Animator3D>(entity)
                    {
                        animator.speed = speed;
                    }
                }
            }
            DomainCommand::SetAnimator3DEnabled { entity, enabled } => {
                if world.is_alive(entity) {
                    if let Some(animator) =
                        world.get_component_mut::<acacia_animation::components::Animator3D>(entity)
                    {
                        animator.enabled = enabled;
                    }
                }
            }
            DomainCommand::SetAnimator3DRootMotionMode { entity, mode } => {
                if world.is_alive(entity) {
                    if let Some(animator) =
                        world.get_component_mut::<acacia_animation::components::Animator3D>(entity)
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
                        world.get_component_mut::<acacia_animation::components::Animator3D>(entity),
                    ) {
                        animator.play_montage(&montage_arc, montage_id, speed);
                    }
                }
            }
            DomainCommand::StopMontage { entity, handle } => {
                if world.is_alive(entity) {
                    if let Some(animator) =
                        world.get_component_mut::<acacia_animation::components::Animator3D>(entity)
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
                            world.get_component_mut::<acacia_animation::components::Animator3D>(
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn taking_domain_commands_preserves_queue_capacity() {
        let _ = take_domain_commands();
        COMMANDS.with(|c| c.borrow_mut().reserve(8));
        let capacity = COMMANDS.with(|c| c.borrow().capacity());

        push_domain_command(DomainCommand::ClearCameraOverlayStack {
            entity: Entity::new(0, 1),
        });
        let commands = take_domain_commands();

        assert_eq!(commands.len(), 1);
        COMMANDS.with(|c| {
            let commands = c.borrow();
            assert!(commands.is_empty());
            assert_eq!(commands.capacity(), capacity);
        });
    }
}
