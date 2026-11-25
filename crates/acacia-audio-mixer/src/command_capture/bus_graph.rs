use super::{RecordedAnalyzer, RecordedEffectChain, RecordedFade, RecordedSnapshotMix};
use crate::AudioConfig;
use crate::config::{BusSend, SidechainDuck};
use acacia_audio_clock::AutomationPoint;

use acacia_audio_core::AudioError;
use acacia_audio_core::RenderLimits;
use serde::{Deserialize, Serialize};

use acacia_audio_voice::voice::modulation::{MAX_MODULATORS, RecordedModulator};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordedSidechainHistory<L = Vec<f32>> {
    pub levels: L,
    pub pcm: L,
    pub channels: usize,
    pub delay_frames: usize,
    pub range: std::ops::Range<u64>,
}

impl RecordedSidechainHistory {
    test_access! {
        pub(crate) fn validate(
            &self,
            frames: usize,
            channels: usize,
        ) -> Result<(), AudioError> {
            if frames > 0
                && self.delay_frames == frames
                && channels > 0
                && channels <= acacia_audio_core::MAX_AUDIO_CHANNELS
                && self.channels == channels
                && self.pcm.len() == frames.saturating_mul(2).saturating_mul(channels)
                && self.pcm.iter().all(|sample| sample.is_finite())
                && self.levels.len() == frames.saturating_mul(2)
                && self.range.start <= self.range.end
                && self.range.end - self.range.start <= self.levels.len() as u64
                && self
                    .levels
                    .iter()
                    .all(|value| value.is_finite() && *value >= 0.0)
            {
                Ok(())
            } else {
                Err(AudioError::InvalidParameter {
                    name: "recorded sidechain",
                    reason: "invalid buffer or timeline range",
                })
            }
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordedBus<
    E = RecordedEffectChain,
    P = Vec<AutomationPoint>,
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
    pub hdr: Option<crate::HdrConfig>,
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
    C = AudioConfig,
    B = Vec<RecordedBus>,
    V = Vec<RecordedVca>,
    S = Vec<Option<BusSend>>,
    D = Vec<Option<SidechainDuck>>,
    P = Vec<Vec<AutomationPoint>>,
> {
    pub config: C,
    pub limits: RenderLimits,
    pub buses: B,
    pub vcas: V,
    pub sends: S,
    pub sidechains: D,
    pub send_automation: P,
}
