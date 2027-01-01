use acacia_core::engine::{TextureRefParts, texture_ref_from_parts};

use super::*;

#[test]
fn new_returns_defaults() {
    let state = CursorState::new();
    assert_eq!(state.texture, TextureRef::nil());
    assert_eq!(state.hotspot, (0.0, 0.0));
    assert_eq!(state.mode, CursorMode::Auto);
    assert_eq!(state.lock_mode, CursorLockMode::None);
    assert!(!state.dirty);
    assert!(!state.is_picture_pending());
    assert!(!state.has_picture_resolver());
    assert_eq!(state.pending_picture(), None);
    assert!(state.visible);
}

#[test]
fn set_custom_updates_fields_and_marks_dirty() {
    let mut state = CursorState::new();
    let texture = texture_ref_from_parts(TextureRefParts::RuntimeTexture(42));
    state.set_custom(0, texture, 10.0, 20.0, CursorMode::ForceSoftware);
    assert_eq!(state.texture, texture);
    assert_eq!(state.hotspot, (10.0, 20.0));
    assert_eq!(state.mode, CursorMode::ForceSoftware);
    assert!(state.dirty);
    assert!(state.is_picture_pending());
    assert_eq!(
        state.pending_picture(),
        Some(PendingCursorPicture {
            window: 0,
            texture,
            hotspot: [10.0, 20.0],
        })
    );
}

#[test]
fn reset_restores_defaults_and_marks_dirty() {
    let mut state = CursorState::new();
    let texture = texture_ref_from_parts(TextureRefParts::RuntimeTexture(42));
    state.set_custom(0, texture, 10.0, 20.0, CursorMode::ForceSoftware);
    state.dirty = false;
    state.reset();
    assert_eq!(state.texture, TextureRef::nil());
    assert_eq!(state.hotspot, (0.0, 0.0));
    assert_eq!(state.mode, CursorMode::Auto);
    assert!(!state.is_picture_pending());
    assert!(state.dirty);
}

#[test]
fn finish_and_withdraw_picture_track_pending_resolution() {
    let mut state = CursorState::new();
    assert!(!state.has_picture_resolver());
    state.enable_picture_resolver();
    assert!(state.has_picture_resolver());
    let texture = texture_ref_from_parts(TextureRefParts::RuntimeTexture(7));
    state.set_custom(3, texture, 2.0, 4.0, CursorMode::Auto);
    assert_eq!(
        state.pending_picture(),
        Some(PendingCursorPicture {
            window: 3,
            texture,
            hotspot: [2.0, 4.0],
        })
    );

    state.finish_pending_picture();
    assert!(!state.is_picture_pending());
    assert_eq!(state.pending_picture(), None);
    assert_eq!(state.texture, texture, "the slot keeps the reference after resolving");

    assert!(!state.withdraw_picture(1), "another window leaves this slot untouched");
    assert_eq!(state.texture, texture);
    assert!(state.withdraw_picture(3));
    assert_eq!(state.texture, TextureRef::nil());
    assert!(!state.withdraw_picture(3), "withdrawing an empty slot is a no-op");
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
fn set_custom_with_nil_texture_acts_as_reset_texture() {
    let mut state = CursorState::new();
    state.set_custom(
        0,
        texture_ref_from_parts(TextureRefParts::RuntimeTexture(42)),
        10.0,
        20.0,
        CursorMode::Auto,
    );
    state.dirty = false;
    state.set_custom(0, TextureRef::nil(), 0.0, 0.0, CursorMode::Auto);
    assert_eq!(state.texture, TextureRef::nil());
    assert!(!state.is_picture_pending());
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
