use super::*;
use acacia_audio_core::AudioEventId;
use acacia_audio_core::engine::RawId as _;

fn close(actual: f32, db: f32) {
    let expected = 10.0_f32.powf(db / 20.0);
    assert!((actual - expected).abs() < 1e-6, "{actual} != {expected} ({db} dB)");
}

#[test]
fn snapshot_priority_preserves_lower_mix_until_scheduled_start_inside_a_block() {
    for high_db in [-12.0, 0.0] {
        let mut h = Harness::new(32);
        h.play();
        h.activate(snapshot("low", -6.0, 0.0));
        let mut high = snapshot("high", high_db, 0.0);
        high.priority = 2;
        h.mixer
            .acquire_snapshot_event(
                AudioEventId::from_raw(1),
                Arc::new(high),
                200.into(),
                1.0,
                AudioFade::IMMEDIATE,
            )
            .unwrap();
        h.mixer.update_snapshots().unwrap();
        let output = h.render(300);
        for (index, sample) in output.into_iter().enumerate() {
            close(sample, if index < 200 { -6.0 } else { high_db });
        }
    }
}

#[test]
fn snapshot_priority_restores_the_current_lower_fade_at_the_exact_release_sample() {
    let mut h = Harness::new(32);
    h.play();
    h.activate(snapshot("low", -6.0, 1.0));
    let mut high = snapshot("high", -12.0, 0.0);
    high.priority = 2;
    h.activate(high);
    h.mixer.update_snapshots().unwrap();
    h.render(100);
    h.mixer.deactivate_snapshot("high", AudioFade::linear(0.1)).unwrap();
    h.mixer.update_snapshots().unwrap();
    // Both the upper release and the continuing lower fade cross this one
    // block without another game-thread snapshot update.
    for (index, sample) in h.render(300).into_iter().enumerate() {
        let db = if index < 100 {
            let high = 1.0 - index as f32 / 100.0;
            let low = (100 + index) as f32 / 1000.0;
            -12.0 * high - 6.0 * low.min(1.0 - high)
        } else {
            -6.0 * (100 + index) as f32 / 1000.0
        };
        close(sample, db);
    }
}

#[test]
fn snapshot_priority_uses_activation_order_for_equal_priorities_and_restores_the_previous_one() {
    let mut h = Harness::new(32);
    h.play();
    h.activate(snapshot("first", -3.0, 0.0));
    h.mixer
        .acquire_snapshot_event(
            AudioEventId::from_raw(1),
            Arc::new(snapshot("second", -9.0, 0.0)),
            10.into(),
            1.0,
            AudioFade::IMMEDIATE,
        )
        .unwrap();
    h.mixer.update_snapshots().unwrap();
    let output = h.render(20);
    close(output[9], -3.0);
    close(output[10], -9.0);
    h.mixer
        .release_snapshot_event(AudioEventId::from_raw(1), "second", 20, AudioFade::linear(0.01))
        .unwrap();
    h.mixer.update_snapshots().unwrap();
    let output = h.render(20);
    close(output[0], -9.0);
    close(output[10], -3.0);
}

#[test]
fn snapshot_priority_replacement_rejection_and_reset_never_free_on_the_render_thread() {
    let mut h = Harness::new(32);
    h.play();
    h.activate(snapshot("first", -6.0, 0.0));
    h.mixer.update_snapshots().unwrap();
    h.drain();
    h.activate(snapshot("second", -12.0, 0.0));
    h.mixer.update_snapshots().unwrap();
    let command = h.receiver.recv().unwrap();
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        h.engine.apply_command(command).unwrap();
        h.engine.render(&mut [0.0; 16], 16, 1, 1_000);
    });
    assert_eq!(operations.allocations, 0);
    assert_eq!(operations.deallocations, 0);
    close(h.engine.graph.buses[0].snapshot.gain_at(0), -12.0);
    let unknown = AudioCommand::SetBusSnapshot {
        bus: AudioBusId::from_raw(u32::MAX),
        mix: h.engine.graph.buses[0].snapshot.clone(),
    };
    let memory = h.audio.memory();
    let invalid = acacia_audio_mixer::mixer::snapshot_ramp::SnapshotMix::new(
        h.engine.graph.buses[0]
            .snapshot
            .layers()
            .iter()
            .enumerate()
            .map(|(index, layer)| {
                acacia_audio_mixer::mixer::snapshot_ramp::SnapshotLayer::new(
                    if index == 0 { f32::NAN } else { layer.volume_db },
                    layer.ramps.iter().cloned().map(Ok),
                    &memory,
                )
            }),
        &memory,
    )
    .unwrap();
    let invalid = AudioCommand::SetBusSnapshot {
        bus: AudioBusId::MASTER,
        mix: invalid,
    };
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        h.engine.apply_command(unknown).unwrap();
        h.engine.apply_command(invalid).unwrap();
    });
    assert_eq!(operations.allocations, 0);
    assert_eq!(operations.deallocations, 0);
    close(h.engine.graph.buses[0].snapshot.gain_at(0), -12.0);
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        h.engine.graph.reset();
        h.engine.render(&mut [0.0; 16], 16, 1, 1_000);
        h.engine
            .apply_command(AudioCommand::SetBusSnapshot {
                bus: AudioBusId::MASTER,
                mix: Default::default(),
            })
            .unwrap();
    });
    assert_eq!(operations.allocations, 0);
    assert_eq!(operations.deallocations, 0);
    close(h.engine.graph.buses[0].snapshot.gain_at(0), 0.0);
}
