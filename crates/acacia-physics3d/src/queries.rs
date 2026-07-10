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
mod tests {
    use super::*;

    #[test]
    fn raycast_hit_construction() {
        let hit = PhysicsHit3D {
            entity: Entity::new(1, 1),
            point: Vec3::new(0.0, 1.0, 0.0),
            normal: Vec3::Y,
            distance: 5.0,
        };
        assert_eq!(hit.distance, 5.0);
    }

    #[test]
    fn query_shape_variants() {
        let s = QueryShape3D::Sphere { radius: 1.0 };
        assert!(matches!(s, QueryShape3D::Sphere { .. }));
        let b = QueryShape3D::Box {
            half_extents: Vec3::ONE,
        };
        assert!(matches!(b, QueryShape3D::Box { .. }));
        let c = QueryShape3D::Capsule {
            half_height: 0.5,
            radius: 0.25,
        };
        assert!(matches!(c, QueryShape3D::Capsule { .. }));
    }

    #[test]
    fn filter_resolves_global_trigger_mode() {
        let filter = PhysicsQueryFilter3D::default();
        assert_eq!(
            filter.resolve_global_triggers(true).trigger_mode,
            QueryTriggerMode3D::Collide
        );
        assert_eq!(
            filter.resolve_global_triggers(false).trigger_mode,
            QueryTriggerMode3D::Ignore
        );
    }
}
