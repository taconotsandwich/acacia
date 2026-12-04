use super::*;

#[test]
fn ambisonic_direction_maps_engine_axes_to_ambisonic_axes() {
    assert_eq!(
        ambisonic_direction(Some(Vec3::new(1.0, 2.0, 3.0))),
        Some(Vec3::new(3.0, -1.0, 2.0))
    );
    assert_eq!(ambisonic_direction(None), None);
}

#[test]
fn loudest_is_the_index_of_the_greatest_energy() {
    assert_eq!(loudest(&[0.5, 0.25, 2.0, 1.0]), 2);
    assert_eq!(loudest(&[3.0, 0.25]), 0);
}
