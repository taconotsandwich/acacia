use super::*;

#[test]
fn every_wave_number_belongs_to_exactly_one_ocean_cascade() {
    for pair in OCEAN_CASCADES.windows(2) {
        assert_eq!(pair[0].max_wavenumber, pair[1].min_wavenumber);
        assert_eq!(pair[0].patch_size, 4.0 * pair[1].patch_size);
        assert!(!pair[0].carries(pair[0].max_wavenumber));
        assert!(pair[1].carries(pair[1].min_wavenumber));
    }
    for step in 1..4000 {
        let k = step as f32 * 0.01;
        let owners = OCEAN_CASCADES.iter().filter(|cascade| cascade.carries(k)).count();
        assert_eq!(owners, 1, "k = {k}");
    }
    assert!(OCEAN_CASCADES.iter().all(|cascade| !cascade.carries(0.0)));
}

#[test]
fn physical_cascades_carry_the_waves_down_to_six_metres() {
    let shortest = OCEAN_CASCADES[PHYSICAL_CASCADE_COUNT - 1].max_wavenumber;
    assert!((TAU / shortest - 6.25).abs() < 1e-4);
}
