use acacia_audio_clock::EffectHandle;
use acacia_audio_core::{BusId, VcaId, VoiceId};
use acacia_audio_effects::cost::CpuCost;
use acacia_audio_effects::dsp::DspEffectKind;
use acacia_audio_effects::dsp::DspParam;
use acacia_audio_effects::dsp::DspValue;
use acacia_audio_mixer::mixer::BusCpuCost;
use acacia_audio_mixer::mixer::graph::meter::BusMeterSnapshot;
use acacia_audio_mixer::voice::monitor::VoiceStatus;
use acacia_audio_mixer::voice::routing::VoiceSend;
use acacia_audio_spatial::spatial::listeners::ListenerSelection;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioBankAssetInspection {
    pub bank: crate::AudioBankId,
    pub id: acacia_core::AssetId,
    pub name: String,
    pub kind: crate::AudioBankAssetKind,
    pub reference: String,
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
    pub graph_inputs: Option<Vec<acacia_audio_mixer::source_graph::GraphInterfacePin>>,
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

pub fn effect_snapshot(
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
