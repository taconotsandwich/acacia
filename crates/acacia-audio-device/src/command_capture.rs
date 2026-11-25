use crate::SourceGraphDefinition;
use acacia_audio_clock::AutomationPoint;
use acacia_audio_core::SpeakerLayout;
use acacia_audio_core::VoiceId;
use acacia_audio_mixer::{
    command_capture::RecordedAnalyzer, command_capture::RecordedBusGraph,
    command_capture::RecordedGraphClip, command_capture::RecordedGraphClipSource,
    command_capture::RecordedSpatialVoice,
};
use acacia_audio_spatial::reverb_zone::RecordedReverbZones;

use acacia_audio_mixer::mixer::state::RecordedReflections;
use std::collections::BTreeMap;

pub type AudioCommandRecord = acacia_audio_capture_api::AudioCommandRecord<
    acacia_audio_mixer::command_capture::MixerCaptureDocument<crate::control_host::DeviceHost>,
>;

pub type AudioCommandCaptureLog = acacia_audio_capture_api::AudioCommandCaptureLog<
    acacia_audio_mixer::command_capture::MixerCaptureDocument<crate::control_host::DeviceHost>,
>;

pub type RecordedAudioCommand =
    acacia_audio_mixer::command_capture::RecordedAudioCommand<crate::SourceGraphDefinition>;

pub type RecordedGraph<
    D = SourceGraphDefinition,
    C = BTreeMap<String, RecordedGraphClip>,
    N = Vec<(u32, RecordedGraphClipSource)>,
    S = Vec<u8>,
> = acacia_audio_mixer::command_capture::RecordedGraph<D, C, N, S>;

pub type RecordedGraphReplacement<G = RecordedGraph> =
    acacia_audio_mixer::command_capture::RecordedGraphReplacement<G>;

pub type RecordedGraphReplacementState<G = Box<RecordedGraph>> =
    acacia_audio_mixer::command_capture::RecordedGraphReplacementState<G>;

pub type RecordedVoiceGroup<V = Vec<RecordedPlayback>> =
    acacia_audio_mixer::command_capture::RecordedVoiceGroup<V>;

pub type RecordedPlayback =
    acacia_audio_mixer::command_capture::RecordedPlayback<crate::SourceGraphDefinition>;

pub type RecordedSource =
    acacia_audio_mixer::command_capture::RecordedSource<crate::SourceGraphDefinition>;

pub type RecordedTransition<V = Vec<RecordedPreparedVoice>, O = Vec<VoiceId>> =
    acacia_audio_mixer::command_capture::RecordedTransition<V, O>;

pub type RecordedPreparedVoice<
    P = RecordedPlayback,
    A = Vec<AutomationPoint>,
    H = Vec<u32>,
    D = RecordedAnalyzer,
    S = Vec<u8>,
    M = Box<acacia_audio_midi::sampler::recording::RecordedMidiSampler>,
> = acacia_audio_mixer::command_capture::RecordedPreparedVoice<P, A, H, D, S, M>;

pub type RecordedMixerVoice<P = RecordedPreparedVoice> =
    acacia_audio_mixer::command_capture::RecordedMixerVoice<P>;

pub type RecordedMixerState<
    G = RecordedBusGraph,
    V = Vec<Option<RecordedMixerVoice>>,
    S = Vec<Option<RecordedSpatialVoice>>,
    R = RecordedReverbZones,
    L = SpeakerLayout,
    C = Vec<u8>,
    Q = Vec<acacia_audio_mixer::command_capture::RecordedGroupCheckpoint>,
    T = Vec<Option<crate::RecordedTransition>>,
    X = Option<RecordedReflections>,
> = acacia_audio_mixer::command_capture::RecordedMixerState<G, V, S, R, L, C, Q, T, X>;

mod control;
pub use control::{AudioCommandCapture, AudioCommandReplay};
