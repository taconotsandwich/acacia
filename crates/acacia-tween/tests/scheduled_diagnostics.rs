#![cfg(feature = "dimension-3d")]
use acacia_app::{App, Plugin, Time};
#[cfg(feature = "ffi")]
use acacia_scripting_core::abi::Out;
use acacia_tween::*;

#[test]
fn scheduled_diagnostics_are_ordered_persistent_and_reset_with_the_session() {
    for phase in [
        TweenUpdatePhase::Update,
        TweenUpdatePhase::FixedUpdate,
        TweenUpdatePhase::LateUpdate,
        TweenUpdatePhase::EarlyUpdate,
    ] {
        for clock in [TweenClock::Scaled, TweenClock::Unscaled] {
            let mut app = App::new();
            let mut time = Time::new();
            time.advance_seconds_before_schedule(2.);
            app.add_resource(time);
            TweenPlugin {
                capacity: TweenCapacity {
                    tweens: 1,
                    sequences: 1,
                    timeline_nodes: 3,
                    callbacks: 1,
                    pending_notifications: 8,
                },
            }
            .build(&mut app);
            let handle = TweenClip::delay(0.125)
                .unwrap()
                .append(TweenClip::callback(|_| {}))
                .unwrap()
                .with(TweenSettings {
                    clock,
                    update_phase: phase,
                    repeat: TweenRepeat::restart(32).unwrap(),
                    ..Default::default()
                })
                .unwrap()
                .play(&mut app.world)
                .unwrap();
            let mut values = [TweenAdvanceDiagnostic::default(); 9];
            assert_eq!(
                TweenPlugin::copy_scheduled_diagnostics(&app.world, &mut []),
                0
            );
            assert_eq!(
                TweenPlugin::copy_scheduled_diagnostics(&app.world, &mut values[..3]),
                3
            );
            app.update();
            app.update();
            assert_eq!(
                TweenPlugin::copy_scheduled_diagnostics(&app.world, &mut values),
                8
            );
            assert_eq!(values[8], TweenAdvanceDiagnostic::default());
            for (index, value) in values[..8].iter().enumerate() {
                assert_eq!(value.clock as usize, index % 2);
                assert_eq!(value.phase as usize, index / 2);
                if value.clock == clock && value.phase == phase {
                    assert_eq!(value.last_error, Some(TweenError::CapacityExceeded));
                    assert_eq!(value.consecutive_rejections, 2);
                    assert_eq!(value.discarded_time, 4.);
                } else {
                    assert_eq!(value.last_error, None);
                    assert_eq!(value.consecutive_rejections, 0);
                    assert_eq!(value.discarded_time, 0.);
                }
            }
            let index = phase as usize * 2 + clock as usize;
            app.world
                .get_resource_mut::<Time>()
                .unwrap()
                .advance_seconds_before_schedule(0.125);
            app.update();
            assert_eq!(handle.get_snapshot(&app.world).unwrap().elapsed, 0.125);
            TweenPlugin::copy_scheduled_diagnostics(&app.world, &mut values);
            assert_eq!(values[index].last_error, Some(TweenError::CapacityExceeded));
            assert_eq!(values[index].consecutive_rejections, 0);
            assert_eq!(values[index].discarded_time, 4.);
            TweenPlugin::reset(&mut app.world);
            TweenPlugin::copy_scheduled_diagnostics(&app.world, &mut values);
            assert!(values.iter().all(|value| value.last_error.is_none()
                && value.consecutive_rejections == 0
                && value.discarded_time == 0.));
        }
    }
}

#[cfg(feature = "ffi")]
#[test]
fn scheduled_diagnostics_bridge_checks_pointers_and_copies_the_same_records() {
    use acacia_scripting_core::{StatusCode, ffi::world_ptr::enter_world};
    let mut world = acacia_ecs::World::new();
    enter_world(&mut world, |_scope| {
        let mut values = [ffi::TweenAdvanceDiagnosticFfi::default(); 9];
        let mut count = 0;
        // SAFETY: arrays and count remain aligned, disjoint and valid for the calls.
        unsafe {
            assert_eq!(
                ffi::acacia_tween_copy_scheduled_diagnostics(
                    values.as_mut_ptr(),
                    9,
                    Out::from(&mut count)
                ),
                StatusCode::Ok
            );
            assert_eq!(count, 8);
            assert_eq!(
                ffi::acacia_tween_copy_scheduled_diagnostics(
                    std::ptr::null_mut(),
                    0,
                    Out::from(&mut count)
                ),
                StatusCode::Ok
            );
            assert_eq!(count, 0);
            assert_eq!(
                ffi::acacia_tween_copy_scheduled_diagnostics(
                    std::ptr::null_mut(),
                    1,
                    Out::from(&mut count)
                ),
                StatusCode::InvalidArgument
            );
        }
        for (index, value) in values[..8].iter().enumerate() {
            assert_eq!(value.clock as usize, index % 2);
            assert_eq!(value.phase as usize, index / 2);
            assert_eq!(value.has_error, 0);
        }
    })
    .unwrap();
}
