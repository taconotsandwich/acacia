use super::*;

fn motion(duration: f64) -> Motion {
    Motion {
        duration,
        speed: 1.0,
        looping: false,
        playing: true,
    }
}

fn engine() -> PlaybackClock {
    PlaybackClock::new(ClockSource::EngineTime)
}

#[test]
fn the_default_source_is_the_audio_master() {
    assert_eq!(PlaybackClock::default().source(), ClockSource::AudioMaster);
}

#[test]
fn a_held_transport_does_not_advance() {
    let mut clock = engine();
    let held = Motion {
        playing: false,
        ..motion(0.3)
    };
    assert_eq!(clock.step(None, 0.05, held), ClockStep::Advanced);
    assert_eq!(clock.position(), 0.0);
}

#[test]
fn engine_time_scales_by_speed() {
    let mut clock = engine();
    let fast = Motion {
        speed: 2.0,
        ..motion(0.4)
    };
    clock.step(None, 0.1, fast);
    assert!((clock.position() - 0.2).abs() < 1e-9);
}

#[test]
fn engine_time_ends_and_clamps_at_the_duration() {
    let mut clock = engine();
    assert_eq!(clock.step(None, 0.5, motion(0.2)), ClockStep::Ended);
    assert!((clock.position() - 0.2).abs() < 1e-9);
}

#[test]
fn engine_time_wraps_a_looping_clip() {
    let mut clock = engine();
    let looping = Motion {
        looping: true,
        ..motion(0.2)
    };
    assert_eq!(clock.step(None, 0.25, looping), ClockStep::Looped);
    assert!((clock.position() - 0.05).abs() < 1e-9);
}

#[test]
fn the_audio_master_takes_the_position_rather_than_integrating_towards_it() {
    let mut clock = PlaybackClock::default();
    // A dt large enough to end the clip on its own is ignored: the master says
    // where the clip is, so drift cannot accumulate against it.
    clock.step(Some(0.25), 10.0, motion(0.4));
    assert!((clock.position() - 0.25).abs() < 1e-9);
}

#[test]
fn the_audio_master_falls_back_to_engine_time_when_the_mixer_has_none() {
    let mut clock = PlaybackClock::default();
    clock.step(None, 0.1, motion(0.4));
    assert!((clock.position() - 0.1).abs() < 1e-9);
}

#[test]
fn a_crossed_loop_boundary_is_reported_once() {
    let mut clock = PlaybackClock::default();
    let looping = Motion {
        looping: true,
        ..motion(0.2)
    };
    assert_eq!(clock.step(Some(0.45), 0.0, looping), ClockStep::Looped);
    assert!((clock.position() - 0.05).abs() < 1e-9);
    assert_eq!(clock.step(Some(0.46), 0.0, looping), ClockStep::Advanced);
}

#[test]
fn a_restarted_voice_counts_wraps_from_zero_again() {
    let mut clock = PlaybackClock::default();
    let looping = Motion {
        looping: true,
        ..motion(0.2)
    };
    clock.step(Some(0.45), 0.0, looping);
    clock.reset_loop_index();
    assert_eq!(clock.step(Some(0.45), 0.0, looping), ClockStep::Looped);
}

#[test]
fn a_manual_clock_ignores_both_masters() {
    let mut clock = PlaybackClock::new(ClockSource::Manual);
    assert_eq!(
        clock.step(Some(0.25), 0.5, motion(0.4)),
        ClockStep::Advanced
    );
    assert_eq!(clock.position(), 0.0);
    clock.set_position(0.3);
    assert!((clock.position() - 0.3).abs() < 1e-9);
}

#[test]
fn changing_the_source_leaves_the_position_alone() {
    let mut clock = engine();
    clock.step(None, 0.1, motion(1.0));
    clock.set_source(ClockSource::Manual);
    assert!((clock.position() - 0.1).abs() < 1e-9);
    assert_eq!(clock.source(), ClockSource::Manual);
}

#[test]
fn seeking_clamps_into_the_clip() {
    let mut clock = engine();
    clock.seek_to(-5.0, 0.3);
    assert_eq!(clock.position(), 0.0);
    clock.seek_to(0.15, 0.3);
    assert!((clock.position() - 0.15).abs() < 1e-9);
    clock.seek_to(99.0, 0.3);
    assert!((clock.position() - 0.3).abs() < 1e-9);
}

#[test]
fn a_clip_of_unknown_length_clamps_every_seek_to_the_start() {
    let mut clock = engine();
    clock.seek_to(0.15, 0.0);
    assert_eq!(clock.position(), 0.0);
}

#[test]
fn non_finite_inputs_do_not_poison_the_position() {
    let mut clock = engine();
    clock.step(None, f64::INFINITY, motion(0.3));
    assert_eq!(clock.position(), 0.0);
    clock.seek_to(f64::NAN, 0.3);
    assert_eq!(clock.position(), 0.0);
    clock.set_position(f64::NAN);
    assert_eq!(clock.position(), 0.0);
    let nan_speed = Motion {
        speed: f32::NAN,
        ..motion(0.3)
    };
    clock.step(None, 0.1, nan_speed);
    assert_eq!(clock.position(), 0.0);
    let mut master = PlaybackClock::default();
    master.step(Some(f64::NAN), 0.1, motion(0.3));
    assert!((master.position() - 0.1).abs() < 1e-9);
}

#[test]
fn a_clip_with_no_duration_never_moves() {
    let mut clock = engine();
    assert_eq!(clock.step(None, 0.1, motion(0.0)), ClockStep::Advanced);
    assert_eq!(clock.position(), 0.0);
}

#[test]
fn rewinding_forgets_the_loop_index_too() {
    let mut clock = PlaybackClock::default();
    let looping = Motion {
        looping: true,
        ..motion(0.2)
    };
    clock.step(Some(0.45), 0.0, looping);
    clock.rewind();
    assert_eq!(clock.position(), 0.0);
    assert_eq!(clock.step(Some(0.45), 0.0, looping), ClockStep::Looped);
}
