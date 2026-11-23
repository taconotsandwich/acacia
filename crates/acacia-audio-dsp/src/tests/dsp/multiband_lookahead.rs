use super::*;
use acacia_benchmark_support::counting_alloc::measure_memory_operations;
use acacia_audio_core::{AudioError, AudioMemory, AudioMemoryCategory};

fn effect(channels: usize, rate: u32, delay: f32) -> MultibandDynamics {
    let mut effect = MultibandDynamics::new(512, channels, rate, &AudioMemory::default()).unwrap();
    assert!(effect.set_param(MultibandDynamics::LOOKAHEAD_MS, delay.into()));
    effect
}

fn save(effect: &MultibandDynamics) -> Vec<u8> {
    let mut bytes = Vec::new();
    effect.write_snapshot(&mut bytes).unwrap();
    bytes
}

#[test]
fn lookahead_delays_all_program_bands_by_the_reported_latency() {
    for channels in [1, 2, 12, 64] {
        let mut immediate = effect(channels, 1000, 0.0);
        let mut delayed = effect(channels, 1000, 5.0);
        let signal: Vec<f32> = (0..40 * channels)
            .map(|i| ((i / channels) as f32 * 0.17).sin() * (i % channels + 1) as f32 * 0.01)
            .collect();
        let mut expected = signal.clone();
        immediate.process(&mut expected, 40, channels, 1000, None);
        let mut actual = signal;
        for block in actual.chunks_mut(7 * channels) {
            delayed.process(block, block.len() / channels, channels, 1000, None);
        }
        assert_eq!(delayed.latency_frames(), 5);
        assert!(actual[..5 * channels].iter().all(|sample| *sample == 0.0));
        assert_eq!(&actual[5 * channels..], &expected[..35 * channels]);
        assert_eq!(delayed.tail_samples(), immediate.tail_samples() + 5);
    }
}

#[test]
fn changing_lookahead_and_processing_reuses_admitted_history() {
    let memory = AudioMemory::default();
    memory.set_limit(Some(AudioMemoryCategory::Dsp), 0).unwrap();
    assert!(matches!(
        MultibandDynamics::new(512, 2, 48_000, &memory),
        Err(AudioError::MemoryBudget { .. })
    ));
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    memory
        .set_limit(Some(AudioMemoryCategory::Dsp), u64::MAX)
        .unwrap();
    let mut effect = MultibandDynamics::new(512, 2, 48_000, &memory).unwrap();
    let bytes = memory.usage(None).reserved_bytes;
    assert!(bytes >= 481 * 2 * 3 * 4);
    memory
        .set_limit(Some(AudioMemoryCategory::Dsp), bytes)
        .unwrap();
    let mut output = [0.125; 64];
    let operations = measure_memory_operations(|| {
        for delay in [0.0, 1.0, 5.0, 10.0, 0.0] {
            assert!(effect.set_param(MultibandDynamics::LOOKAHEAD_MS, delay.into()));
            effect.process(&mut output, 32, 2, 48_000, None);
            assert_eq!(
                effect.latency_frames(),
                super::super::frames_for_ms(delay, 48_000)
            );
        }
        effect.reset();
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(memory.usage(None).reserved_bytes, bytes);
    drop(effect);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn lookahead_snapshot_restores_pending_audio_and_rejects_damage_atomically() {
    let mut original = effect(2, 1000, 10.0);
    original.process(&mut [0.5; 14], 7, 2, 1000, None);
    let bytes = save(&original);
    let mut restored = effect(2, 1000, 0.0);
    restored.restore_snapshot(&bytes).unwrap();
    assert_eq!(restored.latency_frames(), 10);
    let mut expected = [0.0; 40];
    let mut actual = expected;
    original.process(&mut expected, 20, 2, 1000, None);
    restored.process(&mut actual, 20, 2, 1000, None);
    assert_eq!(actual, expected);
    assert!(actual.iter().any(|value| value.abs() > 0.01));
    let before = save(&restored);
    assert!(
        restored
            .restore_snapshot(&bytes[..bytes.len() - 1])
            .is_err()
    );
    assert_eq!(save(&restored), before);
    let mut wrong_format = effect(1, 1000, 10.0);
    assert!(wrong_format.restore_snapshot(&bytes).is_err());
}

#[test]
fn authored_lookahead_uses_the_same_parameter_and_latency_contract() {
    let config: super::super::DspEffectConfig =
        toml::from_str("type = 'MultibandDynamics'\nlookahead_ms = 3.0").unwrap();
    let effect = config
        .build(64, 2, 48_000, &AudioMemory::default())
        .unwrap();
    assert_eq!(
        effect
            .param(MultibandDynamics::LOOKAHEAD_MS)
            .unwrap()
            .float(),
        Some(3.0)
    );
    assert_eq!(effect.latency_frames(), 144);
}

#[test]
fn lookahead_reduces_the_attack_transient_before_the_program_reaches_the_output() {
    let rate = 48_000;
    let mut immediate = effect(1, rate, 0.0);
    let mut delayed = effect(1, rate, 10.0);
    for processor in [&mut immediate, &mut delayed] {
        for band in 0..3 {
            processor.set_param(2 + band * 7, (-20.0).into());
            processor.set_param(3 + band * 7, 10.0.into());
            processor.set_param(6 + band * 7, 10.0.into());
            processor.set_param(7 + band * 7, 1000.0.into());
        }
    }
    let signal: Vec<_> = (0..1440)
        .map(|frame| (std::f32::consts::TAU * 1000.0 * frame as f32 / rate as f32).sin())
        .collect();
    let mut without_delay = signal.clone();
    let mut with_delay = signal;
    immediate.process(&mut without_delay, 1440, 1, rate, None);
    delayed.process(&mut with_delay, 1440, 1, rate, None);
    let peak = |samples: &[f32]| {
        samples
            .iter()
            .fold(0.0f32, |peak, sample| peak.max(sample.abs()))
    };
    let early = peak(&without_delay[..240]);
    let anticipated = peak(&with_delay[480..720]);
    assert!(
        early > 0.1,
        "uncompressed attack must be observable: {early}"
    );
    assert!(
        anticipated < early * 0.8,
        "lookahead attack {anticipated}, immediate attack {early}"
    );
    assert!(with_delay[..480].iter().all(|sample| *sample == 0.0));
}

#[test]
fn fast_release_does_not_let_a_delayed_impulse_escape_compression() {
    let mut immediate = effect(1, 48_000, 0.0);
    let mut delayed = effect(1, 48_000, 10.0);
    for processor in [&mut immediate, &mut delayed] {
        for band in 0..3 {
            processor.set_param(2 + band * 7, (-20.0).into());
            processor.set_param(3 + band * 7, 20.0.into());
            processor.set_param(6 + band * 7, 0.0.into());
            processor.set_param(7 + band * 7, 0.0.into());
        }
    }
    let mut input = [0.0; 1440];
    input[0] = 1.0;
    let mut output = input;
    immediate.process(&mut input, 1440, 1, 48_000, None);
    delayed.process(&mut output, 1440, 1, 48_000, None);
    let peak = |samples: &[f32]| {
        samples
            .iter()
            .fold(0.0f32, |peak, sample| peak.max(sample.abs()))
    };
    assert!(peak(&input) < 0.3);
    assert!(
        peak(&output) <= peak(&input) * 1.1,
        "delayed impulse {}, immediate compression {}",
        peak(&output),
        peak(&input)
    );
}
