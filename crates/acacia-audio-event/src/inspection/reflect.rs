use acacia_audio_clock::BeatClock;
use acacia_audio_device::state::internal::AudioStateInternal as _;
use serde::{Deserialize, Serialize};

use crate::AudioEvents;
use acacia_audio_core::AudioVoiceId;
use acacia_audio_device::{AudioMixer, AudioState};
use acacia_audio_spatial::schema::AudioReflectSettings;
use acacia_audio_spatial::spatial::paths::VoiceTap;

/// Present while at least one voice renders a tap.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReflectInspection {
    pub settings: AudioReflectSettings,
    pub voices: Vec<VoiceTapsInspection>,
}

/// The taps the last update published for one voice.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VoiceTapsInspection {
    pub voice: AudioVoiceId,
    pub taps: Vec<VoiceTap>,
}

pub(super) fn capture(
    audio: &AudioState,
    _mixer: &AudioMixer,
    _events: Option<&AudioEvents>,
    _beat: Option<&BeatClock>,
) -> Option<ReflectInspection> {
    let mut voices: Vec<_> = audio
        .published_reflections()
        .map(|(voice, taps)| VoiceTapsInspection {
            voice,
            taps: taps.to_vec(),
        })
        .collect();
    voices.sort_by_key(|voice| voice.voice);
    (!voices.is_empty()).then(|| ReflectInspection {
        settings: *audio.reflection_settings(),
        voices,
    })
}
