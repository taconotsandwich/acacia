use serde::{Deserialize, Serialize};

use crate::{AudioCommand, BusId, Fade, VoiceId};

macro_rules! value_commands {
    ($($name:ident { $($field:ident: $ty:ty),* $(,)? }),* $(,)?) => {
        #[derive(Debug, Clone, Serialize, Deserialize)]
        #[serde(tag = "operation", rename_all = "snake_case")]
        pub enum RecordedAudioCommand {
            SetVoiceSpatial { voice_id: VoiceId, spatial: crate::SpatialParams },
            UpdateVoice { source_rotation: Option<glam::Quat>, voice_id: VoiceId, listeners: crate::ListenerSelection,
                volume: f32, playback_rate: f32, pan: f32, spatial: Option<crate::SpatialParams> },
            SetVoiceMixMatrix { voice_id: VoiceId, matrix: Option<crate::ChannelMixMatrix> },
            SetVoiceEffectParam { voice_id: VoiceId, slot: usize, index: usize, value: crate::DspValue<'static> },
            SetBusEffectParam { bus: BusId, slot: usize, index: usize, value: crate::DspValue<'static> },
            $($name { $($field: $ty),* },)*
            Playback { playback: Box<super::source::RecordedPlayback> },
            Prepared { command: Box<super::RecordedPreparedCommand> },
            Timed { command: Box<super::RecordedTimedCommand> },
            Group { group: Box<super::RecordedVoiceGroup> },
            GraphReplacement { replacement: Box<super::RecordedGraphReplacement> },
            Transition { transition: Box<super::RecordedTransition> },
            Mixer { command: Box<super::RecordedMixerCommand> },
            StreamReplacement { replacement: Box<super::RecordedStreamReplacement> },
            Analyzer { command: Box<super::RecordedAnalyzerCommand> },
            /// A command whose owned replay recipe is not available.
            Unavailable { command: String },
        }

        #[derive(Serialize)]
        #[serde(tag = "operation", rename_all = "snake_case")]
        enum BorrowedCommand<'a> {
            SetVoiceSpatial { voice_id: &'a VoiceId, spatial: &'a crate::PreparedSpatialParams },
            UpdateVoice { source_rotation: &'a Option<glam::Quat>, voice_id: &'a VoiceId, listeners: &'a crate::ListenerSelection,
                volume: &'a f32, playback_rate: &'a f32, pan: &'a f32, spatial: &'a Option<crate::PreparedSpatialParams> },
            SetVoiceMixMatrix { voice_id: &'a VoiceId, matrix: Option<&'a crate::ChannelMixMatrix> },
            SetVoiceEffectParam { voice_id: &'a VoiceId, slot: &'a usize, index: &'a usize, value: crate::DspValue<'a> },
            SetBusEffectParam { bus: &'a BusId, slot: &'a usize, index: &'a usize, value: crate::DspValue<'a> },
            $($name { $($field: &'a $ty),* },)*
            Playback { playback: Box<super::source::BorrowedPlayback<'a>> },
            Prepared { command: Box<super::prepared::BorrowedPrepared<'a>> },
            Timed { command: Box<super::schedule::BorrowedTimed<'a>> },
            Group { group: Box<super::group::BorrowedGroup<'a>> },
            GraphReplacement { replacement: Box<super::graph::BorrowedGraphReplacement<'a>> },
            Transition { transition: Box<super::transition::BorrowedTransition<'a>> },
            Mixer { command: Box<super::mixer::BorrowedMixer<'a>> },
            StreamReplacement { replacement: Box<super::RecordedStreamReplacement> },
            Analyzer { command: Box<super::RecordedAnalyzerCommand> },
            Unavailable { command: &'static str },
        }

        pub(super) fn encode(command: &AudioCommand, limit: usize) -> Option<(RecordedAudioCommand, usize)> {
            let borrowed = match command {
                AudioCommand::SetVoiceSpatial { voice_id, spatial } => BorrowedCommand::SetVoiceSpatial { voice_id, spatial },
                AudioCommand::UpdateVoice { source_rotation, voice_id, listeners, volume, playback_rate, pan, spatial } => BorrowedCommand::UpdateVoice { source_rotation, voice_id, listeners, volume, playback_rate, pan, spatial },
                AudioCommand::SetVoiceMixMatrix { voice_id, matrix } => BorrowedCommand::SetVoiceMixMatrix { voice_id, matrix: matrix.as_deref() },
                AudioCommand::SetVoiceEffectParam { voice_id, slot, index, value } => BorrowedCommand::SetVoiceEffectParam { voice_id, slot, index, value: value.borrowed() },
                AudioCommand::SetBusEffectParam { bus, slot, index, value } => BorrowedCommand::SetBusEffectParam { bus, slot, index, value: value.borrowed() },
                $(AudioCommand::$name { $($field),* } => BorrowedCommand::$name { $($field),* },)*
                other @ (AudioCommand::SetBusAnalyzer { .. } | AudioCommand::SetVoiceAnalyzer { .. }) =>
                    match super::RecordedAnalyzerCommand::capture(other) {
                        Some(command) => BorrowedCommand::Analyzer { command: Box::new(command) },
                        None => BorrowedCommand::Unavailable { command: unavailable_kind(other) },
                    },
                other => match super::source::BorrowedPlayback::capture(other) {
                    Some(playback) => BorrowedCommand::Playback { playback: Box::new(playback) },
                    None => match super::prepared::BorrowedPrepared::capture(other) {
                        Some(command) => BorrowedCommand::Prepared { command: Box::new(command) },
                        None => match super::schedule::BorrowedTimed::capture(other) {
                            Some(command) => BorrowedCommand::Timed { command: Box::new(command) },
                            None => match super::group::BorrowedGroup::capture(other) {
                                Some(group) => BorrowedCommand::Group { group: Box::new(group) },
                                None => match super::graph::BorrowedGraphReplacement::capture(other) {
                                    Some(replacement) => BorrowedCommand::GraphReplacement { replacement: Box::new(replacement) },
                                    None => match super::transition::BorrowedTransition::capture(other) {
                                        Some(transition) => BorrowedCommand::Transition { transition: Box::new(transition) },
                                        None => match super::mixer::BorrowedMixer::capture(other) {
                                            Some(command) => BorrowedCommand::Mixer { command: Box::new(command) },
                                            None => match super::RecordedStreamReplacement::capture(other) {
                                                Some(replacement) => BorrowedCommand::StreamReplacement { replacement: Box::new(replacement) },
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
            let mut writer = LimitedWriter { bytes: Vec::new(), limit };
            serde_json::to_writer(&mut writer, &borrowed).ok()?;
            // Besides owning only bounded data, this rejects non-finite values
            // which JSON serializes as null but cannot replay as numbers.
            Some((serde_json::from_slice(&writer.bytes).ok()?, writer.bytes.len()))
        }

        impl RecordedAudioCommand {
            pub(super) fn prepare(self, layout: &crate::SpeakerLayout, rate: u32, context: &mut super::graph_replay::ReplayContext) -> Result<AudioCommand, crate::AudioError> {
                Ok(match self {
                    Self::SetVoiceSpatial { voice_id, spatial } => AudioCommand::SetVoiceSpatial { voice_id, spatial: spatial.prepare(&context.graphs.memory)? },
                    Self::UpdateVoice { source_rotation, voice_id, listeners, volume, playback_rate, pan, spatial } => AudioCommand::UpdateVoice { source_rotation, voice_id, listeners, volume, playback_rate, pan, spatial: spatial.map(|spatial| spatial.prepare(&context.graphs.memory)).transpose()? },
                    Self::SetVoiceMixMatrix { voice_id, matrix } => AudioCommand::SetVoiceMixMatrix { voice_id, matrix: matrix.map(|matrix| crate::PreparedMixMatrix::new(matrix, &context.graphs.memory)).transpose()? },
                    Self::SetVoiceEffectParam { voice_id, slot, index, value } => AudioCommand::SetVoiceEffectParam { voice_id, slot, index, value: value.prepare(&context.graphs.memory)? },
                    Self::SetBusEffectParam { bus, slot, index, value } => AudioCommand::SetBusEffectParam { bus, slot, index, value: value.prepare(&context.graphs.memory)? },
                    $(Self::$name { $($field),* } => AudioCommand::$name { $($field),* },)*
                    Self::Playback { playback } => return playback.prepare(layout, rate, context),
                    Self::Prepared { command } => return command.prepare(rate, &mut context.schedule, &context.graphs.memory),
                    Self::Timed { command } => return command.prepare(&mut context.schedule, &context.graphs.memory),
                    Self::Group { group } => return group.prepare(layout, rate, context),
                    Self::GraphReplacement { replacement } => return replacement.prepare(rate, &mut context.graphs, &mut context.streams),
                    Self::Transition { transition } => return transition.prepare(layout, rate, context),
                    Self::Mixer { command } => return command.prepare(&mut context.analyzers, &mut context.schedule),
                    Self::Analyzer { command } => return command.prepare(&mut context.analyzers),
                    Self::StreamReplacement { replacement } => return replacement.prepare(&mut context.streams),
                    Self::Unavailable { .. } => return Err(super::replay::invalid("recording contains an unavailable replay recipe")),
                })
            }
        }
    };
}

value_commands! {
    ClearMidiMessages { voice_id: VoiceId },
    SetMidiLooping { voice_id: VoiceId, looping: bool },
    SetAmbisonicRotation { voice_id: VoiceId, rotation: glam::Quat },
    SetGranular { voice_id: VoiceId, options: crate::GranularOptions },
    SeekGranular { voice_id: VoiceId, seconds: f64, interpolation_seconds: f32 },
    SetOscillator { voice_id: VoiceId, oscillator: crate::OscillatorOptions },
    ResetOscillatorPhase { voice_id: VoiceId, phase: f64 },
    KeyOffVoice { voice_id: VoiceId },
    StopVoice { voice_id: VoiceId, fade: Fade },
    PauseVoice { voice_id: VoiceId },
    ResumeVoice { voice_id: VoiceId },
    SetVoiceVolume { voice_id: VoiceId, volume: f32, fade: Fade },
    SetVoiceDucking { voice_id: VoiceId, gain: f32, fade: Fade, dsp_sample: u64 },
    SetBusModulator { bus: BusId, slot: usize, modulator: Option<crate::Modulator> },
    ControlBusModulator { bus: BusId, slot: usize, action: crate::ModulatorAction },
    ControlVoiceModulator { voice_id: VoiceId, slot: usize, action: crate::ModulatorAction },
    SetBusSidechain { bus: BusId, sidechain: Option<crate::mixer::topology::SidechainDuck> },
    SetVoiceTapeSpeed { voice_id: VoiceId, speed: f32, ramp: Fade },
    SetVoicePlaybackRate { voice_id: VoiceId, playback_rate: f32 },
    SetVoicePan { voice_id: VoiceId, pan: f32 },
    SetVoicePosition { source_rotation: Option<glam::Quat>, voice_id: VoiceId, position: glam::Vec3 },
    SetVoiceCone { voice_id: VoiceId, cone: Option<crate::DirectionalCone> },
    SetVoiceOcclusion { voice_id: VoiceId, occlusion: crate::OcclusionParams },
    SetVoiceListenerOcclusion { voice_id: VoiceId, listener: usize, occlusion: Option<crate::OcclusionParams> },
    SetVoiceListenerOcclusions { voice_id: VoiceId, occlusion: [Option<crate::OcclusionParams>; crate::MAX_LISTENERS] },
    SetBusVolume { bus: BusId, volume: f32, fade: Fade },
    SetVoiceSend { voice_id: VoiceId, send: crate::VoiceSend },
    SetVoiceReverbLevel { voice_id: VoiceId, level: f32 },
    MoveEffect { target: crate::EffectTarget, slot: usize, position: usize },
    SetVoiceEffectBypass { voice_id: VoiceId, slot: usize, bypass: bool },
    SetBusEffectBypass { bus: BusId, slot: usize, bypass: bool },
    SetBusSend { source: BusId, target: BusId, level: f32, tap: crate::SendTap },
    SetVcaVolume { vca: u32, volume: f32, fade: Fade },
    SetBusMute { bus_id: BusId, muted: bool },
    SetBusSolo { bus_id: BusId, soloed: bool },
    SetBusPause { bus_id: BusId, paused: bool },
    SetListener { index: usize, listener: Option<crate::AudioListener> },
    SetVoiceListeners { voice_id: VoiceId, selection: crate::ListenerSelection },
    SetMasterVolume { volume: f32 },
    SetSpeedOfSound { speed: f32 },
    SetDspClockPause { paused: bool },
    SeekVoice { voice_id: VoiceId, frame: u64 },
    SetVoiceLoop { voice_id: VoiceId, looping: bool, loop_region: Option<std::ops::Range<u64>> },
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
        AudioCommand::SetReverbZones(_) => "set_reverb_zones",
        AudioCommand::SetVoiceEffect { .. } => "set_voice_effect",
        AudioCommand::SetVoiceAnalyzer { .. } => "set_voice_analyzer",
        AudioCommand::SetBusEffect { .. } => "set_bus_effect",
        AudioCommand::SetBusAnalyzer { .. } => "set_bus_analyzer",
        AudioCommand::SetBusSidechain { .. } => "set_bus_sidechain",
        AudioCommand::ReplaceStream { .. } => "replace_stream",
        AudioCommand::Captured(_) => "capture_envelope",
        _ => "unavailable",
    }
}

struct LimitedWriter {
    bytes: Vec<u8>,
    limit: usize,
}

pub(super) fn encoded_size(value: &impl Serialize, limit: usize) -> Option<usize> {
    let mut writer = LimitedWriter {
        bytes: Vec::new(),
        limit,
    };
    serde_json::to_writer(&mut writer, value).ok()?;
    Some(writer.bytes.len())
}

impl std::io::Write for LimitedWriter {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        if bytes.len() > self.limit.saturating_sub(self.bytes.len()) {
            return Err(std::io::Error::other("command capture byte limit exceeded"));
        }
        self.bytes.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
