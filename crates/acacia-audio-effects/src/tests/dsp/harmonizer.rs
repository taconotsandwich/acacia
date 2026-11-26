use super::*;
use crate::dsp::DspEffectConfig;
use acacia_benchmark_support::counting_alloc::measure_memory_operations;
use realfft::RealFftPlanner;

const RATE: u32 = 48_000;
const TONE: f64 = 440.0;
/// Past the latency and several analysis windows before the spectrum opens.
const SETTLE: usize = 16_384;
const SPECTRUM: usize = 1 << 16;
/// 0.1% is under two cents, and well under one bin of the spectrum at 880 Hz.
const PITCH_TOLERANCE: f64 = 0.001;
const LEVEL_TOLERANCE_DB: f64 = 0.5;
/// What `pitch_latency` works out to: the 2048 window, four filter lookaheads
/// of 192, and a hop of 64.
const LATENCY: usize = 2880;

fn harmonizer(channels: usize) -> Harmonizer {
    Harmonizer::new(channels, RATE, &acacia_audio_core::AudioMemory::default()).unwrap()
}

fn set(effect: &mut Harmonizer, values: [f32; 5]) {
    for (index, value) in values.into_iter().enumerate() {
        assert!(effect.set_param(index, value.into()));
    }
}

fn tone(frames: usize) -> Vec<f32> {
    (0..frames)
        .map(|frame| {
            (0.5 * (std::f64::consts::TAU * TONE * frame as f64 / f64::from(RATE)).sin()) as f32
        })
        .collect()
}

fn signal(frames: usize, channels: usize) -> Vec<f32> {
    (0..frames * channels)
        .map(|index| (index as f32 * 0.137).sin() * 0.4)
        .collect()
}

/// The Hann-windowed magnitude of `samples` in hertz bins of `SPECTRUM`.
fn spectrum(samples: &[f32]) -> Vec<f64> {
    assert_eq!(samples.len(), SPECTRUM);
    let mut input: Vec<f64> = samples
        .iter()
        .enumerate()
        .map(|(index, sample)| {
            let phase = std::f64::consts::TAU * index as f64 / SPECTRUM as f64;
            f64::from(*sample) * (0.5 - 0.5 * phase.cos())
        })
        .collect();
    let plan = RealFftPlanner::<f64>::new().plan_fft_forward(SPECTRUM);
    let mut output = plan.make_output_vec();
    plan.process(&mut input, &mut output).unwrap();
    // A Hann window passes half of a tone, and a real tone splits in two.
    let scale = 4.0 / SPECTRUM as f64;
    output.iter().map(|bin| bin.norm() * scale).collect()
}

/// The frequency and amplitude of the largest peak within 5% of `around`, both
/// refined by a parabola through the log magnitudes around the bin: a tone
/// between bins would otherwise read up to 1.4 dB low under the Hann window.
fn peak(spectrum: &[f64], around: f64) -> (f64, f64) {
    let hertz = f64::from(RATE) / SPECTRUM as f64;
    let first = (around * 0.95 / hertz) as usize;
    let last = (around * 1.05 / hertz) as usize;
    let bin = (first..=last)
        .max_by(|a, b| spectrum[*a].total_cmp(&spectrum[*b]))
        .unwrap();
    let (a, b, c) = (
        spectrum[bin - 1].ln(),
        spectrum[bin].ln(),
        spectrum[bin + 1].ln(),
    );
    let offset = 0.5 * (a - c) / (a - 2.0 * b + c);
    (
        (bin as f64 + offset) * hertz,
        (b - 0.25 * (a - c) * offset).exp(),
    )
}

fn render(effect: &mut Harmonizer, samples: &mut [f32], channels: usize, block: usize) {
    for chunk in samples.chunks_mut(block * channels) {
        effect.process(chunk, chunk.len() / channels, channels, RATE, None);
    }
}

#[test]
fn each_voice_alone_sounds_at_its_transposition() {
    for semitones in [-24.0f32, -12.0, -5.0, 3.0, 7.0, 12.0, 24.0] {
        for (index, values) in [
            [semitones, 1.0, 11.0, 0.0, 1.0],
            [11.0, 0.0, semitones, 1.0, 1.0],
        ]
        .into_iter()
        .enumerate()
        {
            let mut effect = harmonizer(1);
            set(&mut effect, values);
            let mut samples = tone(SETTLE + SPECTRUM);
            render(&mut effect, &mut samples, 1, 128);
            let spectrum = spectrum(&samples[SETTLE..]);
            let expected = TONE * 2f64.powf(f64::from(semitones) / 12.0);
            let (frequency, amplitude) = peak(&spectrum, expected);
            println!(
                "voice {} at {semitones} semitones: {frequency:.3} Hz, expected {expected:.3}, amplitude {amplitude:.4}",
                index + 1,
            );
            assert!(
                (frequency - expected).abs() / expected < PITCH_TOLERANCE,
                "voice {index} at {semitones}: {frequency} against {expected}"
            );
            let crossings = samples[SETTLE..]
                .windows(2)
                .filter(|pair| pair[0] <= 0.0 && pair[1] > 0.0)
                .count();
            let by_crossings = crossings as f64 * f64::from(RATE) / SPECTRUM as f64;
            println!("  by zero crossings: {by_crossings:.3} Hz");
            assert!(
                (by_crossings - expected).abs() / expected < 0.01,
                "voice {index} at {semitones}: {by_crossings} crossings against {expected}"
            );
            let level = 20.0 * (amplitude / 0.5).log10();
            assert!(level.abs() < LEVEL_TOLERANCE_DB, "{level} dB");
        }
    }
}

#[test]
fn both_voices_and_the_dry_signal_sound_together_at_their_levels() {
    let mut effect = harmonizer(2);
    set(&mut effect, [7.0, 0.5, 12.0, 0.25, 0.5]);
    let input = tone(SETTLE + SPECTRUM);
    let mut samples: Vec<f32> = input.iter().flat_map(|sample| [*sample, *sample]).collect();
    render(&mut effect, &mut samples, 2, 64);
    let frames = samples.as_chunks::<2>().0;
    let left: Vec<f32> = frames.iter().map(|&[left, _]| left).collect();
    assert!(frames.iter().all(|&[left, right]| left == right));
    let spectrum = spectrum(&left[SETTLE..]);
    let fifth = TONE * 2f64.powf(7.0 / 12.0);
    let octave = TONE * 2.0;
    let (dry_hz, dry) = peak(&spectrum, TONE);
    let (fifth_hz, fifth_level) = peak(&spectrum, fifth);
    let (octave_hz, octave_level) = peak(&spectrum, octave);
    println!(
        "dry {dry_hz:.3} Hz at {dry:.4}, fifth {fifth_hz:.3} Hz at {fifth_level:.4}, octave {octave_hz:.3} Hz at {octave_level:.4}"
    );
    for (measured, expected) in [(dry_hz, TONE), (fifth_hz, fifth), (octave_hz, octave)] {
        assert!(
            (measured - expected).abs() / expected < PITCH_TOLERANCE,
            "{measured} against {expected}"
        );
    }
    // A half-scale tone at half mix, then scaled by each voice's level.
    let db = |value: f64, reference: f64| 20.0 * (value / reference).log10();
    assert!(db(dry, 0.25).abs() < LEVEL_TOLERANCE_DB, "{dry}");
    assert!(
        db(fifth_level, 0.125).abs() < LEVEL_TOLERANCE_DB,
        "{fifth_level}"
    );
    assert!(
        db(octave_level, 0.0625).abs() < LEVEL_TOLERANCE_DB,
        "{octave_level}"
    );
}

#[test]
fn zero_wet_is_the_input_after_the_reported_latency_at_every_transposition() {
    for values in [
        [-24.0, 1.0, 24.0, 1.0, 0.0],
        [7.0, 0.5, 12.0, 0.5, 0.0],
        [0.0, 1.0, 0.0, 1.0, 0.0],
    ] {
        let mut effect = harmonizer(2);
        set(&mut effect, values);
        let input: Vec<_> = (0..20_000).map(|i| (i as f32 * 0.157).sin()).collect();
        let mut actual = input.clone();
        render(&mut effect, &mut actual, 2, 31);
        let latency = effect.latency_frames() * 2;
        assert!(actual[..latency].iter().all(|sample| *sample == 0.0));
        assert_eq!(&actual[latency..], &input[..input.len() - latency]);
    }
}

#[test]
fn unity_voices_double_the_dry_signal_without_touching_the_waveform() {
    let mut effect = harmonizer(1);
    set(&mut effect, [0.0, 0.5, 0.0, 0.25, 1.0]);
    let input: Vec<_> = (0..8_000).map(|i| (i as f32 * 0.13).sin()).collect();
    let mut actual = input.clone();
    render(&mut effect, &mut actual, 1, 128);
    let latency = effect.latency_frames();
    for (actual, input) in actual[latency..].iter().zip(&input) {
        assert!(
            (actual - input * 0.75).abs() < 1e-6,
            "{actual} against {input}"
        );
    }
}

#[test]
fn zero_voice_levels_at_full_wet_are_silent() {
    let mut effect = harmonizer(1);
    set(&mut effect, [7.0, 0.0, 12.0, 0.0, 1.0]);
    let mut samples = tone(8_000);
    render(&mut effect, &mut samples, 1, 128);
    assert!(samples.iter().all(|sample| *sample == 0.0));
}

#[test]
fn latency_is_pinned_and_lands_a_click_exactly_there() {
    let config = DspEffectConfig::for_kind(DspEffectKind::Harmonizer).unwrap();
    let mut built = config
        .build(128, 1, RATE, &acacia_audio_core::AudioMemory::default())
        .unwrap();
    assert_eq!(built.latency_frames(), LATENCY);
    assert_eq!(harmonizer(2).latency_frames(), LATENCY);
    assert_eq!(
        built.tail_samples(),
        LATENCY + crate::time_pitch::WINDOW * 4
    );
    assert!(built.set_param(Harmonizer::MIX, 0.0.into()));
    let mut samples = vec![0.0; LATENCY + 64];
    samples[0] = 1.0;
    for chunk in samples.chunks_mut(128) {
        built.process(chunk, chunk.len(), 1, RATE, None);
    }
    let at = samples.iter().position(|sample| *sample != 0.0);
    assert_eq!(at, Some(LATENCY));
    assert_eq!(samples[LATENCY], 1.0);
}

#[test]
fn the_kind_is_appended_and_builds_from_a_minimal_document() {
    assert_eq!(DspEffectKind::Harmonizer as u8, 26);
    assert_eq!(DspEffectKind::MultibandDynamics as u8, 25);
    assert_eq!(
        DspEffectKind::try_from(26).unwrap(),
        DspEffectKind::Harmonizer
    );
    assert_eq!(DspEffectKind::ALL[26], DspEffectKind::Harmonizer);
    assert_eq!(DspEffectKind::Harmonizer.name(), "Harmonizer");
    assert_eq!(DspEffectKind::Harmonizer.params(), Harmonizer::PARAMS);

    let config: DspEffectConfig = toml::from_str("type = \"Harmonizer\"").unwrap();
    assert_eq!(config.kind(), DspEffectKind::Harmonizer);
    assert_eq!(
        toml::from_str::<DspEffectConfig>(&toml::to_string(&config).unwrap()).unwrap(),
        config
    );
    let effect = config
        .build(128, 2, RATE, &acacia_audio_core::AudioMemory::default())
        .unwrap();
    assert_eq!(effect.kind(), DspEffectKind::Harmonizer);
    assert_eq!(effect.name(), "Harmonizer");
    for (index, param) in Harmonizer::PARAMS.iter().enumerate() {
        assert_eq!(effect.param(index), Some(param.default_value()));
    }

    let authored: DspEffectConfig = toml::from_str(
        r#"
        type = "Harmonizer"
        voice_1_semitones = -5.0
        voice_1_level = 0.75
        voice_2_semitones = 4.0
        voice_2_level = 0.25
        mix = 0.125
        "#,
    )
    .unwrap();
    let effect = authored
        .build(128, 2, RATE, &acacia_audio_core::AudioMemory::default())
        .unwrap();
    for (index, value) in [-5.0f32, 0.75, 4.0, 0.25, 0.125].into_iter().enumerate() {
        assert_eq!(effect.param(index), Some(value.into()));
    }
}

#[test]
fn snapshots_resume_exactly_through_transpositions_without_allocating() {
    for channels in [1, 2, 8] {
        for voices in [(7.13f32, -13.7f32), (0.0, 24.0), (-24.0, 0.0), (0.0, 0.0)] {
            let mut original = harmonizer(channels);
            set(&mut original, [voices.0, 0.6, voices.1, 0.4, 0.5]);
            let frames = original.latency_frames() + 377;
            render(&mut original, &mut signal(frames, channels), channels, 64);
            let mut saved = vec![0; original.snapshot_size().unwrap()];
            let operations = measure_memory_operations(|| {
                assert_eq!(
                    original.write_snapshot(&mut saved.as_mut_slice()).unwrap(),
                    saved.len()
                );
            });
            assert_eq!(operations.allocations, 0);
            assert_eq!(operations.deallocations, 0);

            let mut resumed = harmonizer(channels);
            set(&mut resumed, [-3.0, 1.0, 5.0, 1.0, 1.0]);
            render(
                &mut resumed,
                &mut signal(frames + 173, channels),
                channels,
                64,
            );
            let operations = measure_memory_operations(|| {
                resumed.restore_snapshot(&saved).unwrap();
            });
            assert_eq!(operations.allocations, 0);
            assert_eq!(operations.deallocations, 0);

            for (frames, shift) in [(37, 0.0f32), (2091, -13.7), (67, 24.0)] {
                original.set_param(Harmonizer::VOICE_1_SEMITONES, shift.into());
                resumed.set_param(Harmonizer::VOICE_1_SEMITONES, shift.into());
                let mut expected = signal(frames, channels);
                let mut actual = expected.clone();
                render(&mut original, &mut expected, channels, 64);
                render(&mut resumed, &mut actual, channels, 17);
                assert!(
                    expected
                        .iter()
                        .zip(&actual)
                        .all(|(a, b)| a.to_bits() == b.to_bits()),
                    "{channels} channels, voices {voices:?}, shift {shift}"
                );
            }
        }
    }
}

#[test]
fn damaged_snapshots_change_nothing() {
    let save = |effect: &Harmonizer| {
        let mut bytes = vec![0; effect.snapshot_size().unwrap()];
        effect.write_snapshot(&mut bytes.as_mut_slice()).unwrap();
        bytes
    };
    let mut source = harmonizer(2);
    render(&mut source, &mut signal(4096, 2), 2, 64);
    let saved = save(&source);
    let mut target = harmonizer(2);
    set(&mut target, [-3.0, 1.0, 5.0, 1.0, 1.0]);
    render(&mut target, &mut signal(3000, 2), 2, 64);
    let before = save(&target);

    let mut extended = saved.clone();
    extended.push(0);
    assert!(target.restore_snapshot(&saved[..saved.len() - 1]).is_err());
    assert!(target.restore_snapshot(&saved[..saved.len() / 2]).is_err());
    assert!(target.restore_snapshot(&extended).is_err());
    let wrong_kind = {
        let effect =
            crate::dsp::PitchShift::new(2, RATE, &acacia_audio_core::AudioMemory::default())
                .unwrap();
        let mut bytes = vec![0; effect.snapshot_size().unwrap()];
        effect.write_snapshot(&mut bytes.as_mut_slice()).unwrap();
        bytes
    };
    assert!(target.restore_snapshot(&wrong_kind).is_err());
    assert!(harmonizer(1).restore_snapshot(&saved).is_err());
    assert!(save(&target) == before);

    // A parameter out of its range, in the first field of the state.
    let mut out_of_range = saved.clone();
    let semitones = 1;
    out_of_range[semitones..semitones + 4].copy_from_slice(&100.0f32.to_le_bytes());
    assert!(target.restore_snapshot(&out_of_range).is_err());
    assert!(save(&target) == before);
}

#[test]
fn any_block_size_and_wide_channels_render_the_same_without_allocating() {
    for channels in [1, 2, 12, MAX_CHANNELS] {
        let frames = LATENCY + 2048;
        let input = {
            let mut input = signal(frames, channels);
            input[0] = f32::NAN;
            input[1.min(channels)] = f32::INFINITY;
            input
        };
        let mut whole = harmonizer(channels);
        let mut split = harmonizer(channels);
        let mut expected = input.clone();
        let mut actual = input;
        let operations = measure_memory_operations(|| {
            whole.process(&mut expected, frames, channels, RATE, None);
            for chunk in actual.chunks_mut(7 * channels) {
                split.process(chunk, chunk.len() / channels, channels, RATE, None);
            }
        });
        assert_eq!(operations.allocations, 0, "{channels} channels");
        assert_eq!(operations.deallocations, 0, "{channels} channels");
        assert!(expected.iter().all(|sample| sample.is_finite()));
        assert!(
            expected
                .iter()
                .zip(&actual)
                .all(|(a, b)| a.to_bits() == b.to_bits())
        );
        assert!(
            expected[(LATENCY + 512) * channels..]
                .iter()
                .any(|sample| *sample != 0.0)
        );
    }
}

#[test]
fn reset_renders_the_same_again() {
    let mut effect = harmonizer(2);
    set(&mut effect, [7.0, 0.6, -5.0, 0.4, 0.5]);
    let mut first = signal(6000, 2);
    let mut second = first.clone();
    render(&mut effect, &mut first, 2, 64);
    effect.reset();
    render(&mut effect, &mut second, 2, 64);
    assert!(
        first
            .iter()
            .zip(&second)
            .all(|(a, b)| a.to_bits() == b.to_bits())
    );
}
