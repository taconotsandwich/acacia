use crate::CursorLockMode;

#[test]
fn cursor_lock_mode_default_is_none() {
    assert_eq!(CursorLockMode::default(), CursorLockMode::None);
}

#[test]
fn cursor_lock_mode_u8_round_trips() {
    for (raw, mode) in [
        (0u8, CursorLockMode::None),
        (1u8, CursorLockMode::Locked),
        (2u8, CursorLockMode::Confined),
    ] {
        assert_eq!(mode.as_u8(), raw);
        assert_eq!(CursorLockMode::try_from_u8(raw), Some(mode));
        assert_eq!(CursorLockMode::from_u8(raw), mode);
    }
    assert_eq!(CursorLockMode::try_from_u8(3), None);
    assert_eq!(CursorLockMode::try_from_u8(255), None);
    assert_eq!(CursorLockMode::from_u8(255), CursorLockMode::None);
}
