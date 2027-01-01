use acacia_audio_clock::AudioEffect;
use acacia_audio_core::{AudioBusId, AudioVcaId, AudioVoiceId};
use acacia_audio_effects::cost::CpuCost;
use acacia_audio_effects::effects::AudioEffectKind;
use acacia_audio_effects::effects::AudioEffectParameterInfo;
use acacia_audio_effects::effects::AudioEffectParameterValue;
use acacia_audio_mixer::mixer::BusCpuCost;
use acacia_audio_mixer::mixer::graph::meter::BusMeterSnapshot;
use acacia_audio_spatial::spatial::listeners::AudioListenerSelection;
use acacia_audio_voice::voice::monitor::AudioVoiceStatus;
use acacia_audio_voice::voice::routing::VoiceSend;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioVoiceInspection {
    pub id: AudioVoiceId,
    pub bus: AudioBusId,
    pub volume: f32,
    pub playback_rate: f32,
    pub pan: f32,
    pub priority: u8,
    pub status: AudioVoiceStatus,
    pub position_seconds: f64,
    pub played_seconds: f64,
    pub sustaining: bool,
    pub dropped_markers: u64,
    pub looping: bool,
    pub loop_region: Option<std::ops::Range<u64>>,
    pub listeners: AudioListenerSelection,
    pub sends: Vec<VoiceSend>,
    /// In processing order; the slot remains the handle's identity.
    pub effects: Vec<AudioEffectInspection>,
    pub graph_inputs: Option<Vec<acacia_audio_source_graph::AudioGraphInterfacePin>>,
    /// Identifies the graph accepting controls, including an accepted replacement.
    pub graph_id: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioEffectInspection {
    pub handle: AudioEffect,
    pub kind: AudioEffectKind,
    pub bypass: bool,
    pub load_state: crate::control::AudioEffectLoadState,
    pub latency_frames: usize,
    pub cost: CpuCost,
    pub parameters: Vec<AudioEffectParameterInspection>,
    pub sidechain: Option<AudioBusId>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioEffectParameterInspection {
    pub descriptor: AudioEffectParameterInfo,
    pub value: AudioEffectParameterValue<'static>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioBusInspection {
    pub id: AudioBusId,
    pub path: String,
    pub parent: Option<AudioBusId>,
    pub vca: Option<AudioVcaId>,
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
    pub id: AudioVcaId,
    pub name: String,
    pub volume: f32,
}

pub fn effect_snapshot(
    handle: AudioEffect,
    effect: &crate::control::EffectControl,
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
