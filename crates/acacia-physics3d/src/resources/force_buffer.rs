use acacia_core::Entity;
use acacia_ecs::Resource;
use glam::Vec3;

#[derive(Debug, Clone, PartialEq)]
pub enum ForceEntry3D {
    Force {
        entity: Entity,
        force: Vec3,
    },
    Impulse {
        entity: Entity,
        impulse: Vec3,
    },
    Torque {
        entity: Entity,
        torque: Vec3,
    },
    TorqueImpulse {
        entity: Entity,
        impulse: Vec3,
    },
    ForceAtPoint {
        entity: Entity,
        force: Vec3,
        point: Vec3,
    },
    ImpulseAtPoint {
        entity: Entity,
        impulse: Vec3,
        point: Vec3,
    },
}

#[derive(Debug, Clone, Default)]
pub struct ForceBuffer3D {
    entries: Vec<ForceEntry3D>,
}

impl ForceBuffer3D {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add_force(&mut self, entity: Entity, force: Vec3) {
        self.entries.push(ForceEntry3D::Force { entity, force });
    }

    pub fn add_impulse(&mut self, entity: Entity, impulse: Vec3) {
        self.entries.push(ForceEntry3D::Impulse { entity, impulse });
    }

    pub fn add_torque(&mut self, entity: Entity, torque: Vec3) {
        self.entries.push(ForceEntry3D::Torque { entity, torque });
    }

    pub fn add_torque_impulse(&mut self, entity: Entity, impulse: Vec3) {
        self.entries
            .push(ForceEntry3D::TorqueImpulse { entity, impulse });
    }

    pub fn add_force_at_point(&mut self, entity: Entity, force: Vec3, point: Vec3) {
        self.entries.push(ForceEntry3D::ForceAtPoint {
            entity,
            force,
            point,
        });
    }

    pub fn add_impulse_at_point(&mut self, entity: Entity, impulse: Vec3, point: Vec3) {
        self.entries.push(ForceEntry3D::ImpulseAtPoint {
            entity,
            impulse,
            point,
        });
    }

    pub fn drain(&mut self) -> Vec<ForceEntry3D> {
        let mut drained = Vec::with_capacity(self.entries.len());
        drained.append(&mut self.entries);
        drained
    }

    pub(crate) fn drain_entries(&mut self) -> std::vec::Drain<'_, ForceEntry3D> {
        self.entries.drain(..)
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

impl Resource for ForceBuffer3D {}

#[cfg(test)]
#[path = "../tests/resources/force_buffer/mod.rs"]
mod tests;
