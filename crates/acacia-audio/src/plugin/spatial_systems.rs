use std::collections::HashSet;

use acacia_app::{App, Time};
use acacia_core::Entity;
#[cfg(feature = "dimension-2d")]
use acacia_ecs::GlobalTransform2D;
#[cfg(feature = "dimension-3d")]
use acacia_ecs::GlobalTransform3D;
use acacia_ecs::{Active, IncludeInactive, Phase, Query, Res, ResMut, With};

use crate::Fade;
use crate::command::AudioCommand;
#[cfg(feature = "dimension-2d")]
use crate::components::{AudioListener2D, AudioSource2D};
#[cfg(feature = "dimension-3d")]
use crate::components::{AudioListener3D, AudioSource3D};
use crate::components::{AudioSourceComponent, AudioSourceSettings};
use crate::spatial::ListenerState;
use crate::state::{
    AudioSourceDomain, AudioSourceKey, AudioSourceVelocityCache, AudioState, CachedVoiceUpdate,
    velocity_from_delta,
};

#[derive(Default)]
pub(super) struct AudioCleanupScratch {
    pub(super) alive_entities: HashSet<Entity>,
    pub(super) alive_sources: HashSet<AudioSourceKey>,
    pub(super) dead_entries: Vec<AudioSourceKey>,
    pub(super) alive_voices: HashSet<crate::VoiceId>,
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
    super::source_start::install(app);
    app.add_system(Phase::LateUpdate, audio_source_spatial_update);
    app.add_system(Phase::LateUpdate, audio_source_cleanup);
}

pub(super) fn remove_source_instances(
    world: &mut acacia_ecs::World,
    stopped: &HashSet<crate::VoiceId>,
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
    mut should_retain: impl FnMut(&crate::VoiceId) -> bool,
) where
    T: AudioSourceComponent,
{
    if world
        .component_registry()
        .get(acacia_core::ComponentTypeId::of::<T>())
        .is_some()
    {
        world.for_each_component_mut::<T>(IncludeInactive, |_, component| {
            component
                .settings_mut()
                .instances
                .retain(|voice_id| should_retain(voice_id));
        });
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

    // A 3D listener wins when both dimensions have one.
    #[cfg(feature = "dimension-3d")]
    let listener = listeners_3d.iter().next().map(|(_listener, transform)| {
        (
            transform.position,
            transform.rotation * glam::Vec3::Z,
            transform.rotation * glam::Vec3::Y,
        )
    });
    #[cfg(not(feature = "dimension-3d"))]
    let listener: Option<(glam::Vec3, glam::Vec3, glam::Vec3)> = None;
    #[cfg(feature = "dimension-2d")]
    let listener = listener.or_else(|| {
        listeners_2d.iter().next().map(|(_listener, transform)| {
            (
                glam::Vec3::new(transform.position.x, transform.position.y, 0.0),
                glam::Vec3::NEG_Z,
                glam::Vec3::Y,
            )
        })
    });

    if let Some((position, forward, up)) = listener {
        send_listener_state(
            &mut listener_state,
            &mut velocity_cache,
            &state,
            position,
            forward,
            up,
            dt,
        );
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

    let _ = state.try_send(AudioCommand::SetListener {
        index: 0,
        listener: Some(crate::AudioListener {
            state: crate::ListenerState {
                position,
                forward,
                up,
                velocity,
            },
            ..Default::default()
        }),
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
                AudioSourceDomain::Source3D,
                source.settings(),
                (transform.position, transform.rotation * glam::Vec3::Z),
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
                AudioSourceDomain::Source2D,
                source.settings(),
                (
                    glam::Vec3::new(transform.position.x, transform.position.y, 0.0),
                    glam::Vec3::new(-transform.rotation.sin(), transform.rotation.cos(), 0.0),
                ),
                dt,
            );
        }
    }
}

pub(super) fn update_source_spatial(
    state: &AudioState,
    velocity_cache: &mut AudioSourceVelocityCache,
    entity: Entity,
    domain: AudioSourceDomain,
    source: &AudioSourceSettings,
    pose: (glam::Vec3, glam::Vec3),
    dt: f32,
) {
    let (position, forward) = pose;
    let prev = velocity_cache.positions.get(&entity).copied();
    let velocity = velocity_from_delta(prev, position, dt);
    velocity_cache.positions.insert(entity, position);

    let mut spatial = source.spatial_params_at_with_velocity(position, velocity);
    if let Some(cone) = &mut spatial.cone {
        cone.forward = forward;
    }
    let desired = CachedVoiceUpdate {
        volume: source.volume,
        playback_rate: source.playback_rate,
        pan: source.pan,
        spatial: Some(spatial),
    };
    for &voice_id in &source.instances {
        send_voice_update(state, velocity_cache, voice_id, &desired);
    }
    let key = AudioSourceKey { entity, domain };
    if let Some(tracked) = state.tracked_audio_sources.get(&key) {
        for &voice_id in tracked {
            if !source.instances.contains(&voice_id) {
                send_voice_update(state, velocity_cache, voice_id, &desired);
            }
        }
    }
}

fn send_voice_update(
    state: &AudioState,
    velocity_cache: &mut AudioSourceVelocityCache,
    voice_id: crate::VoiceId,
    desired: &CachedVoiceUpdate,
) {
    if velocity_cache.voice_updates.get(&voice_id) == Some(desired) {
        return;
    }
    let command = AudioCommand::UpdateVoice {
        voice_id,
        volume: desired.volume,
        playback_rate: desired.playback_rate,
        pan: desired.pan,
        spatial: desired.spatial.clone(),
    };
    if state.try_send(command).is_ok() {
        velocity_cache
            .voice_updates
            .insert(voice_id, desired.clone());
    }
}

pub(super) fn audio_source_cleanup(
    #[cfg(feature = "dimension-3d")] alive_sources_3d: Query<
        '_,
        Entity,
        Active,
        With<AudioSource3D>,
    >,
    #[cfg(feature = "dimension-2d")] alive_sources_2d: Query<
        '_,
        Entity,
        Active,
        With<AudioSource2D>,
    >,
    mut scratch: ResMut<'_, AudioCleanupScratch>,
    state: Option<ResMut<'_, AudioState>>,
    velocity_cache: Option<ResMut<'_, AudioSourceVelocityCache>>,
) {
    let scratch = &mut *scratch;
    scratch.alive_entities.clear();
    scratch.alive_sources.clear();
    scratch.dead_entries.clear();
    scratch.alive_voices.clear();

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
        if let Some(mut voice_ids) = state.tracked_audio_sources.remove(&key) {
            let mut failed = 0;
            for index in 0..voice_ids.len() {
                let voice_id = voice_ids[index];
                if state.stop(voice_id, Fade::NONE).is_ok() {
                    state.voice_pool.free(voice_id);
                } else {
                    voice_ids[failed] = voice_id;
                    failed += 1;
                }
            }
            voice_ids.truncate(failed);
            if !voice_ids.is_empty() {
                state.tracked_audio_sources.insert(key, voice_ids);
            }
        }
    }

    if let Some(mut velocity_cache) = velocity_cache {
        scratch.alive_voices.extend(
            state
                .voice_pool
                .virtual_voices
                .iter()
                .filter(|voice| voice.state != crate::VoiceState::Inactive)
                .map(|voice| voice.id),
        );
        velocity_cache
            .positions
            .retain(|entity, _| scratch.alive_entities.contains(entity));
        velocity_cache
            .voice_updates
            .retain(|voice_id, _| scratch.alive_voices.contains(voice_id));
    }

    scratch.alive_entities.clear();
    scratch.alive_sources.clear();
    scratch.alive_voices.clear();
}
