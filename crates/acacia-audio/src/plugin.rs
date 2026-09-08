use std::collections::HashSet;
#[cfg(target_arch = "wasm32")]
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::sync::Mutex;

use acacia_app::{App, Plugin};
use acacia_loader::server::AssetServer;

use crate::clock::{BeatClock, DspClock};
#[cfg(all(test, feature = "dimension-2d", feature = "dimension-3d"))]
use crate::command::AudioCommand;
#[cfg(feature = "dimension-2d")]
use crate::components::{AudioListener2D, AudioSource2D};
#[cfg(feature = "dimension-3d")]
use crate::components::{AudioListener3D, AudioSource3D};
use crate::config::AudioConfig;
use crate::event::{AudioEventLoader, AudioSnapshotLoader};
use crate::mixer::diagnostics::AudioDiagnostics;
#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
use crate::mixer::reclaim::drain_reclaims;
use crate::mixer::reclaim::{reclaim_channel, ReclaimReceiver};
use crate::mixer::{AudioMixer, MixerEngine};
#[cfg(feature = "dimension-2d")]
use crate::node_descriptors::{
    register_audio_listener2d_descriptor, register_audio_source2d_descriptor,
};
#[cfg(feature = "dimension-3d")]
use crate::node_descriptors::{
    register_audio_listener3d_descriptor, register_audio_source3d_descriptor,
};
use crate::output::AudioOutputStream;
#[cfg(test)]
use crate::state::RuntimeAudioCommand;
use crate::state::{AudioClock, AudioRuntimeControl, AudioState};
#[cfg(feature = "opus")]
use crate::stream::opus::OpusLoader;
#[cfg(feature = "qoa")]
use crate::stream::qoa::QoaLoader;
#[cfg(any(feature = "flac", feature = "mp3"))]
use crate::stream::symphonia::SymphoniaLoader;
#[cfg(feature = "vorbis")]
use crate::stream::vorbis::VorbisLoader;
#[cfg(feature = "wav")]
use crate::stream::wav::WavLoader;
use crate::transport::{runtime_channel, RuntimeReceiver, RuntimeSender};
use crate::Fade;
use crate::VoiceId;

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
mod source_start;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
mod spatial_systems;
#[cfg(all(test, feature = "dimension-2d", feature = "dimension-3d"))]
use spatial_systems::{
    audio_source_cleanup, audio_source_spatial_update, send_listener_state, update_source_spatial,
    AudioCleanupScratch,
};

static PROCESS_AUDIO_COMMAND_TX: Mutex<Option<RuntimeSender>> = Mutex::new(None);
static PROCESS_AUDIO_CLOCK: Mutex<Option<Arc<DspClock>>> = Mutex::new(None);
static PROCESS_AUDIO_DIAGNOSTICS: Mutex<Option<AudioDiagnostics>> = Mutex::new(None);
static PROCESS_AUDIO_RECLAIM_RX: Mutex<Option<ReclaimReceiver>> = Mutex::new(None);
static PROCESS_AUDIO_RUNTIME_CONTROL: Mutex<Option<AudioRuntimeControl>> = Mutex::new(None);
static PROCESS_AUDIO_CONFIG: Mutex<Option<AudioConfig>> = Mutex::new(None);
#[cfg(target_arch = "wasm32")]
static PROCESS_AUDIO_RECLAIM_DRAINER_STARTED: AtomicBool = AtomicBool::new(false);

mod runtime;
#[cfg(target_arch = "wasm32")]
use runtime::start_process_audio_reclaim_drainer;
use runtime::{drain_audio_reclaims, drain_no_output_audio_commands};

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

struct ProcessAudioRuntimeLifecycle {
    control: AudioRuntimeControl,
    generation: u64,
}
impl acacia_ecs::Resource for ProcessAudioRuntimeLifecycle {}

impl Drop for ProcessAudioRuntimeLifecycle {
    fn drop(&mut self) {
        self.control.retire(self.generation);
        #[cfg(target_arch = "wasm32")]
        if let Err(error) = start_process_audio_reclaim_drainer() {
            eprintln!("warning: failed to start process audio reclaim drainer: {error}");
        }
    }
}

struct AudioNoOutputSink {
    engine: Mutex<MixerEngine>,
    command_rx: Mutex<RuntimeReceiver>,
    runtime_control: AudioRuntimeControl,
    active_generation: u64,
}
impl acacia_ecs::Resource for AudioNoOutputSink {}

struct AudioOutputDisabled;
impl acacia_ecs::Resource for AudioOutputDisabled {}

struct AudioRuntimeHandles {
    command_tx: RuntimeSender,
    clock: Arc<DspClock>,
    diagnostics: AudioDiagnostics,
    reclaim_rx: ReclaimReceiver,
    runtime_control: AudioRuntimeControl,
    generation: u64,
    effective_config: AudioConfig,
}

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
        server.register_loader(AudioEventLoader);
        server.register_loader(AudioSnapshotLoader);
        #[cfg(feature = "wav")]
        server.register_loader(WavLoader);
        #[cfg(feature = "vorbis")]
        server.register_loader(VorbisLoader);
        #[cfg(feature = "flac")]
        server.register_loader(SymphoniaLoader::new(crate::AudioCodec::Flac));
        #[cfg(feature = "mp3")]
        server.register_loader(SymphoniaLoader::new(crate::AudioCodec::Mp3));
        #[cfg(feature = "opus")]
        server.register_loader(OpusLoader);
        #[cfg(feature = "qoa")]
        server.register_loader(QoaLoader);
        app.add_resource(AudioAssetLoadersRegistered);
    }

    let config = app.world.resource::<AudioConfig>().clone();
    let mut effective_config = match app.world.get_resource::<AudioState>() {
        Some(state) if state.runtime_config_is_frozen() => state.runtime_config().clone(),
        _ => config.clone(),
    };
    let mut process_lifecycle = None;

    if app.world.get_resource::<AudioState>().is_none() {
        let runtime = audio_runtime(app, &config, output_mode);
        effective_config = runtime.effective_config;
        if output_mode == AudioOutputMode::ProcessLifetime {
            process_lifecycle = Some((runtime.runtime_control.clone(), runtime.generation));
        }
        app.add_resource(AudioState::from_runtime(
            runtime.command_tx,
            Arc::clone(&runtime.clock),
            runtime.diagnostics,
            runtime.reclaim_rx,
            runtime.runtime_control,
            runtime.generation,
            output_mode == AudioOutputMode::ProcessLifetime,
            &effective_config,
        ));
        app.add_resource(AudioClock(runtime.clock));
    } else if output_mode == AudioOutputMode::ProcessLifetime
        && app.world.get_resource::<AudioOutputDisabled>().is_some()
    {
        let runtime = audio_runtime(app, &config, output_mode);
        effective_config = runtime.effective_config;
        process_lifecycle = Some((runtime.runtime_control.clone(), runtime.generation));
        if let Some(state) = app.world.get_resource_mut::<AudioState>() {
            state.replace_runtime(
                runtime.command_tx,
                Arc::clone(&runtime.clock),
                runtime.diagnostics,
                runtime.reclaim_rx,
                runtime.runtime_control,
                runtime.generation,
                true,
                &effective_config,
            );
        }
        if let Some(audio_clock) = app.world.get_resource_mut::<AudioClock>() {
            audio_clock.0 = runtime.clock;
        } else {
            app.add_resource(AudioClock(runtime.clock));
        }
        #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
        {
            spatial_systems::clear_source_instances(&mut app.world);
            if let Some(cache) = app
                .world
                .get_resource_mut::<crate::state::AudioSourceVelocityCache>()
            {
                cache.voice_updates.clear();
            }
        }
        app.world.remove_resource::<AudioOutputDisabled>();
        app.world.remove_resource::<AudioNoOutputSink>();
    } else if output_mode == AudioOutputMode::ProcessLifetime {
        process_lifecycle = app.world.resource::<AudioState>().runtime_lifecycle();
    }

    refresh_audio_mixer_state_with_config(&mut app.world, &effective_config);
    if let Some((control, generation)) = process_lifecycle {
        register_process_audio_lifecycle(app, control, generation);
    }

    if let Some(clock) = app
        .world
        .get_resource::<AudioClock>()
        .map(|audio_clock| Arc::clone(&audio_clock.0))
    {
        let needs_beat_clock = app
            .world
            .get_resource::<BeatClock>()
            .is_none_or(|beat_clock| !beat_clock.uses_clock(&clock));
        if needs_beat_clock {
            app.add_resource(BeatClock::new(clock));
        }
    }

    #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
    spatial_systems::ensure_resources(app);

    if app.schedule.insert_marker::<AudioSystemsRegistered>() {
        if app.world.get_resource::<crate::AudioEvents>().is_none() {
            app.add_resource(crate::AudioEvents::default());
        }
        app.add_event::<crate::AudioNotice>();
        app.add_system(
            acacia_ecs::Phase::Update,
            crate::event::systems::audio_event_update,
        );
        #[cfg(target_arch = "wasm32")]
        app.add_system(acacia_ecs::Phase::EarlyUpdate, audio_stream_pump);
        #[cfg(feature = "convolution")]
        app.add_system(
            acacia_ecs::Phase::EarlyUpdate,
            crate::mixer::control::audio_impulse_response_update,
        );
        app.add_system(
            acacia_ecs::Phase::LateUpdate,
            crate::event::systems::audio_snapshot_update,
        );
        app.add_system(
            acacia_ecs::Phase::LateUpdate,
            drain_no_output_audio_commands,
        );
        app.add_system(acacia_ecs::Phase::LateUpdate, drain_audio_reclaims);
        #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
        spatial_systems::install_systems(app);
    }
}

#[cfg(target_arch = "wasm32")]
fn audio_stream_pump(state: Option<acacia_ecs::ResMut<'_, AudioState>>) {
    if let Some(mut state) = state {
        state.pump_streams();
    }
}

fn register_process_audio_lifecycle(app: &mut App, control: AudioRuntimeControl, generation: u64) {
    if let Some(lifecycle) = app.world.get_resource_mut::<ProcessAudioRuntimeLifecycle>() {
        if lifecycle.generation != generation || !lifecycle.control.is_same_runtime(&control) {
            lifecycle.control.retire(lifecycle.generation);
        }
        lifecycle.control = control;
        lifecycle.generation = generation;
        return;
    }
    app.add_resource(ProcessAudioRuntimeLifecycle {
        control,
        generation,
    });
    app.add_shutdown_hook("audio-reclaims", |world| {
        if let Some(state) = world.get_resource::<AudioState>() {
            state.request_stop_all();
        }
        if let Some(lifecycle) = world.get_resource::<ProcessAudioRuntimeLifecycle>() {
            lifecycle.control.retire(lifecycle.generation);
        }
        #[cfg(target_arch = "wasm32")]
        start_process_audio_reclaim_drainer()?;
        Ok(())
    });
}

pub fn refresh_audio_mixer_state(world: &mut acacia_ecs::World) {
    let config = match world.get_resource::<AudioState>() {
        Some(state) if state.runtime_config_is_frozen() => state.runtime_config().clone(),
        _ => world
            .get_resource::<AudioConfig>()
            .map(|config| config.clone())
            .unwrap_or_default(),
    };
    refresh_audio_mixer_state_with_config(world, &config);
}

fn refresh_audio_mixer_state_with_config(world: &mut acacia_ecs::World, config: &AudioConfig) {
    let mixer = {
        let Some(state) = world.get_resource::<AudioState>() else {
            return;
        };
        AudioMixer::new(&state, config).expect("validated audio mixer controls")
    };
    world.insert_resource(mixer);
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

fn audio_runtime(
    app: &mut App,
    config: &AudioConfig,
    output_mode: AudioOutputMode,
) -> AudioRuntimeHandles {
    match output_mode {
        AudioOutputMode::ProcessLifetime => process_lifetime_audio_runtime(config),
        AudioOutputMode::Disabled => {
            let runtime_control = AudioRuntimeControl::new();
            let generation = runtime_control.begin_generation();
            let (command_tx, command_rx) = runtime_channel(config.command_queue_capacity);
            let diagnostics = AudioDiagnostics::default();
            let engine = MixerEngine::new_with_diagnostics(config, diagnostics.clone());
            runtime_control.set_render_resources(&engine);
            app.add_resource(AudioNoOutputSink {
                engine: Mutex::new(engine),
                command_rx: Mutex::new(command_rx),
                runtime_control: runtime_control.clone(),
                active_generation: generation,
            });
            app.add_resource(AudioOutputDisabled);
            let (_reclaim_tx, reclaim_rx) = reclaim_channel(config.physical_voices as usize);
            AudioRuntimeHandles {
                command_tx,
                clock: Arc::new(DspClock::new(config.sample_rate)),
                diagnostics,
                reclaim_rx,
                runtime_control,
                generation,
                effective_config: config.clone(),
            }
        }
    }
}

fn process_lifetime_audio_runtime(config: &AudioConfig) -> AudioRuntimeHandles {
    let mut process_command_tx = PROCESS_AUDIO_COMMAND_TX
        .lock()
        .expect("process audio command sender lock poisoned");
    let mut process_clock = PROCESS_AUDIO_CLOCK
        .lock()
        .expect("process audio clock lock poisoned");
    let mut process_diagnostics = PROCESS_AUDIO_DIAGNOSTICS
        .lock()
        .expect("process audio diagnostics lock poisoned");
    let mut process_reclaim_rx = PROCESS_AUDIO_RECLAIM_RX
        .lock()
        .expect("process audio reclaim receiver lock poisoned");
    let mut process_runtime_control = PROCESS_AUDIO_RUNTIME_CONTROL
        .lock()
        .expect("process audio runtime control lock poisoned");
    let mut process_config = PROCESS_AUDIO_CONFIG
        .lock()
        .expect("process audio config lock poisoned");

    if process_command_tx.is_some() {
        let runtime_control = process_runtime_control
            .as_ref()
            .expect("process audio runtime has generation control")
            .clone();
        let generation = runtime_control.begin_generation();
        let resources = runtime_control
            .render_resources()
            .expect("installed audio resources");
        let effective = process_config.as_ref().expect("installed audio config");
        let (command_tx, command_rx) = runtime_channel(effective.command_queue_capacity);
        let graph = AudioMixer::reset_graph(effective, &resources).expect("installed audio graph");
        runtime_control
            .updates
            .publish(generation, command_rx, graph);
        *process_command_tx = Some(command_tx.clone());
        return AudioRuntimeHandles {
            command_tx,
            clock: process_clock
                .clone()
                .expect("process audio runtime has a DSP clock"),
            diagnostics: process_diagnostics
                .clone()
                .expect("process audio runtime has diagnostics"),
            reclaim_rx: process_reclaim_rx
                .as_ref()
                .expect("process audio runtime has a reclaim receiver")
                .clone(),
            runtime_control,
            generation,
            effective_config: process_config
                .as_ref()
                .expect("process audio runtime has an effective config")
                .clone(),
        };
    }

    let runtime_control = AudioRuntimeControl::new();
    let generation = runtime_control.begin_generation();
    let diagnostics = AudioDiagnostics::default();
    let mut effective_config = config.clone();

    let (clock, command_tx, reclaim_rx) =
        match AudioOutputStream::open(config, diagnostics.clone(), runtime_control.clone())
            .and_then(|(stream, resources)| {
                #[cfg(not(target_arch = "wasm32"))]
                runtime_control
                    .stream_driver(
                        config.max_stream_voices as usize,
                        diagnostics.clone(),
                        resources.reclaims.clone(),
                    )
                    .map_err(|error| error.to_string())?;
                Ok((stream, resources))
            }) {
            Ok((stream, resources)) => {
                let crate::output::OutputResources {
                    clock,
                    commands: command_tx,
                    reclaims: reclaim_rx,
                } = resources;
                effective_config.sample_rate = clock.sample_rate();
                stream.install_process_lifetime();
                *process_command_tx = Some(command_tx.clone());
                *process_clock = Some(Arc::clone(&clock));
                *process_diagnostics = Some(diagnostics.clone());
                *process_reclaim_rx = Some(reclaim_rx.clone());
                *process_runtime_control = Some(runtime_control.clone());
                *process_config = Some(effective_config.clone());
                (clock, command_tx, reclaim_rx)
            }
            Err(err) => {
                eprintln!("warning: audio output unavailable: {err}");
                let (command_tx, _command_rx) = runtime_channel(config.command_queue_capacity);
                let (_reclaim_tx, reclaim_rx) = reclaim_channel(config.physical_voices as usize);
                (
                    Arc::new(DspClock::new(config.sample_rate)),
                    command_tx,
                    reclaim_rx,
                )
            }
        };
    AudioRuntimeHandles {
        command_tx,
        clock,
        diagnostics,
        reclaim_rx,
        runtime_control,
        generation,
        effective_config,
    }
}

/// Stop every voice known to the ECS audio state and reset play-session
/// bookkeeping. Intended for editor play-mode teardown, where the process
/// mixer outlives the schedule that created the voices.
pub fn stop_active_audio_voices(world: &mut acacia_ecs::World) -> usize {
    if let Some(events) = world.get_resource_mut::<crate::AudioEvents>() {
        let _ = events.stop_all(Fade::NONE);
    }
    let mut attempted = HashSet::new();
    let mut stopped = HashSet::new();

    if let Some(state) = world.get_resource_mut::<AudioState>() {
        let mut voice_ids: Vec<VoiceId> = state
            .tracked_audio_sources
            .values()
            .flatten()
            .copied()
            .collect();
        voice_ids.extend(state.voice_pool.virtual_voices.iter().map(|voice| voice.id));
        for voice_id in voice_ids {
            if stop_voice_once(state, &mut attempted, voice_id) {
                stopped.insert(voice_id);
            }
        }
        state.tracked_audio_sources.retain(|_, voice_ids| {
            voice_ids.retain(|voice_id| !stopped.contains(voice_id));
            !voice_ids.is_empty()
        });
    }

    #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
    spatial_systems::remove_source_instances(world, &stopped);

    stopped.len()
}

fn stop_voice_once(
    state: &mut AudioState,
    attempted: &mut HashSet<VoiceId>,
    voice_id: VoiceId,
) -> bool {
    if !attempted.insert(voice_id) {
        return false;
    }

    if state.stop(voice_id, Fade::NONE).is_err() {
        return false;
    }
    state.voice_pool.free(voice_id);
    true
}

#[cfg(all(test, feature = "dimension-2d", feature = "dimension-3d"))]
#[path = "tests/plugin/mod.rs"]
mod tests;
