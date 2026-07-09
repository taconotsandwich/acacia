use acacia_core::Entity;
use acacia_ecs::Event;
use glam::Vec3;
use smallvec::SmallVec;

#[derive(Debug, Clone, PartialEq)]
pub struct ContactPoint3D {
    pub position: Vec3,
    pub normal: Vec3,
    pub penetration: f32,
    pub impulse: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CollisionEventKind3D {
    Enter,
    Stay,
    Exit,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CollisionEvent3D {
    pub entity_a: Entity,
    pub entity_b: Entity,
    pub kind: CollisionEventKind3D,
    pub contact_points: SmallVec<[ContactPoint3D; 4]>,
    pub total_normal_impulse: f32,
    pub total_tangent_impulse: Vec3,
}

impl Event for CollisionEvent3D {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TriggerEventKind3D {
    Enter,
    Stay,
    Exit,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TriggerEvent3D {
    pub entity_a: Entity,
    pub entity_b: Entity,
    pub kind: TriggerEventKind3D,
}

impl Event for TriggerEvent3D {}

#[derive(Debug, Clone, PartialEq)]
pub struct JointBrokenEvent3D {
    pub joint_entity: Entity,
    pub body_a: Entity,
    pub body_b: Entity,
    pub breaking_force: f32,
    pub breaking_torque: f32,
}

impl Event for JointBrokenEvent3D {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collision_event_with_contacts() {
        let e = CollisionEvent3D {
            entity_a: Entity::new(1, 1),
            entity_b: Entity::new(2, 1),
            kind: CollisionEventKind3D::Enter,
            contact_points: SmallVec::from_vec(vec![ContactPoint3D {
                position: Vec3::new(0.0, 1.0, 0.0),
                normal: Vec3::Y,
                penetration: 0.01,
                impulse: 5.0,
            }]),
            total_normal_impulse: 5.0,
            total_tangent_impulse: Vec3::ZERO,
        };
        assert_eq!(e.contact_points.len(), 1);
    }

    #[test]
    fn trigger_event_kinds() {
        assert_ne!(TriggerEventKind3D::Enter, TriggerEventKind3D::Exit);
    }

    #[test]
    fn joint_broken_event() {
        let e = JointBrokenEvent3D {
            joint_entity: Entity::new(3, 1),
            body_a: Entity::new(1, 1),
            body_b: Entity::new(2, 1),
            breaking_force: 100.0,
            breaking_torque: 50.0,
        };
        assert_eq!(e.breaking_force, 100.0);
    }
}
