use acacia_ecs::World;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;

use super::*;

fn mode() -> i32 {
    let mut mode = 9;
    assert_eq!(acacia_anti_aliasing_get_mode((&mut mode).into()), StatusCode::Ok);
    mode
}

#[test]
fn the_mode_reads_back_what_was_set_and_minus_one_for_each_renderers() {
    let mut world = World::new();
    world.insert_resource(AntiAliasing::default());

    enter_world(&mut world, |_| {
        assert_eq!(mode(), -1);
        assert_eq!(acacia_anti_aliasing_set_mode(0), StatusCode::Ok);
        assert_eq!(mode(), 0);
        assert_eq!(acacia_anti_aliasing_set_mode(1), StatusCode::Ok);
        assert_eq!(mode(), 1);
        for refused in [-2, 2, i32::MAX] {
            assert_eq!(
                acacia_anti_aliasing_set_mode(refused),
                StatusCode::InvalidArgument,
                "{refused}"
            );
            assert!(peek_last_error().contains("mode"), "{refused}");
        }
        assert_eq!(mode(), 1);
    })
    .expect("no world is bound");
    assert_eq!(world.resource::<AntiAliasing>().mode(), Some(AntiAliasingMode::Fxaa));

    enter_world(&mut world, |_| {
        assert_eq!(acacia_anti_aliasing_set_mode(-1), StatusCode::Ok)
    })
    .expect("no world is bound");
    assert_eq!(world.resource::<AntiAliasing>().mode(), None);
}

#[test]
fn the_mode_needs_the_option_resource_and_an_output() {
    let mut world = World::new();
    enter_world(&mut world, |_| {
        let mut mode = 7;
        assert_eq!(
            acacia_anti_aliasing_get_mode((&mut mode).into()),
            StatusCode::InternalError
        );
        assert_eq!(mode, 7);
        assert_eq!(peek_last_error(), MISSING_ANTI_ALIASING);
        assert_eq!(acacia_anti_aliasing_set_mode(1), StatusCode::InternalError);
    })
    .expect("no world is bound");

    world.insert_resource(AntiAliasing::default());
    enter_world(&mut world, |_| {
        assert_eq!(acacia_anti_aliasing_get_mode(Out::null()), StatusCode::InvalidArgument);
    })
    .expect("no world is bound");
}
