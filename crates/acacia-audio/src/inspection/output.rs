use serde::{Deserialize, Serialize};

use crate::{AudioEvents, AudioMixer, AudioState, BeatClock, BusId, Spatializer, VoiceId};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OutputInspection {
    pub secondaries: Vec<SecondaryOutputInspection>,
    pub objects: Option<AudioObjectInspection>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioObjectInspection {
    pub bus: String,
    pub max_objects: u32,
    pub fallback: Spatializer,
    pub objects: Vec<VoiceId>,
    pub folded: Vec<VoiceId>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SecondaryOutputInspection {
    pub name: String,
    pub bus: BusId,
    pub volume_db: f32,
    /// Empty when the caller reads this output instead of a device.
    pub device_id: String,
    pub device_name: String,
    pub sample_rate: Option<u32>,
    pub channels: Option<u16>,
    pub finished: bool,
    pub error: Option<String>,
    pub written_frames: u64,
    pub underrun_frames: u64,
    pub dropped_frames: u64,
}

pub(super) fn capture(
    audio: &AudioState,
    _mixer: &AudioMixer,
    _events: Option<&AudioEvents>,
    _beat: Option<&BeatClock>,
) -> Option<OutputInspection> {
    let secondaries: Vec<_> = audio
        .secondary_outputs()
        .iter()
        .map(|output| {
            let status = output.status();
            let format = output.format();
            SecondaryOutputInspection {
                name: output.name().to_owned(),
                bus: output.bus(),
                volume_db: output.volume_db(),
                device_id: format.map_or_else(String::new, |format| format.device_id.clone()),
                device_name: format.map_or_else(String::new, |format| format.device_name.clone()),
                sample_rate: format.map(|format| format.sample_rate),
                channels: format.map(|format| format.channels),
                finished: status.finished,
                error: output.error(),
                written_frames: output.written_frames(),
                underrun_frames: output.underrun_frames(),
                dropped_frames: status.dropped_frames,
            }
        })
        .collect();
    let objects = audio
        .audio_object_config()
        .map(|config| AudioObjectInspection {
            bus: config.bus.clone(),
            max_objects: config.max_objects,
            fallback: config.fallback,
            objects: audio.audio_objects().to_vec(),
            folded: audio.folded_audio_objects().collect(),
            error: audio.audio_objects_error().map(str::to_owned),
        });
    (!secondaries.is_empty() || objects.is_some()).then_some(OutputInspection {
        secondaries,
        objects,
    })
}
