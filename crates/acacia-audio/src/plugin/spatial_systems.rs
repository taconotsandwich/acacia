use std::collections::HashSet;
use std::sync::Arc;

use acacia_app::{App, Time};
use acacia_core::Entity;
#[cfg(feature = "dimension-2d")]
use acacia_ecs::GlobalTransform2D;
#[cfg(feature = "dimension-3d")]
use acacia_ecs::GlobalTransform3D;
use acacia_ecs::{Active, Added, Phase, Query, Res, ResMut, With};

use crate::command::AudioCommand;
#[cfg(feature = "dimension-2d")]
use crate::components::{AudioListener2D, AudioSource2D};
#[cfg(feature = "dimension-3d")]
use crate::components::{AudioListener3D, AudioSource3D};
use crate::components::{AudioSourceComponent, AudioSourceSettings};
use crate::spatial::ListenerState;
use crate::state::{
    velocity_from_delta, AudioSourceDomain, AudioSourceKey, AudioSourceVelocityCache, AudioState,
};
use crate::voice::source::VoiceSource;

#[derive(Default)]
pub(super) struct AudioCleanupScratch {
    pub(super) alive_entities: HashSet<Entity>,
    pub(super) alive_sources: HashSet<AudioSourceKey>,
    pub(super) dead_entries: Vec<AudioSourceKey>,
}

impl acacia_ecs::Resource for AudioCleanupScratch {}

pub(super) fn ensure_resources(app: &mut App) {
    if app.world.get_resource::<ListenerState>().is_none() {
        app.add_resource(ListenerState::default());
    }

    if app
        .world
        .get_resource::<AudioSourceVelocityCache>()
        .is_none()
    {
        app.add_resource(AudioSourceVelocityCache::default());
    }

    if app.world.get_resource::<AudioCleanupScratch>().is_none() {
        app.add_resource(AudioCleanupScratch::default());
    }
}

pub(super) fn install_systems(app: &mut App) {
    app.add_system(Phase::LateUpdate, audio_listener_sync);
    app.add_system(Phase::LateUpdate, audio_source_spatial_update);
    app.add_system(Phase::LateUpdate, audio_play_on_start);
    app.add_system(Phase::LateUpdate, audio_source_cleanup);
}

pub(super) fn clear_source_instances(world: &mut acacia_ecs::World) {
    #[cfg(feature = "dimension-3d")]
    clear_component_instances::<AudioSource3D>(world);
    #[cfg(feature = "dimension-2d")]
    clear_component_instances::<AudioSource2D>(world);
}

fn clear_component_instances<T>(world: &mut acacia_ecs::World)
where
    T: AudioSourceComponent,
{
    let component_type_id = acacia_core::ComponentTypeId::of::<T>();
    if world.component_registry().get(component_type_id).is_some() {
        for (_, ptr) in world.iter_component_by_id_mut(component_type_id) {
            let component = unsafe { &mut *(ptr as *mut T) };
            component.settings_mut().instances.clear();
        }
    }
}

pub(super) fn audio_listener_sync(
    #[cfg(feature = "dimension-3d")] listeners_3d: Query<
        '_,
        (&'static AudioListener3D, &'static GlobalTransform3D),
        Active,
    >,
    #[cfg(feature = "dimension-2d")] listeners_2d: Query<
        '_,
        (&'static AudioListener2D, &'static GlobalTransform2D),
        Active,
    >,
    listener_state: Option<ResMut<'_, ListenerState>>,
    velocity_cache: Option<ResMut<'_, AudioSourceVelocityCache>>,
    time: Option<Res<'_, Time>>,
    state: Option<Res<'_, AudioState>>,
) {
    let Some(mut listener_state) = listener_state else {
        return;
    };
    let Some(mut velocity_cache) = velocity_cache else {
        return;
    };
    let Some(state) = state else { return };
    let dt = time.map_or(0.0, |t| t.delta_secs());

    #[cfg(feature = "dimension-3d")]
    {
        if let Some((_listener, transform)) = listeners_3d.iter().next() {
            let forward = transform.rotation * glam::Vec3::Z;
            let up = transform.rotation * glam::Vec3::Y;

            send_listener_state(
                &mut listener_state,
                &mut velocity_cache,
                &state,
                transform.position,
                forward,
                up,
                dt,
            );
            return;
        }
    }

    #[cfg(feature = "dimension-2d")]
    {
        if let Some((_listener, transform)) = listeners_2d.iter().next() {
            send_listener_state(
                &mut listener_state,
                &mut velocity_cache,
                &state,
                glam::Vec3::new(transform.position.x, transform.position.y, 0.0),
                glam::Vec3::NEG_Z,
                glam::Vec3::Y,
                dt,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn send_listener_state(
    listener_state: &mut ListenerState,
    velocity_cache: &mut AudioSourceVelocityCache,
    state: &AudioState,
    position: glam::Vec3,
    forward: glam::Vec3,
    up: glam::Vec3,
    dt: f32,
) {
    let velocity = velocity_from_delta(velocity_cache.listener_position, position, dt);
    velocity_cache.listener_position = Some(position);

    listener_state.position = position;
    listener_state.forward = forward;
    listener_state.up = up;
    listener_state.velocity = velocity;

    let _ = state.command_tx.send(AudioCommand::SetListenerState {
        position,
        forward,
        up,
        velocity,
    });
}

pub(super) fn audio_source_spatial_update(
    #[cfg(feature = "dimension-3d")] sources_3d: Query<
        '_,
        (Entity, &'static AudioSource3D, &'static GlobalTransform3D),
        Active,
    >,
    #[cfg(feature = "dimension-2d")] sources_2d: Query<
        '_,
        (Entity, &'static AudioSource2D, &'static GlobalTransform2D),
        Active,
    >,
    velocity_cache: Option<ResMut<'_, AudioSourceVelocityCache>>,
    time: Option<Res<'_, Time>>,
    state: Option<Res<'_, AudioState>>,
) {
    let Some(state) = state else { return };
    let Some(mut velocity_cache) = velocity_cache else {
        return;
    };
    let dt = time.map_or(0.0, |t| t.delta_secs());

    #[cfg(feature = "dimension-3d")]
    {
        for (entity, source, transform) in sources_3d.iter() {
            update_source_spatial(
                &state,
                &mut velocity_cache,
                entity,
                source.settings(),
                transform.position,
                dt,
            );
        }
    }

    #[cfg(feature = "dimension-2d")]
    {
        for (entity, source, transform) in sources_2d.iter() {
            update_source_spatial(
                &state,
                &mut velocity_cache,
                entity,
                source.settings(),
                glam::Vec3::new(transform.position.x, transform.position.y, 0.0),
                dt,
            );
        }
    }
}

pub(super) fn update_source_spatial(
    state: &AudioState,
    velocity_cache: &mut AudioSourceVelocityCache,
    entity: Entity,
    source: &AudioSourceSettings,
    position: glam::Vec3,
    dt: f32,
) {
    let prev = velocity_cache.positions.get(&entity).copied();
    let velocity = velocity_from_delta(prev, position, dt);
    velocity_cache.positions.insert(entity, position);

    for &voice_id in &source.instances {
        let _ = state.command_tx.send(AudioCommand::SetVoiceVolume {
            voice_id,
            volume: source.volume,
            fade_ms: 0,
        });
        let _ = state.command_tx.send(AudioCommand::SetVoicePitch {
            voice_id,
            pitch: source.pitch,
        });
        let _ = state.command_tx.send(AudioCommand::SetVoicePan {
            voice_id,
            pan: source.pan,
        });
        let _ = state.command_tx.send(AudioCommand::SetVoiceSpatial {
            voice_id,
            spatial: source.spatial_params_at_with_velocity(position, velocity),
        });
    }
}

fn audio_play_on_start(
    #[cfg(feature = "dimension-3d")] sources_3d: Query<
        '_,
        (Entity, &'static AudioSource3D),
        (Added<AudioSource3D>, Active),
    >,
    #[cfg(feature = "dimension-2d")] sources_2d: Query<
        '_,
        (Entity, &'static AudioSource2D),
        (Added<AudioSource2D>, Active),
    >,
    state: Option<ResMut<'_, AudioState>>,
) {
    let Some(mut state) = state else { return };

    #[cfg(feature = "dimension-3d")]
    {
        for (entity, source) in sources_3d.iter() {
            play_on_start_source(
                &mut state,
                AudioSourceKey {
                    entity,
                    domain: AudioSourceDomain::Source3D,
                },
                source.settings(),
            );
        }
    }

    #[cfg(feature = "dimension-2d")]
    {
        for (entity, source) in sources_2d.iter() {
            play_on_start_source(
                &mut state,
                AudioSourceKey {
                    entity,
                    domain: AudioSourceDomain::Source2D,
                },
                source.settings(),
            );
        }
    }
}

fn play_on_start_source(state: &mut AudioState, key: AudioSourceKey, source: &AudioSourceSettings) {
    if !source.play_on_start {
        return;
    }
    let Some(ref clip) = source.play_on_start_clip else {
        return;
    };

    let Some(voice_id) = state
        .voice_pool
        .allocate(crate::voice::scoring::VirtualVoice {
            id: crate::VoiceId(0),
            position: glam::Vec3::ZERO,
            velocity: glam::Vec3::ZERO,
            volume: clip.volume,
            pitch: clip.pitch,
            pan: 0.0,
            priority: clip.priority,
            min_distance: clip.spatial.as_ref().map_or(1.0, |s| s.min_distance),
            max_distance: clip.spatial.as_ref().map_or(100.0, |s| s.max_distance),
            attenuation_model: clip.spatial.as_ref().map_or(
                crate::spatial::attenuation::AttenuationModel::InverseSquared,
                |s| s.attenuation_model.clone(),
            ),
            state: crate::voice::source::VoiceState::Playing,
            bus: clip.bus,
            playback_position: 0,
        })
    else {
        return;
    };

    let _ = state.command_tx.send(AudioCommand::PlayVoice {
        voice_id,
        source: VoiceSource::Buffer,
        bus: clip.bus,
        priority: clip.priority,
        clip_data: Arc::clone(&clip.clip_data),
        clip_sample_rate: clip.clip_sample_rate,
        clip_channels: clip.clip_channels,
        start_frame: 0,
        fade_in_samples: 0,
        volume: clip.volume,
        pitch: clip.pitch,
        pan: 0.0,
        looping: clip.looping,
        spatial: clip.spatial.clone(),
    });

    state
        .tracked_audio_sources
        .entry(key)
        .or_default()
        .push(voice_id);
}

pub(super) fn audio_source_cleanup(
    #[cfg(feature = "dimension-3d")] alive_sources_3d: Query<
        '_,
        Entity,
        (With<AudioSource3D>, Active),
    >,
    #[cfg(feature = "dimension-2d")] alive_sources_2d: Query<
        '_,
        Entity,
        (With<AudioSource2D>, Active),
    >,
    mut scratch: ResMut<'_, AudioCleanupScratch>,
    state: Option<ResMut<'_, AudioState>>,
    velocity_cache: Option<ResMut<'_, AudioSourceVelocityCache>>,
) {
    let scratch = &mut *scratch;
    scratch.alive_entities.clear();
    scratch.alive_sources.clear();
    scratch.dead_entries.clear();

    let Some(mut state) = state else { return };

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

    {
        let alive_sources = &scratch.alive_sources;
        let dead_entries = &mut scratch.dead_entries;
        for key in state.tracked_audio_sources.keys() {
            if !alive_sources.contains(key) {
                dead_entries.push(*key);
            }
        }
    }

    for key in scratch.dead_entries.drain(..) {
        if let Some(voice_ids) = state.tracked_audio_sources.remove(&key) {
            for voice_id in voice_ids {
                let _ = state.command_tx.send(AudioCommand::StopVoice {
                    voice_id,
                    fade_ms: 0,
                });
                state.voice_pool.free(voice_id);
            }
        }
    }

    if let Some(mut velocity_cache) = velocity_cache {
        velocity_cache
            .positions
            .retain(|entity, _| scratch.alive_entities.contains(entity));
    }

    scratch.alive_entities.clear();
    scratch.alive_sources.clear();
}
