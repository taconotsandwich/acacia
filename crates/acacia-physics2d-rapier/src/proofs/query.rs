use acacia_ecs::PhysicsLayerMask;

use super::*;

acacia_physics_rapier::define_rapier_query_proof!(
    RapierBackend2D,
    |mask: u32| PhysicsQueryFilter2D::default().with_layers(PhysicsLayerMask::new(mask)),
    |q: &PhysicsQueryFilter2D| q.layers.value()
);
