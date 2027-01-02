use crate::*;
use acacia_audio_clock::AudioFade;
use acacia_audio_core::AudioRenderState;
use acacia_audio_core::AudioVoiceId;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_spatial::AudioListener;
use acacia_audio_spatial::AudioListenerBlend;
use acacia_audio_spatial::AudioListenerSelection;
use acacia_audio_spatial::HrtfSpatializer;
use acacia_audio_spatial::PanningSpatializer;
use acacia_audio_spatial::PreparedSpatializers;
use acacia_audio_spatial::SpatialParams;
use acacia_audio_voice::voice::{
    monitor::{AudioVoiceMonitor, AudioVoiceMonitorInternal},
    source::VoiceSource,
};
use acacia_core::engine::ToScript;
use glam::Vec3;
use std::sync::Arc;

fn engine(physical: u32) -> MixerEngine {
    MixerEngine::new_from_config(&AudioMixerSettings {
        buffer_size: 16,
        physical_voices: physical,
        virtual_voices: 4,
        ..Default::default()
    })
}

fn listener(x: f32, weight: f32) -> AudioListener {
    AudioListener::default()
        .with_position((Vec3::X * x).to_script())
        .with_weight(weight)
}

fn selection(mask: u8, blend: AudioListenerBlend) -> AudioListenerSelection {
    AudioListenerSelection::default().with_mask(mask).with_blend(blend)
}

fn set_listener(engine: &mut MixerEngine, index: usize, listener: Option<AudioListener>) {
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        engine
            .apply_command(AudioCommand::SetListener { index, listener })
            .unwrap();
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
}

fn play(engine: &mut MixerEngine, id: u32, samples: &[f32], mut start: VoiceStart) -> AudioVoiceMonitor {
    let monitor = AudioVoiceMonitor::new(&[], 48_000, 0.0, 0.0, &acacia_audio_core::AudioMemory::default()).unwrap();
    start.monitor = Some(monitor.clone());
    start.spatial = Some(SpatialParams {
        position: Vec3::ZERO,
        ..Default::default()
    });
    engine
        .apply_command(AudioCommand::PlayVoice {
            voice_id: AudioVoiceId::from_raw(id),
            source: VoiceSource::Buffer,
            clip_data: Arc::from(samples),
            clip_sample_rate: 48_000,
            clip_channels: 1,
            start,
        })
        .unwrap();
    monitor
}

fn render<const N: usize>(engine: &mut MixerEngine) -> [f32; N] {
    let mut output = [0.0; N];
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        engine.render(&mut output, N / 2, 2, 48_000);
        engine.advance_clock((N / 2) as u64);
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    output
}

fn close(actual: &[f32], expected: &[f32]) {
    assert_eq!(actual.len(), expected.len());
    for (a, b) in actual.iter().zip(expected) {
        assert!((a - b).abs() < 1e-5, "{actual:?} != {expected:?}");
    }
}

#[test]
fn batched_source_controls_switch_the_rendered_listener_without_resetting_time() {
    let mut engine = engine(1);
    set_listener(&mut engine, 0, Some(listener(-1.0, 1.0)));
    set_listener(&mut engine, 7, Some(listener(1.0, 1.0)));
    let monitor = play(&mut engine, 1, &[1.0; 32], VoiceStart::default());
    close(&render::<2>(&mut engine), &[1.0, 0.0]);
    for (mask, expected) in [(0x80, [0.0, 0.5]), (0, [0.0, 0.0])] {
        engine
            .apply_command(AudioCommand::UpdateVoice {
                source_rotation: None,
                voice_id: AudioVoiceId::from_raw(1),
                listeners: selection(mask, AudioListenerBlend::Nearest),
                volume: 0.5,
                playback_rate: 1.0,
                pan: 0.0,
                spatial: Some(SpatialParams::default()),
            })
            .unwrap();
        close(&render::<2>(&mut engine), &expected);
    }
    assert_eq!(monitor.position_seconds(), 3.0 / 48_000.0);
}

#[test]
fn weighted_output_keeps_listener_orientation_and_advances_the_voice_once() {
    let mut engine = engine(1);
    set_listener(&mut engine, 0, Some(listener(-1.0, 1.0)));
    set_listener(&mut engine, 7, Some(listener(1.0, 3.0)));
    let monitor = play(
        &mut engine,
        1,
        &[1.0; 32],
        VoiceStart {
            listeners: selection(0x81, AudioListenerBlend::Weighted),
            ..Default::default()
        },
    );
    close(
        &render::<8>(&mut engine),
        &[0.25, 0.75, 0.25, 0.75, 0.25, 0.75, 0.25, 0.75],
    );
    assert_eq!(monitor.position_seconds(), 4.0 / 48_000.0);
    assert_eq!(
        engine
            .active_voices
            .get(&AudioVoiceId::from_raw(1))
            .unwrap()
            .playback_position,
        4
    );
    let mut quiet = listener(1.0, 3.0);
    quiet.volume = 0.5;
    set_listener(&mut engine, 7, Some(quiet));
    close(&render::<2>(&mut engine), &[0.25, 0.375]);
}

#[test]
fn nearest_masks_and_empty_selections_change_output_without_stopping_playback() {
    let mut engine = engine(1);
    set_listener(&mut engine, 0, Some(listener(-1.0, 1.0)));
    set_listener(&mut engine, 1, Some(listener(1.0, 1.0)));
    let monitor = play(&mut engine, 1, &[1.0; 32], VoiceStart::default());
    close(&render::<2>(&mut engine), &[1.0, 0.0]);
    for (mask, expected) in [(2, [0.0, 1.0]), (0, [0.0; 2]), (1, [1.0, 0.0])] {
        engine
            .apply_command(AudioCommand::SetVoiceListeners {
                voice_id: AudioVoiceId::from_raw(1),
                selection: selection(mask, AudioListenerBlend::Nearest),
            })
            .unwrap();
        close(&render::<2>(&mut engine), &expected);
    }
    assert_eq!(monitor.position_seconds(), 4.0 / 48_000.0);
    set_listener(&mut engine, 0, None);
    close(&render::<2>(&mut engine), &[0.0; 2]);
    assert_eq!(monitor.position_seconds(), 5.0 / 48_000.0);
}

struct Echo {
    previous: [f32; 2],
    pan: PanningSpatializer,
    latency: usize,
}

impl HrtfSpatializer for Echo {
    fn set_direction(&mut self, azimuth: f32, elevation: f32) {
        self.pan.set_direction(azimuth, elevation);
    }
    fn process(&mut self, input: [f32; 2]) -> [f32; 2] {
        std::mem::replace(&mut self.previous, self.pan.process(input))
    }
    fn reset(&mut self) {
        self.previous = [0.0; 2];
    }
    fn tail_frames(&self) -> usize {
        1
    }
    fn latency_frames(&self) -> usize {
        self.latency
    }
}

fn echoes() -> Box<PreparedSpatializers> {
    PreparedSpatializers::new(
        || {
            Ok(Box::new(Echo {
                previous: [0.0; 2],
                pan: PanningSpatializer::default(),
                latency: 1,
            }))
        },
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap()
}

#[test]
fn weighted_spatializers_have_independent_histories_and_preserve_tails() {
    let mut engine = engine(1);
    set_listener(&mut engine, 0, Some(listener(-1.0, 1.0)));
    set_listener(&mut engine, 1, Some(listener(1.0, 3.0)));
    let monitor = play(
        &mut engine,
        1,
        &[1.0],
        VoiceStart {
            listeners: selection(3, AudioListenerBlend::Weighted),
            spatializer: Some(echoes()),
            ..Default::default()
        },
    );
    close(&render::<2>(&mut engine), &[0.0; 2]);
    close(&render::<2>(&mut engine), &[0.25, 0.75]);
    assert_eq!(monitor.read().state, AudioRenderState::Finished);
    assert!(engine.active_voices.is_empty());
}

#[test]
fn removing_and_reusing_a_listener_discards_only_its_history() {
    let mut engine = engine(1);
    set_listener(&mut engine, 0, Some(listener(-1.0, 1.0)));
    set_listener(&mut engine, 1, Some(listener(1.0, 1.0)));
    play(
        &mut engine,
        1,
        &[1.0, 0.0, 0.0],
        VoiceStart {
            listeners: selection(3, AudioListenerBlend::Weighted),
            spatializer: Some(echoes()),
            ..Default::default()
        },
    );
    close(&render::<2>(&mut engine), &[0.0; 2]);
    set_listener(&mut engine, 0, None);
    set_listener(&mut engine, 0, Some(listener(-1.0, 1.0)));
    close(&render::<2>(&mut engine), &[0.0, 0.5]);
}

#[test]
fn excluding_a_listener_does_not_replay_its_old_history_when_reselected() {
    let mut engine = engine(1);
    set_listener(&mut engine, 0, Some(listener(-1.0, 1.0)));
    set_listener(&mut engine, 1, Some(listener(1.0, 1.0)));
    play(
        &mut engine,
        1,
        &[1.0, 0.0, 0.0, 0.0],
        VoiceStart {
            listeners: selection(1, AudioListenerBlend::Nearest),
            spatializer: Some(echoes()),
            ..Default::default()
        },
    );
    close(&render::<2>(&mut engine), &[0.0; 2]);
    for mask in [2, 1] {
        engine
            .apply_command(AudioCommand::SetVoiceListeners {
                voice_id: AudioVoiceId::from_raw(1),
                selection: selection(mask, AudioListenerBlend::Nearest),
            })
            .unwrap();
        close(&render::<2>(&mut engine), &[0.0; 2]);
    }
}

#[test]
fn doppler_uses_the_dominant_audible_listener_instead_of_averaging_velocities() {
    let mut blended = engine(1);
    let mut reference = engine(1);
    for engine in [&mut blended, &mut reference] {
        set_listener(engine, 0, Some(listener(-1.0, 1.0)));
        let mut moving = listener(1.0, 3.0);
        moving.velocity = (Vec3::NEG_X * 40.0).to_script();
        set_listener(engine, 1, Some(moving));
    }
    let a = play(
        &mut blended,
        1,
        &[1.0; 128],
        VoiceStart {
            listeners: selection(3, AudioListenerBlend::Weighted),
            ..Default::default()
        },
    );
    let b = play(
        &mut reference,
        1,
        &[1.0; 128],
        VoiceStart {
            listeners: selection(2, AudioListenerBlend::Nearest),
            ..Default::default()
        },
    );
    render::<32>(&mut blended);
    render::<32>(&mut reference);
    assert_eq!(a.position_seconds(), b.position_seconds());
    assert!(a.position_seconds() > 16.0 / 48_000.0);
}

#[test]
fn physical_voice_selection_uses_each_voices_listener_mask() {
    let mut engine = engine(1);
    set_listener(&mut engine, 0, Some(listener(-10.0, 1.0)));
    set_listener(&mut engine, 1, Some(listener(1.0, 1.0)));
    let far = play(
        &mut engine,
        1,
        &[1.0; 32],
        VoiceStart {
            listeners: selection(1, AudioListenerBlend::Nearest),
            ..Default::default()
        },
    );
    let near = play(
        &mut engine,
        2,
        &[1.0; 32],
        VoiceStart {
            listeners: selection(2, AudioListenerBlend::Nearest),
            ..Default::default()
        },
    );
    close(&render::<2>(&mut engine), &[0.0, 1.0]);
    assert_eq!(far.read().state, AudioRenderState::Virtualized);
    assert_eq!(near.read().state, AudioRenderState::Playing);
}

#[test]
fn mismatched_spatializer_latency_is_rejected_during_preparation() {
    let mut count = 0;
    assert!(
        PreparedSpatializers::new(
            || {
                count += 1;
                Ok(Box::new(Echo {
                    previous: [0.0; 2],
                    pan: PanningSpatializer::default(),
                    latency: count,
                }))
            },
            &acacia_audio_core::AudioMemory::default()
        )
        .is_err()
    );
    assert_eq!(count, 2);
}

#[test]
fn weighted_fades_advance_once_per_source_frame() {
    let mut blended = engine(1);
    let mut reference = engine(1);
    for engine in [&mut blended, &mut reference] {
        set_listener(engine, 0, Some(listener(1.0, 1.0)));
        set_listener(engine, 1, Some(listener(1.0, 1.0)));
    }
    for (engine, mask) in [(&mut blended, 3), (&mut reference, 1)] {
        play(
            engine,
            1,
            &[1.0; 64],
            VoiceStart {
                fade_in: AudioFade::linear(0.001),
                listeners: selection(mask, AudioListenerBlend::Weighted),
                ..Default::default()
            },
        );
    }
    let a = render::<128>(&mut blended);
    let b = render::<128>(&mut reference);
    close(&a, &b);
    assert!(a[1] < a[63] && a[63] < a[127]);
}

#[test]
#[cfg(feature = "hrtf")]
fn weighted_hrtf_matches_independently_rendered_listener_impulses() {
    let config = AudioMixerSettings {
        buffer_size: 8,
        physical_voices: 1,
        virtual_voices: 1,
        spatializer: acacia_audio_spatial::AudioSpatializer::HRTF,
        ..Default::default()
    };
    let mut blended = MixerEngine::new_from_config(&config);
    let mut left = MixerEngine::new_from_config(&config);
    let mut right = MixerEngine::new_from_config(&config);
    for (engine, mask) in [(&mut blended, 3), (&mut left, 1), (&mut right, 2)] {
        set_listener(engine, 0, Some(listener(-1.0, 1.0)));
        set_listener(engine, 1, Some(listener(1.0, 3.0)));
        play(
            engine,
            1,
            &[1.0],
            VoiceStart {
                listeners: selection(mask, AudioListenerBlend::Weighted),
                ..Default::default()
            },
        );
    }
    let mut energy = 0.0;
    for _ in 0..32 {
        let a = render::<16>(&mut blended);
        let b = render::<16>(&mut left);
        let c = render::<16>(&mut right);
        let expected: [f32; 16] = std::array::from_fn(|index| b[index] * 0.25 + c[index] * 0.75);
        close(&a, &expected);
        energy += a.iter().map(|value| value * value).sum::<f32>();
    }
    assert!(energy > 0.01);
    assert!(blended.active_voices.is_empty());
}

#[test]
fn finite_extreme_positions_preserve_pitch_and_playback_progress() {
    let mut engine = engine(1);
    set_listener(&mut engine, 0, Some(listener(-f32::MAX, 1.0)));
    let monitor = play(&mut engine, 1, &[1.0; 4], VoiceStart::default());
    engine
        .apply_command(AudioCommand::SetVoicePosition {
            source_rotation: None,
            voice_id: AudioVoiceId::from_raw(1),
            position: Vec3::X * f32::MAX,
        })
        .unwrap();
    close(&render::<2>(&mut engine), &[0.0001, 0.0]);
    assert_eq!(monitor.position_seconds(), 1.0 / 48_000.0);
}

#[test]
fn returning_from_nonspatial_playback_does_not_replay_spatializer_history() {
    let mut engine = engine(1);
    set_listener(&mut engine, 0, Some(listener(1.0, 1.0)));
    let monitor = play(
        &mut engine,
        1,
        &[1.0, 0.0, 0.0, 0.0],
        VoiceStart {
            spatializer: Some(echoes()),
            ..Default::default()
        },
    );
    close(&render::<2>(&mut engine), &[0.0; 2]);
    engine
        .apply_command(AudioCommand::UpdateVoice {
            source_rotation: None,
            listeners: Default::default(),
            voice_id: AudioVoiceId::from_raw(1),
            volume: 1.0,
            playback_rate: 1.0,
            pan: 0.0,
            spatial: None,
        })
        .unwrap();
    close(&render::<2>(&mut engine), &[0.0; 2]);
    engine
        .apply_command(AudioCommand::SetVoiceSpatial {
            voice_id: AudioVoiceId::from_raw(1),
            spatial: SpatialParams::default(),
        })
        .unwrap();
    close(&render::<2>(&mut engine), &[0.0; 2]);
    assert_eq!(monitor.position_seconds(), 3.0 / 48_000.0);
}

/// A spatializer that hands its input straight back.
struct Through;

impl HrtfSpatializer for Through {
    fn set_direction(&mut self, _azimuth: f32, _elevation: f32) {}
    fn process(&mut self, input: [f32; 2]) -> [f32; 2] {
        input
    }
    fn reset(&mut self) {}
    fn tail_frames(&self) -> usize {
        0
    }
    fn latency_frames(&self) -> usize {
        0
    }
}

/// A mono source through a custom spatializer reaches 5.1 speakers through
/// the spatializer's stereo pair, in proportion to its samples.
#[test]
fn a_mono_source_through_a_custom_spatializer_scales_with_its_samples_on_surround_speakers() {
    let surround = |level: f32| {
        let mut engine = MixerEngine::new_from_config(&AudioMixerSettings {
            buffer_size: 16,
            physical_voices: 1,
            virtual_voices: 4,
            mix_layout: Some(acacia_audio_core::AudioSpeakerLayout::surround_5_1()),
            ..Default::default()
        });
        engine
            .prepare_render(acacia_audio_core::RenderLimits::new(4, 6), 48_000)
            .unwrap();
        set_listener(&mut engine, 0, Some(listener(-1.0, 1.0)));
        let spatializer =
            PreparedSpatializers::new(|| Ok(Box::new(Through)), &acacia_audio_core::AudioMemory::default()).unwrap();
        play(
            &mut engine,
            1,
            &[level; 4],
            VoiceStart {
                spatializer: Some(spatializer),
                ..Default::default()
            },
        );
        let mut output = [0.0; 24];
        engine.render(&mut output, 4, 6, 48_000);
        output
    };
    let full = surround(1.0);
    assert!(full.iter().any(|sample| *sample != 0.0));
    close(&surround(0.5), &full.map(|sample| sample * 0.5));
}
