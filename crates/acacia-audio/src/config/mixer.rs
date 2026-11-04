use serde::{Deserialize, Serialize};

use crate::HdrConfig;
use crate::dsp::DspEffectConfig;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MasterConfig {
    pub volume_db: f32,
    pub effects: Vec<DspEffectConfig>,
    /// The bus's HDR window, in force from the first sample.
    pub hdr: Option<HdrConfig>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BusConfig {
    pub name: String,
    pub id: Option<u32>,
    pub parent: Option<String>,
    pub volume_db: f32,
    pub vca: Option<String>,
    pub effects: Vec<DspEffectConfig>,
    pub sidechain: Option<SidechainConfig>,
    /// The bus's HDR window, in force from the first sample.
    pub hdr: Option<HdrConfig>,
}

/// A bus id no bus may take again, so that constants compiled against a removed
/// bus cannot come to name another one.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RetiredBusConfig {
    pub id: u32,
    pub name: Option<String>,
    /// The bus that took over the role of the removed one.
    pub replacement: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct VcaConfig {
    pub name: String,
    pub volume_db: f32,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SendTap {
    PreFader,
    #[default]
    PostFader,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SendConfig {
    pub source: String,
    pub target: String,
    pub level: f32,
    #[serde(default)]
    pub tap: SendTap,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SidechainConfig {
    pub key_bus: String,
    pub threshold_db: f32,
    pub ratio: f32,
    pub attack_ms: f32,
    pub release_ms: f32,
}

impl Default for SidechainConfig {
    fn default() -> Self {
        Self {
            key_bus: String::new(),
            threshold_db: -24.0,
            ratio: 4.0,
            attack_ms: 10.0,
            release_ms: 100.0,
        }
    }
}

/// A concurrency group the project declares, set up when the game starts.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConcurrencyGroupConfig {
    pub name: String,
    #[serde(default)]
    pub settings: crate::ConcurrencySettings,
}
