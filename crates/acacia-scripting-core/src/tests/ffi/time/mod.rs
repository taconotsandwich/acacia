use acacia_ecs::world::World;

use crate::ffi::world_ptr::enter_world;

use super::*;

#[test]
fn time_elapsed_default() {
    let mut world = World::new();
    world.insert_resource(acacia_app::engine::TimeState::new().into_time());
    enter_world(&mut world, |_| {
        assert_eq!(acacia_time_get_elapsed(), 0.0);
    })
    .expect("no world is bound");
}

#[test]
fn time_delta_time_default() {
    let mut world = World::new();
    world.insert_resource(acacia_app::engine::TimeState::new().into_time());
    enter_world(&mut world, |_| {
        assert_eq!(acacia_time_get_delta_time(), 0.0);
    })
    .expect("no world is bound");
}

#[test]
fn time_fixed_delta_time_default() {
    let mut world = World::new();
    world.insert_resource(acacia_app::engine::TimeState::new().into_time());
    enter_world(&mut world, |_| {
        let fdt = acacia_time_get_fixed_delta_time();
        assert!((fdt - 1.0 / 60.0).abs() < 1e-6);
    })
    .expect("no world is bound");
}

#[test]
fn time_frame_count_default() {
    let mut world = World::new();
    world.insert_resource(acacia_app::engine::TimeState::new().into_time());
    enter_world(&mut world, |_| {
        assert_eq!(acacia_time_get_frame_count(), 0);
    })
    .expect("no world is bound");
}

#[test]
fn time_fixed_tick_count_reads_the_live_scheduler_clock() {
    let mut world = World::new();
    enter_world(&mut world, |scope| {
        assert_eq!(acacia_time_get_fixed_tick_count(), 0);
        scope.with_mut(|world| world.insert_resource(acacia_ecs::FixedTimestep::default()));
        scope.with_mut(|world| world.resource_mut::<acacia_ecs::FixedTimestep>().tick_count = 12);
        assert_eq!(acacia_time_get_fixed_tick_count(), 12);
    })
    .expect("no world is bound");
}

#[test]
fn time_scale_default() {
    let mut world = World::new();
    world.insert_resource(acacia_app::engine::TimeState::new().into_time());
    enter_world(&mut world, |_| {
        assert_eq!(acacia_time_get_scale(), 1.0);
    })
    .expect("no world is bound");
}

#[test]
fn time_scale_set_and_get() {
    let mut world = World::new();
    world.insert_resource(acacia_app::engine::TimeState::new().into_time());
    enter_world(&mut world, |_| {
        let status = acacia_time_set_scale(0.5);
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(acacia_time_get_scale(), 0.5);
    })
    .expect("no world is bound");
}

#[test]
fn time_no_world_returns_defaults() {
    assert_eq!(acacia_time_get_elapsed(), 0.0);
    assert_eq!(acacia_time_get_delta_time(), 0.0);
    let fdt = acacia_time_get_fixed_delta_time();
    assert!((fdt - 1.0 / 60.0).abs() < 1e-6);
    assert_eq!(acacia_time_get_frame_count(), 0);
    assert_eq!(acacia_time_get_scale(), 1.0);
    assert_eq!(acacia_time_get_fixed_tick_count(), 0);
}

#[test]
fn time_set_scale_no_world_returns_error() {
    let status = acacia_time_set_scale(2.0);
    assert_eq!(status, StatusCode::InternalError);
}

#[test]
fn time_set_scale_rejects_invalid_values_before_world_access() {
    assert_eq!(acacia_time_set_scale(f32::NAN), StatusCode::InvalidArgument);
    assert_eq!(acacia_time_set_scale(-0.1), StatusCode::InvalidArgument);
}

#[test]
fn both_script_clocks_keep_full_width_ticks() {
    let mut world = World::new();
    world.insert_resource(
        TimeSnapshot {
            frame_count: u64::MAX - 1,
            fixed_tick_count: u64::MAX - 2,
            fixed_elapsed: 12.5,
            ..Default::default()
        }
        .to_time(),
    );
    crate::ffi::world_ptr::enter_world(&mut world, |_| {
        assert_eq!(acacia_time_get_frame_count(), u64::MAX - 1);
        assert_eq!(acacia_time_get_fixed_tick_count(), u64::MAX - 2);
        assert_eq!(acacia_time_get_fixed_elapsed(), 12.5);
    })
    .expect("no world is bound");
}

#[test]
fn declared_callback_reads_its_clock_snapshot_without_world_access() {
    let mut world = World::new();
    world.insert_resource(acacia_app::engine::TimeState::new().into_time());
    crate::ffi::world_ptr::enter_world(&mut world, |_| {
        let snapshot = TimeSnapshot {
            elapsed: 20.0,
            delta_time: 0.125,
            unscaled_elapsed: 40.0,
            unscaled_delta_time: 0.25,
            fixed_delta_time: 0.25,
            frame_count: 80,
            fixed_tick_count: 40,
            fixed_elapsed: 10.0,
            scale: 0.5,
            paused: true,
        };
        acacia_script_time::time::with_script_time_snapshot(snapshot, || {
            crate::ffi::world_ptr::with_world_access_blocked(|| {
                assert_eq!(acacia_time_get_scale(), 0.5);
                assert!(acacia_time_get_paused());
                assert_eq!(acacia_time_get_frame_count(), 80);
                assert_eq!(acacia_time_get_fixed_tick_count(), 40);
                assert_eq!(acacia_time_get_fixed_elapsed(), 10.0);
                assert_eq!(acacia_time_get_elapsed(), 20.0);
                assert_eq!(acacia_time_get_unscaled_elapsed(), 40.0);
                assert_eq!(acacia_time_get_fixed_delta_time(), 0.25);
                assert_eq!(acacia_time_get_delta_time(), 0.125);
                assert_eq!(acacia_time_get_unscaled_delta_time(), 0.25);
            })
            .unwrap();
            let worker = std::thread::spawn((|| acacia_time_get_fixed_tick_count()) as fn() -> _);
            assert_eq!(worker.join().unwrap(), 0);
            let failed = std::panic::catch_unwind(|| {
                acacia_script_time::time::with_script_time_snapshot(TimeSnapshot::default(), || panic!("callback"));
            });
            assert!(failed.is_err());
            assert_eq!(acacia_time_get_fixed_tick_count(), 40);
        });
        assert_eq!(acacia_time_get_frame_count(), 0);
        assert_eq!(acacia_time_get_fixed_tick_count(), 0);
    })
    .expect("no world is bound");
}

#[test]
fn a_declared_callback_sets_the_scale_and_pause_of_its_snapshot_and_reads_them_back() {
    let mut world = World::new();
    world.insert_resource(acacia_app::engine::TimeState::new().into_time());
    enter_world(&mut world, |_| {
        let given = TimeSnapshot {
            frame_count: 9,
            ..Default::default()
        };
        let ((), left) = acacia_script_time::time::with_script_time_snapshot(given, || {
            crate::ffi::world_ptr::with_world_access_blocked(|| {
                assert_eq!(acacia_time_set_scale(0.5), StatusCode::Ok);
                assert_eq!(acacia_time_set_paused(FfiBool::TRUE), StatusCode::Ok);
                assert_eq!(acacia_time_get_scale(), 0.5);
                assert!(acacia_time_get_paused());
                assert_eq!(acacia_time_set_scale(-1.0), StatusCode::InvalidArgument);
                assert_eq!(acacia_time_get_scale(), 0.5, "a refused scale changes nothing");
            })
            .unwrap();
        });
        assert_eq!(
            left,
            TimeSnapshot {
                scale: 0.5,
                paused: true,
                ..given
            }
        );
        assert_eq!(acacia_time_get_scale(), 1.0, "the set waits for its phase to apply it");
        assert!(!acacia_time_get_paused());
    })
    .expect("no world is bound");
}

#[test]
fn missing_clock_resource_returns_defaults_without_unwinding_over_ffi() {
    let mut world = World::new();
    crate::ffi::world_ptr::enter_world(&mut world, |_| {
        assert_eq!(acacia_time_get_frame_count(), 0);
        assert_eq!(acacia_time_get_fixed_tick_count(), 0);
        assert_eq!(acacia_time_get_fixed_elapsed(), 0.0);
    })
    .expect("no world is bound");
}

#[test]
fn clock_table_ffi_manages_builtin_and_custom_clocks() {
    let mut world = World::new();
    let mut time = acacia_app::engine::TimeState::new().into_time();
    acacia_app::engine::TimeState::of_mut(&mut time).advance_seconds_before_schedule(0.25);
    world.insert_resource(time);

    enter_world(&mut world, |scope| {
        let mut exists = 0u8;
        assert_eq!(
            // SAFETY: `b"game"` points to 4 readable bytes and `exists` is valid for write.
            unsafe { acacia_time_has_clock(b"game".as_ptr(), 4, Out::from(&mut exists)) },
            StatusCode::Ok
        );
        assert_eq!(exists, 1);

        let mut state = crate::types::FfiClockState {
            scale: 0.0,
            paused: 0,
            delta_secs: 0.0,
            elapsed_secs: 0.0,
        };
        assert_eq!(
            // SAFETY: `b"real"` points to 4 readable bytes and `state` is valid for write.
            unsafe { acacia_time_get_clock(b"real".as_ptr(), 4, Out::from(&mut state)) },
            StatusCode::Ok
        );
        assert_eq!(state.scale, 1.0);
        assert_eq!(state.delta_secs, 0.25);
        assert_eq!(state.elapsed_secs, 0.25);

        // Built-in "real" rejects scaling, pausing, and removal.
        assert_eq!(
            // SAFETY: `b"real"` points to 4 readable bytes.
            unsafe { acacia_time_set_clock_scale(b"real".as_ptr(), 4, 0.0) },
            StatusCode::InvalidArgument
        );
        assert_eq!(
            // SAFETY: `b"real"` points to 4 readable bytes.
            unsafe { acacia_time_set_clock_paused(b"real".as_ptr(), 4, FfiBool::TRUE) },
            StatusCode::InvalidArgument
        );
        assert_eq!(
            // SAFETY: `b"real"` points to 4 readable bytes.
            unsafe { acacia_time_remove_clock(b"real".as_ptr(), 4) },
            StatusCode::InvalidArgument
        );

        // Custom clock tracks its own scale and pause independently from "game".
        assert_eq!(
            // SAFETY: `b"cutscene"` points to 8 readable bytes.
            unsafe { acacia_time_add_clock(b"cutscene".as_ptr(), 8) },
            StatusCode::Ok
        );
        assert_eq!(acacia_time_set_scale(0.0), StatusCode::Ok);
        assert_eq!(acacia_time_set_paused(FfiBool::TRUE), StatusCode::Ok);
        assert!(acacia_time_get_paused());
        assert_eq!(acacia_time_set_paused(FfiBool::FALSE), StatusCode::Ok);
        assert!(!acacia_time_get_paused());
        assert_eq!(acacia_time_set_paused(FfiBool(2)), StatusCode::Ok);
        assert!(acacia_time_get_paused());
        assert_eq!(
            // SAFETY: `b"cutscene"` points to 8 readable bytes.
            unsafe { acacia_time_set_clock_scale(b"cutscene".as_ptr(), 8, 2.0) },
            StatusCode::Ok
        );

        scope.with_mut(|world| {
            acacia_app::engine::TimeState::of_mut(&mut world.resource_mut::<acacia_app::Time>())
                .advance_seconds_before_schedule(0.5);
        });

        assert_eq!(acacia_time_get_delta_time(), 0.0);
        assert_eq!(acacia_time_get_unscaled_delta_time(), 0.5);
        assert_eq!(acacia_time_get_unscaled_elapsed(), 0.75);
        assert_eq!(
            // SAFETY: `b"cutscene"` points to 8 readable bytes and `state` is valid for write.
            unsafe { acacia_time_get_clock(b"cutscene".as_ptr(), 8, Out::from(&mut state)) },
            StatusCode::Ok
        );
        assert_eq!(state.scale, 2.0);
        assert_eq!(state.paused, 0);
        assert_eq!(state.delta_secs, 1.0);
        assert_eq!(state.elapsed_secs, 1.0);

        // Non-0/1 FfiBool bytes on named clocks are accepted safely without UB.
        assert_eq!(
            // SAFETY: `b"cutscene"` points to 8 readable bytes.
            unsafe { acacia_time_set_clock_paused(b"cutscene".as_ptr(), 8, FfiBool(2)) },
            StatusCode::Ok
        );
        assert_eq!(
            // SAFETY: `b"cutscene"` points to 8 readable bytes and `state` is valid for write.
            unsafe { acacia_time_get_clock(b"cutscene".as_ptr(), 8, Out::from(&mut state)) },
            StatusCode::Ok
        );
        assert_eq!(state.paused, 1);
        assert_eq!(
            // SAFETY: `b"cutscene"` points to 8 readable bytes.
            unsafe { acacia_time_set_clock_paused(b"cutscene".as_ptr(), 8, FfiBool::FALSE) },
            StatusCode::Ok
        );
        assert_eq!(
            // SAFETY: `b"cutscene"` points to 8 readable bytes and `state` is valid for write.
            unsafe { acacia_time_get_clock(b"cutscene".as_ptr(), 8, Out::from(&mut state)) },
            StatusCode::Ok
        );
        assert_eq!(state.paused, 0);

        assert_eq!(
            // SAFETY: `b"cutscene"` points to 8 readable bytes.
            unsafe { acacia_time_remove_clock(b"cutscene".as_ptr(), 8) },
            StatusCode::Ok
        );
        assert_eq!(
            // SAFETY: `b"cutscene"` points to 8 readable bytes and `exists` is valid for write.
            unsafe { acacia_time_has_clock(b"cutscene".as_ptr(), 8, Out::from(&mut exists)) },
            StatusCode::Ok
        );
        assert_eq!(exists, 0);
    })
    .expect("no world is bound");
}
