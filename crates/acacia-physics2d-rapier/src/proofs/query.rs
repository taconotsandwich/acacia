use acacia_physics2d::PhysicsLayerMask;

use super::*;

acacia_physics_rapier::define_rapier_query_proof!(
    RapierBackend2D,
    |mask: u32| PhysicsQueryFilter2D {
        layers: if kani::any() {
            Some(PhysicsLayerMask::new(mask))
        } else {
            None
        },
        ..Default::default()
    },
    |q: &PhysicsQueryFilter2D| q.layers.map_or(u32::MAX, PhysicsLayerMask::value)
);
