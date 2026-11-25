use acacia_audio_bank::AudioBanksInternal as _;
use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_mixer::state::AudioCommandSender;
use acacia_audio_voice::stream::diagnostics::AudioDiagnosticsInternal;
use acacia_audio_voice::voice::monitor::VoiceMonitorInternal;
use acacia_audio_voice::voice::pool::VoicePoolInternal;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use acacia_core::Entity;
use crossbeam_channel::Sender;
use glam::Vec3;

use acacia_audio_clock::DspClock;
use acacia_audio_clock::transport::RuntimeSender;
use acacia_audio_core::VoiceId;
use acacia_audio_io::runtime_control::AudioRuntimeControl;
use acacia_audio_mixer::command::AudioCommand;
use acacia_audio_mixer::config::AudioConfig;
use acacia_audio_mixer::mixer::reclaim::{ReclaimReceiver, drain_reclaims};
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_audio_spatial::PreparedSpatialParams;
use acacia_audio_voice::stream::diagnostics::{AudioDiagnostics, AudioDiagnosticsSnapshot};
use acacia_audio_voice::voice::pool::VoicePool;

pub const AUDIO_TELEPORT_THRESHOLD: f32 = 100.0;
pub const AUDIO_MIN_VELOCITY_DT: f32 = 1e-6;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AudioSourceDomain {
    Source3D,
    Source2D,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AudioSourceKey {
    pub entity: Entity,
    pub domain: AudioSourceDomain,
}
test_access! {

/// Game-side facts about a playing voice that the mixer never reports back.
pub(crate) struct TrackedVoice {
    #[cfg(feature = "convolution")]
    pub(crate) preset_load: preset::loading::PresetLoad,
    pub(crate) reverb_level: f32,
    pub(crate) position: std::sync::Mutex<Option<Vec3>>,
    pub(crate) geometry: Option<acacia_audio_spatial::geometry::GeometryVoice>,
    pub(crate) listener_occlusion:
        std::sync::Mutex<[Option<acacia_audio_spatial::spatial::occlusion::OcclusionParams>; acacia_audio_spatial::spatial::listeners::MAX_LISTENERS]>,
    pub(crate) ambisonic: Option<std::sync::Mutex<acacia_audio_spatial::AmbisonicOptions>>,
#[cfg(feature="test-support")]
    /// What a fold returns the voice to; the mixer holds only the last swap.
    pub named_spatializer: Option<output::objects::NamedSpatializer>,
#[cfg(not(feature="test-support"))]
    /// What a fold returns the voice to; the mixer holds only the last swap.
    pub(crate) named_spatializer: Option<output::objects::NamedSpatializer>,
    pub(crate) mix_channels: u16,
    pub(crate) mix_matrix: Option<acacia_audio_core::PreparedMixMatrix>,
    pub(crate) listeners: std::sync::atomic::AtomicU16,
    pub(crate) ducking: acacia_audio_mixer::event::ducking::DuckingState,
    pub(crate) ducking_sent: f32,
    pub(crate) transition_source: Option<acacia_audio_voice::voice::scoring::VirtualVoice>,
    pub(crate) time_stretch: acacia_audio_voice::voice::time_stretch::TimeStretchOptions,
    pub(crate) time_stretch_format: Option<(u32, u16)>,
    pub(crate) time_stretch_prepared: bool,
    pub(crate) transpose_automation: acacia_audio_clock::clock::automation::AutomationTrack,
    pub(crate) modulators:
        [Option<acacia_audio_voice::voice::modulation::control::ModulatorSlot>; acacia_audio_voice::voice::modulation::MAX_MODULATORS],
    pub(crate) oscillator: Option<acacia_audio_voice::voice::oscillator::OscillatorOptions>,
    pub(crate) graph: Option<acacia_audio_source_graph::runtime::replacement_control::VoiceGraphControl>,
    pub(crate) granular: Option<granular::TrackedGranular>,
    pub(crate) midi: Option<midi::TrackedMidi>,
    pub(crate) tape_speed: f32,
    pub(crate) automation:
        [acacia_audio_clock::clock::automation::AutomationTrack; 2 + acacia_audio_voice::voice::routing::MAX_VOICE_SENDS],
    pub(crate) pcm: [Option<Arc<acacia_audio_pcm::Shared>>; acacia_audio_pcm::MAX_SUBSCRIPTIONS],
    pub(crate) monitor: acacia_audio_voice::voice::monitor::VoiceMonitor,
    pub(crate) sends: [Option<acacia_audio_voice::voice::routing::VoiceSend>; acacia_audio_voice::voice::routing::MAX_VOICE_SENDS],
    pub(crate) effect_order: acacia_audio_mixer::dsp::chain::EffectOrder,
    pub(crate) effects:
        [Option<crate::mixer::control::EffectControl>; acacia_audio_effects::MAX_EFFECTS],
    /// The clip behind the voice; a live stream has none.
    pub(crate) clip: Option<acacia_audio_core::AudioClip>,
    pub(crate) looping: bool,
    pub(crate) loop_region: Option<std::ops::Range<u64>>,
}
}

pub struct AudioState {
    processors: std::sync::OnceLock<crate::processor::AudioProcessors>,
    banks: crate::AudioBanks,
    reverb_zones: reverb_zones::ReverbZoneRegistry,
    #[cfg(feature = "test-support")]
    pub concurrency: crate::event::concurrency::SharedConcurrency,
    #[cfg(not(feature = "test-support"))]
    pub(crate) concurrency: crate::event::concurrency::SharedConcurrency,
    #[cfg(feature = "convolution")]
    pending_voice_impulses: std::collections::BTreeMap<
        (u32, usize),
        crate::mixer::control::impulse_response::PendingImpulse,
    >,
    spatializers: spatializers::Spatializers,
    #[cfg(feature = "test-support")]
    pub tracked_voices: acacia_audio_core::memory::table::Table<VoiceId, TrackedVoice>,
    #[cfg(not(feature = "test-support"))]
    tracked_voices: acacia_audio_core::memory::table::Table<VoiceId, TrackedVoice>,
    command_tx: AudioCommandSender,
    command_capture: Arc<acacia_audio_capture::CaptureSlot>,
    /// Musical deadlines share this sink, so scheduling one never allocates.
    deadline_sink: Arc<acacia_audio_mixer::state::command_sink::CommandSink>,
    pub voice_pool: VoicePool,
    pub tracked_audio_sources: AudioSourceTracking,
    #[cfg(feature = "test-support")]
    pub source_poses:
        acacia_audio_core::memory::table::Table<AudioSourceKey, source_pose::SourcePose>,
    #[cfg(not(feature = "test-support"))]
    pub(crate) source_poses:
        acacia_audio_core::memory::table::Table<AudioSourceKey, source_pose::SourcePose>,
    diagnostics: AudioDiagnostics,
    reclaim_rx: ReclaimReceiver,
    clock: Arc<DspClock>,
    master_volume: f32,
    speed_of_sound: f32,
    runtime_control: Option<AudioRuntimeControl>,
    runtime_generation: u64,
    runtime_config: AudioConfig,
    runtime_config_frozen: bool,
    streams: Option<Arc<acacia_audio_voice::stream::worker::StreamDriver>>,
    output: Option<acacia_audio_io::output::AudioOutputFormat>,
    /// A device asked for and not yet applied: `Some(None)` is the host
    /// default.
    pending_output_device: Option<output::OutputRequest>,
    pending_output_mode: Option<acacia_audio_mixer::AudioOutputMode>,
    output_error: Option<String>,
    #[cfg(feature = "test-support")]
    pub lanes: AudioLaneStates,
    #[cfg(not(feature = "test-support"))]
    pub(crate) lanes: AudioLaneStates,
}
test_access! {

/// State owned by each audio domain, added in `state/<domain>.rs`.
#[derive(Default)]
pub(crate) struct AudioLaneStates {
    pub(crate) spatial: spatial::SpatialState,
    pub(crate) reflect: reflect::ReflectState,
    pub(crate) delivery: delivery::DeliveryState,
    #[cfg(feature = "test-support")]
    pub output: output::OutputState,
    #[cfg(not(feature = "test-support"))]
    pub(crate) output: output::OutputState,
}
}

impl AudioState {
    pub fn new(command_tx: Sender<AudioCommand>, config: &AudioConfig) -> Self {
        let diagnostics = AudioDiagnostics::default();
        let reclaim_rx = ReclaimReceiver::empty();
        let clock = Arc::new(DspClock::new(config.sample_rate));
        Self::build(
            acacia_audio_mixer::state::AudioCommandSender::Direct(command_tx),
            clock,
            diagnostics,
            reclaim_rx,
            None,
            0,
            false,
            config,
        )
        .expect("new unlimited audio memory budget")
    }

    #[allow(clippy::too_many_arguments)]
    fn build(
        command_tx: AudioCommandSender,
        clock: Arc<DspClock>,
        diagnostics: AudioDiagnostics,
        reclaim_rx: ReclaimReceiver,
        runtime_control: Option<AudioRuntimeControl>,
        runtime_generation: u64,
        runtime_config_frozen: bool,
        config: &AudioConfig,
    ) -> Result<Self, acacia_audio_core::AudioError> {
        acacia_audio_mixer::config::register_runtime_apply(crate::plugin::apply_mixer_settings);
        let memory = runtime_control
            .as_ref()
            .map(|control| control.memory.clone())
            .unwrap_or_default();
        let voice_pool = VoicePool::with_memory(
            (config.virtual_voices as usize).clamp(
                1,
                acacia_audio_mixer::mixer::voice_table::MAX_VIRTUAL_VOICES,
            ),
            memory.clone(),
        );
        let concurrency =
            crate::event::concurrency::SharedConcurrency::new(Arc::clone(&clock), &memory)?;
        let command_capture = Arc::default();
        let deadline_sink = Arc::new(command_sink::build_sink(
            &command_tx,
            &diagnostics,
            runtime_control.as_ref(),
            runtime_generation,
            &clock,
            memory.clone(),
            &command_capture,
        ));
        Ok(Self {
            processors: Default::default(),
            command_tx,
            command_capture,
            deadline_sink,
            banks: crate::AudioBanks::new(memory),
            reverb_zones: Default::default(),
            concurrency,
            tracked_voices: Default::default(),
            #[cfg(feature = "convolution")]
            pending_voice_impulses: Default::default(),
            spatializers: Default::default(),
            voice_pool,
            tracked_audio_sources: AudioSourceTracking::default(),
            source_poses: Default::default(),
            diagnostics,
            reclaim_rx,
            clock,
            master_volume: 1.0,
            speed_of_sound: config.speed_of_sound,
            runtime_control,
            runtime_generation,
            runtime_config: config.clone(),
            runtime_config_frozen,
            streams: None,
            output: None,
            pending_output_device: None,
            pending_output_mode: None,
            output_error: None,
            lanes: Default::default(),
        })
    }

    // A refused command goes back to the caller with its payload intact.
    #[allow(clippy::result_large_err)]
    pub fn try_send(&self, command: AudioCommand) -> Result<(), AudioCommand> {
        let position = geometry::position_update(&command);
        let concurrency = concurrency::ConcurrencyControl::from_command(&command);
        let result = command_sink::send_command(
            &self.command_tx,
            &self.diagnostics,
            self.runtime_control.as_ref(),
            self.runtime_generation,
            &self.clock,
            &self.command_capture,
            command,
        );
        if result.is_ok() {
            if let Some((voice, position)) = position
                && let Some(tracked) = self.tracked_voices.get(&voice)
            {
                *tracked
                    .position
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner) = position;
            }
            if let Some(concurrency) = concurrency {
                concurrency.apply(self);
            }
        }
        result
    }

    pub fn request_stop_all(&self) -> bool {
        let Some(control) = &self.runtime_control else {
            return false;
        };
        control.retire(self.runtime_generation);
        control.current_generation() != self.runtime_generation
    }

    /// Reset render, stream and voice-effect costs. Lifetime diagnostic counters
    /// are preserved. Reset the AudioMixer separately to include bus costs.
    pub fn reset_costs(&self) {
        self.diagnostics.reset_costs();
        for voice in self.tracked_voices.values() {
            for effect in voice.monitor.effect_meters() {
                effect.cost.reset();
            }
        }
    }

    pub fn diagnostics(&self) -> AudioDiagnosticsSnapshot {
        self.diagnostics.snapshot()
    }

    /// Bank ownership and sample budgets survive device/runtime replacement.
    pub fn banks(&self) -> &crate::AudioBanks {
        &self.banks
    }

    pub fn memory(&self) -> acacia_audio_core::AudioMemory {
        self.banks.memory()
    }

    /// Output activation observed from the browser context clock, updated every 100 ms.
    /// Native output is active once the stream starts; states without output report false.
    pub fn web_autoplay_resumed(&self) -> bool {
        self.runtime_control
            .as_ref()
            .is_some_and(|control| control.autoplay_resumed.load(Ordering::Acquire))
    }
    /// Shared DSP clock for constructing a matching `BeatClock` when managing
    /// an `AudioState` directly, outside `AudioPlugin`.
    pub fn clock_handle(&self) -> Arc<DspClock> {
        Arc::clone(&self.clock)
    }
}

impl acacia_ecs::Resource for AudioState {}

#[cfg(feature = "test-support")]
pub mod ambisonics;

#[cfg(not(feature = "test-support"))]
mod ambisonics;

#[cfg(feature = "test-support")]
pub mod automation;

#[cfg(not(feature = "test-support"))]
mod automation;

#[cfg(feature = "test-support")]
pub mod channel_mix;

#[cfg(not(feature = "test-support"))]
mod channel_mix;

#[cfg(feature = "test-support")]
pub mod command_capture;

#[cfg(not(feature = "test-support"))]
mod command_capture;

pub mod concurrency;

#[cfg(feature = "test-support")]
pub mod delivery;

#[cfg(not(feature = "test-support"))]
mod delivery;

#[cfg(feature = "test-support")]
pub mod effects;

#[cfg(not(feature = "test-support"))]
mod effects;

pub mod geometry;

#[cfg(feature = "test-support")]
pub mod granular;

#[cfg(not(feature = "test-support"))]
mod granular;

pub mod inspection;

#[cfg(feature = "test-support")]
pub mod listeners;

#[cfg(not(feature = "test-support"))]
mod listeners;

#[cfg(feature = "test-support")]
pub mod midi;

#[cfg(not(feature = "test-support"))]
mod midi;

pub mod mix;

pub mod modulation;

#[cfg(feature = "test-support")]
pub mod oscillator;

#[cfg(not(feature = "test-support"))]
pub(crate) mod oscillator;

pub mod output;

pub mod pcm;

pub mod play;

pub mod source_graph;

pub mod source_pose;

pub mod source_tracking;

pub use source_tracking::AudioSourceTracking;
#[cfg(any(test, feature = "test-support"))]
#[path = "tests/support/source_tracking.rs"]
pub mod source_tracking_support;
#[cfg(any(test, feature = "test-support"))]
pub use source_tracking_support::track_source;

#[cfg(feature = "test-support")]
pub mod playback;

#[cfg(not(feature = "test-support"))]
mod playback;

#[cfg(feature = "test-support")]
pub mod playhead;

#[cfg(not(feature = "test-support"))]
mod playhead;

#[cfg(feature = "test-support")]
pub mod preset;

#[cfg(not(feature = "test-support"))]
mod preset;

pub mod reflect;

#[cfg(feature = "test-support")]
pub mod reverb_zones;

#[cfg(not(feature = "test-support"))]
mod reverb_zones;

#[cfg(feature = "test-support")]
pub mod routing;

#[cfg(not(feature = "test-support"))]
mod routing;

pub mod spatial;

#[cfg(feature = "test-support")]
pub mod stream;

#[cfg(not(feature = "test-support"))]
mod stream;

#[cfg(feature = "test-support")]
pub mod tape;

#[cfg(not(feature = "test-support"))]
mod tape;

#[cfg(feature = "test-support")]
pub mod time_stretch;

#[cfg(not(feature = "test-support"))]
mod time_stretch;

mod session;

#[cfg(test)]
#[path = "tests/state/mod.rs"]
pub(crate) mod tests;

pub mod command_sink;

pub mod processors;

#[cfg(feature = "test-support")]
pub mod spatializers;

#[cfg(not(feature = "test-support"))]
mod spatializers;

pub trait AudioStateInternal: Sized {
    fn drain_reclaims(&self) -> usize;

    #[allow(clippy::too_many_arguments)]
    fn from_runtime(
        command_tx: RuntimeSender<acacia_audio_mixer::state::RuntimeAudioCommand>,
        clock: Arc<DspClock>,
        diagnostics: AudioDiagnostics,
        reclaim_rx: ReclaimReceiver,
        runtime_control: AudioRuntimeControl,
        runtime_generation: u64,
        runtime_config_frozen: bool,
        config: &AudioConfig,
    ) -> Result<Self, acacia_audio_core::AudioError>;

    #[allow(clippy::too_many_arguments)]
    fn replace_runtime(
        &mut self,
        command_tx: RuntimeSender<acacia_audio_mixer::state::RuntimeAudioCommand>,
        clock: Arc<DspClock>,
        diagnostics: AudioDiagnostics,
        reclaim_rx: ReclaimReceiver,
        runtime_control: AudioRuntimeControl,
        runtime_generation: u64,
        runtime_config_frozen: bool,
        config: &AudioConfig,
    );

    fn runtime_config(&self) -> &AudioConfig;

    fn runtime_config_is_frozen(&self) -> bool;

    fn runtime_lifecycle(&self) -> Option<(AudioRuntimeControl, u64)>;
}

impl AudioStateInternal for AudioState {
    fn drain_reclaims(&self) -> usize {
        drain_reclaims(&self.reclaim_rx)
    }

    #[allow(clippy::too_many_arguments)]
    fn from_runtime(
        command_tx: RuntimeSender<acacia_audio_mixer::state::RuntimeAudioCommand>,
        clock: Arc<DspClock>,
        diagnostics: AudioDiagnostics,
        reclaim_rx: ReclaimReceiver,
        runtime_control: AudioRuntimeControl,
        runtime_generation: u64,
        runtime_config_frozen: bool,
        config: &AudioConfig,
    ) -> Result<Self, acacia_audio_core::AudioError> {
        Self::build(
            acacia_audio_mixer::state::AudioCommandSender::Runtime(command_tx),
            clock,
            diagnostics,
            reclaim_rx,
            Some(runtime_control),
            runtime_generation,
            runtime_config_frozen,
            config,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn replace_runtime(
        &mut self,
        command_tx: RuntimeSender<acacia_audio_mixer::state::RuntimeAudioCommand>,
        clock: Arc<DspClock>,
        diagnostics: AudioDiagnostics,
        reclaim_rx: ReclaimReceiver,
        runtime_control: AudioRuntimeControl,
        runtime_generation: u64,
        runtime_config_frozen: bool,
        config: &AudioConfig,
    ) {
        debug_assert!(self.memory().is_same(&runtime_control.memory));
        self.command_capture.retire();
        self.command_capture = Arc::default();
        self.retire_monitors();
        self.streams = None;
        self.command_tx = acacia_audio_mixer::state::AudioCommandSender::Runtime(command_tx);
        {
            let mut concurrency = self.concurrency.lock();
            concurrency.rebase_clock(
                self.clock.current_samples(),
                self.clock.sample_rate(),
                clock.current_samples(),
                clock.sample_rate(),
            );
            concurrency.clock = Arc::clone(&clock);
            concurrency.reset_listeners();
        }
        self.clock = clock;
        self.diagnostics = diagnostics;
        self.reclaim_rx = reclaim_rx;
        self.voice_pool = VoicePool::with_memory(
            (config.virtual_voices as usize).clamp(
                1,
                acacia_audio_mixer::mixer::voice_table::MAX_VIRTUAL_VOICES,
            ),
            runtime_control.memory.clone(),
        );
        self.tracked_audio_sources.clear();
        self.reverb_zones.clear();
        self.source_poses.clear();
        self.master_volume = 1.0;
        self.speed_of_sound = config.speed_of_sound;
        self.runtime_control = Some(runtime_control);
        self.runtime_generation = runtime_generation;
        self.runtime_config = config.clone();
        self.runtime_config_frozen = runtime_config_frozen;
        self.pending_output_device = None;
        self.pending_output_mode = None;
        self.deadline_sink = Arc::new(self.command_sink());
    }

    fn runtime_config(&self) -> &AudioConfig {
        &self.runtime_config
    }

    fn runtime_config_is_frozen(&self) -> bool {
        self.runtime_config_frozen
    }

    fn runtime_lifecycle(&self) -> Option<(AudioRuntimeControl, u64)> {
        self.runtime_control
            .clone()
            .map(|control| (control, self.runtime_generation))
    }
}

pub mod source_velocity;
pub use source_velocity::{AudioSourceVelocityCache, velocity_from_delta};
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
pub use source_velocity::{AudioSourceVelocityCacheAccessInternal, CachedVoiceUpdate};

pub trait AudioStateWebInternal: Sized {
    #[cfg(target_arch = "wasm32")]
    fn pump_streams(&mut self);
}

impl AudioStateWebInternal for AudioState {
    #[cfg(target_arch = "wasm32")]
    fn pump_streams(&mut self) {
        if let Some(streams) = &mut self.streams {
            streams.pump();
        }
    }
}
