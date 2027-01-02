use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_device::state::internal::AudioStateInternal as _;
use acacia_audio_spatial::AttenuationModelInternal;
use acacia_core::engine::ToGlam;
use std::collections::HashSet;

use acacia_app::App;
use acacia_core::{AssetState, Entity};
use acacia_ecs::{Active, Added, Phase, Query, Res, ResMut};
use acacia_loader::AssetServer;

use acacia_audio_core::{AudioClip, AudioError, AudioVoiceId};
use acacia_audio_device::{Audio, AudioSourceDomain, AudioSourceKey, AudioState};
#[cfg(feature = "dimension-2d")]
use acacia_audio_mixer::components::AudioSource2D;
#[cfg(feature = "dimension-3d")]
use acacia_audio_mixer::components::AudioSource3D;
use acacia_audio_mixer::components::{AudioSourceComponent, AudioSourceSettings};
use acacia_audio_mixer::{state::options::AudioPlacement, state::options::AudioPlayOptions};
use acacia_audio_spatial::spatial::attenuation::AudioAttenuation;

#[derive(Default)]
struct SourceStarts {
    seen: HashSet<AudioSourceKey>,
    finished: HashSet<AudioSourceKey>,
}
impl acacia_ecs::Resource for SourceStarts {}

pub(super) fn install(app: &mut App) {
    app.add_resource(SourceStarts::default());
    app.add_system(Phase::LateUpdate, reset_added);
    app.add_system(Phase::LateUpdate, start_sources);
}

fn reset_added(
    #[cfg(feature = "dimension-3d")] sources_3d: Query<'_, Entity, Active, Added<AudioSource3D>>,
    #[cfg(feature = "dimension-2d")] sources_2d: Query<'_, Entity, Active, Added<AudioSource2D>>,
    mut starts: ResMut<'_, SourceStarts>,
) {
    #[cfg(feature = "dimension-3d")]
    for entity in sources_3d.iter() {
        starts.finished.remove(&AudioSourceKey {
            entity,
            domain: AudioSourceDomain::Source3D,
        });
    }
    #[cfg(feature = "dimension-2d")]
    for entity in sources_2d.iter() {
        starts.finished.remove(&AudioSourceKey {
            entity,
            domain: AudioSourceDomain::Source2D,
        });
    }
}

fn start_sources(
    #[cfg(feature = "dimension-3d")] mut sources_3d: Query<
        '_,
        (
            Entity,
            &'static mut AudioSource3D,
            Option<&'static acacia_ecs::WorldTransform3D>,
        ),
        Active,
    >,
    #[cfg(feature = "dimension-2d")] mut sources_2d: Query<
        '_,
        (
            Entity,
            &'static mut AudioSource2D,
            Option<&'static acacia_ecs::WorldTransform2D>,
        ),
        Active,
    >,
    audio: Option<ResMut<'_, Audio>>,
    server: Option<Res<'_, AssetServer>>,
    mut starts: ResMut<'_, SourceStarts>,
) {
    let Some(mut audio) = audio else { return };
    let state = AudioState::of_mut(&mut audio);
    starts.seen.clear();
    #[cfg(feature = "dimension-3d")]
    for (entity, mut source, transform) in sources_3d.iter_mut() {
        update_source(
            state,
            server.as_deref(),
            &mut starts,
            AudioSourceKey {
                entity,
                domain: AudioSourceDomain::Source3D,
            },
            source.settings_mut(),
            transform.map(|transform| (transform.position().to_glam(), transform.rotation().to_glam())),
        );
    }
    #[cfg(feature = "dimension-2d")]
    for (entity, mut source, transform) in sources_2d.iter_mut() {
        update_source(
            state,
            server.as_deref(),
            &mut starts,
            AudioSourceKey {
                entity,
                domain: AudioSourceDomain::Source2D,
            },
            source.settings_mut(),
            transform.map(|transform| {
                (
                    transform.position().to_glam().extend(0.0),
                    glam::Quat::from_rotation_z(transform.rotation()),
                )
            }),
        );
    }
    let starts = &mut *starts;
    starts.finished.retain(|key| starts.seen.contains(key));
}

fn update_source(
    state: &mut AudioState,
    server: Option<&AssetServer>,
    starts: &mut SourceStarts,
    key: AudioSourceKey,
    source: &mut AudioSourceSettings,
    pose: Option<(glam::Vec3, glam::Quat)>,
) {
    starts.seen.insert(key);
    if let Some((position, rotation)) = pose
        && state.observe_source_pose(key, position, rotation).is_err()
    {
        return;
    }
    // Authored components carry an ID-only handle. Resolve it through the same
    // server used by explicit playback, retaining the handle while loading.
    if let Some(id) = source
        .sound_id
        .or_else(|| source.sound.as_ref().map(|sound| sound.id()))
        && source
            .sound
            .as_ref()
            .is_none_or(|sound| sound.id() != id || sound.state() == AssetState::NotLoaded)
        && let Some(server) = server
    {
        source.sound = Some(server.load::<AudioClip>(id));
    }
    if !source.play_on_start || starts.finished.contains(&key) {
        return;
    }
    let Some(clip) = source.sound.as_ref().and_then(|sound| sound.get()) else {
        return;
    };
    if !stop_previous_voices(state, key, source) {
        return;
    }
    let result = play_source(state, key, source, &clip, None);
    match result {
        Ok(voice) => {
            source.instances.push(voice);
            starts.finished.insert(key);
        }
        Err(AudioError::CommandQueueFull | AudioError::NoVoiceSlot) => {}
        Err(error) => {
            eprintln!("warning: audio source {:?} could not start: {error}", key.entity);
            starts.finished.insert(key);
        }
    }
}

/// Play `clip` on the source `key` as `options` says, or as the component's own
/// `settings` say without them. The voice stays with the settings.
pub(crate) fn play_source(
    state: &mut AudioState,
    key: AudioSourceKey,
    settings: &AudioSourceSettings,
    clip: &AudioClip,
    options: Option<&AudioPlayOptions>,
) -> Result<AudioVoiceId, AudioError> {
    let placement = match key.domain {
        #[cfg(feature = "dimension-3d")]
        AudioSourceDomain::Source3D => Some(AudioPlacement::Attached3D(key.entity)),
        #[cfg(feature = "dimension-2d")]
        AudioSourceDomain::Source2D => Some(AudioPlacement::Attached2D(key.entity)),
        #[allow(unreachable_patterns)]
        _ => None,
    };
    if let Some(options) = options {
        return state.play(clip, &{
            let mut options = options.clone();
            options.placement = placement;
            options
        });
    }
    let _attenuation_storage = state.memory().reserve(
        acacia_audio_core::AudioMemoryCategory::Dsp,
        settings.attenuation_model.copy_storage_bytes() as u64,
    )?;
    let options = {
        let mut options = AudioPlayOptions::default()
            .with_listeners(settings.listeners)
            .with_bus(settings.bus)
            .with_volume(settings.volume)
            .with_playback_rate(settings.playback_rate)
            .with_time_stretch(settings.time_stretch)
            .with_pan(settings.pan)
            .with_looping(settings.looping)
            .with_attenuation(
                AudioAttenuation::default()
                    .with_min_distance(settings.min_distance)
                    .with_max_distance(settings.max_distance)
                    .with_model(settings.attenuation_model.clone()),
            )
            .with_occlusion(settings.occlusion);
        options.cone = settings.cone;
        options.placement = placement;
        options
    };
    state.play(clip, &options)
}

fn stop_previous_voices(state: &mut AudioState, key: AudioSourceKey, source: &mut AudioSourceSettings) -> bool {
    let finished = state.stop_source_voices(key);
    source.instances.retain(|voice| {
        state
            .tracked_audio_sources
            .get(&key)
            .is_some_and(|voices| voices.contains(voice))
    });
    finished
}

#[cfg(all(test, feature = "dimension-2d", feature = "dimension-3d"))]
#[path = "../tests/plugin/source_start.rs"]
mod tests;
