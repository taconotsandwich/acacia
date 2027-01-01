use acacia_audio_clock::AudioClockInternal as _;
use acacia_audio_clock::clock::beat_clock::BeatClockInternal;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_audio_device::state::AudioSourceVelocityCacheAccessInternal as _;
use acacia_audio_device::state::internal::AudioStateInternal as _;
use acacia_audio_device::state::source_tracking::AudioSourceTrackingInternal as _;
use acacia_audio_mixer_control::control::internal::AudioMixerInternal as _;
use std::collections::HashSet;
use std::sync::Arc;
use std::sync::Mutex;

use acacia_app::{App, Plugin};
use acacia_loader::server::AssetServer;

use acacia_audio_clock::AudioClock;
use acacia_audio_clock::AudioFade;
use acacia_audio_clock::BeatClock;
use acacia_audio_clock::DspClock;
use acacia_audio_clock::transport::{RuntimeSender, runtime_channel};
#[cfg(feature = "opus")]
use acacia_audio_codec::stream::opus::OpusLoader;
#[cfg(feature = "qoa")]
use acacia_audio_codec::stream::qoa::QoaLoader;
#[cfg(any(feature = "flac", feature = "mp3"))]
use acacia_audio_codec::stream::symphonia::SymphoniaLoader;
#[cfg(feature = "vorbis")]
use acacia_audio_codec::stream::vorbis::VorbisLoader;
#[cfg(feature = "wav")]
use acacia_audio_codec::stream::wav::WavLoader;
use acacia_audio_core::AudioVoiceId;
use acacia_audio_device::AudioMixer;
use acacia_audio_device::{Audio, AudioState};
use acacia_audio_event_model::event::AudioEventLoader;
use acacia_audio_io::output::OutputLifetime;
use acacia_audio_io::runtime_control::AudioRuntimeControl;
#[cfg(feature = "dimension-2d")]
use acacia_audio_mixer::components::AudioSource2D;
#[cfg(feature = "dimension-3d")]
use acacia_audio_mixer::components::AudioSource3D;
use acacia_audio_mixer::config::AudioMixerSettings;
use acacia_audio_mixer::event::snapshot::AudioSnapshotLoader;
use acacia_audio_mixer::mixer::reclaim::{ReclaimReceiver, drain_reclaims};
#[cfg(feature = "dimension-2d")]
use acacia_audio_mixer::node_descriptors::register_audio_source_2d_descriptor;
#[cfg(feature = "dimension-3d")]
use acacia_audio_mixer::node_descriptors::register_audio_source_3d_descriptor;
use acacia_audio_mixer::state::RuntimeAudioCommand;
#[cfg(feature = "dimension-2d")]
use acacia_audio_spatial::AudioListener2D;
#[cfg(feature = "dimension-3d")]
use acacia_audio_spatial::AudioListener3D;
#[cfg(feature = "dimension-2d")]
use acacia_audio_spatial::spatial::listeners::descriptors::register_audio_listener_2d_descriptor;
#[cfg(feature = "dimension-3d")]
use acacia_audio_spatial::spatial::listeners::descriptors::register_audio_listener_3d_descriptor;
use acacia_audio_voice::stream::diagnostics::AudioDiagnostics;

#[cfg(any(feature = "physics-2d", feature = "physics-3d"))]
mod geometry;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
mod listener_sync;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
pub(crate) mod source_start;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
mod spatial_systems;
#[cfg(all(test, feature = "dimension-2d", feature = "dimension-3d"))]
use spatial_systems::{AudioCleanupScratch, audio_source_cleanup, audio_source_spatial_update, update_source_spatial};

mod mix;
mod mixer_settings;
pub mod output;
mod output_mode;
mod reflect;
mod spatial;
pub mod spawn;
mod sync;
mod zone_overrides;
pub(crate) use mixer_settings::apply_event_settings;
pub use output_mode::switch_audio_output_mode;
pub use spawn::AudioSpawnOptions;
#[cfg(feature = "dimension-2d")]
pub use spawn::spawn_2d;
#[cfg(feature = "dimension-3d")]
pub use spawn::spawn_3d;
mod process;
#[cfg(not(target_arch = "wasm32"))]
mod recovery;
mod runtime;
pub use output::switch_audio_output_device;
use process::process_lifetime_audio_runtime;
use runtime::{drain_audio_reclaims, drain_no_output_audio_commands};

pub struct AudioPlugin;

pub struct AudioPluginWithoutOutput;

#[derive(Clone, Copy, PartialEq, Eq)]
enum RuntimeOwnership {
    ProcessLifetime,
    Application,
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
        process::retire_runtime(&self.control, self.generation);
    }
}

/// An application-owned runtime, initially in manual mode.
struct ApplicationAudioRuntime {
    output: Option<OutputLifetime>,
    #[cfg(not(target_arch = "wasm32"))]
    control: AudioRuntimeControl,
    #[cfg(not(target_arch = "wasm32"))]
    recovery: Mutex<recovery::Recovery>,
}
impl acacia_ecs::Resource for ApplicationAudioRuntime {}

impl Drop for ApplicationAudioRuntime {
    fn drop(&mut self) {
        self.output.take();
        #[cfg(not(target_arch = "wasm32"))]
        self.control.shutdown_streams();
    }
}

#[derive(Clone)]
struct AudioRuntimeHandles {
    command_tx: RuntimeSender<RuntimeAudioCommand>,
    clock: Arc<DspClock>,
    diagnostics: AudioDiagnostics,
    reclaim_rx: ReclaimReceiver,
    runtime_control: AudioRuntimeControl,
    generation: u64,
    effective_config: AudioMixerSettings,
    output: Option<acacia_audio_io::AudioOutputFormat>,
    output_error: Option<String>,
}

impl AudioPlugin {
    pub fn without_output() -> AudioPluginWithoutOutput {
        AudioPluginWithoutOutput
    }
}

impl Plugin for AudioPlugin {
    fn build(&self, app: &mut App) {
        build_audio_plugin(app, RuntimeOwnership::ProcessLifetime);
    }
}

impl Plugin for AudioPluginWithoutOutput {
    fn build(&self, app: &mut App) {
        build_audio_plugin(app, RuntimeOwnership::Application);
    }
}

fn build_audio_plugin(app: &mut App, output_mode: RuntimeOwnership) {
    #[cfg(feature = "dimension-3d")]
    {
        let source = app.world.register_component::<AudioSource3D>("AudioSource3D");
        app.world
            .register_clone_observer_once(source, clear_cloned_voices::<AudioSource3D>);
    }
    #[cfg(feature = "dimension-3d")]
    app.world.register_component::<AudioListener3D>("AudioListener3D");
    #[cfg(feature = "dimension-2d")]
    {
        let source = app.world.register_component::<AudioSource2D>("AudioSource2D");
        app.world
            .register_clone_observer_once(source, clear_cloned_voices::<AudioSource2D>);
    }
    #[cfg(feature = "dimension-2d")]
    app.world.register_component::<AudioListener2D>("AudioListener2D");
    #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
    register_audio_node_components(app);
    zone_overrides::ZoneOverrides::register(&mut app.world);

    if app.world.get_resource::<AudioMixerSettings>().is_none() {
        app.register_settings::<AudioMixerSettings>();
    }

    if app.world.get_resource::<AudioAssetLoadersRegistered>().is_none() {
        let mut server = app
            .world
            .get_resource_mut::<AssetServer>()
            .expect("AudioPlugin requires AssetLoaderPlugin to be installed first");
        // The `expect` above is the real precondition and stays in every
        // shape: AudioPlugin needs the asset server whether or not this build
        // can decode anything, since a clip may arrive already decoded.
        server.register_loader(AudioEventLoader);
        server.register_loader(acacia_audio_device::source_graph::SourceGraphLoader);
        server.register_loader(AudioSnapshotLoader);
        server.register_loader(acacia_audio_event_model::schema::AudioStateGroupLoader);
        server.register_loader(acacia_audio_event_model::schema::AudioSurfaceMaterialLoader);
        server.register_loader(acacia_audio_event_model::schema::AudioConversionProfileLoader);
        server.register_loader(acacia_audio_event_model::schema::AudioLanguageVariantsLoader);
        server.register_loader(acacia_audio_event_model::schema::AudioReflectSettingsLoader);
        server.register_loader(acacia_audio_event_model::schema::MidiSamplerDocumentLoader);
        #[cfg(feature = "wav")]
        server.register_loader(WavLoader);
        #[cfg(feature = "vorbis")]
        server.register_loader(VorbisLoader);
        #[cfg(feature = "flac")]
        server.register_loader(SymphoniaLoader::new(acacia_audio_core::AudioCodec::Flac));
        #[cfg(feature = "mp3")]
        server.register_loader(SymphoniaLoader::new(acacia_audio_core::AudioCodec::Mp3));
        #[cfg(feature = "opus")]
        server.register_loader(OpusLoader);
        #[cfg(feature = "qoa")]
        server.register_loader(QoaLoader);
        app.add_resource(AudioAssetLoadersRegistered);
    }

    let config = app.world.resource::<AudioMixerSettings>().clone();
    // What a loaded file opened stands on the mix this build replaces.
    acacia_audio_device::plugin::mixer_settings::release_output_rows(&mut app.world);
    let mut effective_config = match app.world.get_resource::<Audio>() {
        Some(audio) if AudioState::of(&audio).runtime_config_is_frozen() => {
            AudioState::of(&audio).runtime_config().clone()
        }
        _ => config.clone(),
    };
    let mut process_lifecycle = None;

    if app.world.get_resource::<Audio>().is_none() {
        let runtime = audio_runtime(app, &config, output_mode);
        effective_config = runtime.effective_config;
        if output_mode == RuntimeOwnership::ProcessLifetime {
            process_lifecycle = Some((runtime.runtime_control.clone(), runtime.generation));
        }
        app.add_resource(
            AudioState::from_runtime(
                runtime.command_tx,
                Arc::clone(&runtime.clock),
                runtime.diagnostics,
                runtime.reclaim_rx,
                runtime.runtime_control,
                runtime.generation,
                output_mode == RuntimeOwnership::ProcessLifetime,
                &effective_config,
            )
            .expect("audio runtime control storage")
            .into_audio(),
        );
        app.add_resource(AudioClock::from_dsp(runtime.clock));
        AudioState::of_mut(&mut app.world.resource_mut::<Audio>()).set_output_format(runtime.output);
        AudioState::of_mut(&mut app.world.resource_mut::<Audio>()).set_output_error(runtime.output_error);
    } else if output_mode == RuntimeOwnership::ProcessLifetime
        && app.world.get_resource::<ApplicationAudioRuntime>().is_some()
    {
        let runtime = audio_runtime(app, &config, output_mode);
        effective_config = runtime.effective_config;
        process_lifecycle = Some((runtime.runtime_control.clone(), runtime.generation));
        if let Some(mut audio) = app.world.get_resource_mut::<Audio>() {
            let state = AudioState::of_mut(&mut audio);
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
            state.set_output_format(runtime.output);
            state.set_output_error(runtime.output_error);
        }
        if let Some(mut audio_clock) = app.world.get_resource_mut::<AudioClock>() {
            *audio_clock = AudioClock::from_dsp(runtime.clock);
        } else {
            app.add_resource(AudioClock::from_dsp(runtime.clock));
        }
        #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
        {
            spatial_systems::clear_source_instances(&mut app.world);
            if let Some(mut cache) = app
                .world
                .get_resource_mut::<acacia_audio_device::state::AudioSourceVelocityCache>()
            {
                cache.voice_updates_internal().clear();
            }
        }
        app.world.remove_resource::<ApplicationAudioRuntime>();
    } else if output_mode == RuntimeOwnership::ProcessLifetime {
        process_lifecycle = AudioState::of(&app.world.resource::<Audio>()).runtime_lifecycle();
    }

    refresh_audio_mixer_state_with_config(&mut app.world, &effective_config);
    AudioState::of_mut(&mut app.world.resource_mut::<Audio>()).set_soundfield_order_cap(config.ambisonic_order);
    if let Some((control, generation)) = process_lifecycle {
        register_process_audio_lifecycle(app, control, generation);
    }

    if let Some(clock) = app
        .world
        .get_resource::<AudioClock>()
        .map(|audio_clock| Arc::clone(&audio_clock.dsp()))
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

    if app.world.get_resource::<crate::AudioEvents>().is_none() {
        let events = crate::AudioEvents::new(AudioState::of(&app.world.resource::<Audio>()), 512, 0x6163_6163_6961)
            .expect("audio event controller");
        app.add_resource(events);
    }
    mixer_settings::install_bus_bindings(&mut app.world);
    acacia_audio_device::plugin::mixer_settings::install_concurrency(&mut app.world);
    acacia_audio_device::plugin::mixer_settings::install_output_rows(&mut app.world);
    if app.schedule.insert_marker::<AudioSystemsRegistered>() {
        acacia_audio_device::notices::register_notice_events(&mut app.world);
        #[cfg(feature = "native-scripts")]
        app.add_exclusive_system(
            acacia_ecs::Phase::EarlyUpdate,
            crate::event::script_callbacks::audio_script_callbacks,
        );
        app.add_system(acacia_ecs::Phase::EarlyUpdate, crate::session::audio_session_watch);
        if app.world.get_resource::<acacia_audio_io::AudioDevices>().is_none() {
            app.add_resource(acacia_audio_io::AudioDevices::default());
        }
        app.add_system(
            acacia_ecs::Phase::EarlyUpdate,
            acacia_audio_device::notices::audio_device_watch,
        );
        app.add_system(acacia_ecs::Phase::EarlyUpdate, output::audio_output_switch);
        if app.world.get_resource::<acacia_audio_io::AudioInput>().is_none() {
            app.add_resource(acacia_audio_io::AudioInput::default());
        }
        app.add_system(
            acacia_ecs::Phase::EarlyUpdate,
            acacia_audio_device::notices::audio_input_watch,
        );
        app.add_system(acacia_ecs::Phase::Update, crate::event::systems::audio_event_update);
        app.add_system(acacia_ecs::Phase::Update, crate::event::forward::audio_notice_forward);
        app.add_system(
            acacia_ecs::Phase::LateUpdate,
            crate::event::systems::audio_concurrency_flush,
        );
        #[cfg(target_arch = "wasm32")]
        app.add_system(acacia_ecs::Phase::EarlyUpdate, audio_stream_pump);
        #[cfg(feature = "convolution")]
        app.add_system(
            acacia_ecs::Phase::EarlyUpdate,
            acacia_audio_device::mixer::audio_impulse_response_update,
        );
        app.add_system(
            acacia_ecs::Phase::LateUpdate,
            crate::event::systems::audio_snapshot_update,
        );
        app.add_system(acacia_ecs::Phase::LateUpdate, drain_no_output_audio_commands);
        app.add_system(acacia_ecs::Phase::LateUpdate, drain_audio_reclaims);
        app.add_system(acacia_ecs::Phase::PostRender, drain_no_output_audio_commands);
        app.add_system(acacia_ecs::Phase::PostRender, drain_audio_reclaims);
        app.add_system(
            acacia_ecs::Phase::EarlyUpdate,
            acacia_audio_device::mixer::audio_pcm_update,
        );
        #[cfg(feature = "script-bridge")]
        if app
            .world
            .get_resource::<acacia_audio_pcm::managed::ManagedSubscriptions>()
            .is_none()
        {
            app.add_resource(acacia_audio_pcm::managed::ManagedSubscriptions::default());
        }
        #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
        spatial_systems::install_systems(app);
        sync::install_sync(app);
        mix::install_mix(app);
        reflect::install_reflect(app);
        output::install_output(app);
        acacia_inspection::register_provider(
            &mut app.world,
            acacia_inspection::InspectionProviderFactory(crate::inspection::audio_inspection_provider),
        );
    }
}

#[cfg(target_arch = "wasm32")]
fn audio_stream_pump(audio: Option<acacia_ecs::ResMut<'_, Audio>>) {
    if let Some(mut audio) = audio {
        AudioState::of_mut(&mut audio).pump_streams();
    }
}

fn register_process_audio_lifecycle(app: &mut App, control: AudioRuntimeControl, generation: u64) {
    if let Some(mut lifecycle) = app.world.get_resource_mut::<ProcessAudioRuntimeLifecycle>() {
        if lifecycle.generation != generation || !lifecycle.control.is_same_runtime(&control) {
            process::retire_runtime(&lifecycle.control, lifecycle.generation);
        }
        lifecycle.control = control;
        lifecycle.generation = generation;
        return;
    }
    app.add_resource(ProcessAudioRuntimeLifecycle { control, generation });
    app.add_shutdown_hook("audio-reclaims", |world| {
        if let Some(audio) = world.get_resource::<Audio>() {
            AudioState::of(&audio).request_stop_all();
        }
        if let Some(lifecycle) = world.get_resource::<ProcessAudioRuntimeLifecycle>() {
            process::retire_runtime(&lifecycle.control, lifecycle.generation);
        }
        Ok(())
    });
}

pub fn refresh_audio_mixer_state(world: &mut acacia_ecs::World) {
    let config = match world.get_resource::<Audio>() {
        Some(audio) if AudioState::of(&audio).runtime_config_is_frozen() => {
            AudioState::of(&audio).runtime_config().clone()
        }
        _ => world
            .get_resource::<AudioMixerSettings>()
            .map(|config| config.clone())
            .unwrap_or_default(),
    };
    refresh_audio_mixer_state_with_config(world, &config);
}

fn refresh_audio_mixer_state_with_config(world: &mut acacia_ecs::World, config: &AudioMixerSettings) {
    let mixer = {
        let Some(audio) = world.get_resource::<Audio>() else {
            return;
        };
        let state = AudioState::of(&audio);
        if let Some(processors) = world.get_resource::<acacia_audio_device::processor::AudioProcessors>() {
            state
                .bind_processors(&processors)
                .expect("shared audio processor registry");
        }
        AudioMixer::new(state.mixer_parts(), config).expect("validated audio mixer controls")
    };
    world.insert_resource(mixer.processors().clone());
    world.insert_resource(mixer);
}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
fn register_audio_node_components(app: &mut App) {
    if app.world.get_resource::<acacia_node::NodeComponentRegistry>().is_none() {
        app.world.insert_resource(acacia_node::NodeComponentRegistry::new());
    }
    let mut registry = app.world.resource_mut::<acacia_node::NodeComponentRegistry>();
    #[cfg(feature = "dimension-3d")]
    {
        register_audio_source_3d_descriptor(&mut registry);
        register_audio_listener_3d_descriptor(&mut registry);
    }
    #[cfg(feature = "dimension-2d")]
    {
        register_audio_source_2d_descriptor(&mut registry);
        register_audio_listener_2d_descriptor(&mut registry);
    }
}

fn audio_runtime(app: &mut App, config: &AudioMixerSettings, output_mode: RuntimeOwnership) -> AudioRuntimeHandles {
    match output_mode {
        RuntimeOwnership::ProcessLifetime => {
            process_lifetime_audio_runtime(config, app.world.get_resource::<Audio>().map(|audio| audio.memory()))
        }
        RuntimeOwnership::Application => {
            let mut config = config.clone();
            config.output_mode = acacia_audio_mixer::AudioOutputMode::Manual;
            let runtime_control = AudioRuntimeControl::new(Default::default());
            #[cfg(not(target_arch = "wasm32"))]
            runtime_control
                .output_selection_supported
                .store(true, std::sync::atomic::Ordering::Release);
            let generation = runtime_control.begin_generation();
            let diagnostics = AudioDiagnostics::default();
            let (output, resources) =
                acacia_audio_io::output::open_output(&config, diagnostics.clone(), runtime_control.clone(), None)
                    .expect("validated manual audio runtime");
            app.add_resource(ApplicationAudioRuntime {
                output: Some(output),
                #[cfg(not(target_arch = "wasm32"))]
                control: runtime_control.clone(),
                #[cfg(not(target_arch = "wasm32"))]
                recovery: Default::default(),
            });
            AudioRuntimeHandles {
                command_tx: resources.commands,
                clock: resources.clock,
                diagnostics,
                reclaim_rx: resources.reclaims,
                runtime_control,
                generation,
                effective_config: config,
                output: None,
                output_error: None,
            }
        }
    }
}

/// Stop every voice known to the ECS audio state and reset play-session
/// bookkeeping. Intended for editor play-mode teardown, where the process
/// mixer outlives the schedule that created the voices.
pub fn stop_active_audio_voices(world: &mut acacia_ecs::World) -> usize {
    if let Some(mut events) = world.get_resource_mut::<crate::AudioEvents>() {
        let _ = events.stop_all(AudioFade::IMMEDIATE);
    }
    let mut attempted = HashSet::new();
    let mut stopped = HashSet::new();

    if let Some(mut audio) = world.get_resource_mut::<Audio>() {
        let state = AudioState::of_mut(&mut audio);
        let mut voice_ids: Vec<AudioVoiceId> = state.tracked_audio_sources.values().flatten().copied().collect();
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

/// A cloned audio source starts without voices. The voices it was copied
/// with stay the original's, so stopping the copy cannot stop or free them.
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
fn clear_cloned_voices<T>(world: &mut acacia_ecs::World, _source: acacia_core::Entity, cloned: acacia_core::Entity)
where
    T: acacia_audio_mixer::components::AudioSourceComponent,
{
    if let Some(mut source) = world.get_component_mut::<T>(cloned) {
        source.settings_mut().instances.clear();
    }
}

fn stop_voice_once(state: &mut AudioState, attempted: &mut HashSet<AudioVoiceId>, voice_id: AudioVoiceId) -> bool {
    if !attempted.insert(voice_id) {
        return false;
    }

    if state.stop(voice_id, AudioFade::IMMEDIATE).is_err() {
        return false;
    }
    state.voice_pool.free(voice_id);
    true
}

#[cfg(all(test, feature = "dimension-2d", feature = "dimension-3d"))]
#[path = "tests/plugin/mod.rs"]
mod tests;
