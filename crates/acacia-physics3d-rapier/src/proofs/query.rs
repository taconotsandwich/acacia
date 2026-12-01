use super::*;

acacia_physics_rapier::define_rapier_query_proof!(RapierBackend3D, |mask: u32| mask, |mask: &u32| *mask);
