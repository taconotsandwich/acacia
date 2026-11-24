use super::*;

fn settled() -> MultibandDynamics {
    let mut effect =
        MultibandDynamics::new(512, 1, 48_000, &acacia_audio_core::AudioMemory::default()).unwrap();
    effect.process(&mut vec![0.1; 48_000], 48_000, 1, 48_000, None);
    effect
}

#[test]
fn live_makeup_gain_moves_smoothly_to_the_reported_target() {
    let mut effect = settled();
    assert!(effect.set_param(MultibandDynamics::LOW_GAIN_DB, (-24.0).into()));
    assert_eq!(
        effect
            .param(MultibandDynamics::LOW_GAIN_DB)
            .unwrap()
            .float(),
        Some(-24.0)
    );
    let mut output = [0.1; 512];
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        effect.process(&mut output, 512, 1, 48_000, None);
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    let mut previous = 0.1;
    for sample in output {
        assert!(
            (sample - previous).abs() < 0.002,
            "gain jump {previous} -> {sample}"
        );
        previous = sample;
    }
    assert!((previous - 0.1 * db_to_gain(-24.0)).abs() < 0.00001);
}

#[test]
fn parameter_ramps_survive_snapshots_and_callback_partitioning() {
    let mut original = settled();
    original.set_param(MultibandDynamics::LOW_GAIN_DB, (-12.0).into());
    original.set_param(MultibandDynamics::LOW_CROSSOVER_HZ, 1500.0.into());
    original.process(&mut [0.1; 73], 73, 1, 48_000, None);
    let mut state = Vec::new();
    original.write_snapshot(&mut state).unwrap();
    let mut restored = settled();
    restored.restore_snapshot(&state).unwrap();
    let mut expected = [0.1; 512];
    let mut actual = expected;
    original.process(&mut expected, 512, 1, 48_000, None);
    for part in actual.chunks_mut(19) {
        restored.process(part, part.len(), 1, 48_000, None);
    }
    assert_eq!(actual, expected);
    assert!(
        actual
            .iter()
            .all(|sample| sample.is_finite() && sample.abs() < 0.2)
    );
}

#[test]
fn repeating_a_target_does_not_extend_the_gain_transition() {
    let mut once = settled();
    let mut repeated = settled();
    once.set_param(MultibandDynamics::LOW_GAIN_DB, (-24.0).into());
    let mut expected = [0.1; 512];
    let mut actual = expected;
    once.process(&mut expected, 512, 1, 48_000, None);
    for frame in &mut actual {
        repeated.set_param(MultibandDynamics::LOW_GAIN_DB, (-24.0).into());
        repeated.process(std::slice::from_mut(frame), 1, 1, 48_000, None);
    }
    assert_eq!(actual, expected);
}

#[test]
fn live_crossovers_and_band_gains_stay_bounded_at_parameter_extremes() {
    for rate in [44_100, 48_000, 192_000] {
        let mut effect =
            MultibandDynamics::new(512, 2, rate, &acacia_audio_core::AudioMemory::default())
                .unwrap();
        effect.process(
            &mut [0.1, -0.1].repeat(rate as usize),
            rate as usize,
            2,
            rate,
            None,
        );
        let mut frame = 0usize;
        let mut buffer = [0.0; 1024];
        for block in 0..64 {
            let (low, high, gain) = if block % 2 == 0 {
                (10.0, 20_000.0, -24.0)
            } else {
                (20_000.0, 10.0, 24.0)
            };
            effect.set_param(MultibandDynamics::LOW_CROSSOVER_HZ, low.into());
            effect.set_param(MultibandDynamics::HIGH_CROSSOVER_HZ, high.into());
            effect.set_param(MultibandDynamics::LOW_GAIN_DB, gain.into());
            effect.set_param(MultibandDynamics::MID_GAIN_DB, (-gain).into());
            for pair in buffer.as_chunks_mut::<2>().0 {
                let phase = std::f32::consts::TAU * frame as f32 / rate as f32;
                let input = 0.05 * (phase * 83.0).sin() + 0.05 * (phase * 7100.0).sin();
                pair.copy_from_slice(&[input, -input]);
                frame += 1;
            }
            effect.process(&mut buffer, 512, 2, rate, None);
            let peak = buffer
                .iter()
                .fold(0.0f32, |peak, sample| peak.max(sample.abs()));
            assert!(
                buffer
                    .iter()
                    .all(|sample| sample.is_finite() && sample.abs() < 2.0),
                "unbounded crossover transition at {rate} Hz, block {block}: peak {peak}"
            );
            for pair in buffer.as_chunks::<2>().0 {
                assert!((pair[0] + pair[1]).abs() < 0.00001);
            }
        }
    }
}
