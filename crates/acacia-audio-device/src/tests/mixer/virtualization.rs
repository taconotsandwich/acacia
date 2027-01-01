use acacia_audio_clock::AudioFade;
use acacia_audio_core::AudioRenderState;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_core::{AudioVoiceId, clip::AudioClip};
use acacia_audio_pcm::engine::pcm_stream_voice;

use crate::AudioState;
use acacia_audio_effects::{
    effects::AudioEffectKind, effects::AudioEffectParameterInfo, effects::AudioEffectParameterValue,
    effects::AudioEffectProcessor,
};
#[cfg(test)]
use acacia_audio_mixer::mixer::state::MixerEngine;
use acacia_audio_mixer::mixer::state::MixerEngineInternal;
use acacia_audio_mixer::mixer::state::delivery::MixerDeliveryInternal;
use acacia_audio_mixer::{command::AudioCommand, config::AudioMixerSettings, state::options::AudioPlayOptions};
use acacia_audio_pcm::push::AudioPcmStreamOptions;
use acacia_audio_voice::{
    voice::monitor::AudioVoiceStatus, voice::oscillator::AudioOscillatorOptions, voice::source::AudioPlaybackState,
};
#[path = "virtualization/behaviors.rs"]
mod behaviors;
#[path = "virtualization/eviction.rs"]
mod eviction;
#[path = "virtualization/history.rs"]
mod history;
#[path = "virtualization/protection.rs"]
mod protection;
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

struct Harness {
    audio: AudioState,
    mixer: MixerEngine,
    receiver: crossbeam_channel::Receiver<AudioCommand>,
}

impl Harness {
    fn new(physical: u32, retained: u32) -> Self {
        let config = AudioMixerSettings {
            physical_voices: physical,
            virtual_voices: retained,
            buffer_size: 16,
            ..Default::default()
        };
        let (sender, receiver) = crossbeam_channel::bounded(64);
        let mut mixer = MixerEngine::new_from_config(&config);
        let audio = AudioState::new(sender, &config);
        mixer.clock = audio.clock_handle();
        Self { audio, mixer, receiver }
    }

    fn commands(&mut self) {
        while let Ok(command) = self.receiver.try_recv() {
            self.mixer.apply_command(command).unwrap();
        }
    }

    fn render(&mut self, frames: usize) -> Vec<f32> {
        self.commands();
        self.mixer.prepare_delivery_render(frames).unwrap();
        let mut output = vec![0.0; frames * 2];
        self.mixer.render(&mut output, frames, 2, 48_000);
        self.mixer.advance_clock(frames as u64);
        output
    }

    fn tone(&mut self, priority: u8) -> AudioVoiceId {
        self.audio
            .play_oscillator(
                AudioOscillatorOptions {
                    frequency: 1_000.0,
                    ..Default::default()
                },
                &AudioPlayOptions {
                    priority: acacia_audio_core::AudioPriority::new(priority),
                    ..Default::default()
                },
            )
            .unwrap()
    }
}

#[test]
fn virtual_oscillator_preserves_phase_and_resumes_without_restarting() {
    let mut h = Harness::new(1, 4);
    let low = h.tone(1);
    let low_monitor = h.audio.voice_monitor(low).unwrap();
    let high = h.tone(255);
    let high_monitor = h.audio.voice_monitor(high).unwrap();
    h.render(13);
    assert_eq!(h.mixer.active_voices.len(), 2);
    assert_eq!(low_monitor.read().state, AudioRenderState::Virtualized);
    assert_eq!(high_monitor.read().state, AudioRenderState::Playing);
    assert_eq!(h.audio.voice_state(low), AudioPlaybackState::Virtualized);
    assert_eq!(low_monitor.position_seconds(), 13.0 / 48_000.0);
    h.audio.stop_at(high, 0.into(), AudioFade::IMMEDIATE).unwrap();
    let resumed = h.render(11);
    assert_eq!(low_monitor.read().state, AudioRenderState::Playing);
    assert_eq!(h.audio.voice_state(low), AudioPlaybackState::Playing);
    assert_eq!(high_monitor.read().state, AudioRenderState::Stopped);
    let mut reference = Harness::new(1, 4);
    reference.tone(1);
    reference.render(13);
    assert_eq!(resumed, reference.render(11));
}

#[test]
fn virtual_clip_markers_loop_pause_and_stop_follow_the_render_clock() {
    let mut h = Harness::new(1, 4);
    let clip = AudioClip::buffered(Arc::from([1.0; 8]), 48_000, 1, 8, 0.0);
    let low = h
        .audio
        .play(
            &clip,
            &AudioPlayOptions {
                priority: acacia_audio_core::AudioPriority::new(1),
                looping: true,
                loop_region: Some(2..6),
                marker_positions: vec![3.0 / 48_000.0],
                ..Default::default()
            },
        )
        .unwrap();
    let monitor = h.audio.voice_monitor(low).unwrap();
    h.tone(255);
    h.render(8);
    assert_eq!(monitor.read().state, AudioRenderState::Virtualized);
    assert_eq!(monitor.position_seconds(), 4.0 / 48_000.0);
    assert_eq!(monitor.read_marker().unwrap().dsp_sample, 3);
    assert_eq!(monitor.read_marker().unwrap().dsp_sample, 7);
    h.audio.pause(low).unwrap();
    h.render(5);
    assert_eq!(monitor.read().state, AudioRenderState::Paused);
    assert_eq!(monitor.position_seconds(), 4.0 / 48_000.0);
    h.audio.resume(low).unwrap();
    h.audio.stop_at(low, 16.into(), AudioFade::IMMEDIATE).unwrap();
    h.render(6);
    assert_eq!(
        monitor.read(),
        AudioVoiceStatus {
            state: AudioRenderState::Stopped,
            dsp_sample: 16
        }
    );
    assert!(h.mixer.active_voices.get(&low).is_none());
}

struct CountBlocks(Arc<AtomicUsize>);
impl AudioEffectProcessor for CountBlocks {
    fn process(
        &mut self,
        _: &mut [f32],
        _: usize,
        _: usize,
        _: u32,
        _sidechain: Option<acacia_audio_effects::effects::AudioEffectSidechain<'_>>,
    ) {
        self.0.fetch_add(1, Ordering::Relaxed);
    }
    fn reset(&mut self) {}
    fn tail_samples(&self) -> usize {
        0
    }
    fn set_param(&mut self, _: usize, _: AudioEffectParameterValue<'_>) -> bool {
        false
    }
    fn param(&self, _: usize) -> Option<AudioEffectParameterValue<'_>> {
        None
    }
    fn params(&self) -> &'static [AudioEffectParameterInfo] {
        &[]
    }
    fn name(&self) -> &'static str {
        "CountBlocks"
    }
    fn kind(&self) -> AudioEffectKind {
        AudioEffectKind::Custom
    }
}

#[test]
fn virtual_voices_skip_inserts_and_physical_slots_survive_slot_reuse() {
    let mut h = Harness::new(1, 4);
    let low = h.tone(1);
    let blocks = Arc::new(AtomicUsize::new(0));
    let counter = blocks.clone();
    h.audio
        .add_custom_effect(low, move |_, _, _| Box::new(CountBlocks(counter)))
        .unwrap();
    let high = h.tone(255);
    h.render(8);
    assert_eq!(blocks.load(Ordering::Relaxed), 0);
    h.audio.pause(high).unwrap();
    h.render(8);
    assert_eq!(blocks.load(Ordering::Relaxed), 1);
    h.audio.resume(high).unwrap();
    h.render(8);
    assert_eq!(blocks.load(Ordering::Relaxed), 1);
    h.audio.stop_at(high, 0.into(), AudioFade::IMMEDIATE).unwrap();
    h.render(8);
    assert_eq!(blocks.load(Ordering::Relaxed), 2);
}

#[test]
fn virtual_voices_finish_and_retire_without_render_thread_memory_operations() {
    let mut h = Harness::new(1, 8);
    let clip = AudioClip::buffered(Arc::from([1.0; 5]), 48_000, 1, 5, 0.0);
    let mut monitors = Vec::new();
    for priority in 0..8 {
        let voice = h
            .audio
            .play(
                &clip,
                &AudioPlayOptions {
                    priority: acacia_audio_core::AudioPriority::new(priority),
                    ..Default::default()
                },
            )
            .unwrap();
        monitors.push(h.audio.voice_monitor(voice).unwrap());
    }
    h.commands();
    let memory = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        h.mixer.render(&mut [0.0; 16], 8, 2, 48_000);
    });
    assert_eq!(memory.allocations, 0);
    assert_eq!(memory.deallocations, 0);
    assert!(h.mixer.active_voices.is_empty());
    for monitor in monitors {
        assert_eq!(
            monitor.read(),
            AudioVoiceStatus {
                state: AudioRenderState::Finished,
                dsp_sample: 5
            }
        );
        assert_eq!(monitor.position_seconds(), 5.0 / 48_000.0);
    }
    assert_eq!(h.mixer.drain_reclaims(), 8);
    h.audio.reconcile_voices();
    assert_eq!(h.audio.voice_pool.virtual_count(), 0);
}

#[test]
fn scheduled_voice_uses_no_physical_slot_until_its_start() {
    let mut h = Harness::new(1, 4);
    let low = h.tone(1);
    let high = h
        .audio
        .play_oscillator(
            AudioOscillatorOptions::default(),
            &AudioPlayOptions {
                priority: acacia_audio_core::AudioPriority::new(255),
                start_at: Some(12.into()),
                ..Default::default()
            },
        )
        .unwrap();
    let low_monitor = h.audio.voice_monitor(low).unwrap();
    let high_monitor = h.audio.voice_monitor(high).unwrap();
    h.render(8);
    assert_eq!(low_monitor.read().state, AudioRenderState::Playing);
    assert_eq!(high_monitor.read().state, AudioRenderState::Scheduled);
    h.render(8);
    assert_eq!(
        low_monitor.read(),
        AudioVoiceStatus {
            state: AudioRenderState::Virtualized,
            dsp_sample: 12
        }
    );
    assert_eq!(
        high_monitor.read(),
        AudioVoiceStatus {
            state: AudioRenderState::Playing,
            dsp_sample: 12
        }
    );
    assert_eq!(high_monitor.position_seconds(), 4.0 / 48_000.0);
}

#[test]
fn virtual_pcm_stream_consumes_input_and_finishes_after_its_writer() {
    let mut h = Harness::new(1, 4);
    let mut writer = h
        .audio
        .play_pcm_stream(AudioPcmStreamOptions {
            sample_rate: 48_000,
            channels: 1,
            latency_ms: 1,
            priority: acacia_audio_core::AudioPriority::new(1),
            ..Default::default()
        })
        .unwrap();
    let monitor = h.audio.voice_monitor(pcm_stream_voice(&writer)).unwrap();
    assert_eq!(writer.write_interleaved(&[0.25; 32]), 32);
    h.tone(255);
    h.render(16);
    assert_eq!(monitor.read().state, AudioRenderState::Virtualized);
    assert_eq!(monitor.position_seconds(), 16.0 / 48_000.0);
    writer.finish();
    h.render(32);
    assert_eq!(monitor.read().state, AudioRenderState::Finished);
    assert_eq!(monitor.position_seconds(), 32.0 / 48_000.0);
}

#[test]
fn virtual_state_is_published_with_device_consumption_and_can_be_promoted() {
    let mut h = Harness::new(1, 4);
    let delivery = acacia_audio_voice::voice::monitor::delivery::DeliveryQueue::default();
    h.mixer.defer_publications(delivery.clone());
    let low = h.tone(1);
    let high = h.tone(255);
    let monitor = h.audio.voice_monitor(low).unwrap();
    h.render(8);
    assert_eq!(monitor.read().state, AudioRenderState::Pending);
    let mut batch = acacia_audio_voice::voice::monitor::delivery::batch::PlaybackBatch::default();
    delivery.take(&mut batch);
    batch.consume(0, 8);
    batch.finish();
    assert_eq!(monitor.read().state, AudioRenderState::Virtualized);
    assert_eq!(monitor.position_seconds(), 8.0 / 48_000.0);
    h.audio.stop_at(high, 0.into(), AudioFade::IMMEDIATE).unwrap();
    h.render(8);
    assert_eq!(monitor.read().state, AudioRenderState::Virtualized);
    delivery.take(&mut batch);
    batch.consume(8, 16);
    batch.finish();
    assert_eq!(monitor.read().state, AudioRenderState::Playing);
    assert_eq!(monitor.position_seconds(), 16.0 / 48_000.0);
}

#[test]
fn virtual_resampling_keeps_fractional_phase_and_loop_history_for_promotion() {
    for (rate, playback_rate) in [(44_100, 0.73), (48_000, 1.0), (191_254, 4.0)] {
        for looping in [false, true] {
            let pcm: Arc<[f32]> = (0..4096).map(|frame| (frame as f32 * 0.17).sin()).collect();
            let clip = AudioClip::buffered(pcm, rate, 1, 4096, 4096.0 / f64::from(rate));
            let options = AudioPlayOptions {
                priority: acacia_audio_core::AudioPriority::new(1),
                playback_rate,
                looping,
                loop_region: looping.then_some(37..199),
                ..Default::default()
            };
            let mut reference = Harness::new(1, 4);
            let expected = reference.audio.play(&clip, &options).unwrap();
            let mut h = Harness::new(1, 4);
            let voice = h.audio.play(&clip, &options).unwrap();
            let high = h.tone(255);
            for frames in [1, 7, 19] {
                reference.render(frames);
                h.render(frames);
                assert_eq!(
                    h.audio.voice_monitor(voice).unwrap().position_seconds(),
                    reference.audio.voice_monitor(expected).unwrap().position_seconds()
                );
            }
            h.audio.stop_at(high, 0.into(), AudioFade::IMMEDIATE).unwrap();
            assert_eq!(h.render(13), reference.render(13), "rate={rate} looping={looping}");
        }
    }
}

#[test]
fn virtual_stream_resampling_preserves_history_when_it_becomes_physical() {
    let options = AudioPcmStreamOptions {
        sample_rate: 44_100,
        channels: 1,
        latency_ms: 8,
        priority: acacia_audio_core::AudioPriority::new(1),
        ..Default::default()
    };
    let pcm: Vec<_> = (0..350).map(|frame| (frame as f32 * 0.23).sin()).collect();
    let mut reference = Harness::new(1, 4);
    let mut expected = reference.audio.play_pcm_stream(options.clone()).unwrap();
    let mut h = Harness::new(1, 4);
    let mut actual = h.audio.play_pcm_stream(options).unwrap();
    assert_eq!(expected.write_interleaved(&pcm), 350);
    assert_eq!(actual.write_interleaved(&pcm), 350);
    let high = h.tone(255);
    for frames in [1, 7, 19] {
        reference.render(frames);
        h.render(frames);
    }
    assert_eq!(
        acacia_audio_pcm::engine::pcm_stream_completion(&actual).position_seconds(),
        acacia_audio_pcm::engine::pcm_stream_completion(&expected).position_seconds()
    );
    h.audio.stop_at(high, 0.into(), AudioFade::IMMEDIATE).unwrap();
    assert_eq!(h.render(13), reference.render(13));
}
