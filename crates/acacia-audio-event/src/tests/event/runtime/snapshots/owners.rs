use super::*;
use acacia_audio_core::BusId;
use acacia_audio_device::Instrument;
use acacia_audio_mixer::clock::Quantization;
use acacia_audio_mixer::voice::fade::FadeShape;

fn weights(output: &[f32], weight: impl Fn(usize) -> f32) {
    for (frame, samples) in output.as_chunks::<2>().0.iter().enumerate() {
        level(samples, -12.0 * weight(frame));
    }
}

#[test]
fn snapshot_owners_keep_independent_attacks_and_releases_through_a_weight_crossover() {
    let mut h = Harness::new(32);
    asset(&mut h, "duck.acaciadata", 0.02, 0.02);
    tone(&mut h);
    let first = begin(&mut h, None);
    h.tick();
    weights(&h.render(480), |frame| frame as f32 / 960.0);
    let second = begin(&mut h, None);
    h.tick();
    weights(&h.render(240), |frame| (480 + frame) as f32 / 960.0);
    h.events.stop(first, Fade::linear(0.02)).unwrap();
    h.tick();
    assert_eq!(h.events.state(first), EventState::Stopping);
    weights(&h.render(961), |frame| {
        let release = 0.75 * (1.0 - frame as f32 / 960.0).max(0.0);
        let attack = ((240 + frame) as f32 / 960.0).min(1.0);
        release.max(attack)
    });
    h.tick();
    assert_eq!(h.events.state(first), EventState::Stopped);
    assert_eq!(h.events.state(second), EventState::Sustaining);
    assert!(h.events.instance(first).unwrap().error().is_none());
    level(&h.render(8), -12.0);
}

#[test]
fn snapshot_owners_retain_zero_intensity_and_restart_with_the_last_target() {
    for shape in [
        FadeShape::Linear,
        FadeShape::EaseIn,
        FadeShape::EaseOut,
        FadeShape::SCurve,
    ] {
        let mut h = Harness::new(32);
        asset(&mut h, "duck.acaciadata", 0.0, 0.0);
        tone(&mut h);
        let id = begin(&mut h, None);
        h.events
            .set_snapshot_intensity(id, 0.0, Fade::NONE)
            .unwrap();
        h.tick();
        level(&h.render(4_800), 0.0);
        h.tick();
        assert!(!h.mixer.snapshot_active("duck"));
        assert_eq!(h.events.state(id), EventState::Sustaining);
        h.events.pause(id).unwrap();
        h.events
            .set_snapshot_intensity(
                id,
                0.5,
                Fade {
                    seconds: 0.01,
                    shape,
                },
            )
            .unwrap();
        h.tick();
        weights(&h.render(481), |frame| {
            0.5 * shape.sample(frame as f32 / 480.0)
        });
        h.tick();
        assert_eq!(h.events.snapshot_intensity(id).unwrap(), 0.5);
        h.events.stop(id, Fade::NONE).unwrap();
        h.tick();
        level(&h.render(8), 0.0);
        h.events.start(id, Quantization::Immediate).unwrap();
        h.tick();
        level(&h.render(8), -6.0);
    }
}

#[test]
fn snapshot_owners_edit_scheduled_intensity_without_starting_early() {
    let mut h = Harness::new(32);
    asset(&mut h, "duck.acaciadata", 0.0, 0.0);
    tone(&mut h);
    let id = h
        .events
        .create(Arc::new(definition(Instrument::Snapshot {
            snapshot: "duck.acaciadata".into(),
            duration_seconds: None,
        })))
        .unwrap();
    h.events.start(id, Quantization::NextBeat).unwrap();
    h.tick();
    level(&h.render(99), 0.0);
    h.events
        .set_snapshot_intensity(id, 0.5, Fade::linear(0.01))
        .unwrap();
    h.tick();
    let output = h.render(23_900 + 481);
    level(&output[..23_900 * 2], 0.0);
    weights(&output[23_900 * 2..], |frame| 0.5 * frame as f32 / 480.0);
}

#[test]
fn snapshot_owners_and_manual_activation_fade_independently() {
    let mut h = Harness::new(32);
    let data = asset(&mut h, "duck.acaciadata", 0.02, 0.01);
    tone(&mut h);
    h.mixer.register_snapshot(&data).unwrap();
    h.mixer
        .activate_snapshot("duck", Fade::linear(0.02))
        .unwrap();
    let id = begin(&mut h, None);
    h.events
        .set_snapshot_intensity(id, 0.25, Fade::NONE)
        .unwrap();
    h.tick();
    weights(&h.render(480), |frame| (frame as f32 / 960.0).max(0.25));
    h.mixer
        .deactivate_snapshot("duck", Fade::linear(0.01))
        .unwrap();
    h.tick();
    weights(&h.render(481), |frame| {
        (0.5 * (1.0 - frame as f32 / 480.0)).max(0.25)
    });
    h.tick();
    level(&h.render(8), -3.0);
    h.events.stop(id, Fade::NONE).unwrap();
    h.tick();
    level(&h.render(8), 0.0);
}

#[test]
fn snapshot_owners_reject_invalid_edits_without_changing_the_target_or_releasing_other_owners() {
    let mut h = Harness::new(32);
    asset(&mut h, "duck.acaciadata", 0.0, 0.01);
    let id = begin(&mut h, None);
    h.events
        .set_snapshot_intensity(id, 0.25, Fade::NONE)
        .unwrap();
    for intensity in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -0.01, 1.01] {
        assert!(
            h.events
                .set_snapshot_intensity(id, intensity, Fade::NONE)
                .is_err()
        );
    }
    for seconds in [f32::NAN, f32::INFINITY, -1.0] {
        assert!(
            h.events
                .set_snapshot_intensity(id, 0.75, Fade::linear(seconds))
                .is_err()
        );
    }
    assert_eq!(h.events.snapshot_intensity(id).unwrap(), 0.25);
    h.tick();
    h.events.stop(id, Fade::linear(0.01)).unwrap();
    assert!(
        h.events
            .set_snapshot_intensity(id, 0.75, Fade::NONE)
            .is_err()
    );
    assert_eq!(h.events.snapshot_intensity(id).unwrap(), 0.25);
    h.events.release(id).unwrap();
    assert!(h.events.snapshot_intensity(id).is_err());
    assert!(
        h.events
            .set_snapshot_intensity(id, 0.75, Fade::NONE)
            .is_err()
    );
    let ordinary = h
        .events
        .create(Arc::new(definition(Instrument::Single {
            clip: "tone".into(),
        })))
        .unwrap();
    assert!(h.events.snapshot_intensity(ordinary).is_err());
    assert!(
        h.events
            .set_snapshot_intensity(ordinary, 0.5, Fade::NONE)
            .is_err()
    );
    assert_eq!(
        h.events.instance(ordinary).unwrap().state(),
        EventState::Created
    );
}

#[test]
fn snapshot_owners_retry_intensity_after_queue_backpressure_without_restarting_the_fade() {
    let mut h = Harness::new(1);
    asset(&mut h, "duck.acaciadata", 0.0, 0.0);
    tone(&mut h);
    let id = begin(&mut h, None);
    h.tick();
    level(&h.render(1), -12.0);
    h.mixer.set_bus_volume(BusId(0), 1.0, Fade::NONE).unwrap();
    h.events
        .set_snapshot_intensity(id, 0.0, Fade::linear(0.01))
        .unwrap();
    h.tick();
    assert!(h.events.instance(id).unwrap().error().is_none());
    h.render(240);
    h.tick();
    weights(&h.render(241), |frame| 0.5 - frame as f32 / 480.0);
    h.tick();
    assert_eq!(h.events.state(id), EventState::Sustaining);
    assert!(!h.mixer.snapshot_active("duck"));
    level(&h.render(1), 0.0);
    h.events
        .set_snapshot_intensity(id, 0.75, Fade::NONE)
        .unwrap();
    h.tick();
    level(&h.render(1), -9.0);
}

#[test]
fn snapshot_owners_reject_conflicting_assets_while_silent_or_releasing_before_a_future_start() {
    for silent in [false, true] {
        let mut h = Harness::new(32);
        asset(&mut h, "duck.acaciadata", 0.0, 0.01);
        tone(&mut h);
        let first = begin(&mut h, None);
        if silent {
            h.events
                .set_snapshot_intensity(first, 0.0, Fade::NONE)
                .unwrap();
        }
        h.tick();
        h.render(1);
        if !silent {
            h.events.key_off(first).unwrap();
            h.tick();
        }
        let mut conflict = h.snapshots["duck.acaciadata"]
            .get()
            .unwrap()
            .as_ref()
            .clone();
        conflict.bus_volumes[0].1 = -24.0;
        let handle = Handle::new(AssetId::new());
        handle.set_loading();
        handle.set_loaded(conflict);
        h.snapshots.insert("conflict.acaciadata".into(), handle);
        let second = h
            .events
            .create(Arc::new(definition(Instrument::Snapshot {
                snapshot: "conflict.acaciadata".into(),
                duration_seconds: None,
            })))
            .unwrap();
        h.events.start(second, Quantization::NextBeat).unwrap();
        h.tick();
        assert!(h.events.instance(second).unwrap().error().is_some());
        weights(&h.render(481), |frame| {
            if silent {
                0.0
            } else {
                1.0 - frame as f32 / 480.0
            }
        });
        h.tick();
        assert_eq!(h.events.state(second), EventState::Stopped);
        if silent {
            h.events
                .set_snapshot_intensity(first, 0.25, Fade::NONE)
                .unwrap();
            h.tick();
            level(&h.render(1), -3.0);
        }
    }
}

#[test]
fn snapshot_owners_mix_replacement_and_retirement_have_no_render_memory_operations() {
    let mut h = Harness::new(32);
    asset(&mut h, "duck.acaciadata", 0.0, 0.0);
    tone(&mut h);
    let first = begin(&mut h, None);
    let second = begin(&mut h, None);
    h.tick();
    h.render(1);
    h.events
        .set_snapshot_intensity(first, 0.25, Fade::ease_out(0.1))
        .unwrap();
    h.events
        .set_snapshot_intensity(second, 0.5, Fade::ease_in(0.1))
        .unwrap();
    h.tick();
    while let Ok(command) = h.receiver.try_recv() {
        let operations =
            acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
                h.engine.apply_command(command).unwrap();
                h.engine.render(&mut [0.0; 128], 64, 2, 48_000);
            });
        assert_eq!(operations.allocations, 0);
        assert_eq!(operations.deallocations, 0);
    }
    h.events.stop(first, Fade::NONE).unwrap();
    h.events.stop(second, Fade::NONE).unwrap();
    h.tick();
    while let Ok(command) = h.receiver.try_recv() {
        let operations =
            acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
                h.engine.apply_command(command).unwrap();
                h.engine.render(&mut [0.0; 128], 64, 2, 48_000);
            });
        assert_eq!(operations.allocations, 0);
        assert_eq!(operations.deallocations, 0);
    }
    assert!(!h.mixer.snapshot_active("duck"));
}
