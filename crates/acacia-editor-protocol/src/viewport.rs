use serde::{Deserialize, Serialize};

/// Authoring snap preferences, shared by the managed and Rust editor APIs.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SnapSettings {
    pub enabled: bool,
    pub move_step: f32,
    pub rotate_degrees: f32,
    pub scale_step: f32,
}

impl Default for SnapSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            move_step: 1.0,
            rotate_degrees: 15.0,
            scale_step: 0.1,
        }
    }
}
