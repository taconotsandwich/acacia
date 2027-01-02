use crate::AudioState;
use acacia_audio_clock::AudioFade;
use acacia_audio_core::AudioVoiceId;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_core::{AudioError, AudioWaveform};
use acacia_audio_mixer::mixer::state::MixerEngine;
use acacia_audio_mixer::{command::AudioCommand, config::AudioMixerSettings, state::options::AudioPlayOptions};
use acacia_audio_voice::{voice::oscillator::AudioOscillatorOptions, voice::oscillator::Oscillator};

#[test]
fn live_retuning_preserves_phase_and_every_waveform_stays_finite() {
    let mut oscillator = Oscillator::new(AudioOscillatorOptions::default().with_frequency(1000.0));
    for index in 0..12 {
        let expected = (std::f64::consts::TAU * f64::from(index) / 48.0).sin() * 0.5;
        assert!((f64::from(oscillator.sample(48_000, 1.0)) - expected).abs() < 1e-6);
    }
    oscillator.set_options(AudioOscillatorOptions::default().with_frequency(2000.0));
    assert!((oscillator.sample(48_000, 1.0) - 0.5).abs() < 1e-6);
    for waveform in [
        AudioWaveform::Sine,
        AudioWaveform::Square,
        AudioWaveform::Sawtooth,
        AudioWaveform::Triangle,
        AudioWaveform::Noise,
    ] {
        for frequency in [0.01, 440.0, 23_999.0] {
            let mut oscillator = Oscillator::new(
                AudioOscillatorOptions::default()
                    .with_waveform(waveform)
                    .with_frequency(frequency)
                    .with_noise_seed(0),
            );
            for _ in 0..1024 {
                let sample = oscillator.sample(48_000, 4.0);
                assert!(sample.is_finite() && sample.abs() <= 2.0 / std::f32::consts::PI + 1e-6);
            }
        }
    }
}

#[cfg(feature = "analysis")]
#[path = "oscillator_quality.rs"]
mod quality;

#[test]
fn retuning_across_harmonic_boundaries_preserves_the_waveform() {
    for waveform in [AudioWaveform::Sawtooth, AudioWaveform::Square, AudioWaveform::Triangle] {
        let mut oscillator = Oscillator::new(AudioOscillatorOptions::default().with_waveform(waveform));
        for level in 1..11 {
            let boundary = 24_000.0 / f64::from(1 << level);
            for phase in [0.0, 0.0001, 0.13, 0.25, 0.4999, 0.5, 0.731, 0.9999] {
                let mut sample = |frequency| {
                    oscillator.set_options(
                        AudioOscillatorOptions::default()
                            .with_waveform(waveform)
                            .with_frequency(frequency),
                    );
                    oscillator.reset_phase(phase);
                    oscillator.sample(48_000, 1.0)
                };
                let before = sample(boundary * (1.0 - 1e-9));
                let after = sample(boundary * (1.0 + 1e-9));
                assert!(
                    (before - after).abs() < 1e-6,
                    "{waveform:?}, level {level}, phase {phase}"
                );
            }
        }
    }
}

#[test]
fn starting_and_changing_bandlimited_shapes_do_not_allocate_on_the_callback() {
    let (mut audio, mut mixer, rx) = controls();
    let voice = audio
        .play_oscillator(
            AudioOscillatorOptions::default().with_waveform(AudioWaveform::Sawtooth),
            &AudioPlayOptions::default(),
        )
        .unwrap();
    let mut output = [0.0; 31];
    let first = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        apply(&mut mixer, &rx);
        mixer.render(&mut output, 31, 1, 48_000);
    });
    assert_eq!((first.allocations, first.deallocations), (0, 0));
    for waveform in [AudioWaveform::Square, AudioWaveform::Triangle, AudioWaveform::Sawtooth] {
        audio
            .set_oscillator(
                voice,
                AudioOscillatorOptions::default()
                    .with_waveform(waveform)
                    .with_frequency(9375.0),
            )
            .unwrap();
        let changed = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
            apply(&mut mixer, &rx);
            mixer.render(&mut output, 31, 1, 48_000);
        });
        assert_eq!((changed.allocations, changed.deallocations), (0, 0));
        assert!(output.iter().any(|sample| sample.abs() > 0.1));
    }
}

fn controls() -> (AudioState, MixerEngine, crossbeam_channel::Receiver<AudioCommand>) {
    let config = AudioMixerSettings::default()
        .with_mix_layout(acacia_audio_core::AudioSpeakerLayout::mono())
        .with_buffer_size(16);
    let (tx, rx) = crossbeam_channel::bounded(32);
    (AudioState::new(tx, &config), MixerEngine::new_from_config(&config), rx)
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
            AudioOscillatorOptions::default().with_frequency(1000.0),
            &AudioPlayOptions::default().with_start_at((3).into()),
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
        .set_oscillator(voice, AudioOscillatorOptions::default().with_frequency(2000.0))
        .unwrap();
    audio.resume(voice).unwrap();
    apply(&mut mixer, &rx);
    assert!((render(&mut mixer, 1)[0] - 0.5).abs() < 1e-6);
    assert_eq!(audio.oscillator(voice).unwrap().frequency, 2000.0);
    audio.stop(voice, AudioFade::IMMEDIATE).unwrap();
    apply(&mut mixer, &rx);
    render(&mut mixer, 240);
    assert!(render(&mut mixer, 20).iter().all(|sample| *sample == 0.0));
}

#[test]
fn oscillator_render_has_no_callback_allocation_and_playback_rate_keeps_elapsed_time() {
    let (mut audio, mut mixer, rx) = controls();
    let voice = audio
        .play_oscillator(
            AudioOscillatorOptions::default().with_frequency(500.0),
            &AudioPlayOptions::default().with_playback_rate(2.0),
        )
        .unwrap();
    let monitor = audio.voice_monitor(voice).unwrap();
    let mut output = [0.0; 128];
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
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
                    AudioOscillatorOptions::default().with_frequency(frequency),
                    &AudioPlayOptions::default()
                )
                .is_err()
        );
    }
    assert!(
        audio
            .play_oscillator(
                AudioOscillatorOptions::default(),
                &AudioPlayOptions::default().with_looping(true)
            )
            .is_err()
    );
    assert!(
        audio
            .set_oscillator(AudioVoiceId::from_raw(999), AudioOscillatorOptions::default())
            .is_err()
    );
    assert!(rx.is_empty());
}

#[test]
fn phase_reset_applies_to_scheduled_paused_and_playing_voices_without_seeking() {
    let (mut audio, mut mixer, rx) = controls();
    let voice = audio
        .play_oscillator(
            AudioOscillatorOptions::default().with_frequency(1000.0),
            &AudioPlayOptions::default().with_start_at(3.into()),
        )
        .unwrap();
    let monitor = audio.voice_monitor(voice).unwrap();
    audio.reset_oscillator_phase(voice, 0.25).unwrap();
    let mut output = [0.0; 5];
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        apply(&mut mixer, &rx);
        mixer.render(&mut output, 5, 1, 48_000);
    });
    mixer.advance_clock(5);
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(&output[..4], &[0.0, 0.0, 0.0, 0.5]);
    assert!((output[4] - (std::f32::consts::TAU / 48.0).cos() * 0.5).abs() < 1e-6);
    assert_eq!(monitor.position_seconds(), 2.0 / 48_000.0);

    audio.pause(voice).unwrap();
    audio.reset_oscillator_phase(voice, 0.75).unwrap();
    apply(&mut mixer, &rx);
    assert_eq!(render(&mut mixer, 7), [0.0; 7]);
    assert_eq!(monitor.position_seconds(), 2.0 / 48_000.0);
    audio.resume(voice).unwrap();
    apply(&mut mixer, &rx);
    assert_eq!(render(&mut mixer, 1), [-0.5]);
    audio.reset_oscillator_phase(voice, 0.0).unwrap();
    apply(&mut mixer, &rx);
    assert_eq!(render(&mut mixer, 1), [0.0]);
    assert_eq!(monitor.position_seconds(), 4.0 / 48_000.0);
}

#[test]
fn phase_reset_preserves_noise_sequence_and_rejects_invalid_values_without_commands() {
    let options = AudioOscillatorOptions::default()
        .with_waveform(AudioWaveform::Noise)
        .with_noise_seed(123);
    let mut actual = Oscillator::new(options);
    let mut expected = Oscillator::new(options);
    for phase in [0.0, 0.5, 0.999] {
        actual.reset_phase(phase);
        for _ in 0..13 {
            assert_eq!(actual.sample(48_000, 1.0), expected.sample(48_000, 1.0));
        }
    }
    let (mut audio, mut mixer, rx) = controls();
    let voice = audio
        .play_oscillator(AudioOscillatorOptions::default(), &AudioPlayOptions::default())
        .unwrap();
    apply(&mut mixer, &rx);
    for phase in [-0.1, 1.0, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert!(matches!(
            audio.reset_oscillator_phase(voice, phase),
            Err(AudioError::InvalidParameter { name: "phase", .. })
        ));
    }
    let clip = acacia_audio_core::AudioClip::buffered(std::sync::Arc::from([0.0; 8]), 48_000, 1, 8, 0.0);
    let buffered = audio.play(&clip, &AudioPlayOptions::default()).unwrap();
    apply(&mut mixer, &rx);
    assert!(audio.reset_oscillator_phase(buffered, 0.0).is_err());
    assert!(audio.reset_oscillator_phase(AudioVoiceId::from_raw(999), 0.0).is_err());
    assert!(rx.is_empty());
}

#[test]
fn oscillator_snapshot_rejects_invalid_state_without_changing_playback() {
    let options = AudioOscillatorOptions::default().with_waveform(AudioWaveform::Noise);
    let mut oscillator = Oscillator::new(options);
    for _ in 0..117 {
        oscillator.sample(48000, 0.731);
    }
    let size = oscillator.snapshot_size().unwrap();
    let mut original = vec![0; size];
    assert_eq!(oscillator.write_snapshot(&mut original.as_mut_slice()).unwrap(), size);
    for fault in 0..5 {
        let mut state = oscillator.snapshot();
        match fault {
            0 => state.phase = f64::NAN,
            1 => state.phase = -0.1,
            2 => state.phase = 1.0,
            3 => state.noise = 0,
            4 => state.options.frequency += 1.0,
            _ => unreachable!(),
        }
        let invalid = postcard::to_allocvec(&(*b"OSCL", state)).unwrap();
        assert!(oscillator.load_snapshot(&invalid).is_err());
        let mut actual = vec![0; size];
        oscillator.write_snapshot(&mut actual.as_mut_slice()).unwrap();
        assert_eq!(actual, original);
    }
    let mut restored = Oscillator::new(options);
    restored.load_snapshot(&original).unwrap();
    for _ in 0..217 {
        assert_eq!(oscillator.sample(48000, 1.317), restored.sample(48000, 1.317));
    }
}
