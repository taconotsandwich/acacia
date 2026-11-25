use acacia_audio_spatial::PreparedSpatialParams;
use acacia_audio_voice::voice::monitor::VoiceMonitorInternal;
use std::sync::Arc;

use acacia_audio_clock::Fade;
use acacia_audio_core::{BusId, VoiceId};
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
    pub modulators: [Option<acacia_audio_voice::voice::modulation::Modulator>;
        acacia_audio_voice::voice::modulation::MAX_MODULATORS],
    pub effects: crate::dsp::chain::EffectChain,
    pub sends: [Option<acacia_audio_voice::voice::routing::VoiceSend>;
        acacia_audio_voice::voice::routing::MAX_VOICE_SENDS],
    pub spatializer: Option<Box<acacia_audio_spatial::PreparedSpatializers>>,
    pub listeners: acacia_audio_spatial::ListenerSelection,
    pub monitor: Option<acacia_audio_voice::voice::monitor::VoiceMonitor>,
    pub bus: BusId,
    pub priority: u8,
    pub protected: bool,
    pub virtualization: crate::event::VirtualSettings,
    /// Retire the controller-selected capacity victim when accepting this start.
    pub evicted_voice: Option<VoiceId>,
    pub start_at: Option<acacia_audio_clock::ScheduledTime>,
    pub start_frame: u64,
    pub looping: bool,
    pub loop_region: Option<std::ops::Range<u64>>,
    pub fade_in: Fade,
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
    pub fade: Fade,
    pub dsp_sample: u64,
}

impl Default for DuckingRamp {
    fn default() -> Self {
        Self {
            initial: 1.0,
            target: 1.0,
            fade: Fade::NONE,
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
            bus: BusId(0),
            priority: 128,
            protected: false,
            virtualization: Default::default(),
            evicted_voice: None,
            start_at: None,
            start_frame: 0,
            looping: false,
            loop_region: None,
            fade_in: Fade::NONE,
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
    #[cfg(feature = "test-support")]
    pub commands: Box<[Option<AudioCommand>]>,
    #[cfg(not(feature = "test-support"))]
    pub(crate) commands: Box<[Option<AudioCommand>]>,
    #[cfg(feature = "test-support")]
    pub start: Arc<acacia_audio_voice::voice::group::GroupStart>,
    #[cfg(not(feature = "test-support"))]
    pub(crate) start: Arc<acacia_audio_voice::voice::group::GroupStart>,
    #[cfg(feature = "test-support")]
    pub _storage: acacia_audio_core::memory::MemoryReservation,
    #[cfg(not(feature = "test-support"))]
    pub(crate) _storage: acacia_audio_core::memory::MemoryReservation,
}

#[cfg(feature = "test-support")]
pub mod storage;
#[cfg(not(feature = "test-support"))]
mod storage;

impl AudioCommand {
    pub(crate) fn route_delivery(
        &mut self,
        queue: acacia_audio_voice::voice::monitor::delivery::DeliveryQueue,
    ) {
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
        if let Self::PlayStream {
            stream, release, ..
        }
        | Self::ReplaceStream {
            stream, release, ..
        } = self
        {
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
    test_access! {
        pub(crate) fn report_retired(&self, state: acacia_audio_voice::voice::monitor::PlaybackState, sample: u64) {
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
}

#[derive(Debug)]
#[non_exhaustive]
pub enum AudioCommand {
    #[doc(hidden)]
    Captured(Box<crate::command_capture::CapturedCommand>),
    SetAmbisonicRotation {
        voice_id: VoiceId,
        rotation: glam::Quat,
    },
    SetVoiceMixMatrix {
        voice_id: VoiceId,
        matrix: Option<acacia_audio_core::PreparedMixMatrix>,
    },
    UpdateMusicalDeadlines(acacia_audio_clock::clock::deadline::DeadlineUpdate),
    SetVoiceTimeStretch {
        voice_id: VoiceId,
        options: acacia_audio_voice::voice::time_stretch::TimeStretchOptions,
        prepared: Option<Box<acacia_audio_voice::voice::time_stretch::PreparedTimeStretch>>,
    },
    TransitionGroup(Box<VoiceTransition>),
    PlayGroup(VoiceGroup),
    PlaySourceGraph {
        voice_id: VoiceId,
        graph: Box<acacia_audio_source_graph::runtime::replacement::GraphVoice>,
        start: VoiceStart,
    },
    ReplaceSourceGraph {
        voice_id: VoiceId,
        replacement: Box<acacia_audio_source_graph::runtime::replacement::GraphReplacement>,
    },
    PlayMidi {
        voice_id: VoiceId,
        sampler: Box<acacia_audio_midi::sampler::Sampler>,
        start: VoiceStart,
    },
    ReplaceMidi {
        voice_id: VoiceId,
        sampler: Box<acacia_audio_midi::sampler::Sampler>,
    },
    SendMidi {
        voice_id: VoiceId,
        packet: acacia_audio_midi::sampler::queue::Packet,
    },
    ClearMidiMessages {
        voice_id: VoiceId,
    },
    SetMidiLooping {
        voice_id: VoiceId,
        looping: bool,
    },
    PlayGranular {
        voice_id: VoiceId,
        granular: Box<acacia_audio_voice::voice::granular::Granulator>,
        start: VoiceStart,
    },
    SetGranular {
        voice_id: VoiceId,
        options: acacia_audio_voice::voice::granular::GranularOptions,
    },
    SeekGranular {
        voice_id: VoiceId,
        seconds: f64,
        interpolation_seconds: f32,
    },
    PlayOscillator {
        voice_id: VoiceId,
        oscillator: acacia_audio_voice::voice::oscillator::OscillatorOptions,
        start: VoiceStart,
    },
    SetOscillator {
        voice_id: VoiceId,
        oscillator: acacia_audio_voice::voice::oscillator::OscillatorOptions,
    },
    ResetOscillatorPhase {
        voice_id: VoiceId,
        phase: f64,
    },
    SetLatencyCompensation {
        compensation: Option<Box<crate::mixer::compensation::LatencyCompensation>>,
    },
    SetBusGraph {
        graph: Box<crate::mixer::graph::BusGraph>,
    },
    PlayVoice {
        voice_id: VoiceId,
        source: VoiceSource,
        clip_data: Arc<[f32]>,
        clip_sample_rate: u32,
        clip_channels: u16,
        start: VoiceStart,
    },
    PlayStream {
        voice_id: VoiceId,
        stream: StreamingVoiceConsumer,
        release: Option<StreamingVoiceConsumer>,
        start: VoiceStart,
    },
    KeyOffVoice {
        voice_id: VoiceId,
    },
    StopVoice {
        voice_id: VoiceId,
        fade: Fade,
    },
    /// Stop at an absolute sample or retained musical boundary. Past deadlines
    /// apply immediately; future musical positions follow accepted tempo edits.
    StopVoiceAt {
        voice_id: VoiceId,
        at: acacia_audio_clock::ScheduledTime,
        fade: Fade,
    },
    PauseVoice {
        voice_id: VoiceId,
    },
    ResumeVoice {
        voice_id: VoiceId,
    },
    SetVoiceVolume {
        voice_id: VoiceId,
        volume: f32,
        fade: Fade,
    },
    SetVoiceDucking {
        voice_id: VoiceId,
        gain: f32,
        fade: Fade,
        dsp_sample: u64,
    },
    SetAutomation {
        target: acacia_audio_clock::ClockAutomationTarget,
        curve: acacia_audio_clock::AutomationCurve,
        prepared: Option<Box<acacia_audio_voice::voice::time_stretch::PreparedTimeStretch>>,
    },
    SetBusModulator {
        bus: BusId,
        slot: usize,
        modulator: Option<acacia_audio_voice::voice::modulation::Modulator>,
    },
    ControlBusModulator {
        bus: BusId,
        slot: usize,
        action: acacia_audio_voice::voice::modulation::ModulatorAction,
    },
    SetVoiceModulator {
        voice_id: VoiceId,
        slot: usize,
        modulator: Option<acacia_audio_voice::voice::modulation::Modulator>,
        initial_control: Option<acacia_audio_voice::voice::modulation::ModulatorAction>,
        prepared: Option<Box<acacia_audio_voice::voice::time_stretch::PreparedTimeStretch>>,
    },
    ControlVoiceModulator {
        voice_id: VoiceId,
        slot: usize,
        action: acacia_audio_voice::voice::modulation::ModulatorAction,
    },
    SetVoiceTapeSpeed {
        voice_id: VoiceId,
        speed: f32,
        ramp: Fade,
    },
    SetVoicePlaybackRate {
        voice_id: VoiceId,
        playback_rate: f32,
    },
    SetVoicePan {
        voice_id: VoiceId,
        pan: f32,
    },
    SetVoiceSpatial {
        voice_id: VoiceId,
        spatial: PreparedSpatialParams,
    },
    SetVoicePosition {
        source_rotation: Option<glam::Quat>,
        voice_id: VoiceId,
        position: Vec3,
    },
    SetVoiceCone {
        voice_id: VoiceId,
        cone: Option<acacia_audio_spatial::DirectionalCone>,
    },
    SetVoiceOcclusion {
        voice_id: VoiceId,
        occlusion: acacia_audio_spatial::OcclusionParams,
    },
    SetVoiceListenerOcclusion {
        voice_id: VoiceId,
        listener: usize,
        occlusion: Option<acacia_audio_spatial::OcclusionParams>,
    },
    SetVoiceListenerOcclusions {
        voice_id: VoiceId,
        occlusion:
            [Option<acacia_audio_spatial::OcclusionParams>; acacia_audio_spatial::MAX_LISTENERS],
    },
    UpdateVoice {
        source_rotation: Option<glam::Quat>,
        voice_id: VoiceId,
        listeners: acacia_audio_spatial::ListenerSelection,
        volume: f32,
        playback_rate: f32,
        pan: f32,
        spatial: Option<PreparedSpatialParams>,
    },
    SetBusVolume {
        bus: BusId,
        volume: f32,
        fade: Fade,
    },
    SetBusSnapshot {
        bus: BusId,
        mix: crate::mixer::snapshot_ramp::SnapshotMix,
    },
    SetVoicePreset {
        time_stretch: Option<Box<acacia_audio_voice::voice::time_stretch::PreparedTimeStretch>>,
        modulators: [Option<acacia_audio_voice::voice::modulation::Modulator>;
            acacia_audio_voice::voice::modulation::MAX_MODULATORS],
        voice_id: VoiceId,
        effects: crate::dsp::chain::EffectChain,
        sends: [Option<acacia_audio_voice::voice::routing::VoiceSend>;
            acacia_audio_voice::voice::routing::MAX_VOICE_SENDS],
    },
    SetVoiceSend {
        voice_id: VoiceId,
        send: acacia_audio_voice::voice::routing::VoiceSend,
    },
    SetReverbZones(Box<acacia_audio_spatial::PreparedReverbZones>),
    SetVoiceReverbLevel {
        voice_id: VoiceId,
        level: f32,
    },
    SetEffectSidechain {
        target: acacia_audio_clock::EffectTarget,
        slot: usize,
        key: Option<BusId>,
    },
    MoveEffect {
        target: acacia_audio_clock::EffectTarget,
        slot: usize,
        position: usize,
    },
    SetVoiceEffect {
        voice_id: VoiceId,
        slot: usize,
        effect: Option<crate::dsp::chain::PreparedEffect>,
        bypass: bool,
    },
    SetVoiceAnalyzer {
        voice_id: VoiceId,
        slot: usize,
        analyzer: Option<Box<dyn acacia_audio_analysis::AudioAnalyzer>>,
    },
    SetVoiceEffectParam {
        voice_id: VoiceId,
        slot: usize,
        index: usize,
        value: acacia_audio_effects::PreparedDspValue,
    },
    SetVoiceEffectBypass {
        voice_id: VoiceId,
        slot: usize,
        bypass: bool,
    },
    SetBusPreset {
        bus: BusId,
        effects: crate::dsp::chain::EffectChain,
        sends: [Option<acacia_audio_voice::voice::routing::VoiceSend>;
            acacia_audio_voice::voice::routing::MAX_VOICE_SENDS],
        modulators: [Option<acacia_audio_voice::voice::modulation::Modulator>;
            acacia_audio_voice::voice::modulation::MAX_MODULATORS],
        retired_sends:
            acacia_audio_core::memory::buffer::DspBuffer<acacia_audio_clock::AutomationCurve>,
    },
    SetBusEffect {
        bus: BusId,
        slot: usize,
        bypass: bool,
        effect: Option<crate::dsp::chain::PreparedEffect>,
    },
    SetBusEffectParam {
        bus: BusId,
        slot: usize,
        index: usize,
        value: acacia_audio_effects::PreparedDspValue,
    },
    SetBusEffectBypass {
        bus: BusId,
        slot: usize,
        bypass: bool,
    },
    /// Install or clear an analysis tap on the bus's post-fader output.
    /// The analyzer it replaces is reclaimed off the callback.
    SetBusAnalyzer {
        bus: BusId,
        slot: usize,
        analyzer: Option<Box<dyn acacia_audio_analysis::AudioAnalyzer>>,
    },
    SetBusSend {
        source: BusId,
        target: BusId,
        level: f32,
        tap: acacia_audio_clock::SendTap,
    },
    SetBusSidechain {
        bus: BusId,
        sidechain: Option<crate::config::SidechainDuck>,
    },
    SetVcaVolume {
        vca: u32,
        volume: f32,
        fade: Fade,
    },
    SetBusMute {
        bus_id: BusId,
        muted: bool,
    },
    SetBusSolo {
        bus_id: BusId,
        soloed: bool,
    },
    SetBusPause {
        bus_id: BusId,
        paused: bool,
    },
    SetListener {
        index: usize,
        listener: Option<acacia_audio_spatial::AudioListener>,
    },
    SetVoiceListeners {
        voice_id: VoiceId,
        selection: acacia_audio_spatial::ListenerSelection,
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
        voice_id: VoiceId,
        frame: u64,
    },
    /// Replace the loop settings. `loop_region` is in source frames; `None`
    /// with `looping` set loops the whole clip.
    SetVoiceLoop {
        voice_id: VoiceId,
        looping: bool,
        loop_region: Option<std::ops::Range<u64>>,
    },
    /// Move a streamed voice onto a freshly opened stream behind the seek
    /// ramp. A stream without a loop region starts its ring at frame zero
    /// and reports `offset_seconds` as its clip position.
    ReplaceStream {
        voice_id: VoiceId,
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
