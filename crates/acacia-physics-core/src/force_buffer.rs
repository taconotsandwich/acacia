//! Frame-coherent force, impulse, and torque buffers shared across 2D and 3D physics.

use acacia_core::Entity;
use acacia_ecs::Resource;
use serde::{Deserialize, Serialize};

/// Force application mode used by [`ForceBuffer::add`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ForceMode {
    #[default]
    Force,
    Impulse,
}

/// Queued force/impulse/torque entry parameterized by linear vector `V` and torque `T`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ForceEntry<V, T> {
    Force { entity: Entity, force: V },
    Impulse { entity: Entity, impulse: V },
    Torque { entity: Entity, torque: T },
    TorqueImpulse { entity: Entity, impulse: T },
    ForceAtPoint { entity: Entity, force: V, point: V },
    ImpulseAtPoint { entity: Entity, impulse: V, point: V },
}

impl<V, T> ForceEntry<V, T> {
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

/// ECS resource buffering force and impulse commands until the next physics step.
#[derive(Debug, Clone)]
pub struct ForceBuffer<V, T> {
    entries: Vec<ForceEntry<V, T>>,
}

impl<V, T> Default for ForceBuffer<V, T> {
    fn default() -> Self {
        Self { entries: Vec::new() }
    }
}

impl<V, T> ForceBuffer<V, T> {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add(&mut self, entity: Entity, force: V, mode: ForceMode) {
        match mode {
            ForceMode::Force => self.add_force(entity, force),
            ForceMode::Impulse => self.add_impulse(entity, force),
        }
    }

    pub fn add_force(&mut self, entity: Entity, force: V) {
        self.entries.push(ForceEntry::Force { entity, force });
    }

    pub fn add_impulse(&mut self, entity: Entity, impulse: V) {
        self.entries.push(ForceEntry::Impulse { entity, impulse });
    }

    pub fn add_torque(&mut self, entity: Entity, torque: T) {
        self.entries.push(ForceEntry::Torque { entity, torque });
    }

    pub fn add_torque_impulse(&mut self, entity: Entity, impulse: T) {
        self.entries.push(ForceEntry::TorqueImpulse { entity, impulse });
    }

    pub fn add_force_at_point(&mut self, entity: Entity, force: V, point: V) {
        self.entries.push(ForceEntry::ForceAtPoint { entity, force, point });
    }

    pub fn add_impulse_at_point(&mut self, entity: Entity, impulse: V, point: V) {
        self.entries.push(ForceEntry::ImpulseAtPoint { entity, impulse, point });
    }

    pub fn drain(&mut self) -> Vec<ForceEntry<V, T>> {
        let mut drained = Vec::with_capacity(self.entries.len());
        drained.append(&mut self.entries);
        drained
    }

    #[doc(hidden)]
    pub fn drain_entries(&mut self) -> std::vec::Drain<'_, ForceEntry<V, T>> {
        self.entries.drain(..)
    }

    #[doc(hidden)]
    pub fn reserve_capacity(&mut self, additional: usize) {
        self.entries.reserve(additional);
    }

    #[doc(hidden)]
    pub fn capacity(&self) -> usize {
        self.entries.capacity()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

impl<V: Send + Sync + 'static, T: Send + Sync + 'static> Resource for ForceBuffer<V, T> {}
