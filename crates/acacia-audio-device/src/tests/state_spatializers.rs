use crate::*;
use acacia_audio_core::engine::AudioClipInternal;
#[cfg(feature = "dimension-3d")]
use acacia_core::Vector3;

use acacia_audio_core::{AudioError, clip::AudioClip};
#[cfg(feature = "dimension-3d")]
use acacia_audio_mixer::state::options::AudioPlacement;
use acacia_audio_mixer::{config::AudioMixerSettings, state::options::AudioPlayOptions};
#[cfg(feature = "dimension-3d")]
use acacia_audio_spatial::{spatial::hrtf::HrtfSpatializer, spatial::listeners::MAX_LISTENERS};
use std::sync::Arc;
#[cfg(feature = "dimension-3d")]
use std::sync::atomic::{AtomicUsize, Ordering};

#[cfg(feature = "dimension-3d")]
struct Echo {
    delay: f32,
    drops: Arc<AtomicUsize>,
}
#[cfg(feature = "dimension-3d")]
impl Drop for Echo {
    fn drop(&mut self) {
        self.drops.fetch_add(1, Ordering::Relaxed);
    }
}
#[cfg(feature = "dimension-3d")]
impl HrtfSpatializer for Echo {
    fn set_direction(&mut self, _: f32, _: f32) {}
    fn process(&mut self, input: [f32; 2]) -> [f32; 2] {
        [0.0, std::mem::replace(&mut self.delay, input[0])]
    }
    fn reset(&mut self) {
        self.delay = 0.0;
    }
    fn tail_frames(&self) -> usize {
        1
    }
}

#[test]
#[cfg(feature = "dimension-3d")]
fn each_play_owns_its_renderer_and_custom_tails_are_reclaimed_off_render() {
    let config = AudioMixerSettings {
        buffer_size: 1,
        physical_voices: 2,
        ..Default::default()
    };
    let (sender, receiver) = crossbeam_channel::bounded(8);
    let mut audio = AudioState::new(sender, &config);
    let mut mixer = MixerEngine::new_from_config(&config);
    let drops = Arc::new(AtomicUsize::new(0));
    let created = Arc::new(AtomicUsize::new(0));
    let observed = Arc::clone(&created);
    let retired = Arc::clone(&drops);
    audio
        .register_spatializer("echo", move |rate| {
            assert_eq!(rate, 48_000);
            observed.fetch_add(1, Ordering::Relaxed);
            Ok(Box::new(Echo {
                delay: 0.0,
                drops: Arc::clone(&retired),
            }))
        })
        .unwrap();
    audio
        .set_default_spatializer(Some(&acacia_audio_spatial::AudioSpatializer::new("echo")))
        .unwrap();
    let clip = AudioClip::buffered(Arc::from([1.0]), 48_000, 1, 1, 1.0 / 48_000.0);
    for _ in 0..2 {
        audio
            .play(
                &clip,
                &AudioPlayOptions {
                    placement: Some(AudioPlacement::At3D(Vector3::UNIT_Z)),
                    ..Default::default()
                },
            )
            .unwrap();
    }
    assert_eq!(created.load(Ordering::Relaxed), 2 * MAX_LISTENERS);
    let mut commands = receiver.try_iter().collect::<Vec<_>>().into_iter();
    let mut first = [0.0; 2];
    let mut tail = [0.0; 2];
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        for command in commands.by_ref() {
            mixer.apply_command(command).unwrap();
        }
        mixer.render(&mut first, 1, 2, 48_000);
        mixer.render(&mut tail, 1, 2, 48_000);
    });
    assert_eq!(operations.allocations, 0);
    assert_eq!(operations.deallocations, 0);
    assert_eq!(first, [0.0; 2]);
    assert_eq!(tail, [0.0, 2.0]);
    assert!(mixer.active_voices.is_empty());
    assert_eq!(drops.load(Ordering::Relaxed), 0);
    mixer.drain_reclaims();
    assert_eq!(drops.load(Ordering::Relaxed), 2 * MAX_LISTENERS);
}

#[test]
fn missing_or_failed_factory_leaves_voice_capacity_and_queue_untouched() {
    let (sender, receiver) = crossbeam_channel::bounded(1);
    let mut audio = AudioState::new(sender, &AudioMixerSettings::default());
    let clip = AudioClip::buffered(Arc::from([1.0]), 48_000, 1, 1, 1.0 / 48_000.0);
    assert!(
        audio
            .set_default_spatializer(Some(&acacia_audio_spatial::AudioSpatializer::new("absent")))
            .is_err()
    );
    audio
        .register_spatializer("failed", |_| Err(AudioError::InvalidClipMetadata))
        .unwrap();
    for name in ["absent", "failed"] {
        assert!(
            audio
                .play(
                    &clip,
                    &AudioPlayOptions {
                        spatializer: Some(acacia_audio_spatial::AudioSpatializer::new(name)),
                        ..Default::default()
                    }
                )
                .is_err()
        );
        assert_eq!(audio.voice_pool.virtual_count(), 0);
        assert!(receiver.is_empty());
    }
}

#[test]
fn spatializer_names_must_fit_256_bytes_without_nul_and_leave_the_built_ins() {
    let (sender, _receiver) = crossbeam_channel::bounded(1);
    let mut audio = AudioState::new(sender, &AudioMixerSettings::default());
    let longest = "s".repeat(256);
    let too_long = "s".repeat(257);
    for name in ["", " \t", too_long.as_str(), "a\0b", "panning", "hrtf"] {
        assert!(
            matches!(
                audio.register_spatializer(name, |_| Err(AudioError::InvalidClipMetadata)),
                Err(AudioError::InvalidParameter {
                    name: "spatializer",
                    ..
                })
            ),
            "{name:?}"
        );
    }
    for name in [longest.as_str(), " padded "] {
        audio
            .register_spatializer(name, |_| Err(AudioError::InvalidClipMetadata))
            .unwrap();
    }
}

#[path = "state_spatializers/memory.rs"]
mod memory;
