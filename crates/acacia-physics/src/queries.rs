use acacia_core::Entity;
use glam::Vec3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QueryTriggerMode {
    UseGlobal,
    Ignore,
    Collide,
    Only,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PhysicsQueryFilter {
    pub layer_mask: u32,
    pub trigger_mode: QueryTriggerMode,
    pub hit_backfaces: bool,
    pub ignore_entity: Option<Entity>,
}

impl PhysicsQueryFilter {
    pub fn from_layer_mask(layer_mask: u32) -> Self {
        Self {
            layer_mask,
            ..Self::default()
        }
    }

    pub fn resolve_global_triggers(mut self, queries_hit_triggers: bool) -> Self {
        if self.trigger_mode == QueryTriggerMode::UseGlobal {
            self.trigger_mode = if queries_hit_triggers {
                QueryTriggerMode::Collide
            } else {
                QueryTriggerMode::Ignore
            };
        }
        self
    }
}

impl Default for PhysicsQueryFilter {
    fn default() -> Self {
        Self {
            layer_mask: u32::MAX,
            trigger_mode: QueryTriggerMode::UseGlobal,
            hit_backfaces: false,
            ignore_entity: None,
        }
    }
}

/// Result of a spatial query (raycast, shapecast, etc.).
#[derive(Debug, Clone, PartialEq)]
pub struct PhysicsHit {
    pub entity: Entity,
    pub point: Vec3,
    pub normal: Vec3,
    pub distance: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct OverlapHit {
    pub entity: Entity,
}

#[derive(Debug, Clone, PartialEq)]
pub enum QueryShape {
    Sphere { radius: f32 },
    Box { half_extents: Vec3 },
    Capsule { half_height: f32, radius: f32 },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn raycast_hit_construction() {
        let hit = PhysicsHit {
            entity: Entity::new(1, 1),
            point: Vec3::new(0.0, 1.0, 0.0),
            normal: Vec3::Y,
            distance: 5.0,
        };
        assert_eq!(hit.distance, 5.0);
    }

    #[test]
    fn query_shape_variants() {
        let s = QueryShape::Sphere { radius: 1.0 };
        assert!(matches!(s, QueryShape::Sphere { .. }));
        let b = QueryShape::Box {
            half_extents: Vec3::ONE,
        };
        assert!(matches!(b, QueryShape::Box { .. }));
        let c = QueryShape::Capsule {
            half_height: 0.5,
            radius: 0.25,
        };
        assert!(matches!(c, QueryShape::Capsule { .. }));
    }

    #[test]
    fn filter_resolves_global_trigger_mode() {
        let filter = PhysicsQueryFilter::default();
        assert_eq!(
            filter.resolve_global_triggers(true).trigger_mode,
            QueryTriggerMode::Collide
        );
        assert_eq!(
            filter.resolve_global_triggers(false).trigger_mode,
            QueryTriggerMode::Ignore
        );
    }
}
