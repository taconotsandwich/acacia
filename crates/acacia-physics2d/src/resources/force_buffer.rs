//! `ForceBuffer2D` — frame-coherent force/impulse/torque commands.
//!
//! Mirrors the 3D `ForceBuffer` shape, with 2D-appropriate types (scalar
//! torque, `Vec2` forces/points). Entries are drained by `physics_step_2d`
//! before the rapier step.

use acacia_core::Entity;
use acacia_ecs::Resource;
use glam::Vec2;

use crate::components::ForceMode2D;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ForceEntry2D {
    Force {
        entity: Entity,
        force: Vec2,
    },
    Impulse {
        entity: Entity,
        impulse: Vec2,
    },
    Torque {
        entity: Entity,
        torque: f32,
    },
    TorqueImpulse {
        entity: Entity,
        impulse: f32,
    },
    ForceAtPoint {
        entity: Entity,
        force: Vec2,
        point: Vec2,
    },
    ImpulseAtPoint {
        entity: Entity,
        impulse: Vec2,
        point: Vec2,
    },
}

impl ForceEntry2D {
    pub fn entity(&self) -> Entity {
        match *self {
            Self::Force { entity, .. }
            | Self::Impulse { entity, .. }
            | Self::Torque { entity, .. }
            | Self::TorqueImpulse { entity, .. }
            | Self::ForceAtPoint { entity, .. }
            | Self::ImpulseAtPoint { entity, .. } => entity,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct ForceBuffer2D {
    entries: Vec<ForceEntry2D>,
}

impl ForceBuffer2D {
    pub fn new() -> Self {
        Self::default()
    }

    /// Spec-aligned entry point — dispatches `ForceMode2D` to either
    /// `add_force` or `add_impulse`.
    pub fn add(&mut self, entity: Entity, force: Vec2, mode: ForceMode2D) {
        match mode {
            ForceMode2D::Force => self.add_force(entity, force),
            ForceMode2D::Impulse => self.add_impulse(entity, force),
        }
    }

    pub fn add_force(&mut self, entity: Entity, force: Vec2) {
        self.entries.push(ForceEntry2D::Force { entity, force });
    }

    pub fn add_impulse(&mut self, entity: Entity, impulse: Vec2) {
        self.entries.push(ForceEntry2D::Impulse { entity, impulse });
    }

    pub fn add_torque(&mut self, entity: Entity, torque: f32) {
        self.entries.push(ForceEntry2D::Torque { entity, torque });
    }

    pub fn add_torque_impulse(&mut self, entity: Entity, impulse: f32) {
        self.entries
            .push(ForceEntry2D::TorqueImpulse { entity, impulse });
    }

    pub fn add_force_at_point(&mut self, entity: Entity, force: Vec2, point: Vec2) {
        self.entries.push(ForceEntry2D::ForceAtPoint {
            entity,
            force,
            point,
        });
    }

    pub fn add_impulse_at_point(&mut self, entity: Entity, impulse: Vec2, point: Vec2) {
        self.entries.push(ForceEntry2D::ImpulseAtPoint {
            entity,
            impulse,
            point,
        });
    }

    pub fn drain(&mut self) -> Vec<ForceEntry2D> {
        let mut drained = Vec::with_capacity(self.entries.len());
        drained.append(&mut self.entries);
        drained
    }

    pub(crate) fn drain_entries(&mut self) -> std::vec::Drain<'_, ForceEntry2D> {
        self.entries.drain(..)
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

impl Resource for ForceBuffer2D {}

#[cfg(test)]
#[path = "../tests/resources/force_buffer/mod.rs"]
mod tests;
