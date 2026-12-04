use super::*;

fn diffraction(points: Vec<(f32, f32)>) -> AudioDiffractionSettings {
    AudioDiffractionSettings {
        points,
        ..Default::default()
    }
}

#[test]
fn diffraction_points_must_ascend_within_their_ranges() {
    assert!(
        diffraction(vec![(0.0, 0.0), (90.0, 0.5), (180.0, 1.0)])
            .validate()
            .is_ok()
    );
    assert!(diffraction(vec![(45.0, 0.3)]).validate().is_ok());
    let ascending = (0..MAX_DIFFRACTION_POINTS)
        .map(|index| (index as f32, 0.5))
        .collect::<Vec<_>>();
    assert!(diffraction(ascending.clone()).validate().is_ok());

    let mut too_many = ascending;
    too_many.push((MAX_DIFFRACTION_POINTS as f32, 0.5));
    for invalid in [
        Vec::new(),
        too_many,
        vec![(0.0, 0.0), (0.0, 1.0)],
        vec![(90.0, 0.5), (30.0, 0.7)],
        vec![(-1.0, 0.0)],
        vec![(181.0, 0.0)],
        vec![(10.0, 1.5)],
    ] {
        assert!(diffraction(invalid.clone()).validate().is_err(), "{invalid:?}");
    }
}
