use super::*;
use crate::components::{AudioSource3D, AudioSourceSettings};
use crate::spatial::ListenerState;
use crate::state::{AudioSourceDomain, AudioSourceKey, AudioSourceVelocityCache};
use crate::{VoiceId, VoicePool};
use acacia_core::{AssetId, Entity};
use acacia_ecs::Phase;
use acacia_loader::AssetLoaderPlugin;
use acacia_node::{
    load_node, save_node, to_toml_string, NodeComponentRegistry, NodeDimension, NodePlugin,
};
use std::collections::HashMap;
use uuid::Uuid;

fn source3d_key(entity: Entity) -> AudioSourceKey {
    AudioSourceKey {
        entity,
        domain: AudioSourceDomain::Source3D,
    }
}

fn setup_app() -> (App, crossbeam_channel::Receiver<AudioCommand>) {
    let mut app = App::new();
    app.world
        .register_component::<AudioSource3D>("AudioSource3D");
    app.world
        .register_component::<acacia_ecs::GlobalTransform3D>("GlobalTransform3D");
    let (tx, rx) = crossbeam_channel::unbounded();
    app.add_resource(AudioState {
        command_tx: tx,
        voice_pool: VoicePool::new(64),
        tracked_audio_sources: HashMap::new(),
    });
    app.add_resource(AudioSourceVelocityCache::default());
    app.add_resource(AudioCleanupScratch::default());
    app.add_system(Phase::LateUpdate, audio_source_cleanup);
    (app, rx)
}

#[test]
fn plugin_without_output_installs_audio_resources() {
    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin);
    app.add_plugin(AudioPlugin::without_output());

    assert!(app.world.get_resource::<AudioState>().is_some());
    assert!(app.world.get_resource::<ListenerState>().is_some());
    assert!(app.world.get_resource::<AudioCleanupScratch>().is_some());
    assert!(app
        .world
        .get_resource::<AudioAssetLoadersRegistered>()
        .is_some());
}

#[test]
fn plugin_without_output_keeps_command_sink_open() {
    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin);
    app.add_plugin(AudioPlugin::without_output());

    let state = app.world.resource::<AudioState>();
    let result = state
        .command_tx
        .send(AudioCommand::SetMasterVolume { volume: 0.0 });

    assert!(result.is_ok());
}

#[test]
fn reinstall_marks_audio_systems_once() {
    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin);
    app.add_plugin(AudioPlugin::without_output());
    app.add_plugin(AudioPlugin::without_output());

    assert!(!app.schedule.insert_marker::<AudioSystemsRegistered>());
}

#[test]
fn reinstall_preserves_existing_audio_state() {
    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin);
    app.add_plugin(AudioPlugin::without_output());

    let entity = app.world.spawn();
    let voice_id = VoiceId(7);
    {
        let state = app.world.resource_mut::<AudioState>();
        state
            .tracked_audio_sources
            .insert(source3d_key(entity), vec![voice_id]);
    }

    app.add_plugin(AudioPlugin::without_output());

    let state = app.world.resource::<AudioState>();
    assert_eq!(
        state.tracked_audio_sources.get(&source3d_key(entity)),
        Some(&vec![voice_id])
    );
}

#[test]
fn plugin_without_node_preserves_registration_for_later_node_plugin() {
    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin);
    app.add_plugin(AudioPlugin::without_output());
    app.add_plugin(NodePlugin);

    let registry = app.world.resource::<NodeComponentRegistry>();
    assert!(registry.get_by_name("AudioSource3D").is_some());
    assert!(registry.get_by_name("AudioListener3D").is_some());
}

#[test]
fn plugin_node_components_save_and_load_with_stable_fields() {
    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin);
    app.add_plugin(NodePlugin);
    app.add_plugin(AudioPlugin::without_output());

    let sound = AssetId::new();
    let entity = app.world.spawn();
    app.world.assign_id(entity);
    app.world.add_component(entity, NodeDimension::D3);
    app.world.add_component(
        entity,
        acacia_ecs::transform3d::LocalTransform3D::identity(),
    );
    app.world.add_component(
        entity,
        AudioSource3D {
            settings: AudioSourceSettings {
                sound_id: Some(sound),
                sound: Some(acacia_loader::Handle::new(sound)),
                instances: vec![VoiceId(7)],
                bus: crate::BusId(2),
                volume: 0.7,
                pitch: 1.25,
                pan: -0.2,
                min_distance: 2.0,
                max_distance: 30.0,
                attenuation_model: crate::AttenuationModel::Logarithmic,
                loop_enabled: true,
                play_on_start: true,
                play_on_start_clip: None,
            },
        },
    );
    app.world
        .add_component(entity, AudioListener3D { volume: 0.8 });

    let registry = app
        .world
        .remove_resource::<NodeComponentRegistry>()
        .unwrap();
    let node_file = save_node(
        &app.world,
        &registry,
        Uuid::new_v4(),
        "AudioNode",
        &[entity],
    )
    .expect("audio components should save");
    let toml = to_toml_string(&node_file).expect("node file should serialize");

    let mut loaded_app = App::new();
    loaded_app.add_plugin(AssetLoaderPlugin);
    loaded_app.add_plugin(NodePlugin);
    loaded_app.add_plugin(AudioPlugin::without_output());
    let loaded_registry = loaded_app
        .world
        .remove_resource::<NodeComponentRegistry>()
        .unwrap();
    let load = load_node(&mut loaded_app.world, &loaded_registry, &toml)
        .expect("audio components should load");
    let loaded = load.root_entities[0];

    let component = loaded_app
        .world
        .get_component::<AudioSource3D>(loaded)
        .expect("audio component should load");
    assert_eq!(component.sound_id, Some(sound));
    assert_eq!(
        component.sound.as_ref().map(|sound| sound.id()),
        Some(sound)
    );
    assert!(component.instances.is_empty());
    assert_eq!(component.bus, crate::BusId(2));
    assert_eq!(component.volume, 0.7);
    assert_eq!(component.pitch, 1.25);
    assert_eq!(component.pan, -0.2);
    assert_eq!(component.min_distance, 2.0);
    assert_eq!(component.max_distance, 30.0);
    assert!(matches!(
        component.attenuation_model,
        crate::AttenuationModel::Logarithmic
    ));
    assert!(component.loop_enabled);
    assert!(component.play_on_start);
    assert!(component.play_on_start_clip.is_none());

    let listener = loaded_app
        .world
        .get_component::<AudioListener3D>(loaded)
        .expect("audio listener should load");
    assert_eq!(listener.volume, 0.8);
}

#[test]
fn cleanup_noop_without_audio_state() {
    let mut app = App::new();
    app.world
        .register_component::<AudioSource3D>("AudioSource3D");
    app.add_resource(AudioCleanupScratch::default());
    app.add_system(Phase::LateUpdate, audio_source_cleanup);
    app.update();
}

#[test]
fn cleanup_noop_with_no_tracked_audio_sources() {
    let (mut app, _rx) = setup_app();
    app.update();
}

#[test]
fn cleanup_reuses_scratch_buffers() {
    let (mut app, _rx) = setup_app();
    let live = app.world.spawn();
    app.world.add_component(live, AudioSource3D::default());
    let dead = app.world.spawn();

    {
        let state = app.world.resource_mut::<AudioState>();
        state
            .tracked_audio_sources
            .insert(source3d_key(live), vec![VoiceId(10)]);
        state
            .tracked_audio_sources
            .insert(source3d_key(dead), vec![VoiceId(11)]);
    }

    {
        let scratch = app.world.resource_mut::<AudioCleanupScratch>();
        scratch.alive_entities.reserve(4);
        scratch.alive_sources.reserve(4);
        scratch.dead_entries.reserve(4);
    }
    let capacities = {
        let scratch = app.world.resource::<AudioCleanupScratch>();
        (
            scratch.alive_entities.capacity(),
            scratch.alive_sources.capacity(),
            scratch.dead_entries.capacity(),
        )
    };

    app.update();

    let scratch = app.world.resource::<AudioCleanupScratch>();
    assert!(scratch.alive_entities.is_empty());
    assert!(scratch.alive_sources.is_empty());
    assert!(scratch.dead_entries.is_empty());
    assert_eq!(scratch.alive_entities.capacity(), capacities.0);
    assert_eq!(scratch.alive_sources.capacity(), capacities.1);
    assert_eq!(scratch.dead_entries.capacity(), capacities.2);
}

#[test]
fn stop_active_audio_voices_stops_and_resets_playback_state() {
    let (mut app, rx) = setup_app();
    let entity = app.world.spawn();
    app.world.add_component(entity, AudioSource3D::default());

    let tracked_voice = VoiceId(10);
    let pooled_voice = VoiceId(11);
    {
        let state = app.world.resource_mut::<AudioState>();
        state
            .tracked_audio_sources
            .insert(source3d_key(entity), vec![tracked_voice]);

        let voice = crate::VirtualVoice {
            id: tracked_voice,
            position: glam::Vec3::ZERO,
            velocity: glam::Vec3::ZERO,
            volume: 1.0,
            pitch: 1.0,
            pan: 0.0,
            priority: 128,
            min_distance: 1.0,
            max_distance: 100.0,
            attenuation_model: crate::AttenuationModel::Linear,
            state: crate::VoiceState::Playing,
            bus: crate::BusId(1),
            playback_position: 0,
        };
        state.voice_pool.virtual_voices.push(voice.clone());
        let mut voice = voice;
        voice.id = pooled_voice;
        state.voice_pool.virtual_voices.push(voice);
    }
    app.world
        .get_component_mut::<AudioSource3D>(entity)
        .unwrap()
        .instances
        .extend([tracked_voice, pooled_voice]);

    let stopped_count = stop_active_audio_voices(&mut app.world);

    assert_eq!(stopped_count, 2);

    let mut stopped_ids = Vec::new();
    while let Ok(cmd) = rx.try_recv() {
        if let AudioCommand::StopVoice { voice_id, fade_ms } = cmd {
            stopped_ids.push(voice_id);
            assert_eq!(fade_ms, 0);
        }
    }
    assert_eq!(stopped_ids.len(), 2);
    assert!(stopped_ids.contains(&tracked_voice));
    assert!(stopped_ids.contains(&pooled_voice));

    let state = app.world.resource::<AudioState>();
    assert!(state.tracked_audio_sources.is_empty());
    assert_eq!(state.voice_pool.virtual_count(), 0);
    assert_eq!(state.voice_pool.physical_count(), 0);

    let component = app.world.get_component::<AudioSource3D>(entity).unwrap();
    assert!(component.instances.is_empty());
}

#[test]
fn cleanup_noop_for_live_entities() {
    let (mut app, rx) = setup_app();
    let entity = app.world.spawn();
    app.world.add_component(entity, AudioSource3D::default());

    let vid = VoiceId(42);
    {
        let state = app.world.resource_mut::<AudioState>();
        state
            .tracked_audio_sources
            .insert(source3d_key(entity), vec![vid]);
    }

    app.update();

    // Entity is alive and has AudioSource3D, so no StopVoice commands.
    assert!(rx.try_recv().is_err());

    let state = app.world.resource::<AudioState>();
    assert!(state
        .tracked_audio_sources
        .contains_key(&source3d_key(entity)));
}

#[test]
fn spatial_update_sends_component_runtime_properties() {
    let (mut app, rx) = setup_app();
    app.add_system(Phase::LateUpdate, audio_source_spatial_update);
    let entity = app.world.spawn();
    app.world.add_component(
        entity,
        AudioSource3D {
            settings: AudioSourceSettings {
                instances: vec![VoiceId(17)],
                volume: 0.45,
                pitch: 1.35,
                pan: -0.25,
                min_distance: 4.0,
                max_distance: 64.0,
                attenuation_model: crate::AttenuationModel::Logarithmic,
                ..Default::default()
            },
        },
    );
    app.world.add_component(
        entity,
        acacia_ecs::GlobalTransform3D {
            position: glam::Vec3::new(5.0, 6.0, 7.0),
            ..Default::default()
        },
    );

    app.update();

    let mut saw_volume = false;
    let mut saw_pitch = false;
    let mut saw_pan = false;
    let mut saw_spatial = false;
    while let Ok(cmd) = rx.try_recv() {
        match cmd {
            AudioCommand::SetVoiceVolume {
                voice_id,
                volume,
                fade_ms,
            } => {
                assert_eq!(voice_id, VoiceId(17));
                assert_eq!(volume, 0.45);
                assert_eq!(fade_ms, 0);
                saw_volume = true;
            }
            AudioCommand::SetVoicePitch { voice_id, pitch } => {
                assert_eq!(voice_id, VoiceId(17));
                assert_eq!(pitch, 1.35);
                saw_pitch = true;
            }
            AudioCommand::SetVoicePan { voice_id, pan } => {
                assert_eq!(voice_id, VoiceId(17));
                assert_eq!(pan, -0.25);
                saw_pan = true;
            }
            AudioCommand::SetVoiceSpatial { voice_id, spatial } => {
                assert_eq!(voice_id, VoiceId(17));
                assert_eq!(spatial.position, glam::Vec3::new(5.0, 6.0, 7.0));
                assert_eq!(spatial.min_distance, 4.0);
                assert_eq!(spatial.max_distance, 64.0);
                assert!(matches!(
                    spatial.attenuation_model,
                    crate::AttenuationModel::Logarithmic
                ));
                saw_spatial = true;
            }
            AudioCommand::StopVoice { .. } => {}
            other => panic!("unexpected audio command: {other:?}"),
        }
    }

    assert!(saw_volume);
    assert!(saw_pitch);
    assert!(saw_pan);
    assert!(saw_spatial);
}

#[test]
fn component_cleanup_frees_voices() {
    let (mut app, rx) = setup_app();
    let entity = app.world.spawn();

    let v1 = VoiceId(10);
    let v2 = VoiceId(11);
    {
        let state = app.world.resource_mut::<AudioState>();
        state
            .tracked_audio_sources
            .insert(source3d_key(entity), vec![v1, v2]);

        let voice = crate::VirtualVoice {
            id: VoiceId(0),
            position: glam::Vec3::ZERO,
            velocity: glam::Vec3::ZERO,
            volume: 1.0,
            pitch: 1.0,
            pan: 0.0,
            priority: 128,
            min_distance: 1.0,
            max_distance: 100.0,
            attenuation_model: crate::AttenuationModel::Linear,
            state: crate::VoiceState::Playing,
            bus: crate::BusId(1),
            playback_position: 0,
        };
        let mut v = voice.clone();
        v.id = v1;
        state.voice_pool.virtual_voices.push(v);
        let mut v = voice;
        v.id = v2;
        state.voice_pool.virtual_voices.push(v);
    }

    // Despawn the entity to make it dead.
    app.world.despawn(entity);

    app.update();

    // Should have sent 2 StopVoice commands.
    let mut stop_count = 0;
    let mut stopped_ids = Vec::new();
    while let Ok(cmd) = rx.try_recv() {
        if let AudioCommand::StopVoice { voice_id, fade_ms } = cmd {
            stop_count += 1;
            stopped_ids.push(voice_id);
            assert_eq!(fade_ms, 0);
        }
    }
    assert_eq!(stop_count, 2);
    assert!(stopped_ids.contains(&v1));
    assert!(stopped_ids.contains(&v2));

    let state = app.world.resource::<AudioState>();
    assert!(!state
        .tracked_audio_sources
        .contains_key(&source3d_key(entity)));
    assert_eq!(state.voice_pool.virtual_voices.len(), 0);
}

fn drain_spatial_velocity(rx: &crossbeam_channel::Receiver<AudioCommand>) -> Option<glam::Vec3> {
    let mut velocity = None;
    while let Ok(cmd) = rx.try_recv() {
        if let AudioCommand::SetVoiceSpatial { spatial, .. } = cmd {
            velocity = Some(spatial.velocity);
        }
    }
    velocity
}

#[test]
fn source_velocity_zero_on_first_frame_then_nonzero_when_moving() {
    let (tx, rx) = crossbeam_channel::unbounded();
    let state = AudioState {
        command_tx: tx,
        voice_pool: VoicePool::new(64),
        tracked_audio_sources: HashMap::new(),
    };
    let mut cache = AudioSourceVelocityCache::default();
    let entity = Entity::new(1, 0);
    let settings = AudioSourceSettings {
        instances: vec![VoiceId(1)],
        ..Default::default()
    };

    // First observation -> velocity zero.
    update_source_spatial(&state, &mut cache, entity, &settings, glam::Vec3::ZERO, 0.1);
    assert_eq!(drain_spatial_velocity(&rx), Some(glam::Vec3::ZERO));

    // Moved 1 unit on x over 0.1s -> velocity (10, 0, 0).
    update_source_spatial(
        &state,
        &mut cache,
        entity,
        &settings,
        glam::Vec3::new(1.0, 0.0, 0.0),
        0.1,
    );
    assert_eq!(
        drain_spatial_velocity(&rx),
        Some(glam::Vec3::new(10.0, 0.0, 0.0))
    );
}

#[test]
fn source_velocity_zero_on_teleport() {
    let (tx, rx) = crossbeam_channel::unbounded();
    let state = AudioState {
        command_tx: tx,
        voice_pool: VoicePool::new(64),
        tracked_audio_sources: HashMap::new(),
    };
    let mut cache = AudioSourceVelocityCache::default();
    let entity = Entity::new(2, 0);
    let settings = AudioSourceSettings {
        instances: vec![VoiceId(1)],
        ..Default::default()
    };

    update_source_spatial(&state, &mut cache, entity, &settings, glam::Vec3::ZERO, 0.1);
    let _ = drain_spatial_velocity(&rx);

    // Jump 200 units in one frame -> treated as teleport -> velocity zero.
    update_source_spatial(
        &state,
        &mut cache,
        entity,
        &settings,
        glam::Vec3::new(200.0, 0.0, 0.0),
        0.1,
    );
    assert_eq!(drain_spatial_velocity(&rx), Some(glam::Vec3::ZERO));
}

#[test]
fn listener_velocity_from_successive_syncs() {
    let (tx, rx) = crossbeam_channel::unbounded();
    let state = AudioState {
        command_tx: tx,
        voice_pool: VoicePool::new(64),
        tracked_audio_sources: HashMap::new(),
    };
    let mut listener_state = ListenerState::default();
    let mut cache = AudioSourceVelocityCache::default();

    // First sync establishes the previous position -> velocity zero.
    send_listener_state(
        &mut listener_state,
        &mut cache,
        &state,
        glam::Vec3::ZERO,
        glam::Vec3::NEG_Z,
        glam::Vec3::Y,
        0.5,
    );
    assert_eq!(listener_state.velocity, glam::Vec3::ZERO);

    // Second sync after moving 2 units over 0.5s -> velocity (4, 0, 0).
    send_listener_state(
        &mut listener_state,
        &mut cache,
        &state,
        glam::Vec3::new(2.0, 0.0, 0.0),
        glam::Vec3::NEG_Z,
        glam::Vec3::Y,
        0.5,
    );
    assert_eq!(listener_state.velocity, glam::Vec3::new(4.0, 0.0, 0.0));

    let mut last_velocity = None;
    while let Ok(cmd) = rx.try_recv() {
        if let AudioCommand::SetListenerState { velocity, .. } = cmd {
            last_velocity = Some(velocity);
        }
    }
    assert_eq!(last_velocity, Some(glam::Vec3::new(4.0, 0.0, 0.0)));
}

#[test]
fn cleanup_prunes_velocity_cache_for_dead_entities() {
    let (mut app, _rx) = setup_app();
    let alive = app.world.spawn();
    app.world.add_component(alive, AudioSource3D::default());
    let dead = app.world.spawn();
    app.world.add_component(dead, AudioSource3D::default());

    {
        let cache = app.world.resource_mut::<AudioSourceVelocityCache>();
        cache.positions.insert(alive, glam::Vec3::ZERO);
        cache.positions.insert(dead, glam::Vec3::ZERO);
    }

    app.world.despawn(dead);
    app.update();

    let cache = app.world.resource::<AudioSourceVelocityCache>();
    assert!(cache.positions.contains_key(&alive));
    assert!(!cache.positions.contains_key(&dead));
}
