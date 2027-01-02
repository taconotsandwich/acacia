use super::*;
use acacia_audio_clock::AudioFade;
use acacia_audio_core::AudioVoiceId;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_device::{Audio, AudioState};
use acacia_audio_device::{AudioSourceDomain, AudioSourceKey, state::AudioSourceVelocityCache};
use acacia_audio_mixer::components::AudioSourceComponent as _;
use acacia_audio_mixer::components::{AudioSource3D, AudioSourceSettings};
use acacia_audio_mixer::{command::AudioCommand, config::AudioMixerSettings};
use acacia_audio_spatial::AudioListener3D;
use acacia_audio_voice::voice::pool::VoicePoolInternal;
use acacia_core::{AssetId, Entity};
use acacia_ecs::Phase;
use acacia_loader::AssetLoaderPlugin;
use acacia_node::{NodeComponentRegistry, NodeDimension, NodePlugin, load_node, save_node, to_toml_string};
use uuid::Uuid;

mod ambisonics;
mod clone;
mod lifecycle;
mod spatial;

fn linear_attenuation() -> acacia_audio_spatial::spatial::PreparedAttenuation {
    let memory = acacia_audio_core::AudioMemory::default();
    acacia_audio_spatial::spatial::PreparedAttenuation::copy(
        &acacia_audio_spatial::spatial::attenuation::AudioAttenuationMode::Linear,
        &memory,
    )
    .unwrap()
}

fn source3d_key(entity: Entity) -> AudioSourceKey {
    AudioSourceKey {
        entity,
        domain: AudioSourceDomain::Source3D,
    }
}

fn test_audio_state() -> (AudioState, crossbeam_channel::Receiver<AudioCommand>) {
    let config = AudioMixerSettings::default();
    let (command_tx, command_rx) = crossbeam_channel::bounded(config.command_queue_capacity);
    (AudioState::new(command_tx, &config), command_rx)
}

fn setup_app() -> (App, crossbeam_channel::Receiver<AudioCommand>) {
    let mut app = App::new();
    app.world.register_component::<AudioSource3D>("AudioSource3D");
    app.world
        .register_component::<acacia_ecs::WorldTransform3D>("WorldTransform3D");
    let (state, rx) = test_audio_state();
    app.add_resource(state.into_audio());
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

    assert!(app.world.get_resource::<Audio>().is_some());
    assert!(app.world.get_resource::<listener_sync::ListenerSync>().is_some());
    assert!(app.world.get_resource::<AudioCleanupScratch>().is_some());
    assert!(app.world.get_resource::<AudioAssetLoadersRegistered>().is_some());
}

#[test]
fn plugin_without_output_keeps_command_sink_open() {
    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin);
    app.add_plugin(AudioPlugin::without_output());

    let state_audio = app.world.resource::<Audio>();
    let state = AudioState::of(&state_audio);
    let result = state.try_send(AudioCommand::SetMasterVolume { volume: 0.0 });

    assert!(result.is_ok());
}

#[test]
fn plugin_without_output_drains_its_bounded_command_queue() {
    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin);
    app.add_resource(AudioMixerSettings {
        command_queue_capacity: 1,
        ..AudioMixerSettings::default()
    });
    app.add_plugin(AudioPlugin::without_output());

    AudioState::of(&app.world.resource::<Audio>())
        .try_send(AudioCommand::SetMasterVolume { volume: 0.25 })
        .expect("first command fits");
    assert!(
        AudioState::of(&app.world.resource::<Audio>())
            .try_send(AudioCommand::SetMasterVolume { volume: 0.5 })
            .is_err()
    );

    app.update();

    AudioState::of(&app.world.resource::<Audio>())
        .try_send(AudioCommand::PlayVoice {
            voice_id: AudioVoiceId::from_raw(1),
            source: acacia_audio_voice::voice::source::VoiceSource::Buffer,
            clip_data: vec![1.0; 16].into(),
            clip_sample_rate: 48_000,
            clip_channels: 2,
            start: acacia_audio_mixer::command::VoiceStart::default(),
        })
        .unwrap();
    let output = AudioState::of(&app.world.resource::<Audio>()).render(4).unwrap();
    assert!(output.iter().any(|sample| sample.abs() > 0.0));
    assert!(
        AudioState::of(&app.world.resource::<Audio>())
            .try_send(AudioCommand::SetMasterVolume { volume: 0.5 })
            .is_ok()
    );
    let louder = AudioState::of(&app.world.resource::<Audio>()).render(4).unwrap();
    for (before, after) in output.iter().zip(louder) {
        assert!((after - 2.0 * before).abs() < 1e-7);
    }
}

#[test]
fn plugin_without_output_shares_mixer_diagnostics_with_audio_state() {
    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin);
    app.add_resource(AudioMixerSettings {
        physical_voices: 1,
        virtual_voices: 1,
        ..AudioMixerSettings::default()
    });
    app.add_plugin(AudioPlugin::without_output());

    for voice_id in [AudioVoiceId::from_raw(1), AudioVoiceId::from_raw(2)] {
        AudioState::of(&app.world.resource::<Audio>())
            .try_send(AudioCommand::PlayVoice {
                voice_id,
                source: acacia_audio_voice::voice::source::VoiceSource::Buffer,
                clip_data: Arc::from([0.25]),
                clip_sample_rate: 48_000,
                clip_channels: 1,
                start: acacia_audio_mixer::command::VoiceStart::default(),
            })
            .expect("both commands fit before the no-output drain");
    }

    app.update();

    assert_eq!(
        AudioState::of(&app.world.resource::<Audio>())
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
    let voice_id = AudioVoiceId::from_raw(7);
    {
        let mut audio = app.world.resource_mut::<Audio>();
        let state = AudioState::of_mut(&mut audio);
        acacia_audio_device::state::track_source(state, source3d_key(entity), vec![voice_id]);
    }

    app.add_plugin(AudioPlugin::without_output());

    let state_audio = app.world.resource::<Audio>();
    let state = AudioState::of(&state_audio);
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
    app.world
        .add_component(entity, acacia_ecs::transform3d::Transform3D::identity());
    app.world.add_component(
        entity,
        AudioSource3D::from(AudioSourceSettings {
            listeners: Default::default(),
            sound_id: Some(sound),
            sound: Some(acacia_loader::Handle::new(sound)),
            instances: vec![AudioVoiceId::from_raw(7)],
            bus: acacia_audio_core::AudioBusId::from_raw(2),
            volume: 0.7,
            playback_rate: 1.25,
            time_stretch: Default::default(),
            pan: -0.2,
            min_distance: 2.0,
            max_distance: 30.0,
            attenuation_model: acacia_audio_spatial::spatial::attenuation::AudioAttenuationMode::Logarithmic,
            cone: Some(acacia_audio_spatial::spatial::cone::AudioCone {
                inner_angle: 60.0_f32.to_radians(),
                outer_angle: 120.0_f32.to_radians(),
                outer_gain: 0.2,
                ..Default::default()
            }),
            occlusion: acacia_audio_spatial::spatial::occlusion::AudioOcclusion {
                occlusion: 0.5,
                obstruction: 0.25,
            },
            looping: true,
            play_on_start: true,
        }),
    );
    app.world
        .add_component(entity, AudioListener3D::default().with_volume(0.8).unwrap());

    let registry = app.world.remove_resource::<NodeComponentRegistry>().unwrap();
    let node_file =
        save_node(&app.world, &registry, Uuid::new_v4(), "AudioNode", &[entity]).expect("audio components should save");
    let toml = to_toml_string(&node_file).expect("node file should serialize");

    let mut loaded_app = App::new();
    loaded_app.add_plugin(AssetLoaderPlugin);
    loaded_app.add_plugin(NodePlugin);
    loaded_app.add_plugin(AudioPlugin::without_output());
    let loaded_registry = loaded_app.world.remove_resource::<NodeComponentRegistry>().unwrap();
    let load = load_node(&mut loaded_app.world, &loaded_registry, &toml).expect("audio components should load");
    let loaded = load.root_entities[0];

    let component = loaded_app
        .world
        .get_component::<AudioSource3D>(loaded)
        .expect("audio component should load");
    assert_eq!(component.settings().sound_id, Some(sound));
    assert_eq!(component.settings().sound.as_ref().map(|sound| sound.id()), Some(sound));
    assert!(component.settings().instances.is_empty());
    assert_eq!(component.settings().bus, acacia_audio_core::AudioBusId::from_raw(2));
    assert_eq!(component.settings().volume, 0.7);
    assert_eq!(component.settings().playback_rate, 1.25);
    assert_eq!(component.settings().pan, -0.2);
    assert_eq!(component.settings().cone.unwrap().inner_angle, 60.0_f32.to_radians());
    assert_eq!(component.settings().cone.unwrap().outer_gain, 0.2);
    assert_eq!(
        component.settings().occlusion,
        acacia_audio_spatial::spatial::occlusion::AudioOcclusion {
            occlusion: 0.5,
            obstruction: 0.25
        }
    );
    assert_eq!(component.settings().min_distance, 2.0);
    assert_eq!(component.settings().max_distance, 30.0);
    assert!(matches!(
        component.settings().attenuation_model,
        acacia_audio_spatial::spatial::attenuation::AudioAttenuationMode::Logarithmic
    ));
    assert!(component.settings().looping);
    assert!(component.settings().play_on_start);

    let listener = loaded_app
        .world
        .get_component::<AudioListener3D>(loaded)
        .expect("audio listener should load");
    assert_eq!(listener.volume(), 0.8);
}

#[test]
fn cleanup_noop_without_audio_state() {
    let mut app = App::new();
    app.world.register_component::<AudioSource3D>("AudioSource3D");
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
        let mut audio = app.world.resource_mut::<Audio>();
        let state = AudioState::of_mut(&mut audio);
        acacia_audio_device::state::track_source(state, source3d_key(live), vec![AudioVoiceId::from_raw(10)]);
        acacia_audio_device::state::track_source(state, source3d_key(dead), vec![AudioVoiceId::from_raw(11)]);
    }

    {
        let mut scratch = app.world.resource_mut::<AudioCleanupScratch>();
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

    let tracked_voice = AudioVoiceId::from_raw(10);
    let pooled_voice = AudioVoiceId::from_raw(11);
    {
        let mut audio = app.world.resource_mut::<Audio>();
        let state = AudioState::of_mut(&mut audio);
        acacia_audio_device::state::track_source(state, source3d_key(entity), vec![tracked_voice]);

        let voice = acacia_audio_voice::voice::scoring::VirtualVoice {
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
            state: acacia_audio_voice::voice::source::AudioPlaybackState::Playing,
            bus: acacia_audio_core::AudioBusId::from_raw(1),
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
        .settings_mut()
        .instances
        .extend([tracked_voice, pooled_voice]);

    let stopped_count = stop_active_audio_voices(&mut app.world);

    assert_eq!(stopped_count, 2);

    let mut stopped_ids = Vec::new();
    while let Ok(cmd) = rx.try_recv() {
        if let AudioCommand::StopVoice { voice_id, fade } = cmd {
            stopped_ids.push(voice_id);
            assert_eq!(fade, AudioFade::IMMEDIATE);
        }
    }
    assert_eq!(stopped_ids.len(), 2);
    assert!(stopped_ids.contains(&tracked_voice));
    assert!(stopped_ids.contains(&pooled_voice));

    let state_audio = app.world.resource::<Audio>();
    let state = AudioState::of(&state_audio);
    assert!(state.tracked_audio_sources.is_empty());
    assert_eq!(state.voice_pool.virtual_count(), 0);

    let component = app.world.get_component::<AudioSource3D>(entity).unwrap();
    assert!(component.settings().instances.is_empty());
}

#[test]
fn cleanup_noop_for_live_entities() {
    let (mut app, rx) = setup_app();
    let entity = app.world.spawn();
    app.world.add_component(entity, AudioSource3D::default());

    let vid = AudioVoiceId::from_raw(42);
    {
        let mut audio = app.world.resource_mut::<Audio>();
        let state = AudioState::of_mut(&mut audio);
        acacia_audio_device::state::track_source(state, source3d_key(entity), vec![vid]);
    }

    app.update();

    // Entity is alive and has AudioSource3D, so no StopVoice commands.
    assert!(rx.try_recv().is_err());

    let state_audio = app.world.resource::<Audio>();
    let state = AudioState::of(&state_audio);
    assert!(state.tracked_audio_sources.contains_key(&source3d_key(entity)));
}

#[path = "spatial_properties.rs"]
mod spatial_properties;
