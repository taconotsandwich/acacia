use serde::{Deserialize, Serialize};

use super::MultibandDynamics;

/// One band's construction parameters, in low/mid/high order in the effect
/// config. Runtime edits use the corresponding `MultibandDynamics` indices.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DynamicsBandConfig {
    pub upper_threshold_db: f32,
    pub upper_ratio: f32,
    pub lower_threshold_db: f32,
    pub lower_ratio: f32,
    pub attack_ms: f32,
    pub release_ms: f32,
    pub gain_db: f32,
}

impl Default for DynamicsBandConfig {
    fn default() -> Self {
        let params = MultibandDynamics::PARAMS;
        Self {
            upper_threshold_db: params[2].default,
            upper_ratio: params[3].default,
            lower_threshold_db: params[4].default,
            lower_ratio: params[5].default,
            attack_ms: params[6].default,
            release_ms: params[7].default,
            gain_db: params[8].default,
        }
    }
}

impl DynamicsBandConfig {
    pub(crate) fn values(&self) -> [f32; 7] {
        [
            self.upper_threshold_db,
            self.upper_ratio,
            self.lower_threshold_db,
            self.lower_ratio,
            self.attack_ms,
            self.release_ms,
            self.gain_db,
        ]
    }
}
