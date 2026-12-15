use acacia_core::Entity;
use acacia_physics_core::PhysicsLayerMask;
use glam::Vec3;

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

impl PhysicsQueryFilter3D {
    pub fn from_layer_mask(layer_mask: PhysicsLayerMask) -> Self {
        Self {
            layers: Some(layer_mask),
            ..Self::default()
        }
    }

    pub fn resolve_global_triggers(mut self, queries_hit_triggers: bool) -> Self {
        if self.trigger_mode == QueryTriggerMode3D::UseGlobal {
            self.trigger_mode = if queries_hit_triggers {
                QueryTriggerMode3D::Collide
            } else {
                QueryTriggerMode3D::Ignore
            };
        }
        self
    }
}

/// Result of a spatial query (raycast, shapecast, etc.).
#[derive(Debug, Clone, PartialEq)]
pub struct PhysicsHit3D {
    pub entity: Entity,
    pub point: Vec3,
    pub normal: Vec3,
    pub distance: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PhysicsOverlap3D {
    pub entity: Entity,
}

#[derive(Debug, Clone, PartialEq)]
pub enum QueryShape3D {
    Sphere { radius: f32 },
    Box { half_extents: Vec3 },
    Capsule { half_height: f32, radius: f32 },
}

#[cfg(test)]
#[path = "tests/queries/mod.rs"]
mod tests;
