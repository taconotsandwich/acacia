use super::*;
use crate::test_allocation::measure_memory_operations;

#[test]
fn octave_shifts_keep_duration_and_change_frequency_without_callback_allocations() {
    for semitones in [-24.0, -12.0, 12.0, 24.0] {
        let mut effect =
            PitchShift::new(1, 48_000, &acacia_audio_core::AudioMemory::default()).unwrap();
        effect.set_param(PitchShift::SEMITONES, semitones.into());
        let mut samples: Vec<_> = (0..48_000)
            .map(|frame| (std::f32::consts::TAU * 440.0 * frame as f32 / 48_000.0).sin() * 0.5)
            .collect();
        let operations = measure_memory_operations(|| {
            for chunk in samples.chunks_mut(128) {
                effect.process(chunk, chunk.len(), 1, 48_000, None);
            }
        });
        assert_eq!(operations.allocations, 0);
        assert_eq!(operations.deallocations, 0);
        let tail = &samples[8_000..];
        let crossings = tail
            .windows(2)
            .filter(|pair| pair[0] <= 0.0 && pair[1] > 0.0)
            .count();
        let frequency = crossings as f32 * 48_000.0 / tail.len() as f32;
        let expected = 440.0 * 2f32.powf(semitones / 12.0);
        assert!(
            (frequency - expected).abs() / expected < 0.05,
            "{semitones}: {frequency} Hz"
        );
    }
}

#[test]
fn unity_pitch_preserves_the_waveform_after_its_declared_latency() {
    let mut effect =
        PitchShift::new(1, 48_000, &acacia_audio_core::AudioMemory::default()).unwrap();
    let input: Vec<_> = (0..8_000)
        .map(|frame| (frame as f32 * 0.13).sin())
        .collect();
    let mut actual = input.clone();
    effect.process(&mut actual, 8_000, 1, 48_000, None);
    let latency = effect.latency_frames();
    for (actual, expected) in actual[latency..].iter().zip(&input) {
        assert!((actual - expected).abs() < 1e-4);
    }
}

#[test]
fn dry_mix_stays_aligned_with_reported_latency_at_every_transposition() {
    for semitones in [-24.0, 7.0, 24.0] {
        let mut effect =
            PitchShift::new(2, 44_100, &acacia_audio_core::AudioMemory::default()).unwrap();
        effect.set_param(PitchShift::SEMITONES, semitones.into());
        effect.set_param(PitchShift::MIX, 0.0.into());
        let input: Vec<_> = (0..20_000).map(|i| (i as f32 * 0.157).sin()).collect();
        let mut actual = input.clone();
        for chunk in actual.chunks_mut(62) {
            effect.process(chunk, chunk.len() / 2, 2, 44_100, None);
        }
        let latency = effect.latency_frames() * 2;
        assert!(actual[..latency].iter().all(|sample| *sample == 0.0));
        assert_eq!(&actual[latency..], &input[..input.len() - latency]);
    }
}

#[test]
fn reset_discards_prior_audio_and_restores_exact_unity_delay() {
    let mut effect =
        PitchShift::new(1, 48_000, &acacia_audio_core::AudioMemory::default()).unwrap();
    effect.set_param(PitchShift::SEMITONES, 12.0.into());
    effect.process(&mut vec![0.3; 10_000], 10_000, 1, 48_000, None);
    let operations = measure_memory_operations(|| effect.reset());
    assert_eq!(operations.allocations, 0);
    assert_eq!(operations.deallocations, 0);
    effect.set_param(PitchShift::SEMITONES, 0.0.into());
    let mut output = vec![0.0; 12_000];
    output[0] = 0.5;
    effect.process(&mut output, 12_000, 1, 48_000, None);
    assert_eq!(output[effect.latency_frames()], 0.5);
    output[effect.latency_frames()] = 0.0;
    assert!(output.iter().all(|sample| *sample == 0.0));
}

#[test]
fn octave_up_filters_frequencies_above_the_output_nyquist_limit() {
    fn rms_after_shift(frequency: f32) -> f32 {
        let mut effect =
            PitchShift::new(1, 48_000, &acacia_audio_core::AudioMemory::default()).unwrap();
        effect.set_param(PitchShift::SEMITONES, 12.0.into());
        let mut samples: Vec<_> = (0..32_000)
            .map(|frame| (std::f32::consts::TAU * frequency * frame as f32 / 48_000.0).sin() * 0.5)
            .collect();
        effect.process(&mut samples, 32_000, 1, 48_000, None);
        let clean = &samples[8_000..];
        (clean.iter().map(|sample| sample * sample).sum::<f32>() / clean.len() as f32).sqrt()
    }
    let passband = rms_after_shift(1_000.0);
    let rejected = rms_after_shift(16_000.0);
    assert!(passband > 0.1, "passband RMS {passband}");
    assert!(
        rejected < passband * 0.02,
        "aliased RMS {rejected}, passband {passband}"
    );
}

#[test]
#[ignore = "measure spectral transposition cost on the validation host"]
fn pitch_shift_render_cost() {
    for semitones in [-24.0, -7.0, 7.0, 24.0] {
        let mut effect =
            PitchShift::new(2, 48_000, &acacia_audio_core::AudioMemory::default()).unwrap();
        effect.set_param(PitchShift::SEMITONES, semitones.into());
        let source: [f32; 1024] = std::array::from_fn(|i| (i as f32 * 0.0576).sin() * 0.5);
        let mut buffer = [0.0; 1024];
        let blocks = 4 * 48_000 / 512;
        let start = std::time::Instant::now();
        for _ in 0..blocks {
            buffer.copy_from_slice(&source);
            effect.process(std::hint::black_box(&mut buffer), 512, 2, 48_000, None);
            std::hint::black_box(&buffer);
        }
        eprintln!(
            "pitch shift {semitones:+}: {:.3} ms per second of stereo PCM",
            start.elapsed().as_secs_f64() * 250.0
        );
    }
}
