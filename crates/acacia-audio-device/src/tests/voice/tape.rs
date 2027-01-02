use crate::*;
use acacia_audio_clock::AudioFade;
use acacia_audio_core::engine::AudioClipInternal;

use acacia_audio_core::{AudioVoiceId, clip::AudioClip};
use acacia_audio_effects::effects::AudioEffectConfig;
use acacia_audio_mixer::mixer::state::MixerEngine;
use acacia_audio_mixer::{command::AudioCommand, config::AudioMixerSettings, state::options::AudioPlayOptions};
use acacia_audio_voice::{
    voice::monitor::AudioVoiceMonitor, voice::oscillator::AudioOscillatorOptions,
    voice::stream::StreamingVoiceProducer, voice::stream::streaming_voice_with_latency,
};
use std::sync::Arc;

struct Harness {
    audio: AudioState,
    mixer: MixerEngine,
    rx: crossbeam_channel::Receiver<AudioCommand>,
    voice: AudioVoiceId,
    monitor: AudioVoiceMonitor,
    _producer: Option<StreamingVoiceProducer>,
}

impl Harness {
    fn new(streamed: bool, start_at: Option<u64>) -> Self {
        let config = AudioMixerSettings {
            mix_layout: Some(acacia_audio_core::AudioSpeakerLayout::mono()),
            buffer_size: 64,
            ..Default::default()
        };
        let (tx, rx) = crossbeam_channel::bounded(32);
        let mut audio = AudioState::new(tx, &config);
        let mut mixer = MixerEngine::new_from_config(&config);
        let data: Arc<[f32]> = (0..8192).map(|i| (i as f32 * 0.1).cos() * 0.2).collect();
        let clip = AudioClip::buffered(data.clone(), 48_000, 1, 8192, 8192.0 / 48_000.0);
        let voice = audio
            .play(
                &clip,
                &AudioPlayOptions {
                    playback_rate: 1.5,
                    start_at: start_at.map(Into::into),
                    ..Default::default()
                },
            )
            .unwrap();
        let monitor = audio.voice_monitor(voice).unwrap();
        let mut command = rx.recv().unwrap();
        let producer = if streamed {
            let AudioCommand::PlayVoice { start, .. } = command else {
                unreachable!()
            };
            let (mut producer, stream) = streaming_voice_with_latency(48_000, 1, 500).unwrap();
            assert_eq!(producer.write_interleaved(&data), data.len());
            producer.finish();
            command = AudioCommand::PlayStream {
                voice_id: voice,
                stream,
                release: None,
                start,
            };
            Some(producer)
        } else {
            None
        };
        mixer.apply_command(command).unwrap();
        Self {
            audio,
            mixer,
            rx,
            voice,
            monitor,
            _producer: producer,
        }
    }
    fn apply(&mut self) {
        while let Ok(command) = self.rx.try_recv() {
            self.mixer.apply_command(command).unwrap();
        }
    }
    fn render(&mut self, output: &mut [f32], chunk: usize) {
        for block in output.chunks_mut(chunk) {
            self.mixer.render(block, block.len(), 1, 48_000);
            self.mixer.advance_clock(block.len() as u64);
        }
    }
    fn speed(&mut self, target: f32, frames: u32) {
        self.audio
            .set_tape_speed(self.voice, target, AudioFade::linear(frames as f32 / 48_000.0))
            .unwrap();
        self.apply();
    }
}

#[test]
fn tape_stop_holds_fractional_cursor_and_start_preserves_pitch() {
    for streamed in [false, true] {
        let mut h = Harness::new(streamed, None);
        h.speed(0.0, 48);
        let mut output = [0.0; 48];
        let memory = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| h.render(&mut output, 48));
        assert_eq!((memory.allocations, memory.deallocations), (0, 0));
        assert!((h.monitor.position_seconds() * 48_000.0 - 35.25).abs() < 1e-5);
        assert_eq!(output[47], 0.0);
        h.render(&mut output, 7);
        assert_eq!(output, [0.0; 48]);
        assert!((h.monitor.position_seconds() * 48_000.0 - 35.25).abs() < 1e-5);
        assert_eq!(h.audio.voice_playback_rate(h.voice), Some(1.5));
        assert_eq!(h.audio.voice_volume(h.voice), Some(1.0));
        assert_eq!(h.audio.tape_speed(h.voice).unwrap(), 0.0);
        h.speed(1.0, 48);
        h.render(&mut output, 3);
        assert!(output.iter().any(|v| v.abs() > 0.01));
        assert!((h.monitor.position_seconds() * 48_000.0 - 72.0).abs() < 1e-5);
        assert_eq!(h.audio.tape_speed(h.voice).unwrap(), 1.0);
    }
}

#[test]
fn ramp_signal_and_source_progress_do_not_depend_on_callback_size() {
    let render = |streamed, chunk| {
        let mut h = Harness::new(streamed, None);
        let mut output = [0.0; 240];
        h.speed(0.0, 96);
        h.render(&mut output[..96], chunk);
        h.render(&mut output[96..144], chunk);
        h.speed(1.0, 96);
        h.render(&mut output[144..], chunk);
        output
    };
    let buffered = render(false, 1);
    for streamed in [false, true] {
        let expected = render(streamed, 1);
        for chunk in [3, 16, 64, 240] {
            assert_eq!(render(streamed, chunk), expected);
        }
        assert!(expected.iter().zip(buffered).all(|(a, b)| (a - b).abs() < 1e-5));
    }
}

#[test]
fn scheduled_and_paused_voices_hold_ramps_and_reversal_uses_current_speed() {
    for streamed in [false, true] {
        let mut h = Harness::new(streamed, Some(48));
        h.speed(0.0, 0);
        h.speed(1.0, 96);
        let mut output = [0.0; 48];
        h.render(&mut output, 48);
        assert_eq!(output, [0.0; 48]);
        assert_eq!(h.monitor.position_seconds(), 0.0);
        h.render(&mut output, 48);
        let position = h.monitor.position_seconds();
        h.audio.pause(h.voice).unwrap();
        h.apply();
        h.render(&mut output, 48);
        assert_eq!(h.monitor.position_seconds(), position);
        assert_eq!(output, [0.0; 48]);
        h.audio.resume(h.voice).unwrap();
        h.apply();
        h.speed(0.0, 48);
        h.render(&mut output, 48);
        assert!((h.monitor.position_seconds() - position - 17.625 / 48_000.0).abs() < 1e-8);
        h.render(&mut output, 48);
        assert_eq!(output, [0.0; 48]);
    }
}

#[test]
fn invalid_transport_controls_do_not_change_target_or_fill_queue() {
    let mut h = Harness::new(false, None);
    for speed in [-1.0, 1.01, f32::NAN, f32::INFINITY] {
        assert!(h.audio.set_tape_speed(h.voice, speed, AudioFade::IMMEDIATE).is_err());
    }
    assert!(h.audio.set_tape_speed(h.voice, 0.0, AudioFade::linear(-1.0)).is_err());
    assert_eq!(h.audio.tape_speed(h.voice).unwrap(), 1.0);
    assert!(h.rx.is_empty());
    let oscillator = h
        .audio
        .play_oscillator(AudioOscillatorOptions::default(), &AudioPlayOptions::default())
        .unwrap();
    assert!(h.audio.set_tape_speed(oscillator, 0.0, AudioFade::IMMEDIATE).is_err());
}

#[test]
fn tape_hold_keeps_effect_tails_and_survives_a_clip_seek() {
    let mut h = Harness::new(false, None);
    h.audio
        .add_effect(
            h.voice,
            &AudioEffectConfig::Delay {
                time_ms: 1.0,
                feedback: 0.0,
                mix: 1.0,
            },
        )
        .unwrap();
    h.apply();
    h.render(&mut [0.0; 32], 32);
    let position = h.monitor.position_seconds();
    h.speed(0.0, 0);
    let mut tail = [0.0; 96];
    h.render(&mut tail, 32);
    assert!(tail.iter().any(|sample| sample.abs() > 0.01));
    assert_eq!(h.monitor.position_seconds(), position);
    h.audio.seek(h.voice, 0.015625).unwrap();
    h.apply();
    h.render(&mut tail, 32);
    h.render(&mut tail, 32);
    assert_eq!(h.audio.tape_speed(h.voice).unwrap(), 0.0);
    assert!((h.monitor.position_seconds() - 0.015625).abs() < 1e-9);
    assert_eq!(tail, [0.0; 96]);
    h.speed(1.0, 0);
    h.render(&mut [0.0; 16], 16);
    assert!((h.monitor.position_seconds() - 774.0 / 48_000.0).abs() < 1e-9);
}
