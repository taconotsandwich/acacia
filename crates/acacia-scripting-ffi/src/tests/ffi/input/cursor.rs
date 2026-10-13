use super::*;
use acacia_ecs::World;
use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};

#[test]
fn unsupported_cursor_requests_do_not_create_pending_state() {
    let mut world = World::new();
    world.insert_resource(PointerCapabilities::default());
    set_world_ptr(&mut world);
    assert_eq!(acacia_cursor_set_lock_mode(1), StatusCode::Unsupported);
    assert_eq!(acacia_cursor_set_lock_mode(2), StatusCode::Unsupported);
    assert_eq!(acacia_cursor_set_visible(0), StatusCode::Unsupported);
    assert_eq!(
        acacia_cursor_set_custom(42, 0.0, 0.0, 0),
        StatusCode::Unsupported
    );
    assert!(world.get_resource::<acacia_input::CursorState>().is_none());
    assert_eq!(acacia_cursor_set_lock_mode(0), StatusCode::Ok);
    assert_eq!(acacia_cursor_set_visible(1), StatusCode::Ok);
    assert_eq!(acacia_cursor_set_custom(0, 0.0, 0.0, 0), StatusCode::Ok);
    clear_world_ptr();
}

#[test]
fn malformed_cursor_requests_are_invalid_not_unsupported() {
    assert_eq!(acacia_cursor_set_visible(2), StatusCode::InvalidArgument);
    assert_eq!(acacia_cursor_set_lock_mode(3), StatusCode::InvalidArgument);
    assert_eq!(
        acacia_cursor_set_custom(0, 0.0, 0.0, 2),
        StatusCode::InvalidArgument
    );
    assert_eq!(
        acacia_cursor_set_custom(0, f32::NAN, 0.0, 0),
        StatusCode::InvalidArgument
    );
}
