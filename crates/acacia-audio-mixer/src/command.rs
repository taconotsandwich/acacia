use acacia_audio_spatial::PreparedSpatialParams;
use acacia_audio_voice::voice::monitor::AudioVoiceMonitorInternal;
use std::sync::Arc;

use acacia_audio_clock::AudioFade;
use acacia_audio_core::{AudioBusId, AudioVoiceId};
use acacia_audio_voice::voice::source::VoiceSource;
use acacia_audio_voice::voice::stream::StreamingVoiceConsumer;
use glam::Vec3;
use serde::{Deserialize, Serialize};
#[cfg(feature = "test-support")]
pub mod mix;
#[cfg(not(feature = "test-support"))]
mod mix;
pub use mix::MixCommand;
#[cfg(feature = "test-support")]
pub mod output;
#[cfg(not(feature = "test-support"))]
mod output;
pub use output::OutputCommand;
#[cfg(feature = "test-support")]
pub mod reflect;
#[cfg(not(feature = "test-support"))]
mod reflect;
pub use reflect::ReflectCommand;
#[cfg(feature = "test-support")]
pub mod spatial;
#[cfg(not(feature = "test-support"))]
mod spatial;
pub use spatial::SpatialCommand;
pub mod transition;
pub use transition::TransitionBridge;
pub use transition::VoiceTransition;

#[derive(Debug)]
pub struct VoiceStart {
    pub ambisonic: Option<Box<crate::PreparedAmbisonic>>,
    pub resample_history: acacia_audio_core::PreparedResampleHistory,
    pub mix_matrix: Option<acacia_audio_core::PreparedMixMatrix>,
    pub default_mix_matrix: Option<acacia_audio_core::PreparedMixMatrix>,
    pub time_stretch: Option<Box<acacia_audio_voice::voice::time_stretch::PreparedTimeStretch>>,
    pub ducking: DuckingRamp,
    pub key_off: bool,
    pub preset_pending: bool,
    pub modulators: [Option<acacia_audio_voice::voice::modulation::AudioModulator>;
        acacia_audio_voice::voice::modulation::MAX_MODULATORS],
    pub effects: crate::effects::chain::EffectChain,
    pub sends:
        [Option<acacia_audio_voice::voice::routing::VoiceSend>; acacia_audio_voice::voice::routing::MAX_VOICE_SENDS],
    pub spatializer: Option<Box<acacia_audio_spatial::PreparedSpatializers>>,
    pub listeners: acacia_audio_spatial::AudioListenerSelection,
    pub monitor: Option<acacia_audio_voice::voice::monitor::AudioVoiceMonitor>,
    pub bus: AudioBusId,
    pub priority: u8,
    pub protected: bool,
    pub virtualization: crate::event::VirtualSettings,
    /// Retire the controller-selected capacity victim when accepting this start.
    pub evicted_voice: Option<AudioVoiceId>,
    pub start_at: Option<acacia_audio_clock::AudioScheduledTime>,
    pub start_frame: u64,
    pub looping: bool,
    pub loop_region: Option<std::ops::Range<u64>>,
    pub fade_in: AudioFade,
    pub volume: f32,
    pub playback_rate: f32,
    pub pan: f32,
    pub spatial: Option<PreparedSpatialParams>,
}

/// Prepared concurrency gain on the output clock, independent of user volume.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct DuckingRamp {
    pub initial: f32,
    pub target: f32,
    pub fade: AudioFade,
    pub dsp_sample: u64,
}

impl Default for DuckingRamp {
    fn default() -> Self {
        Self {
            initial: 1.0,
            target: 1.0,
            fade: AudioFade::IMMEDIATE,
            dsp_sample: 0,
        }
    }
}

impl Default for VoiceStart {
    fn default() -> Self {
        Self {
            ambisonic: None,
            resample_history: Default::default(),
            mix_matrix: None,
            default_mix_matrix: None,
            time_stretch: None,
            ducking: crate::command::DuckingRamp::default(),
            key_off: false,
            preset_pending: false,
            modulators: [None; acacia_audio_voice::voice::modulation::MAX_MODULATORS],
            effects: Default::default(),
            sends: [None; acacia_audio_voice::voice::routing::MAX_VOICE_SENDS],
            monitor: None,
            spatializer: None,
            listeners: Default::default(),
            bus: AudioBusId::MASTER,
            priority: 128,
            protected: false,
            virtualization: Default::default(),
            evicted_voice: None,
            start_at: None,
            start_frame: 0,
            looping: false,
            loop_region: None,
            fade_in: AudioFade::IMMEDIATE,
            volume: 1.0,
            playback_rate: 1.0,
            pan: 0.0,
            spatial: None,
        }
    }
}

/// Prepared starts owned by one event. Constructed by the event runtime.
#[derive(Debug)]
pub struct VoiceGroup {
    pub commands: Box<[Option<AudioCommand>]>,
    pub start: Arc<acacia_audio_voice::voice::group::GroupStart>,
    pub _storage: acacia_audio_core::memory::MemoryReservation,
}

#[cfg(feature = "test-support")]
pub mod storage;
#[cfg(not(feature = "test-support"))]
mod storage;

impl AudioCommand {
    pub(crate) fn route_delivery(&mut self, queue: acacia_audio_voice::voice::monitor::delivery::DeliveryQueue) {
        match self {
            Self::Mix(command) => return command.route_delivery(queue),
            Self::Spatial(command) => return command.route_delivery(queue),
            Self::Reflect(command) => return command.route_delivery(queue),
            Self::Output(command) => return command.route_delivery(queue),
            _ => {}
        }
        if let Self::TransitionGroup(group) = self {
            group.route_delivery(queue.clone());
        }
        if let Self::PlayGroup(group) = self {
            for command in group.commands.iter_mut().flatten() {
                command.route_delivery(queue.clone());
            }
        }
        if let Self::PlayStream { stream, release, .. } | Self::ReplaceStream { stream, release, .. } = self {
            stream.route_delivery(queue.clone());
            if let Some(release) = release {
                release.route_delivery(queue.clone());
            }
        }
        if let Self::PlayVoice { start, .. }
        | Self::PlayStream { start, .. }
        | Self::PlayGranular { start, .. }
        | Self::PlayMidi { start, .. }
        | Self::PlaySourceGraph { start, .. }
        | Self::PlayOscillator { start, .. } = self
            && let Some(monitor) = &mut start.monitor
        {
            monitor.route_delivery(queue);
        }
    }
    pub fn report_retired(&self, state: acacia_audio_core::AudioRenderState, sample: u64) {
        match self {
            Self::Mix(command) => return command.report_retired(state, sample),
            Self::Spatial(command) => return command.report_retired(state, sample),
            Self::Reflect(command) => return command.report_retired(state, sample),
            Self::Output(command) => return command.report_retired(state, sample),
            _ => {}
        }
        if let Self::Captured(captured) = self {
            captured.receipt.discarded();
            if let Some(command) = &captured.command {
                command.report_retired(state, sample);
            }
        }
        if let Self::ReplaceSourceGraph { replacement, .. } = self {
            replacement.reject();
        }
        if let Self::TransitionGroup(group) = self {
            group.report(state, sample);
        }
        if let Self::PlayGroup(group) = self {
            group.start.cancel();
            for command in group.commands.iter().flatten() {
                command.report_retired(state, sample);
            }
        }
        if let Self::PlayVoice { start, .. }
        | Self::PlayStream { start, .. }
        | Self::PlayGranular { start, .. }
        | Self::PlayMidi { start, .. }
        | Self::PlaySourceGraph { start, .. }
        | Self::PlayOscillator { start, .. } = self
            && let Some(monitor) = &start.monitor
        {
            monitor.update(state, sample);
        }
    }
}

#[derive(Debug)]
pub enum AudioCommand {
    /// A command that carries what the capture recorder observed of it.
    Captured(Box<acacia_audio_capture_api::CapturedCommand<AudioCommand, crate::mixer::MixerEngine>>),
    SetAmbisonicRotation {
        voice_id: AudioVoiceId,
        rotation: glam::Quat,
    },
    SetVoiceMixMatrix {
        voice_id: AudioVoiceId,
        matrix: Option<acacia_audio_core::PreparedMixMatrix>,
    },
    UpdateMusicalDeadlines(acacia_audio_clock::clock::deadline::DeadlineUpdate),
    SetVoiceTimeStretch {
        voice_id: AudioVoiceId,
        options: acacia_audio_voice::voice::time_stretch::AudioTimeStretchOptions,
        prepared: Option<Box<acacia_audio_voice::voice::time_stretch::PreparedTimeStretch>>,
    },
    TransitionGroup(Box<VoiceTransition>),
    PlayGroup(VoiceGroup),
    PlaySourceGraph {
        voice_id: AudioVoiceId,
        graph: Box<acacia_audio_source_graph::engine::replacement::GraphVoice>,
        start: VoiceStart,
    },
    ReplaceSourceGraph {
        voice_id: AudioVoiceId,
        replacement: Box<acacia_audio_source_graph::engine::replacement::GraphReplacement>,
    },
    PlayMidi {
        voice_id: AudioVoiceId,
        sampler: Box<acacia_audio_midi::sampler::Sampler>,
        start: VoiceStart,
    },
    ReplaceMidi {
        voice_id: AudioVoiceId,
        sampler: Box<acacia_audio_midi::sampler::Sampler>,
    },
    SendMidi {
        voice_id: AudioVoiceId,
        packet: acacia_audio_midi::sampler::queue::Packet,
    },
    ClearMidiMessages {
        voice_id: AudioVoiceId,
    },
    SetMidiLooping {
        voice_id: AudioVoiceId,
        looping: bool,
    },
    PlayGranular {
        voice_id: AudioVoiceId,
        granular: Box<acacia_audio_voice::voice::granular::Granulator>,
        start: VoiceStart,
    },
    SetGranular {
        voice_id: AudioVoiceId,
        options: acacia_audio_voice::voice::granular::AudioGranularOptions,
    },
    SeekGranular {
        voice_id: AudioVoiceId,
        seconds: f64,
        interpolation_seconds: f32,
    },
    PlayOscillator {
        voice_id: AudioVoiceId,
        oscillator: acacia_audio_voice::voice::oscillator::AudioOscillatorOptions,
        start: VoiceStart,
    },
    SetOscillator {
        voice_id: AudioVoiceId,
        oscillator: acacia_audio_voice::voice::oscillator::AudioOscillatorOptions,
    },
    ResetOscillatorPhase {
        voice_id: AudioVoiceId,
        phase: f64,
    },
    SetLatencyCompensation {
        compensation: Option<Box<crate::mixer::compensation::LatencyCompensation>>,
    },
    SetBusGraph {
        graph: Box<crate::mixer::graph::BusGraph>,
    },
    PlayVoice {
        voice_id: AudioVoiceId,
        source: VoiceSource,
        clip_data: Arc<[f32]>,
        clip_sample_rate: u32,
        clip_channels: u16,
        start: VoiceStart,
    },
    PlayStream {
        voice_id: AudioVoiceId,
        stream: StreamingVoiceConsumer,
        release: Option<StreamingVoiceConsumer>,
        start: VoiceStart,
    },
    KeyOffVoice {
        voice_id: AudioVoiceId,
    },
    StopVoice {
        voice_id: AudioVoiceId,
        fade: AudioFade,
    },
    /// Stop at an absolute sample or retained musical boundary. Past deadlines
    /// apply immediately; future musical positions follow accepted tempo edits.
    StopVoiceAt {
        voice_id: AudioVoiceId,
        at: acacia_audio_clock::AudioScheduledTime,
        fade: AudioFade,
    },
    PauseVoice {
        voice_id: AudioVoiceId,
    },
    ResumeVoice {
        voice_id: AudioVoiceId,
    },
    SetVoiceVolume {
        voice_id: AudioVoiceId,
        volume: f32,
        fade: AudioFade,
    },
    SetVoiceDucking {
        voice_id: AudioVoiceId,
        gain: f32,
        fade: AudioFade,
        dsp_sample: u64,
    },
    SetAutomation {
        target: acacia_audio_clock::AudioAutomationTarget,
        curve: acacia_audio_clock::AutomationCurve,
        prepared: Option<Box<acacia_audio_voice::voice::time_stretch::PreparedTimeStretch>>,
    },
    SetBusModulator {
        bus: AudioBusId,
        slot: usize,
        modulator: Option<acacia_audio_voice::voice::modulation::AudioModulator>,
    },
    ControlBusModulator {
        bus: AudioBusId,
        slot: usize,
        action: acacia_audio_voice::voice::modulation::ModulatorAction,
    },
    SetVoiceModulator {
        voice_id: AudioVoiceId,
        slot: usize,
        modulator: Option<acacia_audio_voice::voice::modulation::AudioModulator>,
        initial_control: Option<acacia_audio_voice::voice::modulation::ModulatorAction>,
        prepared: Option<Box<acacia_audio_voice::voice::time_stretch::PreparedTimeStretch>>,
    },
    ControlVoiceModulator {
        voice_id: AudioVoiceId,
        slot: usize,
        action: acacia_audio_voice::voice::modulation::ModulatorAction,
    },
    SetVoiceTapeSpeed {
        voice_id: AudioVoiceId,
        speed: f32,
        ramp: AudioFade,
    },
    SetVoicePlaybackRate {
        voice_id: AudioVoiceId,
        playback_rate: f32,
    },
    SetVoicePan {
        voice_id: AudioVoiceId,
        pan: f32,
    },
    SetVoiceSpatial {
        voice_id: AudioVoiceId,
        spatial: PreparedSpatialParams,
    },
    SetVoicePosition {
        source_rotation: Option<glam::Quat>,
        voice_id: AudioVoiceId,
        position: Vec3,
    },
    SetVoiceCone {
        voice_id: AudioVoiceId,
        cone: Option<acacia_audio_spatial::AudioCone>,
    },
    SetVoiceOcclusion {
        voice_id: AudioVoiceId,
        occlusion: acacia_audio_spatial::AudioOcclusion,
    },
    SetVoiceListenerOcclusion {
        voice_id: AudioVoiceId,
        listener: usize,
        occlusion: Option<acacia_audio_spatial::AudioOcclusion>,
    },
    SetVoiceListenerOcclusions {
        voice_id: AudioVoiceId,
        occlusion: [Option<acacia_audio_spatial::AudioOcclusion>; acacia_audio_spatial::MAX_LISTENERS],
    },
    UpdateVoice {
        source_rotation: Option<glam::Quat>,
        voice_id: AudioVoiceId,
        listeners: acacia_audio_spatial::AudioListenerSelection,
        volume: f32,
        playback_rate: f32,
        pan: f32,
        spatial: Option<PreparedSpatialParams>,
    },
    SetBusVolume {
        bus: AudioBusId,
        volume: f32,
        fade: AudioFade,
    },
    SetBusSnapshot {
        bus: AudioBusId,
        mix: crate::mixer::snapshot_ramp::SnapshotMix,
    },
    SetVoicePreset {
        time_stretch: Option<Box<acacia_audio_voice::voice::time_stretch::PreparedTimeStretch>>,
        modulators: [Option<acacia_audio_voice::voice::modulation::AudioModulator>;
            acacia_audio_voice::voice::modulation::MAX_MODULATORS],
        voice_id: AudioVoiceId,
        effects: crate::effects::chain::EffectChain,
        sends: [Option<acacia_audio_voice::voice::routing::VoiceSend>;
            acacia_audio_voice::voice::routing::MAX_VOICE_SENDS],
    },
    SetVoiceSend {
        voice_id: AudioVoiceId,
        send: acacia_audio_voice::voice::routing::VoiceSend,
    },
    SetReverbSends(Box<acacia_audio_spatial::PreparedAudioReverbZones>),
    SetVoiceReverbLevel {
        voice_id: AudioVoiceId,
        level: f32,
    },
    SetEffectSidechain {
        target: acacia_audio_clock::AudioEffectTargetKind,
        slot: usize,
        key: Option<AudioBusId>,
    },
    MoveEffect {
        target: acacia_audio_clock::AudioEffectTargetKind,
        slot: usize,
        position: usize,
    },
    SetVoiceEffect {
        voice_id: AudioVoiceId,
        slot: usize,
        effect: Option<crate::effects::chain::PreparedEffect>,
        bypass: bool,
    },
    SetVoiceAnalyzer {
        voice_id: AudioVoiceId,
        slot: usize,
        analyzer: Option<Box<dyn acacia_audio_analysis::AudioAnalyzer>>,
    },
    SetVoiceEffectParam {
        voice_id: AudioVoiceId,
        slot: usize,
        index: usize,
        value: acacia_audio_effects::PreparedAudioEffectParameterValue,
    },
    SetVoiceEffectBypass {
        voice_id: AudioVoiceId,
        slot: usize,
        bypass: bool,
    },
    SetBusPreset {
        bus: AudioBusId,
        effects: crate::effects::chain::EffectChain,
        sends: [Option<acacia_audio_voice::voice::routing::VoiceSend>;
            acacia_audio_voice::voice::routing::MAX_VOICE_SENDS],
        modulators: [Option<acacia_audio_voice::voice::modulation::AudioModulator>;
            acacia_audio_voice::voice::modulation::MAX_MODULATORS],
        retired_sends: acacia_audio_core::memory::buffer::DspBuffer<acacia_audio_clock::AutomationCurve>,
    },
    SetBusEffect {
        bus: AudioBusId,
        slot: usize,
        bypass: bool,
        effect: Option<crate::effects::chain::PreparedEffect>,
    },
    SetBusEffectParam {
        bus: AudioBusId,
        slot: usize,
        index: usize,
        value: acacia_audio_effects::PreparedAudioEffectParameterValue,
    },
    SetBusEffectBypass {
        bus: AudioBusId,
        slot: usize,
        bypass: bool,
    },
    /// Install or clear an analysis tap on the bus's post-fader output.
    /// The analyzer it replaces is reclaimed off the callback.
    SetBusAnalyzer {
        bus: AudioBusId,
        slot: usize,
        analyzer: Option<Box<dyn acacia_audio_analysis::AudioAnalyzer>>,
    },
    SetBusSend {
        source: AudioBusId,
        target: AudioBusId,
        level: f32,
        tap: acacia_audio_clock::AudioSendTap,
    },
    SetBusSidechain {
        bus: AudioBusId,
        sidechain: Option<crate::config::SidechainDuck>,
    },
    SetVcaVolume {
        vca: u32,
        volume: f32,
        fade: AudioFade,
    },
    SetBusMute {
        bus_id: AudioBusId,
        muted: bool,
    },
    SetBusSolo {
        bus_id: AudioBusId,
        soloed: bool,
    },
    SetBusPause {
        bus_id: AudioBusId,
        paused: bool,
    },
    SetListener {
        index: usize,
        listener: Option<acacia_audio_spatial::AudioListener>,
    },
    SetListenerZoneFilter {
        index: usize,
        filter: acacia_audio_spatial::ListenerZoneFilter,
    },
    SetVoiceListeners {
        voice_id: AudioVoiceId,
        selection: acacia_audio_spatial::AudioListenerSelection,
    },
    SetMasterVolume {
        volume: f32,
    },
    /// Speed of sound in m/s used by the Doppler pitch calculation.
    SetSpeedOfSound {
        speed: f32,
    },
    SetDspClockPause {
        paused: bool,
    },
    /// Move the read cursor to `frame` (source frames at the clip rate). An
    /// active voice ramps its gain down, jumps, then ramps back up so the
    /// jump is click-free; a scheduled voice moves without a ramp.
    SeekVoice {
        voice_id: AudioVoiceId,
        frame: u64,
    },
    /// Replace the loop settings. `loop_region` is in source frames; `None`
    /// with `looping` set loops the whole clip.
    SetVoiceLoop {
        voice_id: AudioVoiceId,
        looping: bool,
        loop_region: Option<std::ops::Range<u64>>,
    },
    /// Move a streamed voice onto a freshly opened stream behind the seek
    /// ramp. A stream without a loop region starts its ring at frame zero
    /// and reports `offset_seconds` as its clip position.
    ReplaceStream {
        voice_id: AudioVoiceId,
        stream: StreamingVoiceConsumer,
        release: Option<StreamingVoiceConsumer>,
        start_frame: u64,
        looping: bool,
        loop_region: Option<std::ops::Range<u64>>,
        offset_seconds: f64,
    },
    Mix(MixCommand),
    Spatial(SpatialCommand),
    Reflect(ReflectCommand),
    Output(OutputCommand),
}

#[cfg(test)]
#[path = "tests/command/mod.rs"]
mod tests;

#[allow(clippy::too_many_arguments)]
pub trait VoiceGroupInternal {
    fn from_parts(
        commands: Box<[Option<AudioCommand>]>,
        start: Arc<acacia_audio_voice::voice::group::GroupStart>,
        _storage: acacia_audio_core::memory::MemoryReservation,
    ) -> Self;
}
impl VoiceGroupInternal for VoiceGroup {
    fn from_parts(
        commands: Box<[Option<AudioCommand>]>,
        start: Arc<acacia_audio_voice::voice::group::GroupStart>,
        _storage: acacia_audio_core::memory::MemoryReservation,
    ) -> Self {
        Self {
            commands,
            start,
            _storage,
        }
    }
}

pub use storage::{VoiceGroupStorageInternal, VoiceTransitionStorageInternal};
