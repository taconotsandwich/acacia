use crate::processor::{
    AudioPluginId, AudioProcessor, AudioProcessorId, AudioProcessorKind, AudioProcessors,
};
use serde::{Deserialize, Serialize};

use crate::{
    AudioBankInfo, AudioDiagnosticsSnapshot, AudioError, AudioEvents, AudioListener, AudioMixer,
    AudioSampleMemory, AudioState, BeatClock, BusCpuCost, BusId, BusMeterSnapshot, CpuCost,
    DspEffectKind, DspParam, DspValue, EffectHandle, ListenerSelection, ParameterDefinition, VcaId,
    VoiceId, VoiceSend, VoiceStatus,
};

mod container;
pub use container::ContainerInspection;
mod delivery;
pub use delivery::DeliveryInspection;
mod mix;
pub use mix::{
    BusAnalysisInspection, BusHdrInspection, LoudnessInspection, MAX_SPECTRUM_BANDS, MixInspection,
    SpectrumInspection, VoiceContributionInspection, VoicePathInspection,
};
mod music;
pub use music::MusicInspection;
mod output;
pub use output::{
    AudioObjectInspection, HapticBusInspection, OutputInspection, SecondaryOutputInspection,
};
mod reflect;
pub use reflect::ReflectInspection;
mod spatial;
pub use spatial::SpatialInspection;
mod sync;
pub use sync::SyncInspection;
mod synth;
pub use synth::SynthInspection;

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
    pub input: Option<crate::AudioInputInspection>,
    pub processors: Option<AudioProcessorsInspection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sync: Option<SyncInspection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub container: Option<ContainerInspection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mix: Option<MixInspection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spatial: Option<SpatialInspection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reflect: Option<ReflectInspection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub music: Option<MusicInspection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delivery: Option<DeliveryInspection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<OutputInspection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub synth: Option<SynthInspection>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioBankAssetInspection {
    pub bank: crate::AudioBankId,
    pub id: acacia_core::AssetId,
    pub name: String,
    pub kind: crate::AudioBankAssetKind,
    pub reference: String,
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
    pub parameters: Vec<DspParam>,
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
pub struct AudioVoiceInspection {
    pub id: VoiceId,
    pub bus: BusId,
    pub volume: f32,
    pub playback_rate: f32,
    pub pan: f32,
    pub priority: u8,
    pub status: VoiceStatus,
    pub position_seconds: f64,
    pub played_seconds: f64,
    pub sustaining: bool,
    pub dropped_markers: u64,
    pub looping: bool,
    pub loop_region: Option<std::ops::Range<u64>>,
    pub listeners: ListenerSelection,
    pub sends: Vec<VoiceSend>,
    /// In processing order; the slot remains the handle's identity.
    pub effects: Vec<AudioEffectInspection>,
    pub graph_inputs: Option<Vec<crate::GraphInterfacePin>>,
    /// Identifies the graph accepting controls, including an accepted replacement.
    pub graph_id: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioEffectInspection {
    pub handle: EffectHandle,
    pub kind: DspEffectKind,
    pub bypass: bool,
    pub load_state: crate::mixer::control::EffectLoadState,
    pub latency_frames: usize,
    pub cost: CpuCost,
    pub parameters: Vec<AudioEffectParameterInspection>,
    pub sidechain: Option<BusId>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioEffectParameterInspection {
    pub descriptor: DspParam,
    pub value: DspValue<'static>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioBusInspection {
    pub id: BusId,
    pub path: String,
    pub parent: Option<BusId>,
    pub vca: Option<VcaId>,
    pub volume: f32,
    pub muted: bool,
    pub soloed: bool,
    pub paused: bool,
    pub meter: BusMeterSnapshot,
    pub cost: BusCpuCost,
    pub sends: Vec<VoiceSend>,
    pub effects: Vec<AudioEffectInspection>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioVcaInspection {
    pub id: VcaId,
    pub name: String,
    pub volume: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioEventsInspection {
    pub instances: Vec<AudioEventInspection>,
    pub globals: Vec<AudioEventParameterInspection>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioEventInspection {
    pub id: crate::AudioEventId,
    pub name: String,
    pub asset_reference: Option<String>,
    pub parent: Option<crate::AudioEventId>,
    pub bus: String,
    pub state: crate::EventState,
    pub volume: f32,
    pub playback_rate: f32,
    pub paused: bool,
    pub released: bool,
    pub timeline_position: f64,
    pub voices: Vec<VoiceId>,
    pub retiring_voices: Vec<VoiceId>,
    pub parameters: Vec<AudioEventParameterInspection>,
    pub builtins: Vec<AudioBuiltinParameterInspection>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioEventParameterInspection {
    pub definition: ParameterDefinition,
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
    pub tempo_map: Vec<crate::clock::TempoSegment>,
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
            container: container::capture(audio, mixer, events, beat),
            mix: mix::capture(audio, mixer, events, beat),
            spatial: spatial::capture(audio, mixer, events, beat),
            reflect: reflect::capture(audio, mixer, events, beat),
            music: music::capture(audio, mixer, events, beat),
            delivery: delivery::capture(audio, mixer, events, beat),
            output: output::capture(audio, mixer, events, beat),
            synth: synth::capture(audio, mixer, events, beat),
        }
    }

    pub fn with_input(mut self, input: Option<&crate::AudioInput>) -> Self {
        self.input = input.map(crate::AudioInput::inspect);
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
                            AudioProcessor::Dsp(factory) => factory.parameters().to_vec(),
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

pub(crate) fn effect_snapshot(
    handle: EffectHandle,
    effect: &crate::mixer::control::EffectControl,
    latency_frames: usize,
    cost: CpuCost,
) -> AudioEffectInspection {
    AudioEffectInspection {
        handle,
        kind: effect.kind,
        bypass: effect.bypass,
        sidechain: effect.sidechain,
        load_state: effect.load_state.clone(),
        latency_frames,
        cost,
        parameters: effect
            .parameters
            .iter()
            .zip(&effect.values)
            .map(|(descriptor, value)| AudioEffectParameterInspection {
                descriptor: descriptor.clone(),
                value: value.borrowed().into_owned(),
            })
            .collect(),
    }
}

struct LimitedWriter(Vec<u8>);

pub(crate) fn encode_json(value: &impl Serialize) -> Result<Vec<u8>, AudioError> {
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
mod tests;
