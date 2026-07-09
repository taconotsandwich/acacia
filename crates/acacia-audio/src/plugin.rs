use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::Mutex;

use acacia_app::{App, Plugin, Time};
use acacia_core::Entity;
use acacia_ecs::{
    Active, Added, GlobalTransform2D, GlobalTransform3D, Phase, Query, Res, ResMut, With,
};
use acacia_loader::server::AssetServer;

use crate::clock::DspClock;
use crate::command::AudioCommand;
use crate::components::{
    AudioListener2D, AudioListener3D, AudioSource2D, AudioSource3D, AudioSourceComponent,
    AudioSourceSettings,
};
use crate::config::AudioConfig;
use crate::mixer::AudioMixerState;
use crate::node_descriptors::{
    register_audio_listener2d_descriptor, register_audio_listener3d_descriptor,
    register_audio_source2d_descriptor, register_audio_source3d_descriptor,
};
use crate::output::AudioOutputStream;
use crate::spatial::ListenerState;
use crate::state::{
    velocity_from_delta, AudioClock, AudioSourceDomain, AudioSourceKey, AudioSourceVelocityCache,
    AudioState,
};
use crate::stream::vorbis::VorbisLoader;
use crate::stream::wav::WavLoader;
use crate::voice::pool::VoicePool;
use crate::voice::source::VoiceSource;
use crate::VoiceId;

static PROCESS_AUDIO_COMMAND_TX: Mutex<Option<crossbeam_channel::Sender<AudioCommand>>> =
    Mutex::new(None);
static PROCESS_AUDIO_CLOCK: Mutex<Option<Arc<DspClock>>> = Mutex::new(None);

pub struct AudioPlugin;

pub struct AudioPluginWithoutOutput;

#[derive(Clone, Copy, PartialEq, Eq)]
enum AudioOutputMode {
    ProcessLifetime,
    Disabled,
}

struct AudioAssetLoadersRegistered;
impl acacia_ecs::Resource for AudioAssetLoadersRegistered {}

struct AudioSystemsRegistered;

#[derive(Default)]
struct AudioCleanupScratch {
    alive_entities: HashSet<Entity>,
    alive_sources: HashSet<AudioSourceKey>,
    dead_entries: Vec<AudioSourceKey>,
}

impl acacia_ecs::Resource for AudioCleanupScratch {}

struct AudioNoOutputSink {
    _command_rx: crossbeam_channel::Receiver<AudioCommand>,
}
impl acacia_ecs::Resource for AudioNoOutputSink {}

struct AudioOutputDisabled;
impl acacia_ecs::Resource for AudioOutputDisabled {}

impl AudioPlugin {
    pub fn without_output() -> AudioPluginWithoutOutput {
        AudioPluginWithoutOutput
    }
}

impl Plugin for AudioPlugin {
    fn build(&self, app: &mut App) {
        build_audio_plugin(app, AudioOutputMode::ProcessLifetime);
    }
}

impl Plugin for AudioPluginWithoutOutput {
    fn build(&self, app: &mut App) {
        build_audio_plugin(app, AudioOutputMode::Disabled);
    }
}

fn build_audio_plugin(app: &mut App, output_mode: AudioOutputMode) {
    app.world
        .register_component::<AudioSource3D>("AudioSource3D");
    app.world
        .register_component::<AudioListener3D>("AudioListener3D");
    app.world
        .register_component::<AudioSource2D>("AudioSource2D");
    app.world
        .register_component::<AudioListener2D>("AudioListener2D");
    register_audio_node_components(app);

    app.register_settings::<AudioConfig>();

    if app
        .world
        .get_resource::<AudioAssetLoadersRegistered>()
        .is_none()
    {
        let server = app
            .world
            .get_resource_mut::<AssetServer>()
            .expect("AudioPlugin requires AssetLoaderPlugin to be installed first");
        server.register_loader(WavLoader);
        server.register_loader(VorbisLoader);
        app.add_resource(AudioAssetLoadersRegistered);
    }

    let config = app.world.resource::<AudioConfig>().clone();
    refresh_audio_mixer_state_with_config(&mut app.world, &config);
    if app.world.get_resource::<AudioState>().is_none() {
        let (command_tx, clock) = audio_command_tx(app, &config, output_mode);

        app.add_resource(AudioState {
            command_tx,
            voice_pool: VoicePool::new(config.physical_voices as usize),
            tracked_audio_sources: HashMap::new(),
        });
        app.add_resource(AudioClock(clock));
    } else if output_mode == AudioOutputMode::ProcessLifetime
        && app.world.get_resource::<AudioOutputDisabled>().is_some()
    {
        let (command_tx, clock) = audio_command_tx(app, &config, output_mode);
        if let Some(state) = app.world.get_resource_mut::<AudioState>() {
            state.command_tx = command_tx;
        }
        if let Some(audio_clock) = app.world.get_resource_mut::<AudioClock>() {
            audio_clock.0 = clock;
        } else {
            app.add_resource(AudioClock(clock));
        }
        app.world.remove_resource::<AudioOutputDisabled>();
        app.world.remove_resource::<AudioNoOutputSink>();
    }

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

    if app.schedule.insert_marker::<AudioSystemsRegistered>() {
        app.add_system(Phase::EarlyUpdate, audio_command_drain);
        app.add_system(Phase::LateUpdate, audio_listener_sync);
        app.add_system(Phase::LateUpdate, audio_source_spatial_update);
        app.add_system(Phase::LateUpdate, audio_play_on_start);
        app.add_system(Phase::LateUpdate, audio_source_cleanup);
    }
}

pub fn refresh_audio_mixer_state(world: &mut acacia_ecs::World) {
    let config = world
        .get_resource::<AudioConfig>()
        .cloned()
        .unwrap_or_default();
    refresh_audio_mixer_state_with_config(world, &config);
}

fn refresh_audio_mixer_state_with_config(world: &mut acacia_ecs::World, config: &AudioConfig) {
    let mixer = AudioMixerState::new_from_config(config);
    if let Some(existing) = world.get_resource_mut::<AudioMixerState>() {
        *existing = mixer;
    } else {
        world.insert_resource(mixer);
    }
}

fn register_audio_node_components(app: &mut App) {
    if app
        .world
        .get_resource::<acacia_node::NodeComponentRegistry>()
        .is_none()
    {
        app.world
            .insert_resource(acacia_node::NodeComponentRegistry::new());
    }
    let registry = app
        .world
        .resource_mut::<acacia_node::NodeComponentRegistry>();
    register_audio_source3d_descriptor(registry);
    register_audio_listener3d_descriptor(registry);
    register_audio_source2d_descriptor(registry);
    register_audio_listener2d_descriptor(registry);
}

fn audio_command_tx(
    app: &mut App,
    config: &AudioConfig,
    output_mode: AudioOutputMode,
) -> (crossbeam_channel::Sender<AudioCommand>, Arc<DspClock>) {
    match output_mode {
        AudioOutputMode::ProcessLifetime => {
            let (command_tx, clock) = process_lifetime_audio_command_tx(config);
            // No device available -> a standalone (non-advancing) clock so the
            // AudioClock resource still exists for readers.
            let clock = clock.unwrap_or_else(|| Arc::new(DspClock::new(config.sample_rate)));
            (command_tx, clock)
        }
        AudioOutputMode::Disabled => {
            let (command_tx, command_rx) = crossbeam_channel::unbounded();
            app.add_resource(AudioNoOutputSink {
                _command_rx: command_rx,
            });
            app.add_resource(AudioOutputDisabled);
            // No audio thread; tests advance this clock by hand.
            (command_tx, Arc::new(DspClock::new(config.sample_rate)))
        }
    }
}

fn process_lifetime_audio_command_tx(
    config: &AudioConfig,
) -> (
    crossbeam_channel::Sender<AudioCommand>,
    Option<Arc<DspClock>>,
) {
    let mut process_command_tx = PROCESS_AUDIO_COMMAND_TX
        .lock()
        .expect("process audio command sender lock poisoned");
    let mut process_clock = PROCESS_AUDIO_CLOCK
        .lock()
        .expect("process audio clock lock poisoned");

    if let Some(command_tx) = process_command_tx.as_ref() {
        return (command_tx.clone(), process_clock.clone());
    }

    let (command_tx, command_rx) = crossbeam_channel::unbounded();

    match AudioOutputStream::open(config, command_rx) {
        Ok((stream, clock)) => {
            stream.install_process_lifetime();
            *process_command_tx = Some(command_tx.clone());
            *process_clock = Some(Arc::clone(&clock));
            (command_tx, Some(clock))
        }
        Err(err) => {
            eprintln!("warning: audio output unavailable: {err}");
            (command_tx, None)
        }
    }
}

/// Stop every voice known to the ECS audio state and reset play-session
/// bookkeeping. Intended for editor play-mode teardown, where the process
/// mixer outlives the schedule that created the voices.
pub fn stop_active_audio_voices(world: &mut acacia_ecs::World) -> usize {
    let mut stopped = HashSet::new();
    let mut stopped_count = 0;

    if let Some(state) = world.get_resource_mut::<AudioState>() {
        let tracked_voice_ids: Vec<VoiceId> = state
            .tracked_audio_sources
            .drain()
            .flat_map(|(_, voice_ids)| voice_ids)
            .collect();

        for voice_id in tracked_voice_ids {
            stopped_count += stop_voice_once(state, &mut stopped, voice_id);
        }

        let pooled_voice_ids: Vec<VoiceId> = state
            .voice_pool
            .virtual_voices
            .iter()
            .map(|v| v.id)
            .collect();
        for voice_id in pooled_voice_ids {
            stopped_count += stop_voice_once(state, &mut stopped, voice_id);
        }

        let max_physical = state.voice_pool.max_physical;
        let max_virtual_voices = state.voice_pool.max_virtual_voices;
        state.voice_pool = VoicePool::new(max_physical);
        state.voice_pool.max_virtual_voices = max_virtual_voices;
    }

    clear_source_instances::<AudioSource3D>(world);
    clear_source_instances::<AudioSource2D>(world);

    stopped_count
}

fn clear_source_instances<T>(world: &mut acacia_ecs::World)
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

fn stop_voice_once(
    state: &mut AudioState,
    stopped: &mut HashSet<VoiceId>,
    voice_id: VoiceId,
) -> usize {
    if !stopped.insert(voice_id) {
        return 0;
    }

    let _ = state.command_tx.send(AudioCommand::StopVoice {
        voice_id,
        fade_ms: 0,
    });
    state.voice_pool.free(voice_id);
    1
}

/// EarlyUpdate: drain any pending back-channel data from the audio thread.
///
/// Currently a no-op placeholder -- the audio thread pushes commands rather
/// than pulling. When a metering back-channel is added this system will read
/// peak levels and update the `DspClock` resource.
fn audio_command_drain() {}

/// LateUpdate: copy the active audio listener transform into `ListenerState`
/// and send it to the audio thread. 3D listeners are selected before 2D
/// listeners when both domains have listeners.
fn audio_listener_sync(
    listeners_3d: Query<'_, (&'static AudioListener3D, &'static GlobalTransform3D), Active>,
    listeners_2d: Query<'_, (&'static AudioListener2D, &'static GlobalTransform2D), Active>,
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

#[allow(clippy::too_many_arguments)]
fn send_listener_state(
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

/// LateUpdate: for each `AudioSource*` with active voice instances, send
/// `SetVoiceSpatial` commands to update their world-space position on the
/// audio thread.
fn audio_source_spatial_update(
    sources_3d: Query<'_, (Entity, &'static AudioSource3D, &'static GlobalTransform3D), Active>,
    sources_2d: Query<'_, (Entity, &'static AudioSource2D, &'static GlobalTransform2D), Active>,
    velocity_cache: Option<ResMut<'_, AudioSourceVelocityCache>>,
    time: Option<Res<'_, Time>>,
    state: Option<Res<'_, AudioState>>,
) {
    let Some(state) = state else { return };
    let Some(mut velocity_cache) = velocity_cache else {
        return;
    };
    let dt = time.map_or(0.0, |t| t.delta_secs());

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

fn update_source_spatial(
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

/// LateUpdate: for newly-added `AudioSource*` components that have
/// `play_on_start: true` and a `play_on_start_clip`, allocate a voice and
/// send a `PlayVoice` command.
fn audio_play_on_start(
    sources_3d: Query<'_, (Entity, &'static AudioSource3D), (Added<AudioSource3D>, Active)>,
    sources_2d: Query<'_, (Entity, &'static AudioSource2D), (Added<AudioSource2D>, Active)>,
    state: Option<ResMut<'_, AudioState>>,
) {
    let Some(mut state) = state else { return };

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

/// Cleanup system that detects despawned entities or removed audio sources and
/// sends StopVoice commands for their voices.
fn audio_source_cleanup(
    alive_sources_3d: Query<'_, Entity, (With<AudioSource3D>, Active)>,
    alive_sources_2d: Query<'_, Entity, (With<AudioSource2D>, Active)>,
    mut scratch: ResMut<'_, AudioCleanupScratch>,
    state: Option<ResMut<'_, AudioState>>,
    velocity_cache: Option<ResMut<'_, AudioSourceVelocityCache>>,
) {
    let scratch = &mut *scratch;
    scratch.alive_entities.clear();
    scratch.alive_sources.clear();
    scratch.dead_entries.clear();

    let Some(mut state) = state else { return };

    for entity in alive_sources_3d.iter() {
        scratch.alive_entities.insert(entity);
        scratch.alive_sources.insert(AudioSourceKey {
            entity,
            domain: AudioSourceDomain::Source3D,
        });
    }
    for entity in alive_sources_2d.iter() {
        scratch.alive_entities.insert(entity);
        scratch.alive_sources.insert(AudioSourceKey {
            entity,
            domain: AudioSourceDomain::Source2D,
        });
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

    // Drop velocity history for emitters that no longer exist so the cache does
    // not grow without bound as entities are spawned and despawned.
    if let Some(mut velocity_cache) = velocity_cache {
        velocity_cache
            .positions
            .retain(|entity, _| scratch.alive_entities.contains(entity));
    }

    scratch.alive_entities.clear();
    scratch.alive_sources.clear();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::AudioSource3D;
    use crate::{VoiceId, VoicePool};
    use acacia_core::AssetId;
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

    fn drain_spatial_velocity(
        rx: &crossbeam_channel::Receiver<AudioCommand>,
    ) -> Option<glam::Vec3> {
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
}
