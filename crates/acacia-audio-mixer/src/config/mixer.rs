use serde::{Deserialize, Serialize};

use super::SecondaryOutputRow;

use acacia_audio_clock::AudioSendTap;
use acacia_audio_effects::effects::AudioEffectConfig;

use crate::{AudioBackend, AudioBackendError, AudioHdrConfig, SecondaryOutputConfig};

impl SecondaryOutputRow {
    /// What the engine's API takes for this row: blank is the default device or
    /// backend.
    pub fn output_config(&self) -> Result<SecondaryOutputConfig, AudioBackendError> {
        let backend = match self.backend.as_str() {
            "" => None,
            id => Some(
                AudioBackend::ALL
                    .iter()
                    .copied()
                    .find(|backend| crate::engine::backend_id(*backend) == id)
                    .ok_or_else(|| AudioBackendError::UnknownBackend(id.to_owned()))?,
            ),
        };
        Ok(SecondaryOutputConfig {
            name: self.name.clone(),
            bus: self.bus.clone(),
            device: (!self.device.is_empty()).then(|| self.device.clone()),
            backend,
            volume_db: self.volume_db,
        })
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AudioMasterConfig {
    pub volume_db: f32,
    pub effects: Vec<AudioEffectConfig>,
    /// The bus's HDR window, in force from the first sample.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hdr: Option<AudioHdrConfig>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AudioBusConfig {
    pub name: String,
    pub id: Option<u32>,
    pub parent: Option<String>,
    pub volume_db: f32,
    pub vca: Option<String>,
    pub effects: Vec<AudioEffectConfig>,
    pub sidechain: Option<AudioSidechainConfig>,
    /// The bus's HDR window, in force from the first sample.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hdr: Option<AudioHdrConfig>,
}

/// A bus id no bus may take again, so that constants compiled against a removed
/// bus cannot come to name another one.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AudioRetiredBusConfig {
    pub id: u32,
    pub name: Option<String>,
    /// The bus that took over the role of the removed one.
    pub replacement: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AudioVcaConfig {
    pub name: String,
    pub volume_db: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AudioSendConfig {
    pub source: String,
    pub target: String,
    pub level: f32,
    #[serde(default)]
    pub tap: AudioSendTap,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AudioSidechainConfig {
    pub key_bus: String,
    pub threshold_db: f32,
    pub ratio: f32,
    pub attack_seconds: f32,
    pub release_seconds: f32,
}

impl Default for AudioSidechainConfig {
    fn default() -> Self {
        Self {
            key_bus: String::new(),
            threshold_db: -24.0,
            ratio: 4.0,
            attack_seconds: 0.01,
            release_seconds: 0.1,
        }
    }
}

/// A concurrency group the project declares, set up when the game starts.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConcurrencyGroupConfig {
    pub name: String,
    #[serde(default)]
    pub settings: crate::AudioConcurrencySettings,
}
