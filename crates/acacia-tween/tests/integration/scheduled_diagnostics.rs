use acacia_app::{App, Plugin, Time};
use acacia_tween::*;

#[test]
fn scheduled_diagnostics_are_ordered_persistent_and_reset_with_the_session() {
    for phase in [
        TweenUpdatePhase::Update,
        TweenUpdatePhase::FixedUpdate,
        TweenUpdatePhase::LateUpdate,
        TweenUpdatePhase::EarlyUpdate,
    ] {
        for clock in [TweenClock::GAME, TweenClock::REAL] {
            let mut app = App::new();
            let mut time = acacia_app::engine::TimeState::new().into_time();
            acacia_app::engine::TimeState::of_mut(&mut time).advance_seconds_before_schedule(2.);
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
            let handle = acacia_tween::engine::clip_play(
                &TweenClip::delay(0.125)
                    .unwrap()
                    .append(acacia_tween::engine::clip_callback(|_| {}))
                    .unwrap()
                    .with(
                        TweenSettings::default()
                            .with_clock(clock)
                            .with_update_phase(phase)
                            .with_repeat(TweenRepeat::restart(32).unwrap()),
                    )
                    .unwrap(),
                &mut app.world,
            )
            .unwrap();
            let mut values = [TweenAdvanceDiagnostic::default(); 9];
            assert_eq!(TweenPlugin::copy_scheduled_diagnostics(&app.world, &mut []), 0);
            assert_eq!(TweenPlugin::copy_scheduled_diagnostics(&app.world, &mut values[..3]), 3);
            app.update();
            app.update();
            assert_eq!(TweenPlugin::copy_scheduled_diagnostics(&app.world, &mut values), 8);
            assert_eq!(values[8], TweenAdvanceDiagnostic::default());
            for (index, value) in values[..8].iter().enumerate() {
                assert_eq!(
                    acacia_tween::engine::clock_wire_code(value.clock).unwrap() as usize,
                    index % 2
                );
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
            let index = phase as usize * 2 + acacia_tween::engine::clock_wire_code(clock).unwrap() as usize;
            acacia_app::engine::TimeState::of_mut(&mut app.world.get_resource_mut::<Time>().unwrap())
                .advance_seconds_before_schedule(0.125);
            app.update();
            assert_eq!(
                acacia_tween::engine::handle_get_snapshot(&handle, &app.world)
                    .unwrap()
                    .elapsed,
                0.125
            );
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
