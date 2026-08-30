use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::Mutex;

use acacia_app::{App, Plugin};
use acacia_loader::server::AssetServer;

use crate::clock::DspClock;
use crate::command::AudioCommand;
#[cfg(feature = "dimension-2d")]
use crate::components::{AudioListener2D, AudioSource2D};
#[cfg(feature = "dimension-3d")]
use crate::components::{AudioListener3D, AudioSource3D};
use crate::config::AudioConfig;
use crate::mixer::AudioMixerState;
#[cfg(feature = "dimension-2d")]
use crate::node_descriptors::{
    register_audio_listener2d_descriptor, register_audio_source2d_descriptor,
};
#[cfg(feature = "dimension-3d")]
use crate::node_descriptors::{
    register_audio_listener3d_descriptor, register_audio_source3d_descriptor,
};
use crate::output::AudioOutputStream;
use crate::state::{AudioClock, AudioState};
#[cfg(feature = "vorbis")]
use crate::stream::vorbis::VorbisLoader;
#[cfg(feature = "wav")]
use crate::stream::wav::WavLoader;
use crate::voice::pool::VoicePool;
use crate::VoiceId;

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
mod spatial_systems;
#[cfg(all(test, feature = "dimension-2d", feature = "dimension-3d"))]
use spatial_systems::{
    audio_source_cleanup, audio_source_spatial_update, send_listener_state, update_source_spatial,
    AudioCleanupScratch,
};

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
    #[cfg(feature = "dimension-3d")]
    app.world
        .register_component::<AudioSource3D>("AudioSource3D");
    #[cfg(feature = "dimension-3d")]
    app.world
        .register_component::<AudioListener3D>("AudioListener3D");
    #[cfg(feature = "dimension-2d")]
    app.world
        .register_component::<AudioSource2D>("AudioSource2D");
    #[cfg(feature = "dimension-2d")]
    app.world
        .register_component::<AudioListener2D>("AudioListener2D");
    #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
    register_audio_node_components(app);

    if app.world.get_resource::<AudioConfig>().is_none() {
        app.register_settings::<AudioConfig>();
    }

    if app
        .world
        .get_resource::<AudioAssetLoadersRegistered>()
        .is_none()
    {
        let server = app
            .world
            .get_resource_mut::<AssetServer>()
            .expect("AudioPlugin requires AssetLoaderPlugin to be installed first");
        // The `expect` above is the real precondition and stays in every
        // shape: AudioPlugin needs the asset server whether or not this build
        // can decode anything, since a clip may arrive already decoded.
        #[cfg(feature = "wav")]
        server.register_loader(WavLoader);
        #[cfg(feature = "vorbis")]
        server.register_loader(VorbisLoader);
        #[cfg(not(any(feature = "wav", feature = "vorbis")))]
        let _ = server;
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

    #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
    spatial_systems::ensure_resources(app);

    if app.schedule.insert_marker::<AudioSystemsRegistered>() {
        #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
        spatial_systems::install_systems(app);
    }
}

pub fn refresh_audio_mixer_state(world: &mut acacia_ecs::World) {
    let config = world
        .get_resource::<AudioConfig>()
        .map(|config| config.clone())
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

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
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
    #[cfg(feature = "dimension-3d")]
    {
        register_audio_source3d_descriptor(registry);
        register_audio_listener3d_descriptor(registry);
    }
    #[cfg(feature = "dimension-2d")]
    {
        register_audio_source2d_descriptor(registry);
        register_audio_listener2d_descriptor(registry);
    }
}

fn audio_command_tx(
    app: &mut App,
    config: &AudioConfig,
    output_mode: AudioOutputMode,
) -> (crossbeam_channel::Sender<AudioCommand>, Arc<DspClock>) {
    match output_mode {
        AudioOutputMode::ProcessLifetime => {
            let (command_tx, clock) = process_lifetime_audio_command_tx(config);
            // Keep a standalone, non-advancing clock available without a device.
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

    #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
    spatial_systems::clear_source_instances(world);

    stopped_count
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

#[cfg(all(test, feature = "dimension-2d", feature = "dimension-3d"))]
#[path = "tests/plugin/mod.rs"]
mod tests;
