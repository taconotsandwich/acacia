use serde::{Deserialize, Serialize};

/// A secondary output as the editor writes it: a blank device or backend means
/// the default one, as an edit cannot take a key out of a row.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SecondaryOutputRow {
    pub name: String,
    pub bus: String,
    pub device: String,
    pub backend: String,
    pub volume_db: f32,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HapticBusRow {
    pub bus: String,
    pub device: u32,
    pub low_gain: f32,
    pub high_gain: f32,
    pub envelope: acacia_audio_analysis::AudioEnvelopeOptions,
}
