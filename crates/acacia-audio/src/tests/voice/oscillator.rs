use super::*;
use crate::mixer::MixerEngine;
use crate::{AudioCommand, AudioConfig, AudioState, Fade, PlayOptions, VoiceId};

#[test]
fn live_retuning_preserves_phase_and_every_waveform_stays_finite() {
    let mut oscillator = Oscillator::new(OscillatorOptions {
        frequency: 1000.0,
        ..Default::default()
    });
    for index in 0..12 {
        let expected = (std::f64::consts::TAU * f64::from(index) / 48.0).sin() * 0.5;
        assert!((f64::from(oscillator.sample(48_000, 1.0)) - expected).abs() < 1e-6);
    }
    oscillator.set_options(OscillatorOptions {
        frequency: 2000.0,
        ..Default::default()
    });
    assert!((oscillator.sample(48_000, 1.0) - 0.5).abs() < 1e-6);
    for waveform in [
        Waveform::Sine,
        Waveform::Square,
        Waveform::Sawtooth,
        Waveform::Triangle,
        Waveform::Noise,
    ] {
        for frequency in [0.01, 440.0, 23_999.0] {
            let mut oscillator = Oscillator::new(OscillatorOptions {
                waveform,
                frequency,
                noise_seed: 0,
            });
            for _ in 0..1024 {
                let sample = oscillator.sample(48_000, 4.0);
                assert!(sample.is_finite() && sample.abs() <= 0.50001);
            }
        }
    }
}

fn magnitude(samples: &[f32], bin: usize) -> f64 {
    let (real, imaginary) =
        samples
            .iter()
            .enumerate()
            .fold((0.0, 0.0), |(real, imaginary), (index, sample)| {
                let angle =
                    std::f64::consts::TAU * bin as f64 * index as f64 / samples.len() as f64;
                (
                    real + f64::from(*sample) * angle.cos(),
                    imaginary - f64::from(*sample) * angle.sin(),
                )
            });
    real.hypot(imaginary) / samples.len() as f64
}

#[test]
fn edge_correction_reduces_aliasing_above_nyquist() {
    let rate = 48_000;
    let frequency = f64::from(rate) * 100.0 / 512.0;
    for waveform in [Waveform::Square, Waveform::Sawtooth] {
        let mut oscillator = Oscillator::new(OscillatorOptions {
            frequency,
            waveform,
            ..Default::default()
        });
        let corrected: Vec<_> = (0..512).map(|_| oscillator.sample(rate, 1.0)).collect();
        let mut noise = 1;
        let plain: Vec<_> = (0..512)
            .map(|index| {
                (waveform.sample((f64::from(index) * 100.0 / 512.0).fract(), &mut noise) * 0.5)
                    as f32
            })
            .collect();
        // The third harmonic (bin 300) folds down to bin 212.
        assert!(magnitude(&corrected, 212) < magnitude(&plain, 212) * 0.5);
    }
}

fn controls() -> (
    AudioState,
    MixerEngine,
    crossbeam_channel::Receiver<AudioCommand>,
) {
    let config = AudioConfig {
        buffer_size: 16,
        ..Default::default()
    };
    let (tx, rx) = crossbeam_channel::bounded(32);
    (
        AudioState::new(tx, &config),
        MixerEngine::new_from_config(&config),
        rx,
    )
}

fn apply(mixer: &mut MixerEngine, rx: &crossbeam_channel::Receiver<AudioCommand>) {
    while let Ok(command) = rx.try_recv() {
        mixer.apply_command(command).unwrap();
    }
}

fn render(mixer: &mut MixerEngine, count: usize) -> Vec<f32> {
    let mut output = vec![0.0; count];
    mixer.render(&mut output, count, 1, 48_000);
    mixer.advance_clock(count as u64);
    output
}

#[test]
fn oscillator_voice_supports_scheduling_pause_retune_and_stop() {
    let (mut audio, mut mixer, rx) = controls();
    let voice = audio
        .play_oscillator(
            OscillatorOptions {
                frequency: 1000.0,
                ..Default::default()
            },
            &PlayOptions {
                start_at: Some((3).into()),
                ..Default::default()
            },
        )
        .unwrap();
    apply(&mut mixer, &rx);
    let output = render(&mut mixer, 15);
    assert_eq!(&output[..3], &[0.0; 3]);
    for (index, sample) in output[3..].iter().enumerate() {
        assert!((*sample - (std::f32::consts::TAU * index as f32 / 48.0).sin() * 0.5).abs() < 1e-5);
    }
    audio.pause(voice).unwrap();
    apply(&mut mixer, &rx);
    assert!(render(&mut mixer, 20).iter().all(|sample| *sample == 0.0));
    audio
        .set_oscillator(
            voice,
            OscillatorOptions {
                frequency: 2000.0,
                ..Default::default()
            },
        )
        .unwrap();
    audio.resume(voice).unwrap();
    apply(&mut mixer, &rx);
    assert!((render(&mut mixer, 1)[0] - 0.5).abs() < 1e-6);
    assert_eq!(audio.oscillator(voice).unwrap().frequency, 2000.0);
    audio.stop(voice, Fade::NONE).unwrap();
    apply(&mut mixer, &rx);
    assert!(render(&mut mixer, 20).iter().all(|sample| *sample == 0.0));
}

#[test]
fn oscillator_render_has_no_callback_allocation_and_playback_rate_keeps_elapsed_time() {
    let (mut audio, mut mixer, rx) = controls();
    let voice = audio
        .play_oscillator(
            OscillatorOptions {
                frequency: 500.0,
                ..Default::default()
            },
            &PlayOptions {
                playback_rate: 2.0,
                ..Default::default()
            },
        )
        .unwrap();
    let monitor = audio.voice_monitor(voice).unwrap();
    let mut output = [0.0; 128];
    let operations = crate::test_allocation::measure_memory_operations(|| {
        apply(&mut mixer, &rx);
        mixer.render(&mut output, 128, 1, 48_000);
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert!((monitor.position_seconds() - 128.0 / 48_000.0).abs() < 1e-9);
    for (index, sample) in output.iter().enumerate() {
        assert!((*sample - (std::f32::consts::TAU * index as f32 / 48.0).sin() * 0.5).abs() < 1e-5);
    }
}

#[test]
fn invalid_oscillator_options_never_start_a_voice() {
    let (mut audio, _, rx) = controls();
    for frequency in [0.0, -1.0, f64::NAN, f64::INFINITY, 24_000.0] {
        assert!(
            audio
                .play_oscillator(
                    OscillatorOptions {
                        frequency,
                        ..Default::default()
                    },
                    &PlayOptions::default()
                )
                .is_err()
        );
    }
    assert!(
        audio
            .play_oscillator(
                OscillatorOptions::default(),
                &PlayOptions {
                    looping: true,
                    ..Default::default()
                }
            )
            .is_err()
    );
    assert!(
        audio
            .set_oscillator(VoiceId(999), OscillatorOptions::default())
            .is_err()
    );
    assert!(rx.is_empty());
}
