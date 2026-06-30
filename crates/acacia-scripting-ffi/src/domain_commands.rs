use std::cell::RefCell;

#[cfg(feature = "acacia-animation")]
#[path = "domain_commands/animation.rs"]
mod animation;
#[cfg(feature = "internal-physics")]
#[path = "domain_commands/joints.rs"]
mod joints;
#[cfg(feature = "acacia-physics2d")]
#[path = "domain_commands/physics2d.rs"]
mod physics2d;
#[cfg(feature = "acacia-physics3d")]
#[path = "domain_commands/physics3d.rs"]
mod physics3d;
#[cfg(feature = "acacia-render2d")]
#[path = "domain_commands/render2d.rs"]
mod render2d;
#[cfg(feature = "acacia-render3d")]
#[path = "domain_commands/render3d.rs"]
mod render3d;

#[cfg(feature = "acacia-render3d")]
use crate::ffi::camera::FfiCamera3D;
#[cfg(feature = "acacia-render3d")]
use crate::ffi::mesh_renderer::{FfiBillboardRenderer, FfiDecal, FfiMeshFilter, FfiMeshRenderer};
#[cfg(feature = "acacia-animation")]
use acacia_animation::root_motion::RootMotionMode;
#[cfg(feature = "acacia-render2d")]
use acacia_core::AssetId;
#[cfg(any(
    feature = "acacia-render3d",
    feature = "acacia-render2d",
    feature = "acacia-render2d",
    feature = "acacia-render2d",
    feature = "acacia-animation",
    feature = "internal-physics",
    feature = "acacia-physics2d",
    feature = "acacia-physics3d",
    feature = "acacia-animation",
))]
use acacia_core::Entity;
#[cfg(feature = "acacia-physics2d")]
use acacia_physics2d::ForceMode2D;
#[cfg(feature = "acacia-physics2d")]
use acacia_scripting_core::script_commands::PendingRigidbody2D;
#[cfg(feature = "internal-physics")]
use acacia_scripting_core::FfiJoint;
#[cfg(feature = "acacia-render3d")]
use acacia_scripting_core::FfiLight;
#[cfg(feature = "acacia-render2d")]
use acacia_scripting_core::FfiLight2D;
#[cfg(feature = "acacia-physics3d")]
use acacia_scripting_core::FfiRigidbody3D;
#[cfg(feature = "acacia-render2d")]
use glam::Vec2;

/// Domain-specific deferred commands (physics, render).
#[derive(Debug)]
pub enum DomainCommand {
    #[cfg(feature = "acacia-render3d")]
    SetCamera3D { entity: Entity, data: FfiCamera3D },
    #[cfg(feature = "acacia-render3d")]
    SetCameraOverlayStack {
        entity: Entity,
        overlays: Vec<Entity>,
    },
    #[cfg(feature = "acacia-render3d")]
    AddCameraOverlay { entity: Entity, overlay: Entity },
    #[cfg(feature = "acacia-render3d")]
    RemoveCameraOverlay { entity: Entity, overlay: Entity },
    #[cfg(feature = "acacia-render3d")]
    ClearCameraOverlayStack { entity: Entity },
    #[cfg(feature = "acacia-render3d")]
    SetLight { entity: Entity, data: FfiLight },
    #[cfg(feature = "acacia-render2d")]
    SetLight2D { entity: Entity, data: FfiLight2D },
    #[cfg(feature = "acacia-render2d")]
    SetShadowCaster2D { entity: Entity, shape: Vec<Vec2> },
    #[cfg(feature = "acacia-render2d")]
    SetSpriteRendererSprite { entity: Entity, sprite: AssetId },
    #[cfg(feature = "acacia-render2d")]
    SetSpriteRendererFlipX { entity: Entity, flip: bool },
    #[cfg(feature = "acacia-render2d")]
    SetSpriteRendererFlipY { entity: Entity, flip: bool },
    #[cfg(feature = "acacia-render2d")]
    SetSpriteRendererVisible { entity: Entity, visible: bool },
    #[cfg(feature = "acacia-render2d")]
    SetSpriteRendererSortingOrder { entity: Entity, order: i16 },
    #[cfg(feature = "acacia-render2d")]
    SetTilemapTile {
        entity: Entity,
        x: u32,
        y: u32,
        tile: Option<u16>,
    },
    #[cfg(all(feature = "acacia-animation", feature = "acacia-render2d"))]
    PlayAnimator2D { entity: Entity, animation: AssetId },
    #[cfg(all(feature = "acacia-animation", feature = "acacia-render2d"))]
    PauseAnimator2D { entity: Entity },
    #[cfg(all(feature = "acacia-animation", feature = "acacia-render2d"))]
    ResumeAnimator2D { entity: Entity },
    #[cfg(all(feature = "acacia-animation", feature = "acacia-render2d"))]
    SetAnimator2DSpeed { entity: Entity, speed: f32 },
    #[cfg(feature = "acacia-render3d")]
    SetMeshRenderer {
        entity: Entity,
        data: FfiMeshRenderer,
    },
    #[cfg(feature = "acacia-render3d")]
    SetMeshFilter { entity: Entity, data: FfiMeshFilter },
    #[cfg(feature = "acacia-render3d")]
    SetBillboardRenderer {
        entity: Entity,
        data: FfiBillboardRenderer,
    },
    #[cfg(feature = "acacia-render3d")]
    SetDecal { entity: Entity, data: FfiDecal },
    #[cfg(feature = "acacia-physics3d")]
    SetRigidbody3D {
        entity: Entity,
        data: FfiRigidbody3D,
    },
    #[cfg(feature = "internal-physics")]
    SetJoint { entity: Entity, data: FfiJoint },
    #[cfg(feature = "internal-physics")]
    RemoveJoint { entity: Entity },
    #[cfg(feature = "acacia-physics3d")]
    SetVelocity { entity: Entity, velocity: [f32; 3] },
    #[cfg(feature = "acacia-physics3d")]
    SetAngularVelocity { entity: Entity, velocity: [f32; 3] },
    #[cfg(feature = "acacia-physics3d")]
    MovePosition { entity: Entity, target: [f32; 3] },
    #[cfg(feature = "acacia-physics3d")]
    MoveRotation { entity: Entity, target: [f32; 4] },
    #[cfg(feature = "acacia-physics3d")]
    AddForce { entity: Entity, force: [f32; 3] },
    #[cfg(feature = "acacia-physics3d")]
    AddImpulse { entity: Entity, impulse: [f32; 3] },
    #[cfg(feature = "acacia-physics3d")]
    AddTorque { entity: Entity, torque: [f32; 3] },
    #[cfg(feature = "acacia-physics3d")]
    AddTorqueImpulse { entity: Entity, impulse: [f32; 3] },
    #[cfg(feature = "acacia-physics3d")]
    AddForceAtPoint {
        entity: Entity,
        force: [f32; 3],
        point: [f32; 3],
    },
    #[cfg(feature = "acacia-physics3d")]
    AddImpulseAtPoint {
        entity: Entity,
        impulse: [f32; 3],
        point: [f32; 3],
    },
    // --- 2D rigidbody (mirrors the 3D variants above; applied to the
    // entity's PhysicsWorlds2D world / ForceBuffer2D) ---
    #[cfg(feature = "acacia-physics2d")]
    SetRigidbody2D {
        entity: Entity,
        data: PendingRigidbody2D,
    },
    #[cfg(feature = "acacia-physics2d")]
    SetLinearVelocity2D { entity: Entity, velocity: [f32; 2] },
    #[cfg(feature = "acacia-physics2d")]
    SetAngularVelocity2D { entity: Entity, velocity: f32 },
    #[cfg(feature = "acacia-physics2d")]
    ApplyForce2D {
        entity: Entity,
        force: [f32; 2],
        mode: ForceMode2D,
    },
    #[cfg(feature = "acacia-physics2d")]
    ApplyTorque2D { entity: Entity, torque: f32 },
    #[cfg(feature = "acacia-physics2d")]
    ApplyTorqueImpulse2D { entity: Entity, impulse: f32 },
    // ApplyForceAtPoint2D and ApplyImpulseAtPoint2D are intentionally separate
    // variants (not unified under ApplyForce2D{mode}) because ForceBuffer2D
    // exposes add_force_at_point / add_impulse_at_point as distinct methods
    // and the at-point variants cannot be mode-unified without losing the point.
    #[cfg(feature = "acacia-physics2d")]
    ApplyForceAtPoint2D {
        entity: Entity,
        force: [f32; 2],
        point: [f32; 2],
    },
    #[cfg(feature = "acacia-physics2d")]
    ApplyImpulseAtPoint2D {
        entity: Entity,
        impulse: [f32; 2],
        point: [f32; 2],
    },
    #[cfg(feature = "acacia-physics2d")]
    WakeUp2D { entity: Entity },
    // Animation
    #[cfg(feature = "acacia-animation")]
    SetAnimator3DFloat {
        entity: Entity,
        name: String,
        value: f32,
    },
    #[cfg(feature = "acacia-animation")]
    SetAnimator3DBool {
        entity: Entity,
        name: String,
        value: bool,
    },
    #[cfg(feature = "acacia-animation")]
    SetAnimator3DInt {
        entity: Entity,
        name: String,
        value: i32,
    },
    #[cfg(feature = "acacia-animation")]
    SetAnimator3DTrigger { entity: Entity, name: String },
    #[cfg(feature = "acacia-animation")]
    SetAnimator3DVec3 {
        entity: Entity,
        name: String,
        value: [f32; 3],
    },
    #[cfg(feature = "acacia-animation")]
    SetAnimator3DSpeed { entity: Entity, speed: f32 },
    #[cfg(feature = "acacia-animation")]
    SetAnimator3DEnabled { entity: Entity, enabled: bool },
    #[cfg(feature = "acacia-animation")]
    SetAnimator3DRootMotionMode {
        entity: Entity,
        mode: RootMotionMode,
    },
    #[cfg(feature = "acacia-animation")]
    PlayMontage {
        entity: Entity,
        montage_id: acacia_core::AssetId,
        speed: f32,
    },
    #[cfg(feature = "acacia-animation")]
    StopMontage { entity: Entity, handle: u64 },
    #[cfg(feature = "acacia-animation")]
    MontageJumpToSection {
        entity: Entity,
        handle: u64,
        section: String,
    },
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

/// Apply domain commands to the world.
pub fn apply_domain_commands(world: &mut acacia_ecs::World, commands: Vec<DomainCommand>) {
    for cmd in commands {
        apply_domain_command(world, cmd);
    }
}

fn apply_domain_command(world: &mut acacia_ecs::World, cmd: DomainCommand) {
    let _ = world;
    #[allow(unused_mut, unused_variables)]
    let mut cmd = cmd;

    #[cfg(feature = "acacia-render3d")]
    {
        cmd = match render3d::apply(world, cmd) {
            Some(cmd) => cmd,
            None => return,
        };
    }
    #[cfg(feature = "acacia-render2d")]
    {
        cmd = match render2d::apply(world, cmd) {
            Some(cmd) => cmd,
            None => return,
        };
    }
    #[cfg(feature = "internal-physics")]
    {
        cmd = match joints::apply(world, cmd) {
            Some(cmd) => cmd,
            None => return,
        };
    }
    #[cfg(feature = "acacia-physics3d")]
    {
        cmd = match physics3d::apply(world, cmd) {
            Some(cmd) => cmd,
            None => return,
        };
    }
    #[cfg(feature = "acacia-physics2d")]
    {
        cmd = match physics2d::apply(world, cmd) {
            Some(cmd) => cmd,
            None => return,
        };
    }
    #[cfg(feature = "acacia-animation")]
    {
        cmd = match animation::apply(world, cmd) {
            Some(cmd) => cmd,
            None => return,
        };
    }

    let _ = cmd;
}

/// Flush all buffered domain commands.
pub fn flush_domain_commands(world: &mut acacia_ecs::World) {
    let commands = take_domain_commands();
    apply_domain_commands(world, commands);
}

#[cfg(all(test, feature = "acacia-render3d"))]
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
