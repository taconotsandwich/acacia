use super::*;

#[test]
fn a_camera_draws_no_effect_by_default() {
    assert_eq!(CameraEffects::default(), CameraEffects::NONE);
    assert!(!CameraEffects::default().contains(CameraEffects::DEPTH_OF_FIELD));
    assert!(CameraEffects::default().contains(CameraEffects::NONE));
}

#[test]
fn effects_turn_on_and_off_one_at_a_time() {
    let mut effects = CameraEffects::NONE | CameraEffects::DEPTH_OF_FIELD;
    assert!(effects.contains(CameraEffects::DEPTH_OF_FIELD));
    effects.set(CameraEffects::DEPTH_OF_FIELD, false);
    assert_eq!(effects, CameraEffects::NONE);
    effects |= CameraEffects::DEPTH_OF_FIELD;
    assert_eq!(effects.bits(), 1);
}

#[test]
fn bits_that_name_no_effect_are_rejected() {
    assert_eq!(
        CameraEffects::from_bits(1),
        Some(CameraEffects::DEPTH_OF_FIELD)
    );
    assert_eq!(CameraEffects::from_bits(0b100), None);
    assert_eq!(
        CameraEffects::from_bits(2),
        Some(CameraEffects::MOTION_BLUR)
    );
    assert_eq!(CameraEffects::from_bits(3), Some(CameraEffects::ALL));
    // Serde reads the bits through this conversion.
    assert!(CameraEffects::try_from(0b101u8).is_err());
    assert_eq!(
        CameraEffects::try_from(1u8),
        Ok(CameraEffects::DEPTH_OF_FIELD)
    );
    assert_eq!(u8::from(CameraEffects::DEPTH_OF_FIELD), 1);
}
