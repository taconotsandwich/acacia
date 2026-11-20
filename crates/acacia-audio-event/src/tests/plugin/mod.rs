use super::*;
use crate::state::{AudioSourceDomain, AudioSourceKey, AudioSourceVelocityCache};
use acacia_audio_core::VoiceId;
use acacia_audio_device::{AudioSource3D, AudioSourceSettings};
use acacia_audio_mixer::voice::pool::VoicePoolInternal;
use acacia_core::{AssetId, Entity};
use acacia_ecs::Phase;
use acacia_loader::AssetLoaderPlugin;
use acacia_node::{
    NodeComponentRegistry, NodeDimension, NodePlugin, load_node, save_node, to_toml_string,
};
use uuid::Uuid;

mod ambisonics;
mod lifecycle;
mod spatial;

fn linear_attenuation() -> crate::PreparedAttenuation {
    let memory = acacia_audio_core::AudioMemory::default();
    crate::PreparedAttenuation::copy(&crate::AttenuationModel::Linear, &memory).unwrap()
}

fn source3d_key(entity: Entity) -> AudioSourceKey {
    AudioSourceKey {
        entity,
        domain: AudioSourceDomain::Source3D,
    }
}

fn test_audio_state() -> (AudioState, crossbeam_channel::Receiver<AudioCommand>) {
    let config = AudioConfig::default();
    let (command_tx, command_rx) = crossbeam_channel::bounded(config.command_queue_capacity);
    (AudioState::new(command_tx, &config), command_rx)
}

fn setup_app() -> (App, crossbeam_channel::Receiver<AudioCommand>) {
    let mut app = App::new();
    app.world
        .register_component::<AudioSource3D>("AudioSource3D");
    app.world
        .register_component::<acacia_ecs::GlobalTransform3D>("GlobalTransform3D");
    let (state, rx) = test_audio_state();
    app.add_resource(state);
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
    assert!(
        app.world
            .get_resource::<listener_sync::ListenerSync>()
            .is_some()
    );
    assert!(app.world.get_resource::<AudioCleanupScratch>().is_some());
    assert!(
        app.world
            .get_resource::<AudioAssetLoadersRegistered>()
            .is_some()
    );
}

#[test]
fn plugin_without_output_keeps_command_sink_open() {
    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin);
    app.add_plugin(AudioPlugin::without_output());

    let state = app.world.resource::<AudioState>();
    let result = state.try_send(AudioCommand::SetMasterVolume { volume: 0.0 });

    assert!(result.is_ok());
}

#[test]
fn plugin_without_output_drains_its_bounded_command_queue() {
    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin);
    app.add_resource(AudioConfig {
        command_queue_capacity: 1,
        ..AudioConfig::default()
    });
    app.add_plugin(AudioPlugin::without_output());

    app.world
        .resource::<AudioState>()
        .try_send(AudioCommand::SetMasterVolume { volume: 0.25 })
        .expect("first command fits");
    assert!(
        app.world
            .resource::<AudioState>()
            .try_send(AudioCommand::SetMasterVolume { volume: 0.5 })
            .is_err()
    );

    app.update();

    app.world
        .resource::<AudioState>()
        .try_send(AudioCommand::PlayVoice {
            voice_id: VoiceId(1),
            source: crate::VoiceSource::Buffer,
            clip_data: vec![1.0; 16].into(),
            clip_sample_rate: 48_000,
            clip_channels: 2,
            start: crate::VoiceStart::default(),
        })
        .unwrap();
    let output = app.world.resource::<AudioState>().render(4).unwrap();
    assert!(output.iter().any(|sample| sample.abs() > 0.0));
    assert!(
        app.world
            .resource::<AudioState>()
            .try_send(AudioCommand::SetMasterVolume { volume: 0.5 })
            .is_ok()
    );
    let louder = app.world.resource::<AudioState>().render(4).unwrap();
    for (before, after) in output.iter().zip(louder) {
        assert!((after - 2.0 * before).abs() < 1e-7);
    }
}

#[test]
fn plugin_without_output_shares_mixer_diagnostics_with_audio_state() {
    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin);
    app.add_resource(AudioConfig {
        physical_voices: 1,
        virtual_voices: 1,
        ..AudioConfig::default()
    });
    app.add_plugin(AudioPlugin::without_output());

    for voice_id in [VoiceId(1), VoiceId(2)] {
        app.world
            .resource::<AudioState>()
            .try_send(AudioCommand::PlayVoice {
                voice_id,
                source: crate::VoiceSource::Buffer,
                clip_data: Arc::from([0.25]),
                clip_sample_rate: 48_000,
                clip_channels: 1,
                start: crate::VoiceStart::default(),
            })
            .expect("both commands fit before the no-output drain");
    }

    app.update();

    assert_eq!(
        app.world
            .resource::<AudioState>()
            .diagnostics()
            .voices_rejected,
        1
    );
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
        acacia_audio_device::state::track_source(state, source3d_key(entity), vec![voice_id]);
    }

    app.add_plugin(AudioPlugin::without_output());

    let state = app.world.resource::<AudioState>();
    assert_eq!(
        state.tracked_audio_sources.get(&source3d_key(entity)),
        Some(&[voice_id][..])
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
                listeners: Default::default(),
                sound_id: Some(sound),
                sound: Some(acacia_loader::Handle::new(sound)),
                instances: vec![VoiceId(7)],
                bus: acacia_audio_core::BusId(2),
                volume: 0.7,
                playback_rate: 1.25,
                time_stretch: Default::default(),
                pan: -0.2,
                min_distance: 2.0,
                max_distance: 30.0,
                attenuation_model: crate::AttenuationModel::Logarithmic,
                cone: Some(crate::DirectionalCone {
                    inner_angle: 60.0,
                    outer_angle: 120.0,
                    outer_gain: 0.2,
                    ..Default::default()
                }),
                occlusion: crate::OcclusionParams {
                    occlusion: 0.5,
                    obstruction: 0.25,
                },
                loop_enabled: true,
                play_on_start: true,
            },
        },
    );
    app.world.add_component(
        entity,
        AudioListener3D {
            volume: 0.8,
            ..Default::default()
        },
    );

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
    assert_eq!(component.bus, acacia_audio_core::BusId(2));
    assert_eq!(component.volume, 0.7);
    assert_eq!(component.playback_rate, 1.25);
    assert_eq!(component.pan, -0.2);
    assert_eq!(component.cone.unwrap().inner_angle, 60.0);
    assert_eq!(component.cone.unwrap().outer_gain, 0.2);
    assert_eq!(
        component.occlusion,
        crate::OcclusionParams {
            occlusion: 0.5,
            obstruction: 0.25
        }
    );
    assert_eq!(component.min_distance, 2.0);
    assert_eq!(component.max_distance, 30.0);
    assert!(matches!(
        component.attenuation_model,
        crate::AttenuationModel::Logarithmic
    ));
    assert!(component.loop_enabled);
    assert!(component.play_on_start);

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
        acacia_audio_device::state::track_source(state, source3d_key(live), vec![VoiceId(10)]);
        acacia_audio_device::state::track_source(state, source3d_key(dead), vec![VoiceId(11)]);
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
        acacia_audio_device::state::track_source(state, source3d_key(entity), vec![tracked_voice]);

        let voice = crate::VirtualVoice {
            id: tracked_voice,
            position: glam::Vec3::ZERO,
            velocity: glam::Vec3::ZERO,
            volume: 1.0,
            playback_rate: 1.0,
            pan: 0.0,
            priority: 128,
            protected: false,
            min_distance: 1.0,
            max_distance: 100.0,
            attenuation_model: linear_attenuation(),
            state: crate::VoiceState::Playing,
            bus: acacia_audio_core::BusId(1),
            playback_position: 0,
        };
        state.voice_pool.prepare_restore(2).unwrap();
        state.voice_pool.virtual_voices.push_reserved(voice.clone());
        let mut voice = voice;
        voice.id = pooled_voice;
        state.voice_pool.virtual_voices.push_reserved(voice);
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
        if let AudioCommand::StopVoice { voice_id, fade } = cmd {
            stopped_ids.push(voice_id);
            assert_eq!(fade, Fade::NONE);
        }
    }
    assert_eq!(stopped_ids.len(), 2);
    assert!(stopped_ids.contains(&tracked_voice));
    assert!(stopped_ids.contains(&pooled_voice));

    let state = app.world.resource::<AudioState>();
    assert!(state.tracked_audio_sources.is_empty());
    assert_eq!(state.voice_pool.virtual_count(), 0);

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
        acacia_audio_device::state::track_source(state, source3d_key(entity), vec![vid]);
    }

    app.update();

    // Entity is alive and has AudioSource3D, so no StopVoice commands.
    assert!(rx.try_recv().is_err());

    let state = app.world.resource::<AudioState>();
    assert!(
        state
            .tracked_audio_sources
            .contains_key(&source3d_key(entity))
    );
}

#[test]
fn spatial_update_sends_component_runtime_properties() {
    let mut app = App::new();
    app.world
        .register_component::<AudioSource3D>("AudioSource3D");
    app.world
        .register_component::<acacia_ecs::GlobalTransform3D>("GlobalTransform3D");
    let (state, rx) = test_audio_state();
    app.add_resource(state);
    app.add_resource(AudioSourceVelocityCache::default());
    app.add_system(Phase::LateUpdate, audio_source_spatial_update);
    let entity = app.world.spawn();
    acacia_audio_device::state::track_source(
        app.world.resource_mut::<AudioState>(),
        source3d_key(entity),
        vec![VoiceId(17)],
    );
    app.world.add_component(
        entity,
        AudioSource3D {
            settings: AudioSourceSettings {
                instances: vec![VoiceId(17)],
                volume: 0.45,
                playback_rate: 1.35,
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

    let command = rx.try_recv().expect("first update is dirty");
    let AudioCommand::UpdateVoice {
        voice_id,
        volume,
        playback_rate,
        pan,
        spatial: Some(spatial),
        ..
    } = command
    else {
        panic!("expected one coalesced UpdateVoice command");
    };
    assert_eq!(voice_id, VoiceId(17));
    assert_eq!(volume, 0.45);
    assert_eq!(playback_rate, 1.35);
    assert_eq!(pan, -0.25);
    assert_eq!(spatial.position, glam::Vec3::new(5.0, 6.0, 7.0));
    assert_eq!(spatial.min_distance, 4.0);
    assert_eq!(spatial.max_distance, 64.0);
    assert!(matches!(
        *spatial.attenuation_model,
        crate::AttenuationModel::Logarithmic
    ));
    assert!(rx.try_recv().is_err(), "first update must emit one command");

    app.update();
    assert!(
        rx.try_recv().is_err(),
        "an unchanged source must not emit an update"
    );

    app.world
        .get_component_mut::<acacia_ecs::GlobalTransform3D>(entity)
        .expect("source transform")
        .position = glam::Vec3::new(6.0, 6.0, 7.0);
    app.update();

    let command = rx.try_recv().expect("changed transform is dirty");
    let AudioCommand::UpdateVoice {
        voice_id,
        spatial: Some(spatial),
        ..
    } = command
    else {
        panic!("expected one coalesced UpdateVoice command");
    };
    assert_eq!(voice_id, VoiceId(17));
    assert_eq!(spatial.position, glam::Vec3::new(6.0, 6.0, 7.0));
    assert!(
        rx.try_recv().is_err(),
        "changed source must emit one command"
    );
}

#[test]
fn component_cleanup_frees_voices() {
    let (mut app, rx) = setup_app();
    let entity = app.world.spawn();

    let v1 = VoiceId(10);
    let v2 = VoiceId(11);
    {
        let state = app.world.resource_mut::<AudioState>();
        acacia_audio_device::state::track_source(state, source3d_key(entity), vec![v1, v2]);

        let voice = crate::VirtualVoice {
            id: VoiceId(0),
            position: glam::Vec3::ZERO,
            velocity: glam::Vec3::ZERO,
            volume: 1.0,
            playback_rate: 1.0,
            pan: 0.0,
            priority: 128,
            protected: false,
            min_distance: 1.0,
            max_distance: 100.0,
            attenuation_model: linear_attenuation(),
            state: crate::VoiceState::Playing,
            bus: acacia_audio_core::BusId(1),
            playback_position: 0,
        };
        state.voice_pool.prepare_restore(2).unwrap();
        let mut v = voice.clone();
        v.id = v1;
        state.voice_pool.virtual_voices.push_reserved(v);
        let mut v = voice;
        v.id = v2;
        state.voice_pool.virtual_voices.push_reserved(v);
    }

    // Despawn the entity to make it dead.
    app.world.despawn(entity);

    app.update();

    // Should have sent 2 StopVoice commands.
    let mut stop_count = 0;
    let mut stopped_ids = Vec::new();
    while let Ok(cmd) = rx.try_recv() {
        if let AudioCommand::StopVoice { voice_id, fade } = cmd {
            stop_count += 1;
            stopped_ids.push(voice_id);
            assert_eq!(fade, Fade::NONE);
        }
    }
    assert_eq!(stop_count, 2);
    assert!(stopped_ids.contains(&v1));
    assert!(stopped_ids.contains(&v2));

    let state = app.world.resource::<AudioState>();
    assert!(
        !state
            .tracked_audio_sources
            .contains_key(&source3d_key(entity))
    );
    assert_eq!(state.voice_pool.virtual_voices.len(), 0);
}

use crate::*;
