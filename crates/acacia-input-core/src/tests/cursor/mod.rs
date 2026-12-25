use super::*;

#[test]
fn new_returns_defaults() {
    let state = CursorState::new();
    assert_eq!(state.texture_handle, 0);
    assert_eq!(state.hotspot, (0.0, 0.0));
    assert_eq!(state.mode, CursorMode::Auto);
    assert_eq!(state.lock_mode, CursorLockMode::None);
    assert!(!state.dirty);
    assert!(state.visible);
}

#[test]
fn set_custom_updates_fields_and_marks_dirty() {
    let mut state = CursorState::new();
    state.set_custom(42, 10.0, 20.0, 1);
    assert_eq!(state.texture_handle, 42);
    assert_eq!(state.hotspot, (10.0, 20.0));
    assert_eq!(state.mode, CursorMode::ForceSoftware);
    assert!(state.dirty);
}

#[test]
fn reset_restores_defaults_and_marks_dirty() {
    let mut state = CursorState::new();
    state.set_custom(42, 10.0, 20.0, 1);
    state.dirty = false;
    state.reset();
    assert_eq!(state.texture_handle, 0);
    assert_eq!(state.hotspot, (0.0, 0.0));
    assert_eq!(state.mode, CursorMode::Auto);
    assert!(state.dirty);
}

#[test]
fn cursor_mode_from_u8() {
    assert_eq!(CursorMode::from_u8(0), CursorMode::Auto);
    assert_eq!(CursorMode::from_u8(1), CursorMode::ForceSoftware);
    assert_eq!(CursorMode::from_u8(255), CursorMode::Auto);
}

#[test]
fn cursor_lock_mode_from_u8() {
    assert_eq!(
        acacia_core::engine::cursor_lock_mode_from_u8(0),
        acacia_core::CursorLockMode::None
    );
    assert_eq!(
        acacia_core::engine::cursor_lock_mode_from_u8(1),
        acacia_core::CursorLockMode::Locked
    );
    assert_eq!(
        acacia_core::engine::cursor_lock_mode_from_u8(2),
        acacia_core::CursorLockMode::Confined
    );
    assert_eq!(
        acacia_core::engine::cursor_lock_mode_from_u8(255),
        acacia_core::CursorLockMode::None
    );
}

#[test]
fn set_custom_with_zero_handle_acts_as_reset_texture() {
    let mut state = CursorState::new();
    state.set_custom(42, 10.0, 20.0, 0);
    state.dirty = false;
    state.set_custom(0, 0.0, 0.0, 0);
    assert_eq!(state.texture_handle, 0);
    assert!(state.dirty);
}

#[test]
fn dirty_flag_not_set_on_construction() {
    let state = CursorState::default();
    assert!(!state.dirty);
}

#[test]
fn set_window_appearance_returns_true_only_when_changed() {
    let mut state = CursorState::new();
    assert!(state.set_window_appearance(1, Some(&CursorRequest::Icon(CursorIcon::Pointer)), false));
    assert!(!state.set_window_appearance(1, Some(&CursorRequest::Icon(CursorIcon::Pointer)), false));
    assert!(state.set_window_appearance(1, None, false));
}

/// A shape's number is its place in `ALL`, with none skipped, so the byte
/// that crosses the C ABI and the C# enum's value both name the shape by
/// position.
#[test]
fn every_shape_is_listed_at_its_own_number() {
    for (position, icon) in CursorIcon::ALL.iter().enumerate() {
        assert_eq!(*icon as usize, position, "{icon:?}");
    }
    assert_eq!(CursorIcon::ALL.first(), Some(&CursorIcon::default()));
}
