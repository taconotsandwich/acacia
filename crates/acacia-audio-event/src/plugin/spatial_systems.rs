use acacia_audio_device::state::AudioSourceVelocityCacheAccessInternal as _;
use acacia_audio_device::state::internal::AudioStateInternal as _;
#[cfg(feature = "dimension-3d")]
use acacia_core::engine::ToGlam;
use acacia_core::engine::ToScript;
use std::collections::HashSet;

use acacia_app::{App, Time};
use acacia_core::Entity;
#[cfg(feature = "dimension-2d")]
use acacia_ecs::WorldTransform2D;
#[cfg(feature = "dimension-3d")]
use acacia_ecs::WorldTransform3D;
use acacia_ecs::{Active, IncludeInactive, Phase, Query, Res, ResMut, With, Without};

use acacia_audio_device::state::{CachedAttachedPose, CachedVoiceUpdate};
use acacia_audio_device::{
    Audio, AudioSourceDomain, AudioSourceKey, AudioState, state::AudioSourceVelocityCache, state::velocity_from_delta,
};
use acacia_audio_mixer::command::AudioCommand;
#[cfg(feature = "dimension-2d")]
use acacia_audio_mixer::components::AudioSource2D;
#[cfg(feature = "dimension-3d")]
use acacia_audio_mixer::components::AudioSource3D;
use acacia_audio_mixer::components::{AudioSourceComponent, AudioSourceSettings};

#[derive(Default)]
pub(super) struct AudioCleanupScratch {
    pub(super) alive_entities: HashSet<Entity>,
    pub(super) alive_sources: HashSet<AudioSourceKey>,
    pub(super) dead_entries: Vec<AudioSourceKey>,
    pub(super) alive_voices: HashSet<acacia_audio_core::AudioVoiceId>,
}

impl acacia_ecs::Resource for AudioCleanupScratch {}

pub(super) fn ensure_resources(app: &mut App) {
    if app.world.get_resource::<AudioSourceVelocityCache>().is_none() {
        app.add_resource(AudioSourceVelocityCache::default());
    }

    if app.world.get_resource::<AudioCleanupScratch>().is_none() {
        app.add_resource(AudioCleanupScratch::default());
    }
}

pub(super) fn install_systems(app: &mut App) {
    super::listener_sync::install(app);
    super::source_start::install(app);
    app.add_system(Phase::LateUpdate, audio_source_spatial_update);
    super::spatial::install_rooms(app);
    #[cfg(any(feature = "physics-2d", feature = "physics-3d"))]
    app.add_system(Phase::LateUpdate, super::geometry::update);
    app.add_system(Phase::LateUpdate, audio_source_cleanup);
}

pub(super) fn remove_source_instances(
    world: &mut acacia_ecs::World,
    stopped: &HashSet<acacia_audio_core::AudioVoiceId>,
) {
    #[cfg(feature = "dimension-3d")]
    retain_component_instances::<AudioSource3D>(world, |voice_id| !stopped.contains(voice_id));
    #[cfg(feature = "dimension-2d")]
    retain_component_instances::<AudioSource2D>(world, |voice_id| !stopped.contains(voice_id));
}

pub(super) fn clear_source_instances(world: &mut acacia_ecs::World) {
    #[cfg(feature = "dimension-3d")]
    retain_component_instances::<AudioSource3D>(world, |_| false);
    #[cfg(feature = "dimension-2d")]
    retain_component_instances::<AudioSource2D>(world, |_| false);
}

fn retain_component_instances<T>(
    world: &mut acacia_ecs::World,
    mut should_retain: impl FnMut(&acacia_audio_core::AudioVoiceId) -> bool,
) where
    T: AudioSourceComponent,
{
    if world
        .component_registry()
        .get(acacia_core::ComponentTypeId::of::<T>())
        .is_some()
    {
        world.for_each_component_mut::<T>(IncludeInactive, |_, mut component| {
            component
                .settings_mut()
                .instances
                .retain(|voice_id| should_retain(voice_id));
        });
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn audio_source_spatial_update(
    #[cfg(feature = "dimension-3d")] sources_3d: Query<
        '_,
        (Entity, &'static AudioSource3D, &'static WorldTransform3D),
        Active,
    >,
    #[cfg(feature = "dimension-2d")] sources_2d: Query<
        '_,
        (Entity, &'static AudioSource2D, &'static WorldTransform2D),
        Active,
    >,
    #[cfg(feature = "dimension-3d")] attached_3d: Query<
        '_,
        (Entity, &'static WorldTransform3D),
        Active,
        Without<AudioSource3D>,
    >,
    #[cfg(feature = "dimension-2d")] attached_2d: Query<
        '_,
        (Entity, &'static WorldTransform2D),
        Active,
        Without<AudioSource2D>,
    >,
    velocity_cache: Option<ResMut<'_, AudioSourceVelocityCache>>,
    time: Option<Res<'_, Time>>,
    audio: Option<ResMut<'_, Audio>>,
) {
    let Some(mut audio) = audio else { return };
    let state = AudioState::of_mut(&mut audio);
    let Some(mut velocity_cache) = velocity_cache else {
        return;
    };
    let dt = time.map_or(0.0, |t| t.delta_time());

    #[cfg(feature = "dimension-3d")]
    {
        for (entity, source, transform) in sources_3d.iter() {
            update_source_spatial(
                state,
                &mut velocity_cache,
                entity,
                AudioSourceDomain::Source3D,
                source.settings(),
                (transform.position().to_glam(), transform.rotation().to_glam()),
                dt,
            );
        }
    }

    #[cfg(feature = "dimension-2d")]
    {
        for (entity, source, transform) in sources_2d.iter() {
            update_source_spatial(
                state,
                &mut velocity_cache,
                entity,
                AudioSourceDomain::Source2D,
                source.settings(),
                (
                    glam::Vec3::new(transform.position().x, transform.position().y, 0.0),
                    glam::Quat::from_rotation_z(transform.rotation()),
                ),
                dt,
            );
        }
    }

    if !state.tracked_audio_sources.is_empty() {
        #[cfg(feature = "dimension-3d")]
        {
            for (entity, transform) in attached_3d.iter() {
                let key = AudioSourceKey {
                    entity,
                    domain: AudioSourceDomain::Source3D,
                };
                if state.tracked_audio_sources.contains_key(&key) {
                    update_attached_spatial(
                        state,
                        &mut velocity_cache,
                        entity,
                        AudioSourceDomain::Source3D,
                        (transform.position().to_glam(), transform.rotation().to_glam()),
                    );
                }
            }
        }

        #[cfg(feature = "dimension-2d")]
        {
            for (entity, transform) in attached_2d.iter() {
                let key = AudioSourceKey {
                    entity,
                    domain: AudioSourceDomain::Source2D,
                };
                if state.tracked_audio_sources.contains_key(&key) {
                    update_attached_spatial(
                        state,
                        &mut velocity_cache,
                        entity,
                        AudioSourceDomain::Source2D,
                        (
                            glam::Vec3::new(transform.position().x, transform.position().y, 0.0),
                            glam::Quat::from_rotation_z(transform.rotation()),
                        ),
                    );
                }
            }
        }
    }
}

fn update_attached_spatial(
    state: &mut AudioState,
    velocity_cache: &mut AudioSourceVelocityCache,
    entity: Entity,
    domain: AudioSourceDomain,
    pose: (glam::Vec3, glam::Quat),
) {
    let (position, rotation) = pose;
    let key = AudioSourceKey { entity, domain };
    if state.observe_source_pose(key, position, rotation).is_err() {
        return;
    }
    let pose = state.source_pose_internal(key).unwrap();
    velocity_cache.positions.insert(entity, position);

    let desired = CachedAttachedPose {
        key,
        position,
        rotation: pose.rotation,
    };
    if let Some(tracked) = state.tracked_audio_sources.get(&key) {
        for &voice_id in tracked {
            if velocity_cache.attached_poses_internal().get(&voice_id) == Some(&desired) {
                continue;
            }
            let command = AudioCommand::SetVoicePosition {
                voice_id,
                position: desired.position,
                source_rotation: Some(desired.rotation),
            };
            if state.try_send(command).is_ok() {
                velocity_cache.attached_poses_internal().insert(voice_id, desired);
            }
        }
    }
}

pub(super) fn update_source_spatial(
    state: &mut AudioState,
    velocity_cache: &mut AudioSourceVelocityCache,
    entity: Entity,
    domain: AudioSourceDomain,
    source: &AudioSourceSettings,
    pose: (glam::Vec3, glam::Quat),
    dt: f32,
) {
    let (position, rotation) = pose;
    let key = AudioSourceKey { entity, domain };
    if state.observe_source_pose(key, position, rotation).is_err() {
        return;
    }
    let pose = state.source_pose_internal(key).unwrap();
    let prev = velocity_cache.positions.get(&entity).copied();
    let velocity = velocity_from_delta(prev, position, dt);
    velocity_cache.positions.insert(entity, position);

    let Ok(mut spatial) = source.spatial_params_at_with_velocity(position, velocity, &state.memory()) else {
        return;
    };
    if let Some(cone) = &mut spatial.cone {
        cone.forward = pose.forward(domain).to_script();
    }
    let desired = CachedVoiceUpdate {
        source_rotation: pose.rotation,
        listeners: source.listeners,
        volume: source.volume,
        playback_rate: source.playback_rate,
        pan: source.pan,
        spatial: Some(spatial),
    };
    if let Some(tracked) = state.tracked_audio_sources.get(&key) {
        for &voice_id in tracked {
            send_voice_update(state, velocity_cache, voice_id, &desired);
        }
    }
}

fn send_voice_update(
    state: &AudioState,
    velocity_cache: &mut AudioSourceVelocityCache,
    voice_id: acacia_audio_core::AudioVoiceId,
    desired: &CachedVoiceUpdate,
) {
    if velocity_cache.voice_updates_internal().get(&voice_id) == Some(desired) {
        return;
    }
    let command = AudioCommand::UpdateVoice {
        source_rotation: Some(desired.source_rotation),
        voice_id,
        listeners: desired.listeners,
        volume: desired.volume,
        playback_rate: desired.playback_rate,
        pan: desired.pan,
        spatial: desired.spatial.clone(),
    };
    if state.try_send(command).is_ok() {
        velocity_cache
            .voice_updates_internal()
            .insert(voice_id, desired.clone());
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn audio_source_cleanup(
    #[cfg(feature = "dimension-3d")] alive_sources_3d: Query<'_, Entity, Active, With<AudioSource3D>>,
    #[cfg(feature = "dimension-2d")] alive_sources_2d: Query<'_, Entity, Active, With<AudioSource2D>>,
    #[cfg(feature = "dimension-3d")] alive_transforms_3d: Query<
        '_,
        Entity,
        Active,
        (With<WorldTransform3D>, Without<AudioSource3D>),
    >,
    #[cfg(feature = "dimension-2d")] alive_transforms_2d: Query<
        '_,
        Entity,
        Active,
        (With<WorldTransform2D>, Without<AudioSource2D>),
    >,
    mut scratch: ResMut<'_, AudioCleanupScratch>,
    audio: Option<ResMut<'_, Audio>>,
    velocity_cache: Option<ResMut<'_, AudioSourceVelocityCache>>,
) {
    let scratch = &mut *scratch;
    scratch.alive_entities.clear();
    scratch.alive_sources.clear();
    scratch.dead_entries.clear();
    scratch.alive_voices.clear();

    let Some(mut audio) = audio else { return };
    let state = AudioState::of_mut(&mut audio);

    #[cfg(feature = "dimension-3d")]
    {
        for entity in alive_sources_3d.iter() {
            scratch.alive_entities.insert(entity);
            scratch.alive_sources.insert(AudioSourceKey {
                entity,
                domain: AudioSourceDomain::Source3D,
            });
        }
    }
    #[cfg(feature = "dimension-2d")]
    {
        for entity in alive_sources_2d.iter() {
            scratch.alive_entities.insert(entity);
            scratch.alive_sources.insert(AudioSourceKey {
                entity,
                domain: AudioSourceDomain::Source2D,
            });
        }
    }
    if !state.tracked_audio_sources.is_empty() {
        #[cfg(feature = "dimension-3d")]
        {
            for entity in alive_transforms_3d.iter() {
                let key = AudioSourceKey {
                    entity,
                    domain: AudioSourceDomain::Source3D,
                };
                if state.tracked_audio_sources.contains_key(&key) {
                    scratch.alive_entities.insert(entity);
                    scratch.alive_sources.insert(key);
                }
            }
        }
        #[cfg(feature = "dimension-2d")]
        {
            for entity in alive_transforms_2d.iter() {
                let key = AudioSourceKey {
                    entity,
                    domain: AudioSourceDomain::Source2D,
                };
                if state.tracked_audio_sources.contains_key(&key) {
                    scratch.alive_entities.insert(entity);
                    scratch.alive_sources.insert(key);
                }
            }
        }
    }

    {
        let alive_sources = &scratch.alive_sources;
        let dead_entries = &mut scratch.dead_entries;
        for key in state.tracked_audio_sources.keys() {
            if !alive_sources.contains(key) {
                dead_entries.push(*key);
            }
        }
    }

    state.retain_source_poses_internal(|key| scratch.alive_sources.contains(key));
    for key in scratch.dead_entries.drain(..) {
        state.stop_source_voices(key);
    }

    if let Some(mut velocity_cache) = velocity_cache {
        scratch.alive_voices.extend(
            state
                .voice_pool
                .virtual_voices
                .iter()
                .filter(|voice| voice.state != acacia_audio_voice::voice::source::AudioPlaybackState::Invalid)
                .map(|voice| voice.id),
        );
        velocity_cache
            .positions
            .retain(|entity, _| scratch.alive_entities.contains(entity));
        velocity_cache
            .voice_updates_internal()
            .retain(|voice_id, _| scratch.alive_voices.contains(voice_id));
        velocity_cache.attached_poses_internal().retain(|voice_id, cached| {
            scratch.alive_voices.contains(voice_id)
                && state
                    .tracked_audio_sources
                    .get(&cached.key)
                    .is_some_and(|voices| voices.contains(voice_id))
        });
    }

    scratch.alive_entities.clear();
    scratch.alive_sources.clear();
    scratch.alive_voices.clear();
}
