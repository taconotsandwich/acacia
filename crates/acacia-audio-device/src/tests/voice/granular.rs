use crate::AudioState;
use acacia_audio_clock::AudioFade;
use acacia_audio_core::AudioClip;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_mixer::mixer::state::MixerEngine;
use acacia_audio_mixer::{command::AudioCommand, config::AudioMixerSettings, state::options::AudioPlayOptions};
use acacia_audio_voice::voice::granular::engine::GranulatorInternal;
use acacia_audio_voice::{
    voice::granular::AudioGrainEnvelope, voice::granular::AudioGranularOptions, voice::granular::Granulator,
};

fn clip(rate: u32, data: Vec<f32>, channels: u16) -> AudioClip {
    let frames = (data.len() / usize::from(channels)) as u64;
    AudioClip::buffered(data.into(), rate, channels, frames, frames as f64 / f64::from(rate))
}

#[test]
fn grains_apply_windows_and_preserve_stereo_and_pan() {
    for envelope in [
        AudioGrainEnvelope::Hann,
        AudioGrainEnvelope::Triangle,
        AudioGrainEnvelope::Sine,
        AudioGrainEnvelope::Trapezoid,
    ] {
        let source = clip(1000, [0.2, 0.4].repeat(100), 2);
        let mut engine = Granulator::new(
            &source,
            AudioGranularOptions {
                grain_seconds: 0.009,
                grains_per_second: 1.0,
                playback_rate: 0.0,
                envelope,
                ..Default::default()
            },
            &acacia_audio_core::AudioMemory::default(),
        )
        .unwrap();
        let values: Vec<_> = (0..9).map(|_| engine.sample(1000, 1.0)).collect();
        assert_eq!(values[0], [0.0; 2]);
        assert!(values[8].iter().all(|v| v.abs() < 1e-6));
        assert!((values[4][0] - 0.2 * std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-6);
        for value in values {
            assert!((value[1] - value[0] * 2.0).abs() < 1e-6);
        }
        let mut options = engine.options();
        options.pan = -1.0;
        options.grains_per_second = 1000.0;
        engine.set_options(options);
        for _ in 0..10 {
            assert!(engine.sample(1000, 1.0)[1].abs() < 1e-6);
        }
    }
}

#[test]
fn scrub_seek_and_reverse_playhead_are_independent_of_pitch() {
    let source = clip(1000, (0..1000).map(|v| v as f32 / 1000.0).collect(), 1);
    let options = AudioGranularOptions {
        playback_rate: 0.0,
        grain_pitch: 0.0,
        ..Default::default()
    };
    let mut engine = Granulator::new(&source, options, &acacia_audio_core::AudioMemory::default()).unwrap();
    engine.seek(0.5, 0.0, 1000);
    for _ in 0..10 {
        engine.sample(1000, 4.0);
    }
    engine.publish();
    assert_eq!(engine.monitor().read().playhead_seconds, 0.5);
    engine.seek(0.6, 0.01, 1000);
    for _ in 0..5 {
        engine.sample(1000, 1.0);
    }
    engine.publish();
    assert!((engine.monitor().read().playhead_seconds - 0.55).abs() < 1e-9);
    for _ in 0..5 {
        engine.sample(1000, 1.0);
    }
    engine.set_options(AudioGranularOptions {
        playback_rate: -2.0,
        ..options
    });
    for _ in 0..10 {
        engine.sample(1000, 0.25);
    }
    engine.publish();
    assert!((engine.monitor().read().playhead_seconds - 0.58).abs() < 1e-9);
}

#[test]
fn grain_pitch_changes_wave_frequency_without_changing_playhead() {
    let source = clip(
        48_000,
        (0..4800)
            .map(|i| (i as f32 * std::f32::consts::TAU / 48.0).sin())
            .collect(),
        1,
    );
    let options = AudioGranularOptions {
        grain_seconds: 0.1,
        grains_per_second: 1.0,
        playback_rate: 0.0,
        grain_pitch: 2.0,
        ..Default::default()
    };
    let mut engine = Granulator::new(&source, options, &acacia_audio_core::AudioMemory::default()).unwrap();
    let samples: Vec<_> = (0..2400).map(|_| engine.sample(48_000, 1.0)[0]).collect();
    let crossings = samples.windows(2).filter(|w| w[0] <= 0.0 && w[1] > 0.0).count();
    assert!((99..=101).contains(&crossings));
    engine.publish();
    assert_eq!(engine.monitor().read().playhead_seconds, 0.0);
}

#[test]
fn pool_is_bounded_and_seeded_randomization_is_repeatable() {
    let source = clip(1000, (0..100).map(|i| i as f32 / 100.0).collect(), 1);
    let options = AudioGranularOptions {
        max_grains: 2,
        grains_per_second: 1000.0,
        grain_seconds: 0.1,
        duration_spread: 0.5,
        position_spread_seconds: 0.1,
        pitch_spread_semitones: 12.0,
        pan_spread: 1.0,
        volume_spread: 0.5,
        ..Default::default()
    };
    let mut a = Granulator::new(&source, options, &acacia_audio_core::AudioMemory::default()).unwrap();
    let mut b = Granulator::new(&source, options, &acacia_audio_core::AudioMemory::default()).unwrap();
    for _ in 0..40 {
        assert_eq!(a.sample(1000, 1.0), b.sample(1000, 1.0));
    }
    a.publish();
    let status = a.monitor().read();
    assert_eq!(status.active_grains, 2);
    assert_eq!(status.dropped_grains, 38);
    a.key_off();
    for _ in 0..150 {
        a.sample(1000, 1.0);
    }
    a.publish();
    assert!(a.finished());
    assert_eq!(a.monitor().read().active_grains, 0);
}

#[test]
fn probability_zero_and_non_looping_end_drain_cleanly() {
    let source = clip(1000, vec![1.0; 10], 1);
    for rate in [1.0, -1.0] {
        let mut engine = Granulator::new(
            &source,
            AudioGranularOptions {
                looping: false,
                playback_rate: rate,
                probability: 0.0,
                ..Default::default()
            },
            &acacia_audio_core::AudioMemory::default(),
        )
        .unwrap();
        for _ in 0..20 {
            assert_eq!(engine.sample(1000, 1.0), [0.0; 2]);
        }
        assert!(engine.finished());
    }
}

fn controls() -> (AudioState, MixerEngine, crossbeam_channel::Receiver<AudioCommand>) {
    let config = AudioMixerSettings {
        mix_layout: Some(acacia_audio_core::AudioSpeakerLayout::mono()),
        buffer_size: 32,
        ..Default::default()
    };
    let (tx, rx) = crossbeam_channel::bounded(32);
    (AudioState::new(tx, &config), MixerEngine::new_from_config(&config), rx)
}
fn apply(mixer: &mut MixerEngine, rx: &crossbeam_channel::Receiver<AudioCommand>) {
    while let Ok(command) = rx.try_recv() {
        mixer.apply_command(command).unwrap();
    }
}
fn render(mixer: &mut MixerEngine, output: &mut [f32]) {
    mixer.render(output, output.len(), 1, 48_000);
    mixer.advance_clock(output.len() as u64);
}

#[test]
fn scheduled_pause_seek_key_off_and_reclaim_allocate_nothing_on_callback() {
    let (mut audio, mut mixer, rx) = controls();
    let voice = audio
        .play_granular(
            &clip(48_000, vec![0.1; 48000], 1),
            AudioGranularOptions {
                grain_seconds: 0.002,
                grains_per_second: 1000.0,
                ..Default::default()
            },
            &AudioPlayOptions {
                start_at: Some((10).into()),
                ..Default::default()
            },
        )
        .unwrap();
    let monitor = audio.granular_monitor(voice).unwrap();
    let playback = audio.voice_monitor(voice).unwrap();
    let mut output = [0.0; 32];
    let memory = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        apply(&mut mixer, &rx);
        render(&mut mixer, &mut output);
    });
    assert_eq!((memory.allocations, memory.deallocations), (0, 0));
    assert_eq!(&output[..10], &[0.0; 10]);
    assert!(output[11..].iter().any(|v| *v > 0.0));
    assert!((playback.position_seconds() - 22.0 / 48_000.0).abs() < 1e-9);
    audio.pause(voice).unwrap();
    apply(&mut mixer, &rx);
    let paused = monitor.read();
    render(&mut mixer, &mut output);
    assert_eq!(output, [0.0; 32]);
    assert_eq!(monitor.read(), paused);
    audio.seek_granular(voice, 0.5, 0.0).unwrap();
    audio.resume(voice).unwrap();
    apply(&mut mixer, &rx);
    render(&mut mixer, &mut output);
    assert!((monitor.read().playhead_seconds - (0.5 + 32.0 / 48_000.0)).abs() < 1e-8);
    audio.key_off(voice).unwrap();
    let memory = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        apply(&mut mixer, &rx);
        for _ in 0..4 {
            render(&mut mixer, &mut output);
        }
    });
    assert_eq!((memory.allocations, memory.deallocations), (0, 0));
    assert_eq!(monitor.read().active_grains, 0);
    assert!(playback.read().state.is_terminal());
}

#[test]
fn live_edits_do_not_rewindow_existing_grains_and_invalid_edits_do_not_queue() {
    let source = clip(1000, vec![1.0; 1000], 1);
    let options = AudioGranularOptions {
        grains_per_second: 1.0,
        grain_seconds: 0.1,
        ..Default::default()
    };
    let mut a = Granulator::new(&source, options, &acacia_audio_core::AudioMemory::default()).unwrap();
    let mut b = Granulator::new(&source, options, &acacia_audio_core::AudioMemory::default()).unwrap();
    assert_eq!(a.sample(1000, 1.0), b.sample(1000, 1.0));
    a.set_options(AudioGranularOptions {
        envelope: AudioGrainEnvelope::Trapezoid,
        volume: 0.0,
        grain_pitch: 4.0,
        ..options
    });
    for _ in 0..100 {
        assert_eq!(a.sample(1000, 1.0), b.sample(1000, 1.0));
    }
    let (mut audio, _, rx) = controls();
    let voice = audio
        .play_granular(&source, options, &AudioPlayOptions::default())
        .unwrap();
    drop(rx.recv().unwrap());
    for invalid in [
        AudioGranularOptions {
            max_grains: 2,
            ..options
        },
        AudioGranularOptions {
            grain_seconds: f32::NAN,
            ..options
        },
    ] {
        assert!(audio.set_granular(voice, invalid).is_err());
    }
    assert!(audio.seek(voice, 0.5).is_err());
    assert!(audio.seek_granular(voice, 1.1, 0.0).is_err());
    assert!(audio.seek_granular(voice, 0.5, f32::INFINITY).is_err());
    assert_eq!(audio.granular(voice).unwrap(), options);
    assert!(rx.is_empty());
    audio.stop(voice, AudioFade::IMMEDIATE).unwrap();
}
