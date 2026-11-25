use super::*;
use acacia_audio_mixer::state::options::PlayOptions;
use std::f64::consts::PI;

#[test]
fn steady_tones_preserve_fundamental_gain_and_keep_aliases_below_minus_96_db() {
    const FRAMES: usize = 65_536;
    let fft = realfft::RealFftPlanner::<f64>::new().plan_fft_forward(FRAMES);
    let mut input = fft.make_input_vec();
    let mut output = fft.make_output_vec();
    let mut scratch = fft.make_scratch_vec();
    for (waveform, expected_peak) in [
        (Waveform::Sawtooth, 1.0 / PI),
        (Waveform::Square, 2.0 / PI),
        (Waveform::Triangle, 4.0 / (PI * PI)),
    ] {
        for (sample_rate, playback_rate) in
            [(44_100, 2.0), (48_000, 1.0), (96_000, 4.0), (48_000, 0.5)]
        {
            // Coherent tones, including bass, table boundaries, the old folded
            // third-harmonic failure, and pitches immediately below Nyquist.
            for fundamental in [
                7, 13, 17, 29, 31, 33, 63, 65, 127, 129, 521, 1361, 4093, 8191, 12289, 16381,
                24571, 30011, 32609,
            ] {
                let frequency = fundamental as f64 * f64::from(sample_rate)
                    / FRAMES as f64
                    / f64::from(playback_rate);
                if frequency >= f64::from(sample_rate) * 0.5 {
                    continue;
                }
                let options = OscillatorOptions {
                    waveform,
                    frequency,
                    ..Default::default()
                };
                options.validate(sample_rate).unwrap();
                let mut oscillator = Oscillator::new(options);
                for sample in &mut input {
                    *sample = f64::from(oscillator.sample(sample_rate, playback_rate));
                }
                fft.process_with_scratch(&mut input, &mut output, &mut scratch)
                    .unwrap();
                let fundamental_power = output[fundamental].norm_sqr();
                let actual_peak = 2.0 * fundamental_power.sqrt() / FRAMES as f64;
                assert!(
                    (actual_peak - expected_peak).abs() < 1e-6,
                    "{waveform:?}, {sample_rate}, bin {fundamental}: fundamental {actual_peak}"
                );
                let unwanted: f64 = output
                    .iter()
                    .enumerate()
                    .skip(1)
                    .filter(|(bin, _)| {
                        let harmonic = bin / fundamental;
                        !(*bin < FRAMES / 2
                            && bin % fundamental == 0
                            && (waveform == Waveform::Sawtooth || harmonic % 2 == 1))
                    })
                    .map(|(_, value)| value.norm_sqr())
                    .sum();
                let alias_db = 10.0 * (unwanted / fundamental_power).log10();
                assert!(
                    alias_db <= -96.0,
                    "{waveform:?}, {sample_rate}, rate {playback_rate}, bin {fundamental}: {alias_db} dB"
                );
                assert!(output[0].norm() / (FRAMES as f64) < 1e-7);
            }
        }
    }
}

#[test]
fn mixer_block_boundaries_do_not_change_bandlimited_waveforms() {
    for waveform in [Waveform::Sawtooth, Waveform::Square, Waveform::Triangle] {
        let (mut audio, mut mixer, rx) = controls();
        let options = OscillatorOptions {
            waveform,
            frequency: 9000.0,
            ..Default::default()
        };
        audio
            .play_oscillator(options, &PlayOptions::default())
            .unwrap();
        apply(&mut mixer, &rx);
        let mut reference = Oscillator::new(options);
        for frames in [1, 17, 256, 31, 13, 512] {
            for actual in render(&mut mixer, frames) {
                assert_eq!(actual, reference.sample(48_000, 1.0));
            }
        }
    }
}
