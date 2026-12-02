use std::cmp::Ordering;
use std::sync::Arc;

use acacia_ecs::{Active, Entity, World};

use crate::Zones;
use crate::profile::ZoneProfile;
use crate::registry::{ZoneOverride, ZoneOverrideRegistry};
use crate::zone::{Zone, blend_factor};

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
    /// Blend every `Zone3D` that reaches the 3D `point` into `base`.
    ///
    /// Only enabled zones on active nodes whose layers intersect `layers`
    /// take part. Each one's blend factor is
    /// `weight * (1 - saturate(distance / blend_distance))`, where the
    /// distance is zero inside the shape and always zero for a global zone.
    /// Zones apply in ascending priority; ties go to global zones first,
    /// then to the lower entity. Each parameter the zone's override sets
    /// lerps or steps from the running value toward the zone's, as `T`'s
    /// owner registered it. The `overrides` flags of the result are
    /// `base`'s.
    ///
    /// Returns `base` unchanged when `T` is not registered.
    #[cfg(feature = "dimension-3d")]
    pub fn evaluate<T: ZoneOverride>(world: &World, point: glam::Vec3, layers: u32, base: T) -> T {
        blend::<crate::Zone3D, T>(world, point, layers, base)
    }

    /// Blend every `Zone2D` that reaches the 2D `point` into `base`, by the
    /// same rules as [`Zones::evaluate`] for 3D zones. A 2D point never sees
    /// a `Zone3D`, nor a 3D point a `Zone2D`.
    #[cfg(feature = "dimension-2d")]
    pub fn evaluate_2d<T: ZoneOverride>(world: &World, point: glam::Vec2, layers: u32, base: T) -> T {
        blend::<crate::Zone2D, T>(world, point, layers, base)
    }
}

/// Blend every zone of type `Z` that reaches `point` into `base`.
fn blend<Z: Zone, T: ZoneOverride>(world: &World, point: Z::Point, layers: u32, base: T) -> T {
    let Some(registry) = world.get_resource::<ZoneOverrideRegistry>() else {
        return base;
    };
    let Ok(binding) = registry.bind_typed::<T>() else {
        return base;
    };

    let mut contributions = Vec::new();
    world.query_each::<(Entity, &Z, Option<&Z::Transform>), Active, ()>(|(entity, zone, transform)| {
        let common = zone.common();
        if common.layers & layers == 0 {
            return;
        }
        let Some(distance) = zone.distance(point, transform) else {
            return;
        };
        let factor = blend_factor(common.weight, common.blend_distance, distance);
        // A degenerate transform yields a NaN distance, and so a NaN factor.
        if factor.is_nan() || factor <= 0.0 {
            return;
        }
        let Some(profile) = common.profile.get() else {
            return;
        };
        contributions.push(Contribution {
            priority: common.priority,
            global: zone.is_global(),
            entity,
            factor,
            profile,
        });
    });
    contributions.sort_unstable_by(Contribution::order);

    let mut value = base.encode_fields().expect("base agrees with its registered schema");
    for contribution in &contributions {
        if let Ok(Some(zone)) = contribution.profile.get(&binding) {
            value.apply(
                &zone.encode_fields().expect("profile fields were validated"),
                contribution.factor,
            );
        }
    }
    T::decode_fields(&value).expect("closed resolver preserves field kinds")
}
