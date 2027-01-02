use super::*;

#[test]
fn a_ramp_moves_from_its_first_weight_to_its_last_along_its_shape() {
    let ramp = SnapshotRamp {
        from_weight: 0.25,
        to_weight: 0.75,
        start_at: 100.into(),
        duration_samples: 100,
        shape: acacia_audio_effects::CurveShape::Linear,
    };
    assert_eq!(ramp.weight_at(50), 0.25);
    assert_eq!(ramp.weight_at(150), 0.5);
    assert_eq!(ramp.weight_at(400), 0.75);
}
