use super::*;
use acacia_ecs::world::World;
use acacia_ffi_abi::Out;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::script_commands::{
    begin_script_overlay, end_script_overlay, enter_deferred, exit_deferred, flush_core_commands, take_commands,
};
use acacia_scripting_ffi::ffi::component_probe::managed_component_exists;

fn setup() -> World {
    exit_deferred();
    end_script_overlay();
    let _ = take_commands();

    crate::register();
    let mut world = World::new();
    world.register_component::<ParallaxLayer>("ParallaxLayer");
    world
}

fn read_scalars(entity: FfiEntity) -> FfiParallaxLayer {
    let mut out = FfiParallaxLayer::default();
    assert_eq!(acacia_parallax_layer_get(entity, Out::from(&mut out)), StatusCode::Ok);
    out
}

fn read_clock(entity: FfiEntity) -> String {
    let mut buf = [0_u8; 64];
    let mut len = 0_u32;
    // SAFETY: `buf` has 64 writable bytes matching the `out_cap` argument.
    let status = unsafe { acacia_parallax_layer_get_clock(entity, buf.as_mut_ptr(), 64, Out::from(&mut len)) };
    assert_eq!(status, StatusCode::Ok);
    std::str::from_utf8(&buf[..len as usize]).unwrap().to_owned()
}

#[test]
fn immediate_add_get_set_clock_remove_and_error_ordinals() {
    let mut world = setup();
    let entity = world.spawn();
    let ffi_entity = FfiEntity::from(entity);

    enter_world(&mut world, |scope| {
        assert_eq!(
            acacia_parallax_layer_get(ffi_entity, Out::from(&mut FfiParallaxLayer::default())),
            StatusCode::ComponentNotFound
        );
        assert_eq!(acacia_parallax_layer_add(ffi_entity), StatusCode::Ok);
        assert_eq!(acacia_parallax_layer_last_error(), PARALLAX_LAYER_NO_ERROR);
        assert_eq!(acacia_parallax_layer_add(ffi_entity), StatusCode::AlreadyExists);

        scope.with_mut(|w| assert_eq!(managed_component_exists(w, entity, 87), Some(true)));

        let defaults = read_scalars(ffi_entity);
        assert_eq!(
            defaults,
            FfiParallaxLayer {
                scroll_factor_x: 1.0,
                scroll_factor_y: 1.0,
                repeat_size_x: 0.0,
                repeat_size_y: 0.0,
                autoscroll_x: 0.0,
                autoscroll_y: 0.0,
            }
        );
        assert_eq!(read_clock(ffi_entity), "game");

        let next = FfiParallaxLayer {
            scroll_factor_x: 0.25,
            scroll_factor_y: 1.75,
            repeat_size_x: 128.0,
            repeat_size_y: 64.0,
            autoscroll_x: -10.0,
            autoscroll_y: 5.0,
        };
        assert_eq!(acacia_parallax_layer_set(ffi_entity, Some(&next)), StatusCode::Ok);
        assert_eq!(read_scalars(ffi_entity), next);

        let clock = b"real";
        // SAFETY: `clock` points to `clock.len()` readable UTF-8 bytes.
        let set_status = unsafe { acacia_parallax_layer_set_clock(ffi_entity, clock.as_ptr(), clock.len() as i32) };
        assert_eq!(set_status, StatusCode::Ok);
        assert_eq!(read_clock(ffi_entity), "real");

        // Error ordinals: 0 = ScrollFactorOutOfRange, 1 = RepeatSizeOutOfRange,
        // 2 = AutoscrollOutOfRange, 3 = InvalidClock.
        let mut bad = next;
        bad.scroll_factor_x = f32::NAN;
        assert_eq!(
            acacia_parallax_layer_set(ffi_entity, Some(&bad)),
            StatusCode::InvalidArgument
        );
        assert_eq!(acacia_parallax_layer_last_error(), 0);

        bad = next;
        bad.repeat_size_y = -0.5;
        assert_eq!(
            acacia_parallax_layer_set(ffi_entity, Some(&bad)),
            StatusCode::InvalidArgument
        );
        assert_eq!(acacia_parallax_layer_last_error(), 1);

        bad = next;
        bad.autoscroll_x = f32::INFINITY;
        assert_eq!(
            acacia_parallax_layer_set(ffi_entity, Some(&bad)),
            StatusCode::InvalidArgument
        );
        assert_eq!(acacia_parallax_layer_last_error(), 2);

        // SAFETY: `name_len` is 0, so `name_ptr` is not dereferenced.
        let empty_status = unsafe { acacia_parallax_layer_set_clock(ffi_entity, std::ptr::null(), 0) };
        assert_eq!(empty_status, StatusCode::InvalidArgument);
        assert_eq!(acacia_parallax_layer_last_error(), 3);

        // Previous valid values remain intact.
        assert_eq!(read_scalars(ffi_entity), next);
        assert_eq!(read_clock(ffi_entity), "real");

        // Null pointer diagnostics.
        assert_eq!(
            acacia_parallax_layer_get(ffi_entity, Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "out: null pointer");
        assert_eq!(acacia_parallax_layer_set(ffi_entity, None), StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "data: null pointer");

        assert_eq!(acacia_parallax_layer_remove(ffi_entity), StatusCode::Ok);
        assert_eq!(acacia_parallax_layer_remove(ffi_entity), StatusCode::ComponentNotFound);
        scope.with_mut(|w| assert_eq!(managed_component_exists(w, entity, 87), Some(false)));
    })
    .expect("no world is bound");
}

#[test]
fn deferred_read_your_writes_and_rejected_writes_do_not_enqueue() {
    let mut world = setup();
    let entity = world.spawn();
    let ffi_entity = FfiEntity::from(entity);

    enter_world(&mut world, |scope| {
        enter_deferred();
        begin_script_overlay();

        // Add inside deferred callback is immediately visible to probe and getters.
        assert_eq!(acacia_parallax_layer_add(ffi_entity), StatusCode::Ok);
        scope.with_mut(|w| {
            assert_eq!(managed_component_exists(w, entity, 87), Some(true));
            assert!(w.get_component::<ParallaxLayer>(entity).is_none());
        });

        let written = FfiParallaxLayer {
            scroll_factor_x: 0.5,
            scroll_factor_y: 0.5,
            repeat_size_x: 256.0,
            repeat_size_y: 0.0,
            autoscroll_x: -4.0,
            autoscroll_y: 0.0,
        };
        assert_eq!(acacia_parallax_layer_set(ffi_entity, Some(&written)), StatusCode::Ok);
        let clock = b"real";
        // SAFETY: `clock` points to `clock.len()` readable UTF-8 bytes.
        let set_status = unsafe { acacia_parallax_layer_set_clock(ffi_entity, clock.as_ptr(), clock.len() as i32) };
        assert_eq!(set_status, StatusCode::Ok);

        // Rejected deferred write records ordinal and leaves overlay untouched.
        let mut bad = written;
        bad.repeat_size_x = -10.0;
        assert_eq!(
            acacia_parallax_layer_set(ffi_entity, Some(&bad)),
            StatusCode::InvalidArgument
        );
        assert_eq!(acacia_parallax_layer_last_error(), 1);
        assert_eq!(read_scalars(ffi_entity), written);
        assert_eq!(read_clock(ffi_entity), "real");

        end_script_overlay();
        exit_deferred();
        scope.with_mut(flush_core_commands);

        scope.with_mut(|w| {
            let live = *w.get_component::<ParallaxLayer>(entity).unwrap();
            assert_eq!(live.scroll_factor(), Vec2::splat(0.5));
            assert_eq!(live.repeat_size(), Vec2::new(256.0, 0.0));
            assert_eq!(live.autoscroll(), Vec2::new(-4.0, 0.0));
            assert_eq!(live.clock(), "real");
        });
    })
    .expect("no world is bound");
}
