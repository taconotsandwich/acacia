use acacia_core::Entity;
use acacia_physics2d::ForceMode2D;
use acacia_scripting_core::script_commands::PendingRigidbody2D;

#[derive(Debug)]
pub enum Physics2dCommand {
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
    // ForceBuffer2D exposes at-point force and impulse APIs as separate
    // operations, so these stay distinct instead of being folded into mode.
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
}
