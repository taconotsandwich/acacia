use acacia_core::Entity;
use glam::Vec3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QueryTriggerMode3D {
    UseGlobal,
    Ignore,
    Collide,
    Only,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PhysicsQueryFilter3D {
    pub layer_mask: u32,
    pub trigger_mode: QueryTriggerMode3D,
    pub hit_backfaces: bool,
    pub ignore_entity: Option<Entity>,
}

impl PhysicsQueryFilter3D {
    pub fn from_layer_mask(layer_mask: u32) -> Self {
        Self {
            layer_mask,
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

impl Default for PhysicsQueryFilter3D {
    fn default() -> Self {
        Self {
            layer_mask: u32::MAX,
            trigger_mode: QueryTriggerMode3D::UseGlobal,
            hit_backfaces: false,
            ignore_entity: None,
        }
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

#[derive(Debug, Clone, PartialEq)]
pub struct OverlapHit3D {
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
