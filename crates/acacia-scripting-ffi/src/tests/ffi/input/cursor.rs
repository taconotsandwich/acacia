use super::*;
use acacia_ecs::World;
use acacia_scripting_core::ffi::world_ptr::enter_world;

#[test]
fn unsupported_custom_cursor_does_not_create_pending_state() {
    let mut world = World::new();
    world.insert_resource(PointerCapabilities::default());
    enter_world(&mut world, |scope| {
        assert_eq!(
            acacia_cursor_set_custom(42, 0.0, 0.0, 0),
            StatusCode::Unsupported
        );
        scope
            .with_mut(|world| assert!(world.get_resource::<acacia_input::CursorState>().is_none()));
        assert_eq!(acacia_cursor_set_custom(0, 0.0, 0.0, 0), StatusCode::Ok);
    })
    .expect("no world is bound");
}

#[test]
fn malformed_custom_cursor_requests_are_invalid() {
    assert_eq!(
        acacia_cursor_set_custom(0, 0.0, 0.0, 2),
        StatusCode::InvalidArgument
    );
    assert_eq!(
        acacia_cursor_set_custom(0, f32::NAN, 0.0, 0),
        StatusCode::InvalidArgument
    );
}
