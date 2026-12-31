use crate::AudioSourceGraphDefinition;
use acacia_audio_capture::{
    RecordedAnalyzer, RecordedBusGraph, RecordedGraphClip, RecordedGraphClipSource, RecordedSpatialVoice,
};
use acacia_audio_clock::AudioAutomationPoint;
use acacia_audio_core::AudioSpeakerLayout;
use acacia_audio_core::AudioVoiceId;
use acacia_audio_spatial::RecordedAudioReverbZones;

use acacia_audio_mixer::mixer::state::RecordedReflections;
use std::collections::BTreeMap;

pub type AudioCommandRecord = acacia_audio_capture_api::AudioCommandRecord<
    acacia_audio_capture::MixerCaptureDocument<crate::control_host::DeviceHost>,
>;

pub type AudioCommandCaptureLog = acacia_audio_capture_api::AudioCommandCaptureLog<
    acacia_audio_capture::MixerCaptureDocument<crate::control_host::DeviceHost>,
>;

pub type RecordedAudioCommand = acacia_audio_capture::RecordedAudioCommand<crate::AudioSourceGraphDefinition>;

pub type RecordedGraph<
    D = AudioSourceGraphDefinition,
    C = BTreeMap<String, RecordedGraphClip>,
    N = Vec<(u32, RecordedGraphClipSource)>,
    S = Vec<u8>,
> = acacia_audio_capture::RecordedGraph<D, C, N, S>;

pub type RecordedGraphReplacement<G = RecordedGraph> = acacia_audio_capture::RecordedGraphReplacement<G>;

pub type RecordedGraphReplacementState<G = Box<RecordedGraph>> = acacia_audio_capture::RecordedGraphReplacementState<G>;

pub type RecordedVoiceGroup<V = Vec<RecordedPlayback>> = acacia_audio_capture::RecordedVoiceGroup<V>;

pub type RecordedPlayback = acacia_audio_capture::RecordedPlayback<crate::AudioSourceGraphDefinition>;

pub type RecordedSource = acacia_audio_capture::RecordedSource<crate::AudioSourceGraphDefinition>;

pub type RecordedTransition<V = Vec<RecordedPreparedVoice>, O = Vec<AudioVoiceId>> =
    acacia_audio_capture::RecordedTransition<V, O>;

pub type RecordedPreparedVoice<
    P = RecordedPlayback,
    A = Vec<AudioAutomationPoint>,
    H = Vec<u32>,
    D = RecordedAnalyzer,
    S = Vec<u8>,
    M = Box<acacia_audio_midi::sampler::recording::RecordedMidiSampler>,
> = acacia_audio_capture::RecordedPreparedVoice<P, A, H, D, S, M>;

pub type RecordedMixerVoice<P = RecordedPreparedVoice> = acacia_audio_capture::RecordedMixerVoice<P>;

pub type RecordedMixerState<
    G = RecordedBusGraph,
    V = Vec<Option<RecordedMixerVoice>>,
    S = Vec<Option<RecordedSpatialVoice>>,
    R = RecordedAudioReverbZones,
    L = AudioSpeakerLayout,
    C = Vec<u8>,
    Q = Vec<acacia_audio_capture::RecordedGroupCheckpoint>,
    T = Vec<Option<crate::RecordedTransition>>,
    X = Option<RecordedReflections>,
> = acacia_audio_capture::RecordedMixerState<G, V, S, R, L, C, Q, T, X>;

mod control;
pub use control::{AudioCommandCapture, AudioCommandReplay};

#[cfg(test)]
#[path = "tests/command_capture.rs"]
mod command_capture_tests;
