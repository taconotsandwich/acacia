use acacia_audio_bank::AudioBankAssetInspection;
use acacia_audio_bank::AudioBanksInternal as _;
use acacia_audio_clock::BeatClock;
use acacia_audio_device::processor::AudioProcessors;
use acacia_audio_device::state::internal::AudioStateInternal as _;
use acacia_audio_io::input::inspection::AudioInputInternal as _;
use acacia_audio_mixer::{
    processor::plugin::AudioPluginId, processor::registry::AudioProcessor, processor::registry::AudioProcessorId,
    processor::registry::AudioProcessorKind,
};
use acacia_audio_mixer_control::control::internal::AudioMixerInternal as _;
use acacia_audio_mixer_control::inspection::{AudioBusInspection, AudioVcaInspection, AudioVoiceInspection};

use serde::{Deserialize, Serialize};

use crate::AudioEvents;
use acacia_audio_bank::AudioBankInfo;
use acacia_audio_core::{AudioError, AudioSampleMemory, AudioVoiceId};
use acacia_audio_device::{AudioMixer, AudioState};
use acacia_audio_effects::effects::AudioEffectParameterInfo;
use acacia_audio_mixer::event::parameter::AudioEventParameterInfo;
use acacia_audio_spatial::spatial::listeners::AudioListener;
use acacia_audio_voice::stream::diagnostics::AudioDiagnosticsSnapshot;

mod delivery;
pub use delivery::DeliveryInspection;
mod mix;
pub use mix::{
    BusAnalysisInspection, LoudnessInspection, MAX_SPECTRUM_BANDS, MixInspection, SpectrumInspection,
    VoiceContributionInspection, VoicePathInspection,
};
mod output;
pub use output::{AudioObjectInspection, HapticBusInspection, OutputInspection, SecondaryOutputInspection};
mod provider;
pub use provider::{
    AUDIO_EDIT_RESULT_ENTITY, AUDIO_INSPECTION_DOMAIN, AUDIO_SNAPSHOT_ENTITY, AudioInspectionError,
    AudioInspectionProvider, AudioLiveCaptureResource, MAX_AUDIO_LIVE_EDIT_BYTES, STALE_AUDIO_RUNTIME_PREFIX,
    ScopedAudioEdit, apply_audio_command_json, apply_audio_command_result, audio_inspection_provider, audio_runtime_id,
    capture_audio_inspection, decode_audio_command_records, decode_audio_inspection_record, encode_audio_edit,
    encode_scoped_audio_edit, is_stale_audio_runtime_error,
};
mod reflect;
pub use reflect::ReflectInspection;
mod spatial;
pub use spatial::{
    ListenerReverbBusTarget, ListenerReverbZoneContribution, ListenerSpatialInspection, ReverbBusSlotInspection,
    RoomPortalInspection, RoomPortalRouteInspection, SpatialInspection,
};
mod sync;
pub use sync::SyncInspection;

pub const MAX_AUDIO_INSPECTION_BYTES: usize = 16 * 1024 * 1024;

/// An owned control-thread view. Controls are the last accepted values; meters,
/// playheads and status are individually published render-thread observations,
/// not an atomic view of one rendered sample. Capturing consumes no notices.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioInspection {
    pub dsp_sample: u64,
    pub sample_rate: u32,
    pub paused: bool,
    pub master_volume: f32,
    pub output_latency_frames: u64,
    pub diagnostics: AudioDiagnosticsSnapshot,
    pub sample_memory: AudioSampleMemory,
    pub banks: Vec<AudioBankInfo>,
    pub bank_assets: Vec<AudioBankAssetInspection>,
    pub listeners: Vec<AudioListenerInspection>,
    pub voices: Vec<AudioVoiceInspection>,
    pub buses: Vec<AudioBusInspection>,
    pub vcas: Vec<AudioVcaInspection>,
    pub events: Option<AudioEventsInspection>,
    pub beat: Option<AudioBeatInspection>,
    pub input: Option<acacia_audio_io::AudioInputInspection>,
    pub processors: Option<AudioProcessorsInspection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sync: Option<SyncInspection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mix: Option<MixInspection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reflect: Option<ReflectInspection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delivery: Option<DeliveryInspection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<OutputInspection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spatial: Option<SpatialInspection>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioProcessorsInspection {
    pub factories: Vec<AudioProcessorInspection>,
    pub plugins: Vec<AudioPluginInspection>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioProcessorInspection {
    pub id: AudioProcessorId,
    pub name: String,
    pub kind: AudioProcessorKind,
    pub live_instances: usize,
    pub fault_count: u64,
    pub parameters: Vec<AudioEffectParameterInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioPluginInspection {
    pub id: AudioPluginId,
    pub name: String,
    pub path: String,
    pub processors: Vec<AudioProcessorId>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioListenerInspection {
    pub index: usize,
    pub listener: AudioListener,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioEventsInspection {
    pub instances: Vec<AudioEventInspection>,
    pub globals: Vec<AudioEventParameterInspection>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioEventInspection {
    pub id: acacia_audio_core::AudioEventId,
    pub name: String,
    pub asset_reference: Option<String>,
    pub parent: Option<acacia_audio_core::AudioEventId>,
    pub bus: String,
    pub state: crate::EventState,
    pub volume: f32,
    pub playback_rate: f32,
    pub paused: bool,
    pub released: bool,
    pub timeline_position: f64,
    pub voices: Vec<AudioVoiceId>,
    pub retiring_voices: Vec<AudioVoiceId>,
    pub parameters: Vec<AudioEventParameterInspection>,
    pub builtins: Vec<AudioBuiltinParameterInspection>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioEventParameterInspection {
    pub definition: AudioEventParameterInfo,
    pub value: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioBuiltinParameterInspection {
    pub name: String,
    pub value: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioBeatInspection {
    pub bpm: f64,
    pub beat: f64,
    pub signature: (u8, u8),
    pub ticks_per_quarter_note: u16,
    pub origin_sample: u64,
    pub tempo_map: Vec<acacia_audio_clock::TempoSegment>,
}

impl AudioInspection {
    /// Allocate an independent snapshot on the control thread. Pass controllers
    /// from the same runtime. Omitted event/beat controllers remain absent.
    pub fn capture(
        audio: &AudioState,
        mixer: &AudioMixer,
        events: Option<&AudioEvents>,
        beat: Option<&BeatClock>,
    ) -> Self {
        let clock = audio.clock_handle();
        let (banks, bank_assets) = audio.banks().inspect();
        Self {
            dsp_sample: clock.current_samples(),
            sample_rate: clock.sample_rate(),
            paused: clock.is_paused(),
            master_volume: audio.master_volume(),
            output_latency_frames: clock.output_latency_frames(),
            diagnostics: audio.diagnostics(),
            sample_memory: audio.banks().memory().samples(),
            banks,
            bank_assets,
            listeners: audio
                .listeners()
                .iter()
                .map(|(index, listener)| AudioListenerInspection {
                    index,
                    listener: *listener,
                })
                .collect(),
            voices: audio.inspect_voices(),
            buses: mixer.inspect_buses(),
            vcas: mixer
                .vcas()
                .iter()
                .map(|vca| AudioVcaInspection {
                    id: vca.id,
                    name: vca.name.clone(),
                    volume: vca.volume,
                })
                .collect(),
            events: events.map(AudioEvents::inspect_events),
            beat: beat.map(|beat| AudioBeatInspection {
                bpm: beat.bpm(),
                beat: beat.beat(),
                signature: beat.signature(),
                ticks_per_quarter_note: beat.ticks_per_quarter_note(),
                origin_sample: beat.origin_sample(),
                tempo_map: beat.tempo_map().segments().to_vec(),
            }),
            input: None,
            processors: None,
            sync: sync::capture(audio, mixer, events, beat),
            mix: mix::capture(audio, mixer, events, beat),
            reflect: reflect::capture(audio, mixer, events, beat),
            delivery: delivery::capture(audio, mixer, events, beat),
            output: output::capture(audio, mixer, events, beat),
            spatial: spatial::capture(audio, mixer, events, beat),
        }
    }

    pub fn with_input(mut self, input: Option<&acacia_audio_io::AudioInput>) -> Self {
        self.input = input.map(acacia_audio_io::AudioInput::inspect);
        self
    }

    /// Copy factory metadata without retaining plugin leases or creating processors.
    pub fn with_processors(mut self, processors: Option<&AudioProcessors>) -> Self {
        self.processors = processors.map(|processors| {
            let registry = processors.lock();
            AudioProcessorsInspection {
                factories: registry
                    .iter()
                    .map(|(id, processor)| AudioProcessorInspection {
                        id,
                        name: processor.name().into(),
                        kind: processor.kind(),
                        live_instances: processor.live_instances(),
                        fault_count: processor.fault_count(),
                        parameters: match processor {
                            AudioProcessor::Effect(factory) => factory.parameters().to_vec(),
                            AudioProcessor::Spatializer(_) => Vec::new(),
                        },
                    })
                    .collect(),
                plugins: registry
                    .plugins()
                    .map(|(id, plugin)| AudioPluginInspection {
                        id,
                        name: plugin.name().into(),
                        path: plugin.path().to_string_lossy().into_owned(),
                        processors: plugin.processors().collect(),
                    })
                    .collect(),
            }
        });
        self
    }

    /// UTF-8 JSON, preserving full-width integer IDs/counters. Consumers must
    /// decode these as integers, not through an IEEE-754 double intermediate.
    /// Encoding is bounded and fails without publishing a partial snapshot.
    pub fn to_json(&self) -> Result<Vec<u8>, AudioError> {
        encode_json(self)
    }

    pub fn from_json(bytes: &[u8]) -> Result<Self, AudioError> {
        if bytes.len() > MAX_AUDIO_INSPECTION_BYTES {
            return Err(invalid());
        }
        serde_json::from_slice(bytes).map_err(|_| invalid())
    }
}

struct LimitedWriter(Vec<u8>);

pub fn encode_json(value: &impl Serialize) -> Result<Vec<u8>, AudioError> {
    let mut writer = LimitedWriter(Vec::new());
    serde_json::to_writer(&mut writer, value).map_err(|_| invalid())?;
    Ok(writer.0)
}

impl std::io::Write for LimitedWriter {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        if bytes.len() > MAX_AUDIO_INSPECTION_BYTES - self.0.len() {
            return Err(std::io::Error::other("audio inspection exceeds byte limit"));
        }
        self.0.extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn invalid() -> AudioError {
    AudioError::InvalidParameter {
        name: "inspection",
        reason: "invalid inspection JSON or snapshot exceeds 16 MiB",
    }
}

#[cfg(test)]
#[path = "tests/inspection.rs"]
pub(crate) mod tests;
