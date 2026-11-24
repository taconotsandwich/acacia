use acacia_audio_clock::BeatClock;
use acacia_audio_device::state::output::secondary::AudioStateInternal as _;
use serde::{Deserialize, Serialize};

use crate::AudioEvents;
use acacia_audio_core::{BusId, VoiceId};
use acacia_audio_device::{AudioMixer, AudioState};
use acacia_audio_mixer::analysis::EnvelopeOptions;
use acacia_audio_spatial::spatial::hrtf::Spatializer;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OutputInspection {
    pub secondaries: Vec<SecondaryOutputInspection>,
    pub objects: Option<AudioObjectInspection>,
    pub haptics: Vec<HapticBusInspection>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HapticBusInspection {
    pub bus: String,
    pub device: u32,
    pub low_gain: f32,
    pub high_gain: f32,
    pub envelope: EnvelopeOptions,
    /// The envelope the last drive read.
    pub level: f32,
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
    let haptics: Vec<_> = audio
        .haptic_buses()
        .filter_map(|bus| {
            let (device, level, low_gain, high_gain) = audio.haptic_bus(bus)?;
            Some(HapticBusInspection {
                bus: bus.to_owned(),
                device,
                low_gain,
                high_gain,
                envelope: audio.haptic_bus_envelope(bus)?,
                level,
            })
        })
        .collect();
    (!secondaries.is_empty() || objects.is_some() || !haptics.is_empty()).then_some(
        OutputInspection {
            secondaries,
            objects,
            haptics,
        },
    )
}
