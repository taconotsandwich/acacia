use crate::mixer::state::ReflectionStorage;

use acacia_audio_core::AudioVoiceId;
use acacia_audio_spatial::spatial::paths::VoiceTap;

/// Only results of the geometry reach the mixer: storage built ahead of time,
/// and the taps each voice renders.
#[derive(Debug)]
pub enum ReflectCommand {
    /// Replace the mixer's storage. What it holds moves across, so this makes no
    /// sound of its own.
    Prepare { storage: Box<ReflectionStorage> },
    /// Replace one voice's taps. No taps forgets the voice.
    SetVoiceTaps {
        voice_id: AudioVoiceId,
        taps: Box<[VoiceTap]>,
    },
}

impl ReflectCommand {
    pub(super) fn route_delivery(&mut self, _queue: acacia_audio_voice::voice::monitor::delivery::DeliveryQueue) {}

    pub(super) fn report_retired(&self, _state: acacia_audio_core::AudioRenderState, _sample: u64) {}
}
