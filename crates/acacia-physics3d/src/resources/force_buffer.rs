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
        drained.extend(self.entries.drain(..));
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
mod tests {
    use super::*;

    #[test]
    fn force_buffer_empty_by_default() {
        let buffer = ForceBuffer3D::new();
        assert!(buffer.is_empty());
        assert_eq!(buffer.len(), 0);
    }

    #[test]
    fn add_force_entries() {
        let mut buffer = ForceBuffer3D::new();
        let e = Entity::new(1, 1);
        buffer.add_force(e, Vec3::new(0.0, 10.0, 0.0));
        buffer.add_impulse(e, Vec3::X);
        buffer.add_torque(e, Vec3::Z);
        assert_eq!(buffer.len(), 3);
    }

    #[test]
    fn drain_clears_buffer() {
        let mut buffer = ForceBuffer3D::new();
        buffer.entries.reserve(4);
        let capacity = buffer.entries.capacity();
        let e = Entity::new(1, 1);
        buffer.add_force(e, Vec3::Y);
        let entries = buffer.drain();
        assert_eq!(entries.len(), 1);
        assert!(buffer.is_empty());
        assert_eq!(buffer.entries.capacity(), capacity);
    }

    #[test]
    fn drain_entries_reuses_internal_capacity() {
        let mut buffer = ForceBuffer3D::new();
        buffer.entries.reserve(4);
        let capacity = buffer.entries.capacity();
        let e = Entity::new(1, 1);
        buffer.add_force(e, Vec3::Y);
        buffer.add_impulse(e, Vec3::X);

        let drained: Vec<_> = buffer.drain_entries().collect();

        assert_eq!(drained.len(), 2);
        assert!(buffer.is_empty());
        assert_eq!(buffer.entries.capacity(), capacity);
    }

    #[test]
    fn force_at_point() {
        let mut buffer = ForceBuffer3D::new();
        let e = Entity::new(1, 1);
        buffer.add_force_at_point(e, Vec3::new(0.0, 10.0, 0.0), Vec3::new(1.0, 0.0, 0.0));
        assert_eq!(buffer.len(), 1);
        let entries = buffer.drain();
        assert!(matches!(&entries[0], ForceEntry3D::ForceAtPoint { .. }));
    }

    #[test]
    fn impulse_at_point() {
        let mut buffer = ForceBuffer3D::new();
        let e = Entity::new(1, 1);
        buffer.add_impulse_at_point(e, Vec3::new(5.0, 0.0, 0.0), Vec3::ZERO);
        let entries = buffer.drain();
        assert!(matches!(&entries[0], ForceEntry3D::ImpulseAtPoint { .. }));
    }

    #[test]
    fn torque_impulse() {
        let mut buffer = ForceBuffer3D::new();
        let e = Entity::new(1, 1);
        buffer.add_torque_impulse(e, Vec3::new(0.0, 1.0, 0.0));
        let entries = buffer.drain();
        assert!(matches!(&entries[0], ForceEntry3D::TorqueImpulse { .. }));
    }
}
