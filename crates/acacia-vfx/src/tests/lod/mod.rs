use super::*;

fn cfg() -> LodConfig {
    LodConfig {
        near: 20.0,
        far: 50.0,
        factor: 0.5,
    }
}

#[test]
fn full_band_below_near_is_one() {
    assert_eq!(lod_spawn_scale(0.0, &cfg()), 1.0);
    assert_eq!(lod_spawn_scale(10.0, &cfg()), 1.0);
    // The `near` boundary is inclusive of Full.
    assert_eq!(lod_spawn_scale(20.0, &cfg()), 1.0);
}

#[test]
fn reduced_band_returns_factor() {
    assert_eq!(lod_spawn_scale(20.0001, &cfg()), 0.5);
    assert_eq!(lod_spawn_scale(35.0, &cfg()), 0.5);
    // The `far` boundary is inclusive of Reduced.
    assert_eq!(lod_spawn_scale(50.0, &cfg()), 0.5);
}

#[test]
fn culled_band_beyond_far_is_zero() {
    assert_eq!(lod_spawn_scale(50.0001, &cfg()), 0.0);
    assert_eq!(lod_spawn_scale(1000.0, &cfg()), 0.0);
}

#[test]
fn non_finite_distance_is_culled() {
    assert_eq!(lod_spawn_scale(f32::NAN, &cfg()), 0.0);
    assert_eq!(lod_spawn_scale(f32::INFINITY, &cfg()), 0.0);
}

#[test]
fn default_matches_spec_example() {
    let d = LodConfig::default();
    assert_eq!(d.near, 20.0);
    assert_eq!(d.far, 50.0);
    assert_eq!(d.factor, 0.5);
}
