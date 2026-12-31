use super::{RecordedAnalyzer, RecordedEffectChain, RecordedFade, RecordedSnapshotMix};
use acacia_audio_clock::AudioAutomationPoint;
use acacia_audio_mixer::AudioMixerSettings;
use acacia_audio_mixer::config::{BusSend, SidechainDuck};

use acacia_audio_capture_api::RecordedSidechainHistory;
use acacia_audio_core::RenderLimits;
use serde::{Deserialize, Serialize};

use acacia_audio_voice::voice::modulation::{MAX_MODULATORS, RecordedModulator};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordedBus<
    E = RecordedEffectChain,
    P = Vec<AudioAutomationPoint>,
    A = Vec<Option<RecordedAnalyzer>>,
    M = RecordedSnapshotMix,
    L = Vec<f32>,
> {
    pub volume: f32,
    pub fade: RecordedFade,
    pub muted: bool,
    pub soloed: bool,
    pub paused: bool,
    pub effects: E,
    pub gain_automation: P,
    pub analyzers: A,
    pub snapshot: M,
    pub modulators: [Option<RecordedModulator>; MAX_MODULATORS],
    pub duck_gain: f32,
    pub sidechain_levels: RecordedSidechainHistory<L>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hdr: Option<acacia_audio_mixer::AudioHdrConfig>,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub hdr_reduction_db: f32,
}

fn is_zero(value: &f32) -> bool {
    *value == 0.0
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordedVca {
    pub volume: f32,
    pub fade: RecordedFade,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordedBusGraph<
    C = AudioMixerSettings,
    B = Vec<RecordedBus>,
    V = Vec<RecordedVca>,
    S = Vec<Option<BusSend>>,
    D = Vec<Option<SidechainDuck>>,
    P = Vec<Vec<AudioAutomationPoint>>,
> {
    pub config: C,
    pub limits: RenderLimits,
    pub buses: B,
    pub vcas: V,
    pub sends: S,
    pub sidechains: D,
    pub send_automation: P,
}

#[cfg(feature = "test-support")]
pub mod recorded;
#[cfg(not(feature = "test-support"))]
mod recorded;
pub(crate) use recorded::BorrowedBusGraph;
