use acacia_core::Entity;
use acacia_scripting_core::FfiRigidbody3D;

#[derive(Debug)]
pub enum Physics3dCommand {
    SetRigidbody3D {
        entity: Entity,
        data: FfiRigidbody3D,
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
}
