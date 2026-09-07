use std::collections::HashSet;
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
#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
use crate::mixer::reclaim::drain_reclaims_until_disconnected;
use crate::mixer::reclaim::{reclaim_channel, Reclaim};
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
use crate::state::{AudioClock, AudioRuntimeControl, AudioState, RuntimeAudioCommand};
#[cfg(feature = "flac")]
use crate::stream::flac::FlacLoader;
#[cfg(feature = "opus")]
use crate::stream::opus::OpusLoader;
#[cfg(feature = "qoa")]
use crate::stream::qoa::QoaLoader;
#[cfg(feature = "vorbis")]
use crate::stream::vorbis::VorbisLoader;
#[cfg(feature = "wav")]
use crate::stream::wav::WavLoader;
use crate::Fade;
use crate::VoiceId;

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
mod spatial_systems;
#[cfg(all(test, feature = "dimension-2d", feature = "dimension-3d"))]
use spatial_systems::{
    audio_source_cleanup, audio_source_spatial_update, send_listener_state, update_source_spatial,
    AudioCleanupScratch,
};

static PROCESS_AUDIO_COMMAND_TX: Mutex<Option<crossbeam_channel::Sender<RuntimeAudioCommand>>> =
    Mutex::new(None);
static PROCESS_AUDIO_COMMAND_RX: Mutex<Option<crossbeam_channel::Receiver<RuntimeAudioCommand>>> =
    Mutex::new(None);
static PROCESS_AUDIO_CLOCK: Mutex<Option<Arc<DspClock>>> = Mutex::new(None);
static PROCESS_AUDIO_DIAGNOSTICS: Mutex<Option<AudioDiagnostics>> = Mutex::new(None);
static PROCESS_AUDIO_RECLAIM_RX: Mutex<Option<crossbeam_channel::Receiver<Reclaim>>> =
    Mutex::new(None);
static PROCESS_AUDIO_RUNTIME_CONTROL: Mutex<Option<AudioRuntimeControl>> = Mutex::new(None);
static PROCESS_AUDIO_CONFIG: Mutex<Option<AudioConfig>> = Mutex::new(None);
static PROCESS_AUDIO_RECLAIM_DRAINER_STARTED: AtomicBool = AtomicBool::new(false);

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
        if let Err(error) = start_process_audio_reclaim_drainer() {
            eprintln!("warning: failed to start process audio reclaim drainer: {error}");
        }
    }
}

struct AudioNoOutputSink {
    command_rx: crossbeam_channel::Receiver<RuntimeAudioCommand>,
    runtime_control: AudioRuntimeControl,
    active_generation: u64,
}
impl acacia_ecs::Resource for AudioNoOutputSink {}

struct AudioOutputDisabled;
impl acacia_ecs::Resource for AudioOutputDisabled {}

struct AudioRuntimeHandles {
    command_tx: crossbeam_channel::Sender<RuntimeAudioCommand>,
    clock: Arc<DspClock>,
    diagnostics: AudioDiagnostics,
    reclaim_rx: crossbeam_channel::Receiver<Reclaim>,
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
        server.register_loader(FlacLoader);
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
        #[cfg(target_arch = "wasm32")]
        app.add_system(acacia_ecs::Phase::EarlyUpdate, audio_stream_pump);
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
        start_process_audio_reclaim_drainer()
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
    let diagnostics = world
        .get_resource::<AudioState>()
        .map(|state| state.diagnostics_handle())
        .unwrap_or_default();
    let mixer = AudioMixerState::new_with_diagnostics(config, diagnostics);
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
            let (command_tx, command_rx) =
                crossbeam_channel::bounded::<RuntimeAudioCommand>(config.command_queue_capacity);
            app.add_resource(AudioNoOutputSink {
                command_rx,
                runtime_control: runtime_control.clone(),
                active_generation: generation,
            });
            app.add_resource(AudioOutputDisabled);
            let diagnostics = AudioDiagnostics::default();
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
    let mut process_command_rx = PROCESS_AUDIO_COMMAND_RX
        .lock()
        .expect("process audio command receiver lock poisoned");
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

    if let Some(command_tx) = process_command_tx.as_ref() {
        let runtime_control = process_runtime_control
            .as_ref()
            .expect("process audio runtime has generation control")
            .clone();
        let generation = runtime_control.begin_generation();
        drain_retired_runtime_commands(
            process_command_rx
                .as_ref()
                .expect("process audio runtime has a command receiver"),
        );
        return AudioRuntimeHandles {
            command_tx: command_tx.clone(),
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
    let (command_tx, command_rx) =
        crossbeam_channel::bounded::<RuntimeAudioCommand>(config.command_queue_capacity);
    let diagnostics = AudioDiagnostics::default();
    let (reclaim_tx, reclaim_rx) = reclaim_channel(config.physical_voices as usize);
    let mut effective_config = config.clone();

    let clock = match AudioOutputStream::open(
        config,
        command_rx.clone(),
        diagnostics.clone(),
        reclaim_tx,
        runtime_control.clone(),
    ) {
        Ok((stream, clock)) => {
            effective_config.sample_rate = clock.sample_rate();
            stream.install_process_lifetime();
            *process_command_tx = Some(command_tx.clone());
            *process_command_rx = Some(command_rx);
            *process_clock = Some(Arc::clone(&clock));
            *process_diagnostics = Some(diagnostics.clone());
            *process_reclaim_rx = Some(reclaim_rx.clone());
            *process_runtime_control = Some(runtime_control.clone());
            *process_config = Some(effective_config.clone());
            clock
        }
        Err(err) => {
            eprintln!("warning: audio output unavailable: {err}");
            Arc::new(DspClock::new(config.sample_rate))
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

fn drain_retired_runtime_commands(
    receiver: &crossbeam_channel::Receiver<RuntimeAudioCommand>,
) -> usize {
    let mut drained = 0;
    while let Ok(command) = receiver.try_recv() {
        drop(command);
        drained += 1;
    }
    drained
}

fn start_process_audio_reclaim_drainer() -> Result<(), String> {
    let receiver = PROCESS_AUDIO_RECLAIM_RX
        .lock()
        .map_err(|_| "process audio reclaim receiver lock poisoned".to_string())?
        .clone();
    let Some(receiver) = receiver else {
        return Ok(());
    };
    if PROCESS_AUDIO_RECLAIM_DRAINER_STARTED
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return Ok(());
    }

    if let Err(error) = spawn_process_audio_reclaim_drainer(receiver) {
        PROCESS_AUDIO_RECLAIM_DRAINER_STARTED.store(false, Ordering::Release);
        return Err(error);
    }
    Ok(())
}

#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
fn spawn_process_audio_reclaim_drainer(
    receiver: crossbeam_channel::Receiver<Reclaim>,
) -> Result<(), String> {
    std::thread::Builder::new()
        .name("acacia-audio-reclaim".to_string())
        .spawn(move || drain_reclaims_until_disconnected(receiver))
        .map_err(|error| format!("failed to spawn reclaim thread: {error}"))?;
    Ok(())
}

#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
fn spawn_process_audio_reclaim_drainer(
    receiver: crossbeam_channel::Receiver<Reclaim>,
) -> Result<(), String> {
    use wasm_bindgen::{closure::Closure, JsCast};

    let window = web_sys::window()
        .ok_or_else(|| "browser window is unavailable for reclaim draining".to_string())?;
    let drain = Closure::wrap(Box::new(move || {
        drain_reclaims(&receiver);
    }) as Box<dyn FnMut()>);
    window
        .set_interval_with_callback_and_timeout_and_arguments_0(drain.as_ref().unchecked_ref(), 16)
        .map_err(|_| "failed to schedule browser reclaim draining".to_string())?;
    drain.forget();
    Ok(())
}

fn drain_audio_reclaims(state: Option<acacia_ecs::Res<'_, AudioState>>) {
    if let Some(state) = state {
        state.drain_reclaims();
    }
}

fn drain_no_output_audio_commands(
    sink: Option<acacia_ecs::ResMut<'_, AudioNoOutputSink>>,
    mixer: Option<acacia_ecs::ResMut<'_, AudioMixerState>>,
) {
    let (Some(mut sink), Some(mut mixer)) = (sink, mixer) else {
        return;
    };
    synchronize_no_output_generation(&mut sink, &mut mixer);
    while let Ok(queued) = sink.command_rx.try_recv() {
        synchronize_no_output_generation(&mut sink, &mut mixer);
        mixer.drain_reclaims();
        if queued.generation == sink.active_generation {
            mixer
                .apply_command(queued.command)
                .expect("game thread drains reclaims before applying commands");
        } else {
            mixer
                .reclaim_command(queued.command)
                .expect("game thread drains reclaims before retiring commands");
        }
    }
    synchronize_no_output_generation(&mut sink, &mut mixer);
    mixer.drain_reclaims();
}

fn synchronize_no_output_generation(sink: &mut AudioNoOutputSink, mixer: &mut AudioMixerState) {
    let requested = sink.runtime_control.current_generation();
    if requested == sink.active_generation {
        return;
    }
    mixer.reset_runtime_generation();
    sink.active_generation = requested;
}

/// Stop every voice known to the ECS audio state and reset play-session
/// bookkeeping. Intended for editor play-mode teardown, where the process
/// mixer outlives the schedule that created the voices.
pub fn stop_active_audio_voices(world: &mut acacia_ecs::World) -> usize {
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
