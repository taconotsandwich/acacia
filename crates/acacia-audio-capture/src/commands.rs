use crate::{RecordedGraph, RecordedGraphClip, RecordedGraphClipSource, RecordedPlayback, RecordedPreparedVoice};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

use acacia_audio_clock::AudioFade;
use acacia_audio_core::{AudioBusId, AudioVoiceId};
use acacia_audio_mixer::AudioCommand;

#[cfg(feature = "test-support")]
pub mod finite;
#[cfg(not(feature = "test-support"))]
mod finite;
#[path = "mix.rs"]
#[cfg(feature = "test-support")]
pub mod mix;
#[path = "mix.rs"]
#[cfg(not(feature = "test-support"))]
mod mix;
#[path = "output.rs"]
#[cfg(feature = "test-support")]
pub mod output;
#[path = "output.rs"]
#[cfg(not(feature = "test-support"))]
mod output;
#[cfg(feature = "test-support")]
pub mod payload;
#[cfg(not(feature = "test-support"))]
mod payload;
#[path = "reflect.rs"]
#[cfg(feature = "test-support")]
pub mod reflect;
#[path = "reflect.rs"]
#[cfg(not(feature = "test-support"))]
mod reflect;
#[path = "spatial.rs"]
#[cfg(feature = "test-support")]
pub mod spatial;
#[path = "spatial.rs"]
#[cfg(not(feature = "test-support"))]
mod spatial;
pub(super) use payload::{EncodedCommand, Kind};

macro_rules! value_commands {
    (lanes: [$($lane:ident: $module:ident),* $(,)?], $($name:ident { $($field:ident: $ty:ty),* $(,)? }),* $(,)?) => {
        #[derive(Debug, Clone, Serialize, Deserialize)]
        #[serde(tag = "operation", rename_all = "snake_case")]
        pub enum RecordedAudioCommand<
            GraphDefinition = acacia_audio_source_graph::definition::AudioSourceGraphDefinition<
                acacia_audio_source_graph::MixerHost,
            >,
        > {
            SetVoiceSpatial { voice_id: AudioVoiceId, spatial: acacia_audio_spatial::SpatialParams },
            UpdateVoice { source_rotation: Option<glam::Quat>, voice_id: AudioVoiceId, listeners: acacia_audio_spatial::AudioListenerSelection,
                volume: f32, playback_rate: f32, pan: f32, spatial: Option<acacia_audio_spatial::SpatialParams> },
            SetVoiceMixMatrix { voice_id: AudioVoiceId, matrix: Option<acacia_audio_core::AudioChannelMixMatrix> },
            SetVoiceEffectParam {
                voice_id: AudioVoiceId,
                slot: usize,
                index: usize,
                value: acacia_audio_effects::AudioEffectParameterValue<'static>,
            },
            SetBusEffectParam {
                bus: AudioBusId,
                slot: usize,
                index: usize,
                value: acacia_audio_effects::AudioEffectParameterValue<'static>,
            },
            $($name { $($field: $ty),* },)*
            Playback { playback: Box<super::source::RecordedPlayback<GraphDefinition>> },
            Prepared { command: Box<super::RecordedPreparedCommand> },
            Timed { command: Box<super::RecordedTimedCommand> },
            Group { group: Box<super::RecordedVoiceGroup<Vec<RecordedPlayback<GraphDefinition>>>> },
            GraphReplacement { replacement: Box<super::RecordedGraphReplacement<RecordedGraph<GraphDefinition, BTreeMap<String, RecordedGraphClip>, Vec<(u32, RecordedGraphClipSource)>, Vec<u8>>>> },
            Transition { transition: Box<super::RecordedTransition<Vec<RecordedPreparedVoice<RecordedPlayback<GraphDefinition>>>>> },
            Mixer { command: Box<super::RecordedMixerCommand> },
            StreamReplacement { replacement: Box<super::RecordedStreamReplacement> },
            Analyzer { command: Box<super::RecordedAnalyzerCommand> },
            $($lane { command: $module::Recorded },)*
            /// A command whose owned replay recipe is not available.
            Unavailable { command: String },
        }

        #[derive(Serialize)]
        #[serde(tag = "operation", rename_all = "snake_case")]
        #[allow(clippy::large_enum_variant, reason = "inline borrowed recipes keep capture encoding allocation-free")]
        enum BorrowedCommand<'a> {
            SetVoiceSpatial { voice_id: &'a AudioVoiceId, spatial: &'a acacia_audio_spatial::PreparedSpatialParams },
            UpdateVoice { source_rotation: &'a Option<glam::Quat>, voice_id: &'a AudioVoiceId, listeners: &'a acacia_audio_spatial::AudioListenerSelection,
                volume: &'a f32, playback_rate: &'a f32, pan: &'a f32, spatial: &'a Option<acacia_audio_spatial::PreparedSpatialParams> },
            SetVoiceMixMatrix {
                voice_id: &'a AudioVoiceId,
                matrix: Option<&'a acacia_audio_core::AudioChannelMixMatrix>,
            },
            SetVoiceEffectParam {
                voice_id: &'a AudioVoiceId,
                slot: &'a usize,
                index: &'a usize,
                value: acacia_audio_effects::AudioEffectParameterValue<'a>,
            },
            SetBusEffectParam {
                bus: &'a AudioBusId,
                slot: &'a usize,
                index: &'a usize,
                value: acacia_audio_effects::AudioEffectParameterValue<'a>,
            },
            $($name { $($field: &'a $ty),* },)*
            Playback { playback: super::source::BorrowedPlayback<'a> },
            Prepared { command: super::prepared::BorrowedPrepared<'a> },
            Timed { command: super::schedule::BorrowedTimed<'a> },
            Group { group: super::group::BorrowedGroup<'a> },
            GraphReplacement { replacement: super::graph::BorrowedGraphReplacement<'a> },
            Transition { transition: super::transition::BorrowedTransition<'a> },
            Mixer { command: super::mixer::BorrowedMixer<'a> },
            StreamReplacement { replacement: super::RecordedStreamReplacement },
            Analyzer { command: super::RecordedAnalyzerCommand },
            $($lane { command: $module::Borrowed<'a> },)*
            Unavailable { command: &'static str },
        }

        pub fn encode(command: &AudioCommand, limit: usize, memory: &acacia_audio_core::AudioMemory) -> Option<(EncodedCommand, usize)> {
            let borrowed = match command {
                AudioCommand::SetVoiceSpatial { voice_id, spatial } => BorrowedCommand::SetVoiceSpatial { voice_id, spatial },
                AudioCommand::UpdateVoice { source_rotation, voice_id, listeners, volume, playback_rate, pan, spatial } => BorrowedCommand::UpdateVoice { source_rotation, voice_id, listeners, volume, playback_rate, pan, spatial },
                AudioCommand::SetVoiceMixMatrix { voice_id, matrix } => BorrowedCommand::SetVoiceMixMatrix { voice_id, matrix: matrix.as_deref() },
                AudioCommand::SetVoiceEffectParam { voice_id, slot, index, value } => BorrowedCommand::SetVoiceEffectParam { voice_id, slot, index, value: value.borrowed() },
                AudioCommand::SetBusEffectParam { bus, slot, index, value } => BorrowedCommand::SetBusEffectParam { bus, slot, index, value: value.borrowed() },
                $(AudioCommand::$name { $($field),* } => BorrowedCommand::$name { $($field),* },)*
                $(other @ AudioCommand::$lane(lane) => match $module::capture(lane) {
                    Some(command) => BorrowedCommand::$lane { command },
                    None => BorrowedCommand::Unavailable { command: unavailable_kind(other) },
                },)*
                other @ (AudioCommand::SetBusAnalyzer { .. } | AudioCommand::SetVoiceAnalyzer { .. }) =>
                    match super::RecordedAnalyzerCommand::capture(other) {
                        Some(command) => BorrowedCommand::Analyzer { command },
                        None => BorrowedCommand::Unavailable { command: unavailable_kind(other) },
                    },
                other => match super::source::BorrowedPlayback::capture(other) {
                    Some(playback) => BorrowedCommand::Playback { playback },
                    None => match super::prepared::BorrowedPrepared::capture(other) {
                        Some(command) => BorrowedCommand::Prepared { command },
                        None => match super::schedule::BorrowedTimed::capture(other) {
                            Some(command) => BorrowedCommand::Timed { command },
                            None => match super::group::BorrowedGroup::capture(other) {
                                Some(group) => BorrowedCommand::Group { group },
                                None => match super::graph::BorrowedGraphReplacement::capture(other) {
                                    Some(replacement) => BorrowedCommand::GraphReplacement { replacement },
                                    None => match super::transition::BorrowedTransition::capture(other) {
                                        Some(transition) => BorrowedCommand::Transition { transition },
                                        None => match super::mixer::BorrowedMixer::capture(other) {
                                            Some(command) => BorrowedCommand::Mixer { command },
                                            None => match super::stream::capture_replacement(other) {
                                                Some(replacement) => BorrowedCommand::StreamReplacement { replacement },
                                                None => BorrowedCommand::Unavailable { command: unavailable_kind(other) },
                                            },
                                        },
                                    },
                                },
                            },
                        },
                    },
                },
            };
            let kind = match &borrowed {
                BorrowedCommand::Group { .. } => Kind::Group,
                BorrowedCommand::Transition { .. } => Kind::Transition,
                BorrowedCommand::Unavailable { .. } => Kind::Unavailable,
                _ => Kind::Value,
            };
            EncodedCommand::new(&borrowed, kind, limit, memory)
        }

        impl RecordedAudioCommand {
            pub(super) fn encode(&self, memory: &acacia_audio_core::AudioMemory) -> Result<EncodedCommand, acacia_audio_core::AudioError> {
                EncodedCommand::try_new(self, Kind::Value, isize::MAX as usize, memory).map(|(command, _)| command)
            }

            pub fn prepare(self, layout: &acacia_audio_core::AudioSpeakerLayout, rate: u32, context: &mut super::graph_replay::ReplayContext) -> Result<AudioCommand, acacia_audio_core::AudioError> {
                Ok(match self {
                    Self::SetVoiceSpatial { voice_id, spatial } => AudioCommand::SetVoiceSpatial { voice_id, spatial: spatial.prepare(&context.graphs.memory)? },
                    Self::UpdateVoice { source_rotation, voice_id, listeners, volume, playback_rate, pan, spatial } => AudioCommand::UpdateVoice { source_rotation, voice_id, listeners, volume, playback_rate, pan, spatial: spatial.map(|spatial| spatial.prepare(&context.graphs.memory)).transpose()? },
                    Self::SetVoiceMixMatrix { voice_id, matrix } => AudioCommand::SetVoiceMixMatrix { voice_id, matrix: matrix.map(|matrix| acacia_audio_core::PreparedMixMatrix::new(matrix, &context.graphs.memory)).transpose()? },
                    Self::SetVoiceEffectParam { voice_id, slot, index, value } => AudioCommand::SetVoiceEffectParam { voice_id, slot, index, value: acacia_audio_effects::PreparedAudioEffectParameterValue::new(&value, &context.graphs.memory)? },
                    Self::SetBusEffectParam { bus, slot, index, value } => AudioCommand::SetBusEffectParam { bus, slot, index, value: acacia_audio_effects::PreparedAudioEffectParameterValue::new(&value, &context.graphs.memory)? },
                    $(Self::$name { $($field),* } => AudioCommand::$name { $($field),* },)*
                    Self::Playback { playback } => return playback.prepare(layout, rate, context),
                    Self::Prepared { command } => return command.prepare(rate, &mut context.schedule, &context.graphs.memory),
                    Self::Timed { command } => return command.prepare(&mut context.schedule, &context.graphs.memory),
                    Self::Group { group } => return group.prepare(layout, rate, context),
                    Self::GraphReplacement { replacement } => return replacement.prepare(rate, &mut context.graphs, &mut context.streams),
                    Self::Transition { transition } => return transition.prepare(layout, rate, context),
                    Self::Mixer { command } => return command.prepare(&mut context.analyzers, &mut context.schedule),
                    Self::Analyzer { command } => return command.prepare(&mut context.analyzers),
                    Self::StreamReplacement { replacement } => return super::stream::prepare_replacement(*replacement, &mut context.streams),
                    $(Self::$lane { command } => return command.prepare(layout, rate, context),)*
                    Self::Unavailable { .. } => return Err(super::replay::invalid("recording contains an unavailable replay recipe")),
                })
            }
        }
    };
}

value_commands! {
    lanes: [Mix: mix, Spatial: spatial, Reflect: reflect, Output: output],
    ClearMidiMessages { voice_id: AudioVoiceId },
    SetMidiLooping { voice_id: AudioVoiceId, looping: bool },
    SetAmbisonicRotation { voice_id: AudioVoiceId, rotation: glam::Quat },
    SetGranular { voice_id: AudioVoiceId, options: acacia_audio_voice::voice::granular::AudioGranularOptions },
    SeekGranular { voice_id: AudioVoiceId, seconds: f64, interpolation_seconds: f32 },
    SetOscillator { voice_id: AudioVoiceId, oscillator: acacia_audio_voice::voice::oscillator::AudioOscillatorOptions },
    ResetOscillatorPhase { voice_id: AudioVoiceId, phase: f64 },
    KeyOffVoice { voice_id: AudioVoiceId },
    StopVoice { voice_id: AudioVoiceId, fade: AudioFade },
    PauseVoice { voice_id: AudioVoiceId },
    ResumeVoice { voice_id: AudioVoiceId },
    SetVoiceVolume { voice_id: AudioVoiceId, volume: f32, fade: AudioFade },
    SetVoiceDucking { voice_id: AudioVoiceId, gain: f32, fade: AudioFade, dsp_sample: u64 },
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
    ControlVoiceModulator { voice_id: AudioVoiceId, slot: usize, action: acacia_audio_voice::voice::modulation::ModulatorAction },
    SetBusSidechain { bus: AudioBusId, sidechain: Option<acacia_audio_mixer::config::SidechainDuck> },
    SetVoiceTapeSpeed { voice_id: AudioVoiceId, speed: f32, ramp: AudioFade },
    SetVoicePlaybackRate { voice_id: AudioVoiceId, playback_rate: f32 },
    SetVoicePan { voice_id: AudioVoiceId, pan: f32 },
    SetVoicePosition { source_rotation: Option<glam::Quat>, voice_id: AudioVoiceId, position: glam::Vec3 },
    SetVoiceCone { voice_id: AudioVoiceId, cone: Option<acacia_audio_spatial::AudioCone> },
    SetVoiceOcclusion { voice_id: AudioVoiceId, occlusion: acacia_audio_spatial::AudioOcclusion },
    SetVoiceListenerOcclusion { voice_id: AudioVoiceId, listener: usize, occlusion: Option<acacia_audio_spatial::AudioOcclusion> },
    SetVoiceListenerOcclusions { voice_id: AudioVoiceId, occlusion: [Option<acacia_audio_spatial::AudioOcclusion>; acacia_audio_spatial::MAX_LISTENERS] },
    SetBusVolume { bus: AudioBusId, volume: f32, fade: AudioFade },
    SetVoiceSend { voice_id: AudioVoiceId, send: acacia_audio_voice::voice::routing::VoiceSend },
    SetVoiceReverbLevel { voice_id: AudioVoiceId, level: f32 },
    SetEffectSidechain { target: acacia_audio_clock::AudioEffectTargetKind, slot: usize, key: Option<AudioBusId> },
    MoveEffect { target: acacia_audio_clock::AudioEffectTargetKind, slot: usize, position: usize },
    SetVoiceEffectBypass { voice_id: AudioVoiceId, slot: usize, bypass: bool },
    SetBusEffectBypass { bus: AudioBusId, slot: usize, bypass: bool },
    SetBusSend { source: AudioBusId, target: AudioBusId, level: f32, tap: acacia_audio_clock::AudioSendTap },
    SetVcaVolume { vca: u32, volume: f32, fade: AudioFade },
    SetBusMute { bus_id: AudioBusId, muted: bool },
    SetBusSolo { bus_id: AudioBusId, soloed: bool },
    SetBusPause { bus_id: AudioBusId, paused: bool },
    SetListener { index: usize, listener: Option<acacia_audio_spatial::AudioListener> },
    SetListenerZoneFilter { index: usize, filter: acacia_audio_spatial::ListenerZoneFilter },
    SetVoiceListeners { voice_id: AudioVoiceId, selection: acacia_audio_spatial::AudioListenerSelection },
    SetMasterVolume { volume: f32 },
    SetSpeedOfSound { speed: f32 },
    SetDspClockPause { paused: bool },
    SeekVoice { voice_id: AudioVoiceId, frame: u64 },
    SetVoiceLoop { voice_id: AudioVoiceId, looping: bool, loop_region: Option<std::ops::Range<u64>> },
}

fn unavailable_kind(command: &AudioCommand) -> &'static str {
    match command {
        AudioCommand::UpdateMusicalDeadlines(_) => "update_musical_deadlines",
        AudioCommand::SetVoiceTimeStretch { .. } => "set_voice_time_stretch",
        AudioCommand::TransitionGroup(_) => "transition_group",
        AudioCommand::PlayGroup(_) => "play_group",
        AudioCommand::PlaySourceGraph { .. } => "play_source_graph",
        AudioCommand::ReplaceSourceGraph { .. } => "replace_source_graph",
        AudioCommand::PlayGranular { .. } => "play_granular",
        AudioCommand::PlayMidi { .. } => "play_midi",
        AudioCommand::ReplaceMidi { .. } => "replace_midi",
        AudioCommand::SendMidi { .. } => "send_midi",
        AudioCommand::PlayOscillator { .. } => "play_oscillator",
        AudioCommand::SetLatencyCompensation { .. } => "set_latency_compensation",
        AudioCommand::SetBusGraph { .. } => "set_bus_graph",
        AudioCommand::PlayVoice { .. } => "play_voice",
        AudioCommand::PlayStream { .. } => "play_stream",
        AudioCommand::StopVoiceAt { .. } => "stop_voice_at",
        AudioCommand::SetAutomation { .. } => "set_automation",
        AudioCommand::ControlBusModulator { .. } => "control_bus_modulator",
        AudioCommand::SetVoiceModulator { .. } => "set_voice_modulator",
        AudioCommand::ControlVoiceModulator { .. } => "control_voice_modulator",
        AudioCommand::SetBusSnapshot { .. } => "set_bus_snapshot",
        AudioCommand::SetVoicePreset { .. } => "set_voice_preset",
        AudioCommand::SetBusPreset { .. } => "set_bus_preset",
        AudioCommand::SetReverbSends(_) => "set_reverb_sends",
        AudioCommand::SetVoiceEffect { .. } => "set_voice_effect",
        AudioCommand::SetVoiceAnalyzer { .. } => "set_voice_analyzer",
        AudioCommand::SetBusEffect { .. } => "set_bus_effect",
        AudioCommand::SetBusAnalyzer { .. } => "set_bus_analyzer",
        AudioCommand::SetBusSidechain { .. } => "set_bus_sidechain",
        AudioCommand::ReplaceStream { .. } => "replace_stream",
        AudioCommand::Captured(_) => "capture_envelope",
        // `encode` records these directly, so they never become unavailable.
        AudioCommand::SetAmbisonicRotation { .. }
        | AudioCommand::SetVoiceMixMatrix { .. }
        | AudioCommand::ClearMidiMessages { .. }
        | AudioCommand::SetMidiLooping { .. }
        | AudioCommand::SetGranular { .. }
        | AudioCommand::SeekGranular { .. }
        | AudioCommand::SetOscillator { .. }
        | AudioCommand::ResetOscillatorPhase { .. }
        | AudioCommand::KeyOffVoice { .. }
        | AudioCommand::StopVoice { .. }
        | AudioCommand::PauseVoice { .. }
        | AudioCommand::ResumeVoice { .. }
        | AudioCommand::SetVoiceVolume { .. }
        | AudioCommand::SetVoiceDucking { .. }
        | AudioCommand::SetBusModulator { .. }
        | AudioCommand::SetVoiceTapeSpeed { .. }
        | AudioCommand::SetVoicePlaybackRate { .. }
        | AudioCommand::SetVoicePan { .. }
        | AudioCommand::SetVoiceSpatial { .. }
        | AudioCommand::SetVoicePosition { .. }
        | AudioCommand::SetVoiceCone { .. }
        | AudioCommand::SetVoiceOcclusion { .. }
        | AudioCommand::SetVoiceListenerOcclusion { .. }
        | AudioCommand::SetVoiceListenerOcclusions { .. }
        | AudioCommand::UpdateVoice { .. }
        | AudioCommand::SetBusVolume { .. }
        | AudioCommand::SetVoiceSend { .. }
        | AudioCommand::SetVoiceReverbLevel { .. }
        | AudioCommand::SetEffectSidechain { .. }
        | AudioCommand::MoveEffect { .. }
        | AudioCommand::SetVoiceEffectParam { .. }
        | AudioCommand::SetVoiceEffectBypass { .. }
        | AudioCommand::SetBusEffectParam { .. }
        | AudioCommand::SetBusEffectBypass { .. }
        | AudioCommand::SetBusSend { .. }
        | AudioCommand::SetVcaVolume { .. }
        | AudioCommand::SetBusMute { .. }
        | AudioCommand::SetBusSolo { .. }
        | AudioCommand::SetBusPause { .. }
        | AudioCommand::SetListener { .. }
        | AudioCommand::SetListenerZoneFilter { .. }
        | AudioCommand::SetVoiceListeners { .. }
        | AudioCommand::SetMasterVolume { .. }
        | AudioCommand::SetSpeedOfSound { .. }
        | AudioCommand::SetDspClockPause { .. }
        | AudioCommand::SeekVoice { .. }
        | AudioCommand::SetVoiceLoop { .. } => "recorded",
        AudioCommand::Mix(command) => mix::kind(command),
        AudioCommand::Spatial(command) => spatial::kind(command),
        AudioCommand::Reflect(command) => reflect::kind(command),
        AudioCommand::Output(command) => output::kind(command),
    }
}
