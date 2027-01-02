use super::*;
use crate::effects::AudioEffectSidechain;
use crate::effects::sidechain::AudioEffectSidechainInternal;
use acacia_audio_core::engine::RawId as _;
use acacia_benchmark_support::counting_alloc::measure_memory_operations;

fn effect(channels: usize, rate: u32) -> MultibandDynamics {
    let mut effect = MultibandDynamics::new(8, channels, rate, &acacia_audio_core::AudioMemory::default()).unwrap();
    effect.set_param(MultibandDynamics::LOOKAHEAD_MS, 3.0.into());
    for band in 0..3 {
        effect.set_param(2 + band * 7, (-24.0).into());
        effect.set_param(3 + band * 7, 10.0.into());
        effect.set_param(6 + band * 7, 1.0.into());
        effect.set_param(7 + band * 7, 10.0.into());
    }
    effect
}

#[test]
fn external_detector_matches_internal_dynamics_at_the_reported_key_delay() {
    for channels in [1, 2, 12] {
        let source: Vec<f32> = (0..256)
            .flat_map(|frame| {
                (0..channels).map(move |channel| {
                    let value = if frame % 43 == 0 {
                        0.9
                    } else {
                        (frame as f32 * 0.73).sin() * 0.2
                    };
                    if channel % 2 == 0 { value } else { -value }
                })
            })
            .collect();
        let mut internal = effect(channels, 1000);
        let mut external = effect(channels, 1000);
        assert!(external.set_sidechain(Some(acacia_audio_core::AudioBusId::from_raw(7))));
        assert_eq!(external.latency_frames(), internal.latency_frames() + 8);
        let mut expected = source.clone();
        internal.process(&mut expected, 256, channels, 1000, None);
        let mut actual = source.clone();
        let operations = measure_memory_operations(|| {
            let mut start = 0;
            for count in [1, 7, 2, 4, 8].into_iter().cycle() {
                let count = count.min(256 - start);
                let input = AudioEffectSidechain::history(&source, channels, 0..256, start as u64, 8);
                external.process(
                    &mut actual[start * channels..(start + count) * channels],
                    count,
                    channels,
                    1000,
                    Some(input),
                );
                start += count;
                if start == 256 {
                    break;
                }
            }
        });
        assert_eq!((operations.allocations, operations.deallocations), (0, 0));
        assert!(actual[..8 * channels].iter().all(|value| *value == 0.0));
        assert_eq!(&actual[8 * channels..], &expected[..248 * channels]);

        let mut direct = effect(channels, 1000);
        direct.set_sidechain(Some(acacia_audio_core::AudioBusId::from_raw(7)));
        let mut direct_output = source.clone();
        for (block, samples) in direct_output.chunks_mut(5 * channels).enumerate() {
            let start = block * 5 * channels;
            let frames = samples.len() / channels;
            let input = AudioEffectSidechain::new(&source[start..start + samples.len()], channels).unwrap();
            direct.process(samples, frames, channels, 1000, Some(input));
        }
        assert_eq!(direct.latency_frames(), external.latency_frames());
        assert_eq!(direct_output, actual);
    }
}

#[test]
fn detector_snapshot_preserves_the_key_filters_envelopes_and_delayed_program() {
    let source: Vec<f32> = (0..256).map(|frame| (frame as f32 * 0.7).sin() * 0.3).collect();
    let key: Vec<f32> = (0..256).map(|frame| if frame % 17 < 3 { 0.8 } else { 0.0 }).collect();
    let mut original = effect(1, 1000);
    original.set_sidechain(Some(acacia_audio_core::AudioBusId::from_raw(7)));
    original.process(
        &mut source[..119].to_vec(),
        119,
        1,
        1000,
        Some(AudioEffectSidechain::history(&key, 1, 0..256, 0, 8)),
    );
    let mut snapshot = Vec::new();
    original.write_snapshot(&mut snapshot).unwrap();
    let mut restored = effect(1, 1000);
    restored.restore_snapshot(&snapshot).unwrap();
    assert_eq!(restored.sidechain(), Some(acacia_audio_core::AudioBusId::from_raw(7)));
    assert_eq!(restored.latency_frames(), original.latency_frames());
    let mut expected = source[119..].to_vec();
    let mut actual = expected.clone();
    original.process(
        &mut expected,
        137,
        1,
        1000,
        Some(AudioEffectSidechain::history(&key, 1, 0..256, 119, 8)),
    );
    for (block, samples) in actual.chunks_mut(7).enumerate() {
        restored.process(
            samples,
            samples.len(),
            1,
            1000,
            Some(AudioEffectSidechain::history(
                &key,
                1,
                0..256,
                (119 + block * 7) as u64,
                8,
            )),
        );
    }
    assert_eq!(actual, expected);
}

#[test]
fn missing_external_key_is_silent_instead_of_using_the_program_as_detector() {
    let source: Vec<f32> = (0..256).map(|frame| (frame as f32 * 0.7).sin() * 0.8).collect();
    let mut missing = effect(1, 1000);
    let mut explicit = effect(1, 1000);
    missing.set_sidechain(Some(acacia_audio_core::AudioBusId::from_raw(7)));
    explicit.set_sidechain(Some(acacia_audio_core::AudioBusId::from_raw(7)));
    let mut first = source.clone();
    let mut second = source;
    missing.process(&mut first, 256, 1, 1000, None);
    explicit.process(
        &mut second,
        256,
        1,
        1000,
        Some(AudioEffectSidechain::history(&[0.0; 256], 1, 0..256, 0, 8)),
    );
    assert_eq!(first, second);
    assert!(first.iter().any(|value| value.abs() > 0.4));
}

#[test]
fn external_key_only_compresses_the_selected_frequency_band_without_stereo_cancellation() {
    const RATE: u32 = 48_000;
    const FRAMES: usize = 4800;
    let signal = |hz: f32| -> Vec<f32> {
        (0..FRAMES)
            .flat_map(|frame| {
                let value = (std::f32::consts::TAU * hz * frame as f32 / RATE as f32).sin() * 0.6;
                [value, -value]
            })
            .collect()
    };
    let source = signal(80.0);
    let low_key = signal(80.0);
    let high_key = signal(12_000.0);
    let render = |key: &[f32]| {
        let mut dynamics = effect(2, RATE);
        dynamics.set_param(MultibandDynamics::MID_UPPER_RATIO, 1.0.into());
        dynamics.set_param(MultibandDynamics::HIGH_UPPER_RATIO, 1.0.into());
        dynamics.set_sidechain(Some(acacia_audio_core::AudioBusId::from_raw(7)));
        let mut output = source.clone();
        dynamics.process(
            &mut output,
            FRAMES,
            2,
            RATE,
            Some(AudioEffectSidechain::new(key, 2).unwrap()),
        );
        output
    };
    let low = render(&low_key);
    let high = render(&high_key);
    let energy = |samples: &[f32]| samples[FRAMES..].iter().map(|value| value * value).sum::<f32>();
    assert!(energy(&low) < energy(&high) * 0.1);
    assert!(energy(&high) > energy(&source) * 0.8);
    assert!(low.as_chunks::<2>().0.iter().all(|frame| frame[0] == -frame[1]));
}
