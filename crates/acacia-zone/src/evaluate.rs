use std::cmp::Ordering;
use std::sync::Arc;

use acacia_ecs::{Active, Entity, GlobalTransform3D, World};
use glam::Vec3;

use crate::profile::ZoneProfile;
use crate::registry::{ZoneOverride, ZoneOverrideRegistry};
use crate::zone::{Zone3D, ZoneShape};

/// Zone evaluation.
pub struct Zones;

/// A zone that reaches the query point, with what decides its place in the
/// blend order.
struct Contribution {
    priority: i32,
    global: bool,
    entity: Entity,
    factor: f32,
    profile: Arc<ZoneProfile>,
}

impl Contribution {
    /// Ascending priority; ties go to global zones first, then to the lower
    /// entity.
    fn order(&self, other: &Self) -> Ordering {
        self.priority
            .cmp(&other.priority)
            .then(other.global.cmp(&self.global))
            .then(self.entity.cmp(&other.entity))
    }
}

impl Zones {
    /// Blend every zone that reaches `point` into `base`.
    ///
    /// Only enabled `Zone3D`s on active nodes whose layers intersect
    /// `layers` take part. Each one's blend factor is
    /// `weight * (1 - saturate(distance / blend_distance))`, where the
    /// distance is zero inside the shape and always zero for a global zone.
    /// Zones apply in ascending priority; ties go to global zones first,
    /// then to the lower entity. Each parameter the zone's override sets
    /// lerps or steps from the running value toward the zone's, as `T`'s
    /// owner registered it. The `overrides` flags of the result are
    /// `base`'s.
    ///
    /// Returns `base` unchanged when `T` is not registered.
    pub fn evaluate<T: ZoneOverride>(world: &World, point: Vec3, layers: u32, base: T) -> T {
        let Some(registry) = world.get_resource::<ZoneOverrideRegistry>() else {
            return base;
        };
        let Some(parameters) = registry.parameters::<T>() else {
            return base;
        };

        let mut contributions = Vec::new();
        world.query_each::<(Entity, &Zone3D, Option<&GlobalTransform3D>), Active, ()>(
            |(entity, zone, transform)| {
                if zone.layers & layers == 0 {
                    return;
                }
                let Some(distance) = zone.distance(point, transform) else {
                    return;
                };
                let factor = zone.blend_factor(distance);
                // A degenerate transform yields a NaN distance, and so a NaN factor.
                if factor.is_nan() || factor <= 0.0 {
                    return;
                }
                let Some(profile) = zone.profile.get() else {
                    return;
                };
                contributions.push(Contribution {
                    priority: zone.priority,
                    global: zone.shape == ZoneShape::Global,
                    entity,
                    factor,
                    profile,
                });
            },
        );
        contributions.sort_unstable_by(Contribution::order);

        let mut value = base;
        for contribution in &contributions {
            if let Some(zone) = contribution.profile.get::<T>() {
                parameters.apply(&mut value, zone, contribution.factor);
            }
        }
        value
    }
}
