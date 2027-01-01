use acacia_core::{Entity, Vector3};
use acacia_physics_core::PhysicsLayerMask;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum QueryTriggerMode3D {
    #[default]
    UseGlobal,
    Ignore,
    Collide,
    Only,
}

/// Filter for 3D physics queries. `None` for `layers` means all layers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PhysicsQueryFilter3D {
    pub layers: Option<PhysicsLayerMask>,
    pub trigger_mode: QueryTriggerMode3D,
    pub hit_backfaces: bool,
    pub ignore: Option<Entity>,
}

/// Result of a spatial query (raycast, shapecast, etc.).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PhysicsHit3D {
    pub entity: Entity,
    pub point: Vector3,
    pub normal: Vector3,
    pub distance: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PhysicsOverlap3D {
    pub entity: Entity,
}

#[cfg(test)]
#[path = "tests/queries/mod.rs"]
mod tests;
