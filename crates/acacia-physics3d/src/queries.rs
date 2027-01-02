use acacia_core::{Entity, Vector3};
use acacia_ecs::PhysicsLayerMask;

#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum QueryTriggerMode3D {
    #[default]
    UseGlobal,
    Ignore,
    Collide,
    Only,
}

/// Filter for 3D physics queries. `None` for `layers` means all layers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub struct PhysicsQueryFilter3D {
    pub layers: Option<PhysicsLayerMask>,
    pub trigger_mode: QueryTriggerMode3D,
    pub hit_backfaces: bool,
    pub ignore: Option<Entity>,
}

impl PhysicsQueryFilter3D {
    /// This filter seeing only colliders that are on a layer of `layers`.
    #[must_use]
    pub fn with_layers(mut self, layers: PhysicsLayerMask) -> Self {
        self.layers = Some(layers);
        self
    }

    /// This filter with the trigger rule `trigger_mode`.
    #[must_use]
    pub fn with_trigger_mode(mut self, trigger_mode: QueryTriggerMode3D) -> Self {
        self.trigger_mode = trigger_mode;
        self
    }

    /// This filter seeing the back faces of meshes as well when
    /// `hit_backfaces`.
    #[must_use]
    pub fn with_hit_backfaces(mut self, hit_backfaces: bool) -> Self {
        self.hit_backfaces = hit_backfaces;
        self
    }

    /// This filter not seeing the colliders of `entity`.
    #[must_use]
    pub fn with_ignore(mut self, entity: Entity) -> Self {
        self.ignore = Some(entity);
        self
    }
}

/// Result of a spatial query (raycast, shapecast, etc.).
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct PhysicsHit3D {
    pub entity: Entity,
    /// The point on the hit collider: where the shapes touch for a shape cast,
    /// where the ray enters for a raycast.
    pub point: Vector3,
    pub normal: Vector3,
    pub distance: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct PhysicsOverlap3D {
    pub entity: Entity,
}

#[cfg(test)]
#[path = "tests/queries/mod.rs"]
mod tests;
