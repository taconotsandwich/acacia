use super::*;
use crate::AudioMixer;
use acacia_audio_core::AudioRenderState;
use acacia_audio_core::clip::AudioClip;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_effects::effects::AudioEffectConfig;
use acacia_audio_mixer::config::AudioMixerSettings;
use acacia_audio_mixer::state::options::AudioPlayOptions;
use acacia_audio_mixer_control::control::internal::AudioMixerInternal as _;
use acacia_audio_pcm::engine::pcm_stream_voice;
use acacia_audio_pcm::push::AudioPcmStreamOptions;
use acacia_audio_spatial::{SpatialParams, spatial::hrtf::HrtfSpatializer};
use acacia_audio_voice::voice::monitor::AudioVoiceStatus;

fn impulse_clip(frames: usize) -> AudioClip {
    let mut samples = vec![0.0; frames];
    samples[0] = 1.0;
    if frames > 64 {
        samples[64] = 0.5;
    }
    AudioClip::buffered(Arc::from(samples), 48_000, 1, frames as u64, 0.0)
}

fn render_without_memory_operations(h: &mut Harness, output: &mut [f32]) {
    let frames = output.len() / 2;
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        h.commands();
        h.mixer.render(output, frames, 2, 48_000);
        h.mixer.advance_clock(frames as u64);
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
}

fn delayed_voice(h: &mut Harness, frames: usize) -> AudioVoiceId {
    let voice = h
        .audio
        .play(
            &impulse_clip(frames),
            &AudioPlayOptions {
                priority: acacia_audio_core::AudioPriority::new(1),
                ..Default::default()
            },
        )
        .unwrap();
    h.audio
        .add_effect(
            voice,
            &AudioEffectConfig::Delay {
                time_ms: 16.0 / 48.0,
                feedback: 0.0,
                mix: 1.0,
            },
        )
        .unwrap();
    voice
}

#[test]
fn promotion_does_not_replay_insert_history_and_preserves_effect_parameters() {
    let mut h = Harness::new(1, 4);
    delayed_voice(&mut h, 128);
    assert_eq!(h.render(4), [0.0; 8]);
    let high = h.tone(255);
    render_without_memory_operations(&mut h, &mut [0.0; 64]);
    h.audio.stop_at(high, 0.into(), AudioFade::IMMEDIATE).unwrap();
    let mut promoted = [0.0; 128];
    render_without_memory_operations(&mut h, &mut promoted);
    for (frame, stereo) in promoted.as_chunks::<2>().0.iter().enumerate() {
        let expected = if frame == 44 {
            0.5 * std::f32::consts::FRAC_1_SQRT_2
        } else {
            0.0
        };
        assert!(
            stereo.iter().all(|sample| (sample - expected).abs() < 1e-6),
            "frame {frame}: {stereo:?}"
        );
    }
}

#[test]
fn a_virtual_voice_discards_its_inaudible_tail_at_the_demotion_sample() {
    let mut h = Harness::new(1, 4);
    let voice = delayed_voice(&mut h, 1);
    let monitor = h.audio.voice_monitor(voice).unwrap();
    h.render(1);
    assert_eq!(monitor.read().state, AudioRenderState::Playing);
    h.tone(255);
    render_without_memory_operations(&mut h, &mut [0.0; 2]);
    assert_eq!(
        monitor.read(),
        AudioVoiceStatus {
            state: AudioRenderState::Finished,
            dsp_sample: 1
        }
    );
}

struct DelayedSpatializer {
    previous: [f32; 2],
    resets: Arc<AtomicUsize>,
}

impl HrtfSpatializer for DelayedSpatializer {
    fn set_direction(&mut self, _: f32, _: f32) {}
    fn process(&mut self, input: [f32; 2]) -> [f32; 2] {
        std::mem::replace(&mut self.previous, input)
    }
    fn reset(&mut self) {
        self.previous = [0.0; 2];
        self.resets.fetch_add(1, Ordering::Relaxed);
    }
    fn tail_frames(&self) -> usize {
        1
    }
}

#[test]
fn custom_spatializer_history_is_reset_once_when_demoted() {
    let mut h = Harness::new(1, 4);
    let resets = Arc::new(AtomicUsize::new(0));
    let observed = Arc::clone(&resets);
    h.audio
        .register_spatializer("delayed", move |_| {
            Ok(Box::new(DelayedSpatializer {
                previous: [0.0; 2],
                resets: Arc::clone(&observed),
            }))
        })
        .unwrap();
    let voice = h
        .audio
        .play(
            &impulse_clip(128),
            &AudioPlayOptions {
                priority: acacia_audio_core::AudioPriority::new(1),
                spatializer: Some(acacia_audio_spatial::AudioSpatializer::new("delayed")),
                ..Default::default()
            },
        )
        .unwrap();
    h.audio
        .try_send(AudioCommand::SetVoiceSpatial {
            voice_id: voice,
            spatial: SpatialParams::default(),
        })
        .unwrap();
    assert_eq!(h.render(1), [0.0; 2]);
    let high = h.tone(255);
    render_without_memory_operations(&mut h, &mut [0.0; 8]);
    assert_eq!(
        resets.load(Ordering::Relaxed),
        acacia_audio_spatial::spatial::listeners::MAX_LISTENERS
    );
    render_without_memory_operations(&mut h, &mut [0.0; 8]);
    assert_eq!(
        resets.load(Ordering::Relaxed),
        acacia_audio_spatial::spatial::listeners::MAX_LISTENERS
    );
    h.audio.stop_at(high, 0.into(), AudioFade::IMMEDIATE).unwrap();
    assert_eq!(h.render(1), [0.0; 2]);
    assert_eq!(
        resets.load(Ordering::Relaxed),
        acacia_audio_spatial::spatial::listeners::MAX_LISTENERS
    );
}

#[test]
fn promotion_clears_compensation_history_even_if_the_intervening_voice_starves() {
    let mut h = Harness::new(1, 4);
    let config = AudioMixerSettings {
        physical_voices: 1,
        virtual_voices: 4,
        buffer_size: 16,
        ..Default::default()
    };
    let mut control = AudioMixer::new(h.audio.mixer_parts(), &config).unwrap();
    control.set_latency_compensation(16).unwrap();
    h.audio
        .play(
            &impulse_clip(128),
            &AudioPlayOptions {
                priority: acacia_audio_core::AudioPriority::new(1),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(h.render(4), [0.0; 8]);
    let high = h
        .audio
        .play_pcm_stream(AudioPcmStreamOptions {
            priority: acacia_audio_core::AudioPriority::new(255),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(h.render(32), [0.0; 64]);
    h.audio
        .stop_at(pcm_stream_voice(&high), 0.into(), AudioFade::IMMEDIATE)
        .unwrap();
    let mut promoted = [0.0; 32];
    render_without_memory_operations(&mut h, &mut promoted);
    assert_eq!(promoted, [0.0; 32]);
}
