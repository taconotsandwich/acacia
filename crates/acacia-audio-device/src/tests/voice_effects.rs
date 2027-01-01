use crate::*;
use acacia_audio_clock::AudioEffectInternal as _;
use acacia_audio_clock::AudioFade;
use acacia_audio_core::AudioRenderState;
use acacia_audio_core::engine::AudioClipInternal;

use acacia_audio_clock::AudioEffectTargetKind;
use acacia_audio_core::{AudioBusId, AudioError, AudioVoiceId, channels::AudioSpeakerLayout, clip::AudioClip};
use acacia_audio_effects::cost::CpuCost;
use acacia_audio_effects::effects::AudioEffectConfig;
use acacia_audio_mixer::{command::AudioCommand, config::AudioMixerSettings, state::options::AudioPlayOptions};
use acacia_audio_voice::{voice::monitor::AudioVoiceStatus, voice::stream::streaming_voice_with_latency};
use acacia_benchmark_support::counting_alloc::{MemoryOperations, measure_memory_operations};
use std::sync::Arc;

struct Harness {
    audio: AudioState,
    engine: MixerEngine,
    receiver: crossbeam_channel::Receiver<AudioCommand>,
}

fn clip(samples: &[f32]) -> AudioClip {
    AudioClip::buffered(
        Arc::from(samples),
        1_000,
        1,
        samples.len() as u64,
        samples.len() as f64 / 1_000.0,
    )
}

fn delay(frames: f32) -> AudioEffectConfig {
    AudioEffectConfig::Delay {
        time_ms: frames,
        feedback: 0.0,
        mix: 1.0,
    }
}

impl Harness {
    fn new(capacity: usize) -> Self {
        Self::with_layout(capacity, AudioSpeakerLayout::mono())
    }

    fn with_layout(capacity: usize, layout: AudioSpeakerLayout) -> Self {
        let config = AudioMixerSettings {
            mix_layout: Some(layout),
            sample_rate: 1_000,
            ..Default::default()
        };
        let (sender, receiver) = crossbeam_channel::bounded(capacity);
        let audio = AudioState::new(sender, &config);
        let mut engine = MixerEngine::new_from_config(&config);
        engine.clock = audio.clock_handle();
        Self {
            audio,
            engine,
            receiver,
        }
    }

    fn play(&mut self, samples: &[f32], looping: bool) -> AudioVoiceId {
        self.audio
            .play(
                &clip(samples),
                &AudioPlayOptions {
                    looping,
                    ..Default::default()
                },
            )
            .unwrap()
    }

    fn drain(&mut self) {
        while let Ok(command) = self.receiver.try_recv() {
            self.engine.apply_command(command).unwrap();
        }
    }

    fn render<const N: usize>(&mut self) -> [f32; N] {
        self.drain();
        let mut output = [0.0; N];
        self.engine.render(&mut output, N, 1, 1_000);
        self.engine.advance_clock(N as u64);
        output
    }
}

#[test]
fn voice_inserts_are_isolated_ordered_and_editable() {
    let mut h = Harness::new(32);
    let wet = h.play(&[1.0; 4], true);
    let dry = h.play(&[2.0; 4], true);
    let gain = h
        .audio
        .add_effect(wet, &AudioEffectConfig::Gain { gain_db: -6.0206 })
        .unwrap();
    assert_eq!(gain.target_kind(), AudioEffectTargetKind::Voice(wet));
    assert_eq!(h.audio.effect_count(dry).unwrap(), 0);
    for sample in h.render::<4>() {
        assert!((sample - 2.5).abs() < 1e-5);
    }
    h.audio.set_effect_bypass(gain, true).unwrap();
    assert_eq!(h.render::<4>(), [3.0; 4]);
    h.audio.set_effect_param(gain, 0, -12.0412).unwrap();
    h.audio.set_effect_bypass(gain, false).unwrap();
    for sample in h.render::<4>() {
        assert!((sample - 2.25).abs() < 1e-5);
    }
    h.audio.remove_effect(gain).unwrap();
    let replacement = h.audio.add_effect(wet, &delay(2.0)).unwrap();
    assert_eq!(replacement.slot(), gain.slot());
    assert_ne!(replacement.generation(), gain.generation());
    assert!(h.audio.set_effect_param(gain, 0, 0.0).is_err());
    assert_eq!(h.render::<4>(), [2.0, 2.0, 3.0, 3.0]);
}

#[test]
fn serial_effect_tails_finish_at_the_exact_output_frame() {
    let mut h = Harness::new(32);
    let voice = h.play(&[1.0], false);
    let monitor = h.audio.voice_monitor(voice).unwrap();
    let handle = h.audio.add_effect(voice, &delay(4.0)).unwrap();
    h.audio.add_effect(voice, &delay(3.0)).unwrap();
    assert_eq!(h.render::<4>(), [0.0; 4]);
    assert_eq!(monitor.read().state, AudioRenderState::Playing);
    assert_eq!(monitor.position_seconds(), 0.001);
    assert_eq!(h.render::<4>(), [0.0, 0.0, 0.0, 1.0]);
    assert_eq!(
        monitor.read(),
        AudioVoiceStatus {
            state: AudioRenderState::Finished,
            dsp_sample: 8
        }
    );
    assert_eq!(monitor.position_seconds(), 0.001);
    assert!(h.audio.effect(handle).is_none());
    h.audio.reconcile_voices();
    assert!(h.audio.effect_count(voice).is_err());
}

#[test]
fn live_pcm_voices_drain_effect_tails_after_the_producer_finishes() {
    let mut h = Harness::new(32);
    let (mut producer, consumer) = streaming_voice_with_latency(1_000, 1, 10).unwrap();
    assert_eq!(producer.write_interleaved(&[1.0]), 1);
    producer.finish();
    let (voice, monitor) = h
        .audio
        .play_stream(
            consumer,
            acacia_audio_io::input::StreamPlay {
                ambisonic: None,
                retiring: None,
                concurrency: Default::default(),
                bus: AudioBusId::MASTER,
                volume: 1.0,
                priority: acacia_audio_core::AudioPriority::new(128),
                fade_in: AudioFade::IMMEDIATE,
            },
        )
        .unwrap();
    h.audio.add_effect(voice, &delay(4.0)).unwrap();
    assert_eq!(h.render::<3>(), [0.0; 3]);
    assert_eq!(monitor.read().state, AudioRenderState::Playing);
    assert_eq!(h.render::<3>(), [0.0, 1.0, 0.0]);
    assert_eq!(
        monitor.read(),
        AudioVoiceStatus {
            state: AudioRenderState::Finished,
            dsp_sample: 5
        }
    );
}

#[test]
fn effects_rejected_after_voice_completion_are_reclaimed_off_the_callback() {
    let mut h = Harness::new(32);
    let voice = h.play(&[1.0], false);
    h.drain();
    let handle = h.audio.add_effect(voice, &delay(4.0)).unwrap();
    let install = h.receiver.try_recv().unwrap();
    let mut output = [0.0; 1];
    let operations = measure_memory_operations(|| {
        h.engine.render(&mut output, 1, 1, 1_000);
        h.engine.apply_command(install).unwrap();
    });
    assert_eq!(operations, MemoryOperations::default());
    assert_eq!(h.engine.drain_reclaims(), 2);
    assert!(h.audio.effect(handle).is_none());
}

#[test]
fn pause_freezes_an_effect_tail_and_stop_cuts_it() {
    let mut h = Harness::new(32);
    let voice = h.play(&[1.0], false);
    let monitor = h.audio.voice_monitor(voice).unwrap();
    h.audio.add_effect(voice, &delay(6.0)).unwrap();
    assert_eq!(h.render::<2>(), [0.0; 2]);
    h.audio.pause(voice).unwrap();
    assert_eq!(h.render::<8>(), [0.0; 8]);
    assert_eq!(monitor.read().state, AudioRenderState::Paused);
    h.audio.resume(voice).unwrap();
    assert_eq!(h.render::<5>(), [0.0, 0.0, 0.0, 0.0, 1.0]);
    assert_eq!(monitor.read().dsp_sample, 15);

    let voice = h.play(&[1.0], false);
    let monitor = h.audio.voice_monitor(voice).unwrap();
    h.audio.add_effect(voice, &delay(6.0)).unwrap();
    h.render::<2>();
    h.audio.stop_at(voice, (19).into(), AudioFade::IMMEDIATE).unwrap();
    assert_eq!(h.render::<8>(), [0.0; 8]);
    assert_eq!(
        monitor.read(),
        AudioVoiceStatus {
            state: AudioRenderState::Stopped,
            dsp_sample: 19
        }
    );
}

#[test]
fn scheduled_voices_accept_effects_before_their_first_sample() {
    let mut h = Harness::new(32);
    let voice = h
        .audio
        .play(
            &clip(&[1.0]),
            &AudioPlayOptions {
                start_at: Some((3).into()),
                ..Default::default()
            },
        )
        .unwrap();
    h.audio.add_effect(voice, &delay(2.0)).unwrap();
    assert_eq!(h.render::<8>(), [0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
    assert_eq!(h.audio.voice_monitor(voice).unwrap().read().dsp_sample, 6);
}

#[test]
fn seeking_resets_delay_memory_and_restarts_the_source_after_a_tail() {
    let mut h = Harness::new(32);
    let voice = h.play(&[1.0], false);
    h.audio.add_effect(voice, &delay(10.0)).unwrap();
    assert_eq!(h.render::<2>(), [0.0; 2]);
    h.audio.seek(voice, 0.0).unwrap();
    assert_eq!(h.render::<2>(), [0.0; 2]);
    let samples = h.render::<12>();
    assert_eq!(samples[6], 0.0, "pre-seek impulse must be erased");
    assert_eq!(samples[10], 1.0);
    assert_eq!(h.audio.voice_monitor(voice).unwrap().read().dsp_sample, 15);
}

#[test]
fn queue_pressure_preserves_voice_controls_and_failed_installation() {
    let mut h = Harness::new(1);
    let voice = h.play(&[1.0; 4], true);
    assert!(matches!(
        h.audio.add_effect(voice, &delay(2.0)),
        Err(AudioError::CommandQueueFull)
    ));
    assert_eq!(h.audio.effect_count(voice).unwrap(), 0);
    h.drain();
    let handle = h.audio.add_effect(voice, &delay(2.0)).unwrap();
    assert!(matches!(
        h.audio.set_effect_param(handle, 0, 10.0),
        Err(AudioError::CommandQueueFull)
    ));
    assert_eq!(
        h.audio
            .effect_param(handle, 0)
            .and_then(|value| acacia_audio_effects::engine::float_value(&value)),
        Some(2.0)
    );
    assert!(matches!(
        h.audio.remove_effect(handle),
        Err(AudioError::CommandQueueFull)
    ));
    assert!(h.audio.effect(handle).is_some());
    h.drain();
    h.audio.remove_effect(handle).unwrap();
    assert!(h.audio.effect(handle).is_none());
}

#[test]
fn installing_rendering_and_retiring_voice_effects_never_allocate_or_free() {
    let mut h = Harness::new(32);
    let voice = h.play(&[1.0; 4], true);
    h.drain();
    let handle = h.audio.add_effect(voice, &delay(8.0)).unwrap();
    let install = h.receiver.try_recv().unwrap();
    h.audio.remove_effect(handle).unwrap();
    let remove = h.receiver.try_recv().unwrap();
    let mut output = [0.0; 512];
    let operations = measure_memory_operations(|| {
        h.engine.apply_command(install).unwrap();
        h.engine.render(&mut output, 512, 1, 1_000);
        h.engine.apply_command(remove).unwrap();
    });
    assert_eq!(operations, MemoryOperations::default());
    assert_eq!(h.engine.drain_reclaims(), 1);
}

#[cfg(feature = "convolution")]
#[test]
fn voice_convolution_loads_assets_preserves_handles_and_retries_queue_pressure() {
    use acacia_audio_mixer_control::control::AudioEffectLoadState;
    let mut h = Harness::with_layout(1, AudioSpeakerLayout::stereo());
    let voice = h.play(&[1.0], false);
    h.drain();
    let handle = h
        .audio
        .add_effect(
            voice,
            &AudioEffectConfig::ConvolutionReverb {
                ir: "room".into(),
                mix: 1.0,
                gain_db: 0.0,
            },
        )
        .unwrap();
    let asset = acacia_loader::Handle::new(acacia_core::AssetId::new());
    acacia_loader::engine::handle_set_loading(&asset);
    acacia_loader::engine::handle_set_loaded(&asset, clip(&[0.5, 0.25]));
    h.audio.update_impulse_responses(|path| {
        assert_eq!(path, "room");
        Ok(asset.clone())
    });
    assert_eq!(
        h.audio.effect(handle).unwrap().load_state,
        AudioEffectLoadState::Loading
    );
    h.drain();
    h.audio
        .update_impulse_responses(|_| panic!("prepared impulse must survive queue pressure"));
    assert_eq!(h.audio.effect(handle).unwrap().load_state, AudioEffectLoadState::Ready);
    h.drain();
    let mut output = [0.0; 8];
    h.engine.render(&mut output, 4, 2, 1_000);
    for (actual, expected) in output.into_iter().zip([0.5, 0.5, 0.25, 0.25, 0.0, 0.0, 0.0, 0.0]) {
        assert!(
            (actual - expected * std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-5,
            "{output:?}"
        );
    }
}

#[test]
fn cost_reset_preserves_voice_effect_delay_history_and_rejects_retired_handles() {
    let mut h = Harness::new(32);
    let voice = h.play(&[1.0], false);
    let effect = h.audio.add_effect(voice, &delay(4.0)).unwrap();
    assert_eq!(h.render::<2>(), [0.0, 0.0]);
    let before = h.audio.effect_cost(effect).unwrap();
    assert!(before.measurements > 0);
    h.audio.reset_effect_cost(effect).unwrap();
    assert_eq!(
        h.audio.effect_cost(effect).unwrap(),
        CpuCost {
            window: before.window + 1,
            ..Default::default()
        }
    );
    assert_eq!(h.render::<3>(), [0.0, 0.0, 1.0]);
    h.render::<4>();
    assert!(h.audio.reset_effect_cost(effect).is_err());
}
