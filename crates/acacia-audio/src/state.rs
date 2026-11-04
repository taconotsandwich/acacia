use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use acacia_core::Entity;
use crossbeam_channel::Sender;
use glam::Vec3;

use crate::VoiceId;
use crate::clock::DspClock;
use crate::command::AudioCommand;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use crate::command::PreparedSpatialParams;
use crate::config::AudioConfig;
use crate::mixer::diagnostics::{AudioDiagnostics, AudioDiagnosticsSnapshot};
use crate::mixer::reclaim::{ReclaimReceiver, drain_reclaims};
use crate::transport::{RuntimeMailbox, RuntimeSender};
use crate::voice::pool::VoicePool;

pub const AUDIO_TELEPORT_THRESHOLD: f32 = 100.0;
pub const AUDIO_MIN_VELOCITY_DT: f32 = 1e-6;

pub struct AudioClock(pub Arc<DspClock>);

impl acacia_ecs::Resource for AudioClock {}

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

/// Game-side facts about a playing voice that the mixer never reports back.
pub(crate) struct TrackedVoice {
    #[cfg(feature = "convolution")]
    pub(crate) preset_load: preset::loading::PresetLoad,
    pub(crate) reverb_level: f32,
    pub(crate) position: std::sync::Mutex<Option<Vec3>>,
    pub(crate) geometry: Option<crate::geometry::GeometryVoice>,
    pub(crate) listener_occlusion:
        std::sync::Mutex<[Option<crate::OcclusionParams>; crate::MAX_LISTENERS]>,
    pub(crate) ambisonic: Option<std::sync::Mutex<crate::AmbisonicOptions>>,
    /// What a fold returns the voice to; the mixer holds only the last swap.
    pub(crate) named_spatializer: Option<output::objects::NamedSpatializer>,
    pub(crate) mix_channels: u16,
    pub(crate) mix_matrix: Option<crate::PreparedMixMatrix>,
    pub(crate) listeners: std::sync::atomic::AtomicU16,
    pub(crate) ducking: crate::event::ducking::DuckingState,
    pub(crate) ducking_sent: f32,
    pub(crate) transition_source: Option<crate::voice::scoring::VirtualVoice>,
    pub(crate) time_stretch: crate::TimeStretchOptions,
    pub(crate) time_stretch_format: Option<(u32, u16)>,
    pub(crate) time_stretch_prepared: bool,
    pub(crate) transpose_automation: crate::clock::automation::AutomationTrack,
    pub(crate) modulators:
        [Option<crate::voice::modulation::control::ModulatorSlot>; crate::MAX_MODULATORS],
    pub(crate) oscillator: Option<crate::OscillatorOptions>,
    pub(crate) graph: Option<crate::source_graph::runtime::replacement_control::VoiceGraphControl>,
    pub(crate) granular: Option<granular::TrackedGranular>,
    pub(crate) midi: Option<midi::TrackedMidi>,
    pub(crate) tape_speed: f32,
    pub(crate) automation:
        [crate::clock::automation::AutomationTrack; 2 + crate::voice::routing::MAX_VOICE_SENDS],
    pub(crate) pcm: [Option<Arc<crate::pcm::Shared>>; crate::pcm::MAX_SUBSCRIPTIONS],
    pub(crate) monitor: crate::VoiceMonitor,
    pub(crate) sends: [Option<crate::VoiceSend>; crate::voice::routing::MAX_VOICE_SENDS],
    pub(crate) effect_order: crate::dsp::chain::EffectOrder,
    pub(crate) effects:
        [Option<crate::mixer::control::EffectControl>; crate::dsp::chain::MAX_EFFECTS],
    /// The clip behind the voice; a live stream has none.
    pub(crate) clip: Option<crate::AudioClip>,
    pub(crate) looping: bool,
    pub(crate) loop_region: Option<std::ops::Range<u64>>,
}

pub struct AudioState {
    processors: std::sync::OnceLock<crate::processor::AudioProcessors>,
    banks: crate::AudioBanks,
    reverb_zones: reverb_zones::ReverbZoneRegistry,
    pub(crate) concurrency: crate::event::concurrency::SharedConcurrency,
    #[cfg(feature = "convolution")]
    pending_voice_impulses: std::collections::BTreeMap<
        (u32, usize),
        crate::mixer::control::impulse_response::PendingImpulse,
    >,
    spatializers: spatializers::Spatializers,
    tracked_voices: crate::memory::table::Table<VoiceId, TrackedVoice>,
    command_tx: AudioCommandSender,
    command_capture: Arc<crate::command_capture::CaptureSlot>,
    pub voice_pool: VoicePool,
    pub tracked_audio_sources: AudioSourceTracking,
    pub(crate) source_poses: crate::memory::table::Table<AudioSourceKey, source_pose::SourcePose>,
    diagnostics: AudioDiagnostics,
    reclaim_rx: ReclaimReceiver,
    clock: Arc<DspClock>,
    master_volume: f32,
    speed_of_sound: f32,
    runtime_control: Option<AudioRuntimeControl>,
    runtime_generation: u64,
    runtime_config: AudioConfig,
    runtime_config_frozen: bool,
    streams: Option<Arc<crate::stream::worker::StreamDriver>>,
    output: Option<crate::output::AudioOutputFormat>,
    /// A device asked for and not yet applied: `Some(None)` is the host
    /// default.
    pending_output_device: Option<output::OutputRequest>,
    pending_output_mode: Option<crate::AudioOutputMode>,
    output_error: Option<String>,
    #[allow(dead_code)] // Empty until a domain adds its first field.
    pub(crate) lanes: AudioLaneStates,
}

/// State owned by each audio domain, added in `state/<domain>.rs`.
#[derive(Default)]
#[allow(dead_code)] // Empty until a domain adds its first field.
pub(crate) struct AudioLaneStates {
    pub(crate) sync: sync::SyncState,
    pub(crate) container: container::ContainerState,
    pub(crate) mix: mix::MixState,
    pub(crate) spatial: spatial::SpatialState,
    pub(crate) reflect: reflect::ReflectState,
    pub(crate) music: music::MusicState,
    pub(crate) delivery: delivery::DeliveryState,
    pub(crate) output: output::OutputState,
    pub(crate) synth: synth::SynthState,
}

#[derive(Debug)]
pub(crate) struct RuntimeAudioCommand {
    pub(crate) generation: u64,
    pub(crate) command: AudioCommand,
}

#[derive(Clone)]
enum AudioCommandSender {
    Direct(Sender<AudioCommand>),
    Runtime(RuntimeSender),
}

#[derive(Clone)]
pub(crate) struct AudioRuntimeControl {
    pub(crate) memory: crate::AudioMemory,
    pub(crate) updates: Arc<RuntimeMailbox>,
    pub(crate) autoplay_resumed: Arc<AtomicBool>,
    pub(crate) output_selection_supported: Arc<AtomicBool>,
    generation: Arc<AtomicU64>,
    render: Arc<std::sync::Mutex<Option<crate::mixer::control::RenderResources>>>,
    output: Arc<std::sync::Mutex<std::sync::Weak<crate::output::OutputAccess>>>,
    #[cfg(not(target_arch = "wasm32"))]
    streams: Arc<std::sync::Mutex<Option<Arc<crate::stream::worker::StreamDriver>>>>,
}

impl AudioRuntimeControl {
    pub(crate) fn new(memory: crate::AudioMemory) -> Self {
        Self {
            memory,
            updates: Arc::new(RuntimeMailbox::default()),
            autoplay_resumed: Arc::new(AtomicBool::new(false)),
            output_selection_supported: Arc::new(AtomicBool::new(false)),
            generation: Arc::new(AtomicU64::new(0)),
            render: Arc::new(std::sync::Mutex::new(None)),
            output: Arc::default(),
            #[cfg(not(target_arch = "wasm32"))]
            streams: Arc::new(std::sync::Mutex::new(None)),
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn stream_driver(
        &self,
        capacity: usize,
        diagnostics: AudioDiagnostics,
        reclaim_rx: ReclaimReceiver,
        clock: Arc<crate::DspClock>,
        limits: crate::RenderLimits,
    ) -> Result<Arc<crate::stream::worker::StreamDriver>, crate::AudioError> {
        let mut streams = self
            .streams
            .lock()
            .expect("audio stream driver initialization");
        if let Some(driver) = streams.as_ref() {
            return Ok(Arc::clone(driver));
        }
        let driver = crate::stream::worker::StreamDriver::new(
            capacity,
            diagnostics,
            reclaim_rx,
            clock,
            limits,
            &self.memory,
        )?;
        *streams = Some(Arc::clone(&driver));
        Ok(driver)
    }

    pub(crate) fn render_resources(&self) -> Option<crate::mixer::control::RenderResources> {
        self.render.lock().expect("audio render resources").clone()
    }

    pub(crate) fn output_access(&self) -> Option<Arc<crate::output::OutputAccess>> {
        self.output.lock().expect("audio output access").upgrade()
    }

    pub(crate) fn set_output_access(&self, output: &Arc<crate::output::OutputAccess>) {
        *self.output.lock().expect("audio output access") = Arc::downgrade(output);
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn shutdown_streams(&self) {
        if let Some(driver) = self
            .streams
            .lock()
            .expect("audio stream driver shutdown")
            .take()
        {
            driver.shutdown();
        }
    }

    pub(crate) fn set_render_resources(&self, resources: crate::mixer::control::RenderResources) {
        *self.render.lock().expect("audio render resources") = Some(resources);
    }

    pub(crate) fn begin_generation(&self) -> u64 {
        let mut current = self.generation.load(Ordering::Acquire);
        loop {
            let next = current.wrapping_add(1).max(1);
            match self.generation.compare_exchange_weak(
                current,
                next,
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => return next,
                Err(observed) => current = observed,
            }
        }
    }

    pub(crate) fn retire(&self, generation: u64) {
        let next = generation.wrapping_add(1).max(1);
        let _ =
            self.generation
                .compare_exchange(generation, next, Ordering::AcqRel, Ordering::Acquire);
    }

    pub(crate) fn current_generation(&self) -> u64 {
        self.generation.load(Ordering::Acquire)
    }

    pub(crate) fn is_same_runtime(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.generation, &other.generation)
    }
}

impl AudioState {
    pub fn new(command_tx: Sender<AudioCommand>, config: &AudioConfig) -> Self {
        let diagnostics = AudioDiagnostics::default();
        let reclaim_rx = ReclaimReceiver::empty();
        let clock = Arc::new(DspClock::new(config.sample_rate));
        Self::build(
            AudioCommandSender::Direct(command_tx),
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
    pub(crate) fn from_runtime(
        command_tx: RuntimeSender,
        clock: Arc<DspClock>,
        diagnostics: AudioDiagnostics,
        reclaim_rx: ReclaimReceiver,
        runtime_control: AudioRuntimeControl,
        runtime_generation: u64,
        runtime_config_frozen: bool,
        config: &AudioConfig,
    ) -> Result<Self, crate::AudioError> {
        Self::build(
            AudioCommandSender::Runtime(command_tx),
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
    fn build(
        command_tx: AudioCommandSender,
        clock: Arc<DspClock>,
        diagnostics: AudioDiagnostics,
        reclaim_rx: ReclaimReceiver,
        runtime_control: Option<AudioRuntimeControl>,
        runtime_generation: u64,
        runtime_config_frozen: bool,
        config: &AudioConfig,
    ) -> Result<Self, crate::AudioError> {
        let memory = runtime_control
            .as_ref()
            .map(|control| control.memory.clone())
            .unwrap_or_default();
        let voice_pool = VoicePool::with_memory(
            (config.virtual_voices as usize)
                .clamp(1, crate::mixer::voice_table::MAX_VIRTUAL_VOICES),
            memory.clone(),
        );
        let concurrency =
            crate::event::concurrency::SharedConcurrency::new(Arc::clone(&clock), &memory)?;
        Ok(Self {
            processors: Default::default(),
            command_tx,
            command_capture: Arc::default(),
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

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn replace_runtime(
        &mut self,
        command_tx: RuntimeSender,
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
        self.command_tx = AudioCommandSender::Runtime(command_tx);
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
            (config.virtual_voices as usize)
                .clamp(1, crate::mixer::voice_table::MAX_VIRTUAL_VOICES),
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

    pub fn memory(&self) -> crate::AudioMemory {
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

    #[cfg(target_arch = "wasm32")]
    pub(crate) fn pump_streams(&mut self) {
        if let Some(streams) = &mut self.streams {
            streams.pump();
        }
    }

    pub(crate) fn drain_reclaims(&self) -> usize {
        drain_reclaims(&self.reclaim_rx)
    }

    pub(crate) fn runtime_lifecycle(&self) -> Option<(AudioRuntimeControl, u64)> {
        self.runtime_control
            .clone()
            .map(|control| (control, self.runtime_generation))
    }

    pub(crate) fn runtime_config(&self) -> &AudioConfig {
        &self.runtime_config
    }

    pub(crate) fn runtime_config_is_frozen(&self) -> bool {
        self.runtime_config_frozen
    }
}

impl acacia_ecs::Resource for AudioState {}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct CachedVoiceUpdate {
    pub(crate) source_rotation: glam::Quat,
    pub(crate) listeners: crate::ListenerSelection,
    pub(crate) volume: f32,
    pub(crate) playback_rate: f32,
    pub(crate) pan: f32,
    pub(crate) spatial: Option<PreparedSpatialParams>,
}

#[derive(Debug, Default)]
pub struct AudioSourceVelocityCache {
    pub positions: HashMap<Entity, Vec3>,
    #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
    pub(crate) voice_updates: HashMap<VoiceId, CachedVoiceUpdate>,
}

impl acacia_ecs::Resource for AudioSourceVelocityCache {}

pub fn velocity_from_delta(prev: Option<Vec3>, current: Vec3, dt: f32) -> Vec3 {
    let Some(prev) = prev else {
        return Vec3::ZERO;
    };
    if dt <= AUDIO_MIN_VELOCITY_DT {
        return Vec3::ZERO;
    }
    let delta = current - prev;
    if delta.length() > AUDIO_TELEPORT_THRESHOLD {
        return Vec3::ZERO;
    }
    delta / dt
}

mod ambisonics;
mod automation;
mod channel_mix;
mod command_capture;
mod concurrency;
mod container;
mod delivery;
mod effects;
pub(crate) mod geometry;
mod granular;
mod inspection;
mod listeners;
mod midi;
mod mix;
mod modulation;
mod music;
mod options;
pub(crate) mod oscillator;
pub(crate) mod output;
mod pcm;
mod play;
mod source_graph;
mod source_pose;
mod source_tracking;
pub(crate) use play::validate_clip;
pub use source_tracking::AudioSourceTracking;
#[cfg(test)]
pub(crate) use source_tracking::tests::track_source;
mod playback;
mod playhead;
mod preset;
mod reflect;
mod reverb_zones;
mod routing;
mod spatial;
mod stream;
mod sync;
mod synth;
mod tape;
mod time_stretch;
pub use options::{Placement, PlayOptions};
pub(crate) use stream::StreamPlay;

#[cfg(test)]
#[path = "tests/state/mod.rs"]
mod tests;

pub(crate) mod command_sink;

mod processors;
mod spatializers;
