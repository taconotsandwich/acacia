use super::*;

acacia_physics_rapier::define_rapier_query_proof!(
    RapierBackend2D,
    |mask: u32| PhysicsQuery2D {
        layers: if kani::any() { Some(mask) } else { None },
        ..Default::default()
    },
    |q: &PhysicsQuery2D| q.layers.unwrap_or(u32::MAX)
);
