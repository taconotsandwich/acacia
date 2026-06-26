use std::cell::RefCell;

#[cfg(feature = "engine-package-rendering-3d")]
use crate::ffi::camera::FfiCamera3D;
#[cfg(feature = "engine-package-rendering-3d")]
use crate::ffi::mesh_renderer::{FfiBillboardRenderer, FfiDecal, FfiMeshFilter, FfiMeshRenderer};
#[cfg(feature = "engine-package-animation-3d")]
use acacia_animation::root_motion::RootMotionMode;
#[cfg(any(
    feature = "engine-package-rendering-2d",
    feature = "engine-package-animation-2d"
))]
use acacia_core::AssetId;
#[cfg(any(
    feature = "engine-package-rendering-3d",
    feature = "engine-package-lighting-2d",
    feature = "engine-package-rendering-2d",
    feature = "engine-package-tilemap",
    feature = "engine-package-animation-2d",
    feature = "engine-package-physics",
    feature = "engine-package-physics-2d",
    feature = "engine-package-physics-3d",
    feature = "engine-package-animation-3d",
))]
use acacia_core::Entity;
#[cfg(feature = "engine-package-physics-2d")]
use acacia_physics2d::ForceMode2D;
#[cfg(feature = "engine-package-physics-2d")]
use acacia_scripting_core::script_commands::PendingRigidbody2D;
#[cfg(feature = "engine-package-physics")]
use acacia_scripting_core::FfiJoint;
#[cfg(feature = "engine-package-rendering-3d")]
use acacia_scripting_core::FfiLight;
#[cfg(feature = "engine-package-lighting-2d")]
use acacia_scripting_core::FfiLight2D;
#[cfg(feature = "engine-package-physics-3d")]
use acacia_scripting_core::FfiRigidbody3D;
#[cfg(any(
    feature = "engine-package-lighting-2d",
    feature = "engine-package-physics-2d"
))]
use glam::Vec2;

/// Domain-specific deferred commands (physics, render).
#[derive(Debug)]
pub enum DomainCommand {
    #[cfg(feature = "engine-package-rendering-3d")]
    SetCamera3D { entity: Entity, data: FfiCamera3D },
    #[cfg(feature = "engine-package-rendering-3d")]
    SetCameraOverlayStack {
        entity: Entity,
        overlays: Vec<Entity>,
    },
    #[cfg(feature = "engine-package-rendering-3d")]
    AddCameraOverlay { entity: Entity, overlay: Entity },
    #[cfg(feature = "engine-package-rendering-3d")]
    RemoveCameraOverlay { entity: Entity, overlay: Entity },
    #[cfg(feature = "engine-package-rendering-3d")]
    ClearCameraOverlayStack { entity: Entity },
    #[cfg(feature = "engine-package-rendering-3d")]
    SetLight { entity: Entity, data: FfiLight },
    #[cfg(feature = "engine-package-lighting-2d")]
    SetLight2D { entity: Entity, data: FfiLight2D },
    #[cfg(feature = "engine-package-lighting-2d")]
    SetShadowCaster2D { entity: Entity, shape: Vec<Vec2> },
    #[cfg(feature = "engine-package-rendering-2d")]
    SetSpriteRendererSprite { entity: Entity, sprite: AssetId },
    #[cfg(feature = "engine-package-rendering-2d")]
    SetSpriteRendererFlipX { entity: Entity, flip: bool },
    #[cfg(feature = "engine-package-rendering-2d")]
    SetSpriteRendererFlipY { entity: Entity, flip: bool },
    #[cfg(feature = "engine-package-rendering-2d")]
    SetSpriteRendererVisible { entity: Entity, visible: bool },
    #[cfg(feature = "engine-package-rendering-2d")]
    SetSpriteRendererSortingOrder { entity: Entity, order: i16 },
    #[cfg(feature = "engine-package-tilemap")]
    SetTilemapTile {
        entity: Entity,
        x: u32,
        y: u32,
        tile: Option<u16>,
    },
    #[cfg(feature = "engine-package-animation-2d")]
    PlayAnimator2D { entity: Entity, animation: AssetId },
    #[cfg(feature = "engine-package-animation-2d")]
    PauseAnimator2D { entity: Entity },
    #[cfg(feature = "engine-package-animation-2d")]
    ResumeAnimator2D { entity: Entity },
    #[cfg(feature = "engine-package-animation-2d")]
    SetAnimator2DSpeed { entity: Entity, speed: f32 },
    #[cfg(feature = "engine-package-rendering-3d")]
    SetMeshRenderer {
        entity: Entity,
        data: FfiMeshRenderer,
    },
    #[cfg(feature = "engine-package-rendering-3d")]
    SetMeshFilter { entity: Entity, data: FfiMeshFilter },
    #[cfg(feature = "engine-package-rendering-3d")]
    SetBillboardRenderer {
        entity: Entity,
        data: FfiBillboardRenderer,
    },
    #[cfg(feature = "engine-package-rendering-3d")]
    SetDecal { entity: Entity, data: FfiDecal },
    #[cfg(feature = "engine-package-physics-3d")]
    SetRigidbody3D {
        entity: Entity,
        data: FfiRigidbody3D,
    },
    #[cfg(feature = "engine-package-physics")]
    SetJoint { entity: Entity, data: FfiJoint },
    #[cfg(feature = "engine-package-physics")]
    RemoveJoint { entity: Entity },
    #[cfg(feature = "engine-package-physics-3d")]
    SetVelocity { entity: Entity, velocity: [f32; 3] },
    #[cfg(feature = "engine-package-physics-3d")]
    SetAngularVelocity { entity: Entity, velocity: [f32; 3] },
    #[cfg(feature = "engine-package-physics-3d")]
    MovePosition { entity: Entity, target: [f32; 3] },
    #[cfg(feature = "engine-package-physics-3d")]
    MoveRotation { entity: Entity, target: [f32; 4] },
    #[cfg(feature = "engine-package-physics-3d")]
    AddForce { entity: Entity, force: [f32; 3] },
    #[cfg(feature = "engine-package-physics-3d")]
    AddImpulse { entity: Entity, impulse: [f32; 3] },
    #[cfg(feature = "engine-package-physics-3d")]
    AddTorque { entity: Entity, torque: [f32; 3] },
    #[cfg(feature = "engine-package-physics-3d")]
    AddTorqueImpulse { entity: Entity, impulse: [f32; 3] },
    #[cfg(feature = "engine-package-physics-3d")]
    AddForceAtPoint {
        entity: Entity,
        force: [f32; 3],
        point: [f32; 3],
    },
    #[cfg(feature = "engine-package-physics-3d")]
    AddImpulseAtPoint {
        entity: Entity,
        impulse: [f32; 3],
        point: [f32; 3],
    },
    // --- 2D rigidbody (mirrors the 3D variants above; applied to the
    // entity's PhysicsWorlds2D world / ForceBuffer2D) ---
    #[cfg(feature = "engine-package-physics-2d")]
    SetRigidbody2D {
        entity: Entity,
        data: PendingRigidbody2D,
    },
    #[cfg(feature = "engine-package-physics-2d")]
    SetLinearVelocity2D { entity: Entity, velocity: [f32; 2] },
    #[cfg(feature = "engine-package-physics-2d")]
    SetAngularVelocity2D { entity: Entity, velocity: f32 },
    #[cfg(feature = "engine-package-physics-2d")]
    ApplyForce2D {
        entity: Entity,
        force: [f32; 2],
        mode: ForceMode2D,
    },
    #[cfg(feature = "engine-package-physics-2d")]
    ApplyTorque2D { entity: Entity, torque: f32 },
    #[cfg(feature = "engine-package-physics-2d")]
    ApplyTorqueImpulse2D { entity: Entity, impulse: f32 },
    // ApplyForceAtPoint2D and ApplyImpulseAtPoint2D are intentionally separate
    // variants (not unified under ApplyForce2D{mode}) because ForceBuffer2D
    // exposes add_force_at_point / add_impulse_at_point as distinct methods
    // and the at-point variants cannot be mode-unified without losing the point.
    #[cfg(feature = "engine-package-physics-2d")]
    ApplyForceAtPoint2D {
        entity: Entity,
        force: [f32; 2],
        point: [f32; 2],
    },
    #[cfg(feature = "engine-package-physics-2d")]
    ApplyImpulseAtPoint2D {
        entity: Entity,
        impulse: [f32; 2],
        point: [f32; 2],
    },
    #[cfg(feature = "engine-package-physics-2d")]
    WakeUp2D { entity: Entity },
    // Animation
    #[cfg(feature = "engine-package-animation-3d")]
    SetAnimator3DFloat {
        entity: Entity,
        name: String,
        value: f32,
    },
    #[cfg(feature = "engine-package-animation-3d")]
    SetAnimator3DBool {
        entity: Entity,
        name: String,
        value: bool,
    },
    #[cfg(feature = "engine-package-animation-3d")]
    SetAnimator3DInt {
        entity: Entity,
        name: String,
        value: i32,
    },
    #[cfg(feature = "engine-package-animation-3d")]
    SetAnimator3DTrigger { entity: Entity, name: String },
    #[cfg(feature = "engine-package-animation-3d")]
    SetAnimator3DVec3 {
        entity: Entity,
        name: String,
        value: [f32; 3],
    },
    #[cfg(feature = "engine-package-animation-3d")]
    SetAnimator3DSpeed { entity: Entity, speed: f32 },
    #[cfg(feature = "engine-package-animation-3d")]
    SetAnimator3DEnabled { entity: Entity, enabled: bool },
    #[cfg(feature = "engine-package-animation-3d")]
    SetAnimator3DRootMotionMode {
        entity: Entity,
        mode: RootMotionMode,
    },
    #[cfg(feature = "engine-package-animation-3d")]
    PlayMontage {
        entity: Entity,
        montage_id: acacia_core::AssetId,
        speed: f32,
    },
    #[cfg(feature = "engine-package-animation-3d")]
    StopMontage { entity: Entity, handle: u64 },
    #[cfg(feature = "engine-package-animation-3d")]
    MontageJumpToSection {
        entity: Entity,
        handle: u64,
        section: String,
    },
}

#[cfg(feature = "engine-package-rendering-3d")]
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
#[cfg(feature = "engine-package-physics-2d")]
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
    let _ = world;

    for cmd in commands {
        match cmd {
            #[cfg(feature = "engine-package-rendering-3d")]
            DomainCommand::SetCamera3D { entity, data } => {
                if world.is_alive(entity) {
                    if let Ok(cam) = crate::ffi::camera::camera_from_ffi(data) {
                        world.add_component(entity, cam);
                    }
                }
            }
            #[cfg(feature = "engine-package-rendering-3d")]
            DomainCommand::SetCameraOverlayStack { entity, overlays } => {
                if world.is_alive(entity) {
                    ensure_camera_overlay_stack(world).set_overlays(entity, overlays);
                }
            }
            #[cfg(feature = "engine-package-rendering-3d")]
            DomainCommand::AddCameraOverlay { entity, overlay } => {
                if world.is_alive(entity) && world.is_alive(overlay) {
                    ensure_camera_overlay_stack(world).add_overlay(entity, overlay);
                }
            }
            #[cfg(feature = "engine-package-rendering-3d")]
            DomainCommand::RemoveCameraOverlay { entity, overlay } => {
                if world.is_alive(entity) {
                    ensure_camera_overlay_stack(world).remove_overlay(entity, overlay);
                }
            }
            #[cfg(feature = "engine-package-rendering-3d")]
            DomainCommand::ClearCameraOverlayStack { entity } => {
                if world.is_alive(entity) {
                    ensure_camera_overlay_stack(world).clear(entity);
                }
            }
            #[cfg(feature = "engine-package-rendering-3d")]
            DomainCommand::SetLight { entity, data } => {
                if world.is_alive(entity) {
                    if crate::ffi::light::validate_light(&data).is_ok() {
                        crate::ffi::light::write_light(world, entity, &data);
                    }
                }
            }
            #[cfg(feature = "engine-package-lighting-2d")]
            DomainCommand::SetLight2D { entity, data } => {
                if world.is_alive(entity) {
                    if crate::ffi::light2d::validate_light2d(&data).is_ok() {
                        crate::ffi::light2d::write_light2d(world, entity, &data);
                    }
                }
            }
            #[cfg(feature = "engine-package-lighting-2d")]
            DomainCommand::SetShadowCaster2D { entity, shape } => {
                if world.is_alive(entity) {
                    if let Some(sc) =
                        world.get_component_mut::<acacia_light2d::ShadowCaster2D>(entity)
                    {
                        sc.shape = shape;
                    }
                }
            }
            #[cfg(feature = "engine-package-rendering-2d")]
            DomainCommand::SetSpriteRendererSprite { entity, sprite } => {
                if world.is_alive(entity) {
                    crate::ffi::sprite_renderer::write_sprite_renderer_sprite(
                        world, entity, sprite,
                    );
                }
            }
            #[cfg(feature = "engine-package-rendering-2d")]
            DomainCommand::SetSpriteRendererFlipX { entity, flip } => {
                if world.is_alive(entity) {
                    if let Some(renderer) =
                        world.get_component_mut::<acacia_sprite::SpriteRenderer2D>(entity)
                    {
                        renderer.flags.set(acacia_sprite::FLAG_FLIP_X, flip);
                    }
                }
            }
            #[cfg(feature = "engine-package-rendering-2d")]
            DomainCommand::SetSpriteRendererFlipY { entity, flip } => {
                if world.is_alive(entity) {
                    if let Some(renderer) =
                        world.get_component_mut::<acacia_sprite::SpriteRenderer2D>(entity)
                    {
                        renderer.flags.set(acacia_sprite::FLAG_FLIP_Y, flip);
                    }
                }
            }
            #[cfg(feature = "engine-package-rendering-2d")]
            DomainCommand::SetSpriteRendererVisible { entity, visible } => {
                if world.is_alive(entity) {
                    if let Some(renderer) =
                        world.get_component_mut::<acacia_sprite::SpriteRenderer2D>(entity)
                    {
                        renderer.flags.set(acacia_sprite::FLAG_VISIBLE, visible);
                    }
                }
            }
            #[cfg(feature = "engine-package-rendering-2d")]
            DomainCommand::SetSpriteRendererSortingOrder { entity, order } => {
                if world.is_alive(entity) {
                    if let Some(renderer) =
                        world.get_component_mut::<acacia_sprite::SpriteRenderer2D>(entity)
                    {
                        renderer.order_in_layer = order;
                    }
                }
            }
            #[cfg(feature = "engine-package-tilemap")]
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
            #[cfg(feature = "engine-package-animation-2d")]
            DomainCommand::PlayAnimator2D { entity, animation } => {
                if world.is_alive(entity) {
                    crate::ffi::animator2d::write_play(world, entity, animation);
                }
            }
            #[cfg(feature = "engine-package-animation-2d")]
            DomainCommand::PauseAnimator2D { entity } => {
                if world.is_alive(entity) {
                    crate::ffi::animator2d::write_pause(world, entity);
                }
            }
            #[cfg(feature = "engine-package-animation-2d")]
            DomainCommand::ResumeAnimator2D { entity } => {
                if world.is_alive(entity) {
                    crate::ffi::animator2d::write_resume(world, entity);
                }
            }
            #[cfg(feature = "engine-package-animation-2d")]
            DomainCommand::SetAnimator2DSpeed { entity, speed } => {
                if world.is_alive(entity) {
                    crate::ffi::animator2d::write_speed(world, entity, speed);
                }
            }
            #[cfg(feature = "engine-package-rendering-3d")]
            DomainCommand::SetMeshRenderer { entity, data } => {
                if world.is_alive(entity) {
                    crate::ffi::mesh_renderer::write_mesh_renderer(world, entity, &data);
                }
            }
            #[cfg(feature = "engine-package-rendering-3d")]
            DomainCommand::SetMeshFilter { entity, data } => {
                if world.is_alive(entity) {
                    crate::ffi::mesh_renderer::write_mesh_filter(world, entity, &data);
                }
            }
            #[cfg(feature = "engine-package-rendering-3d")]
            DomainCommand::SetBillboardRenderer { entity, data } => {
                if world.is_alive(entity) {
                    crate::ffi::mesh_renderer::write_billboard_renderer(world, entity, &data);
                }
            }
            #[cfg(feature = "engine-package-rendering-3d")]
            DomainCommand::SetDecal { entity, data } => {
                if world.is_alive(entity) {
                    crate::ffi::mesh_renderer::write_decal(world, entity, &data);
                }
            }
            #[cfg(feature = "engine-package-physics-3d")]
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
            #[cfg(feature = "engine-package-physics")]
            DomainCommand::SetJoint { entity, data } => {
                if world.is_alive(entity) {
                    crate::ffi::joints::write_joint(world, entity, data);
                }
            }
            #[cfg(feature = "engine-package-physics")]
            DomainCommand::RemoveJoint { entity } => {
                if world.is_alive(entity) {
                    crate::ffi::joints::remove_joint(world, entity);
                }
            }
            #[cfg(feature = "engine-package-physics-3d")]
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
            #[cfg(feature = "engine-package-physics-3d")]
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
            #[cfg(feature = "engine-package-physics-3d")]
            DomainCommand::MovePosition { entity, target } => {
                if world.is_alive(entity) {
                    if let Some(pw) = world.get_resource_mut::<acacia_physics::PhysicsWorld>() {
                        pw.move_position(entity, glam::Vec3::new(target[0], target[1], target[2]));
                    }
                }
            }
            #[cfg(feature = "engine-package-physics-3d")]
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
            #[cfg(feature = "engine-package-physics-3d")]
            DomainCommand::AddForce { entity, force } => {
                if world.is_alive(entity) {
                    if let Some(buf) = world.get_resource_mut::<acacia_physics::ForceBuffer>() {
                        buf.add_force(entity, glam::Vec3::new(force[0], force[1], force[2]));
                    }
                }
            }
            #[cfg(feature = "engine-package-physics-3d")]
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
            #[cfg(feature = "engine-package-physics-3d")]
            DomainCommand::AddTorque { entity, torque } => {
                if world.is_alive(entity) {
                    if let Some(buf) = world.get_resource_mut::<acacia_physics::ForceBuffer>() {
                        buf.add_torque(entity, glam::Vec3::new(torque[0], torque[1], torque[2]));
                    }
                }
            }
            #[cfg(feature = "engine-package-physics-3d")]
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
            #[cfg(feature = "engine-package-physics-3d")]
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
            #[cfg(feature = "engine-package-physics-3d")]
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
            #[cfg(feature = "engine-package-physics-2d")]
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
            #[cfg(feature = "engine-package-physics-2d")]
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
            #[cfg(feature = "engine-package-physics-2d")]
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
            #[cfg(feature = "engine-package-physics-2d")]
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
            #[cfg(feature = "engine-package-physics-2d")]
            DomainCommand::ApplyTorque2D { entity, torque } => {
                if world.is_alive(entity) {
                    if let Some(buf) =
                        world.get_resource_mut::<acacia_physics2d::resources::ForceBuffer2D>()
                    {
                        buf.add_torque(entity, torque);
                    }
                }
            }
            #[cfg(feature = "engine-package-physics-2d")]
            DomainCommand::ApplyTorqueImpulse2D { entity, impulse } => {
                if world.is_alive(entity) {
                    if let Some(buf) =
                        world.get_resource_mut::<acacia_physics2d::resources::ForceBuffer2D>()
                    {
                        buf.add_torque_impulse(entity, impulse);
                    }
                }
            }
            #[cfg(feature = "engine-package-physics-2d")]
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
            #[cfg(feature = "engine-package-physics-2d")]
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
            #[cfg(feature = "engine-package-physics-2d")]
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
            #[cfg(feature = "engine-package-animation-3d")]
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
            #[cfg(feature = "engine-package-animation-3d")]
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
            #[cfg(feature = "engine-package-animation-3d")]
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
            #[cfg(feature = "engine-package-animation-3d")]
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
            #[cfg(feature = "engine-package-animation-3d")]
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
            #[cfg(feature = "engine-package-animation-3d")]
            DomainCommand::SetAnimator3DSpeed { entity, speed } => {
                if world.is_alive(entity) {
                    if let Some(animator) =
                        world.get_component_mut::<acacia_animation::components::Animator3D>(entity)
                    {
                        animator.speed = speed;
                    }
                }
            }
            #[cfg(feature = "engine-package-animation-3d")]
            DomainCommand::SetAnimator3DEnabled { entity, enabled } => {
                if world.is_alive(entity) {
                    if let Some(animator) =
                        world.get_component_mut::<acacia_animation::components::Animator3D>(entity)
                    {
                        animator.enabled = enabled;
                    }
                }
            }
            #[cfg(feature = "engine-package-animation-3d")]
            DomainCommand::SetAnimator3DRootMotionMode { entity, mode } => {
                if world.is_alive(entity) {
                    if let Some(animator) =
                        world.get_component_mut::<acacia_animation::components::Animator3D>(entity)
                    {
                        animator.root_motion_mode = mode;
                    }
                }
            }
            #[cfg(feature = "engine-package-animation-3d")]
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
            #[cfg(feature = "engine-package-animation-3d")]
            DomainCommand::StopMontage { entity, handle } => {
                if world.is_alive(entity) {
                    if let Some(animator) =
                        world.get_component_mut::<acacia_animation::components::Animator3D>(entity)
                    {
                        animator.montage_stop(acacia_animation::MontageHandle::from_raw(handle));
                    }
                }
            }
            #[cfg(feature = "engine-package-animation-3d")]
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

#[cfg(all(test, feature = "engine-package-rendering-3d"))]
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
