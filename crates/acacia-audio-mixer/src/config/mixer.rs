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
#[non_exhaustive]
pub struct AudioMasterConfig {
    pub volume_db: f32,
    pub effects: Vec<AudioEffectConfig>,
    /// The bus's HDR window, in force from the first sample.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hdr: Option<AudioHdrConfig>,
}

impl AudioMasterConfig {
    /// Replaces [`Self::volume_db`].
    pub fn with_volume_db(mut self, volume_db: f32) -> Self {
        self.volume_db = volume_db;
        self
    }

    /// Replaces [`Self::effects`].
    pub fn with_effects(mut self, effects: Vec<AudioEffectConfig>) -> Self {
        self.effects = effects;
        self
    }

    /// Replaces [`Self::hdr`].
    pub fn with_hdr(mut self, hdr: AudioHdrConfig) -> Self {
        self.hdr = Some(hdr);
        self
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
#[non_exhaustive]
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

impl AudioBusConfig {
    /// Replaces [`Self::name`].
    pub fn with_name(mut self, name: impl Into<String>) -> Self {
        self.name = name.into();
        self
    }

    /// Replaces [`Self::id`].
    pub fn with_id(mut self, id: u32) -> Self {
        self.id = Some(id);
        self
    }

    /// Replaces [`Self::parent`].
    pub fn with_parent(mut self, parent: impl Into<String>) -> Self {
        self.parent = Some(parent.into());
        self
    }

    /// Replaces [`Self::volume_db`].
    pub fn with_volume_db(mut self, volume_db: f32) -> Self {
        self.volume_db = volume_db;
        self
    }

    /// Replaces [`Self::vca`].
    pub fn with_vca(mut self, vca: impl Into<String>) -> Self {
        self.vca = Some(vca.into());
        self
    }

    /// Replaces [`Self::effects`].
    pub fn with_effects(mut self, effects: Vec<AudioEffectConfig>) -> Self {
        self.effects = effects;
        self
    }

    /// Replaces [`Self::sidechain`].
    pub fn with_sidechain(mut self, sidechain: AudioSidechainConfig) -> Self {
        self.sidechain = Some(sidechain);
        self
    }

    /// Replaces [`Self::hdr`].
    pub fn with_hdr(mut self, hdr: AudioHdrConfig) -> Self {
        self.hdr = Some(hdr);
        self
    }
}

/// A bus id no bus may take again, so that constants compiled against a removed
/// bus cannot come to name another one.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
#[non_exhaustive]
pub struct AudioRetiredBusConfig {
    pub id: u32,
    pub name: Option<String>,
    /// The bus that took over the role of the removed one.
    pub replacement: Option<String>,
}

impl AudioRetiredBusConfig {
    /// Replaces [`Self::id`].
    pub fn with_id(mut self, id: u32) -> Self {
        self.id = id;
        self
    }

    /// Replaces [`Self::name`].
    pub fn with_name(mut self, name: impl Into<String>) -> Self {
        self.name = Some(name.into());
        self
    }

    /// Replaces [`Self::replacement`].
    pub fn with_replacement(mut self, replacement: impl Into<String>) -> Self {
        self.replacement = Some(replacement.into());
        self
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
#[non_exhaustive]
pub struct AudioVcaConfig {
    pub name: String,
    pub volume_db: f32,
}

impl AudioVcaConfig {
    /// Replaces [`Self::name`].
    pub fn with_name(mut self, name: impl Into<String>) -> Self {
        self.name = name.into();
        self
    }

    /// Replaces [`Self::volume_db`].
    pub fn with_volume_db(mut self, volume_db: f32) -> Self {
        self.volume_db = volume_db;
        self
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct AudioSendConfig {
    pub source: String,
    pub target: String,
    pub level: f32,
    #[serde(default)]
    pub tap: AudioSendTap,
}

impl AudioSendConfig {
    pub fn new(source: impl Into<String>, target: impl Into<String>, level: f32, tap: AudioSendTap) -> Self {
        Self {
            source: source.into(),
            target: target.into(),
            level,
            tap,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
#[non_exhaustive]
pub struct AudioSidechainConfig {
    pub key_bus: String,
    pub threshold_db: f32,
    pub ratio: f32,
    pub attack_seconds: f32,
    pub release_seconds: f32,
}

impl AudioSidechainConfig {
    /// Replaces [`Self::key_bus`].
    pub fn with_key_bus(mut self, key_bus: impl Into<String>) -> Self {
        self.key_bus = key_bus.into();
        self
    }

    /// Replaces [`Self::threshold_db`].
    pub fn with_threshold_db(mut self, threshold_db: f32) -> Self {
        self.threshold_db = threshold_db;
        self
    }

    /// Replaces [`Self::ratio`].
    pub fn with_ratio(mut self, ratio: f32) -> Self {
        self.ratio = ratio;
        self
    }

    /// Replaces [`Self::attack_seconds`].
    pub fn with_attack_seconds(mut self, attack_seconds: f32) -> Self {
        self.attack_seconds = attack_seconds;
        self
    }

    /// Replaces [`Self::release_seconds`].
    pub fn with_release_seconds(mut self, release_seconds: f32) -> Self {
        self.release_seconds = release_seconds;
        self
    }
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
