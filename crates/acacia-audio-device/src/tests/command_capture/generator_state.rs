use super::*;
use crate::command_capture::AudioCommandReplay;
use crate::command_capture::RecordedSource;
use acacia_audio_core::clip::AudioWaveform;
use acacia_audio_mixer::config::AudioMixerSettings;
use acacia_audio_mixer::state::options::AudioPlayOptions;
use acacia_audio_voice::voice::granular::AudioGrainEnvelope;
use acacia_audio_voice::voice::granular::AudioGranularOptions;
use acacia_audio_voice::voice::oscillator::AudioOscillatorOptions;

#[test]
fn command_capture_checkpoint_preserves_generator_phase_random_state_and_live_controls() {
    for waveform in [
        AudioWaveform::Sine,
        AudioWaveform::Square,
        AudioWaveform::Sawtooth,
        AudioWaveform::Triangle,
        AudioWaveform::Noise,
    ] {
        for scheduled in [false, true] {
            let mut run = Run::new();
            let options = AudioOscillatorOptions {
                waveform,
                frequency: 733.713,
                noise_seed: 817,
            };
            let id = run
                .audio
                .play_oscillator(
                    options,
                    &AudioPlayOptions {
                        playback_rate: 0.731,
                        start_at: scheduled.then(|| 277.into()),
                        fade_in: AudioFade::linear(0.013),
                        ..Default::default()
                    },
                )
                .unwrap();
            run.audio.reset_oscillator_phase(id, 0.391).unwrap();
            run.render(179);
            let capture = run.audio.capture_commands(Default::default()).unwrap();
            run.samples.clear();
            run.render(53);
            run.audio.set_pan(id, -0.31).unwrap();
            run.render(79);
            run.audio
                .set_oscillator(
                    id,
                    AudioOscillatorOptions {
                        frequency: 411.731,
                        ..options
                    },
                )
                .unwrap();
            run.render(101);
            run.audio.reset_oscillator_phase(id, 0.277).unwrap();
            run.audio
                .set_oscillator(
                    id,
                    AudioOscillatorOptions {
                        waveform: AudioWaveform::Noise,
                        noise_seed: 219,
                        ..options
                    },
                )
                .unwrap();
            run.render(127);
            run.audio.stop(id, AudioFade::linear(0.001)).unwrap();
            run.render(101);
            checkpoint::finish(run, capture);
        }
    }
}

#[test]
fn command_capture_checkpoint_preserves_paused_and_virtual_generator_voices() {
    let mut run = Run::configured(AudioMixerSettings {
        buffer_size: 64,
        physical_voices: 1,
        virtual_voices: 4,
        ..Default::default()
    });
    let mut voices = Vec::new();
    for index in 0..3 {
        voices.push(
            run.audio
                .play_oscillator(
                    AudioOscillatorOptions {
                        waveform: AudioWaveform::Noise,
                        noise_seed: 919 + index,
                        ..Default::default()
                    },
                    &AudioPlayOptions {
                        volume: (index + 1) as f32 / 5.0,
                        ..Default::default()
                    },
                )
                .unwrap(),
        );
    }
    run.render(193);
    run.audio.pause(voices[2]).unwrap();
    run.render(19);
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    run.samples.clear();
    run.render(53);
    run.audio.resume(voices[2]).unwrap();
    run.audio.stop(voices[1], AudioFade::IMMEDIATE).unwrap();
    run.render(71);
    run.audio.stop(voices[2], AudioFade::IMMEDIATE).unwrap();
    run.render(113);
    checkpoint::finish(run, capture);
}

fn granular_options(envelope: AudioGrainEnvelope) -> AudioGranularOptions {
    AudioGranularOptions {
        max_grains: 5,
        grains_per_second: 917.0,
        grain_seconds: 0.017,
        duration_spread: 0.37,
        position_spread_seconds: 0.017,
        grain_pitch: -0.93,
        pitch_spread_semitones: 19.1,
        pan_spread: 0.71,
        volume_spread: 0.39,
        probability: 0.79,
        playback_rate: -1.11,
        envelope,
        seed: 9731,
        ..Default::default()
    }
}

#[test]
fn command_capture_checkpoint_preserves_live_grains_seek_and_key_off_tails() {
    for envelope in [
        AudioGrainEnvelope::Hann,
        AudioGrainEnvelope::Triangle,
        AudioGrainEnvelope::Sine,
        AudioGrainEnvelope::Trapezoid,
    ] {
        for keyed_off in [false, true] {
            let mut run = Run::new();
            let options = granular_options(envelope);
            let id = run
                .audio
                .play_granular(
                    &clip(),
                    options,
                    &AudioPlayOptions {
                        volume: 0.31,
                        playback_rate: 1.31,
                        ..Default::default()
                    },
                )
                .unwrap();
            run.render(919);
            run.audio.seek_granular(id, 0.007, 0.019).unwrap();
            if keyed_off {
                run.audio.key_off(id).unwrap();
            }
            run.render(37);
            let capture = run.audio.capture_commands(Default::default()).unwrap();
            run.samples.clear();
            run.render(79);
            run.audio
                .set_granular(
                    id,
                    AudioGranularOptions {
                        seed: 133,
                        pan: -0.27,
                        ..options
                    },
                )
                .unwrap();
            run.render(117);
            run.audio.set_playback_rate(id, 0.731).unwrap();
            run.render(677);
            if !keyed_off {
                run.audio.key_off(id).unwrap();
            }
            run.render(1401);
            assert!(run.samples.iter().any(|sample| sample.abs() > 0.001));
            checkpoint::finish(run, capture);
        }
    }
}

#[test]
fn command_capture_checkpoint_rejects_missing_mismatched_or_corrupt_generator_history() {
    for granular in [false, true] {
        let mut run = Run::new();
        if granular {
            run.audio
                .play_granular(
                    &clip(),
                    granular_options(AudioGrainEnvelope::Hann),
                    &AudioPlayOptions::default(),
                )
                .unwrap();
        } else {
            run.audio
                .play_oscillator(AudioOscillatorOptions::default(), &AudioPlayOptions::default())
                .unwrap();
        }
        run.render(311);
        let capture = run.audio.capture_commands(Default::default()).unwrap();
        run.samples.clear();
        run.render(19);
        let log = checkpoint::finish(run, capture);
        for fault in 0..5 {
            let mut invalid = log.clone();
            let voice = &mut invalid
                .checkpoint
                .as_mut()
                .unwrap()
                .active
                .iter_mut()
                .flatten()
                .next()
                .unwrap()
                .voice;
            match fault {
                0 => voice.source_snapshot = None,
                1 => {
                    voice.source_snapshot.as_mut().unwrap().pop();
                }
                2 => voice.source_snapshot.as_mut().unwrap().push(0),
                3 => voice.source_snapshot.as_mut().unwrap()[0] = 0,
                4 => match &mut voice.playback.source {
                    RecordedSource::Oscillator { options } => options.frequency += 1.0,
                    RecordedSource::Granular { options, .. } => options.seed += 1,
                    _ => unreachable!(),
                },
                _ => unreachable!(),
            }
            assert!(
                AudioCommandReplay::new(invalid, &acacia_audio_core::AudioMemory::default()).is_err(),
                "granular {granular}, fault {fault}"
            );
        }
    }
}
