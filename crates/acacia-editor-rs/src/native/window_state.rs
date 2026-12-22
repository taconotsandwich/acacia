use std::time::Duration;

use acacia_binary::BinaryError;
use serde::{Deserialize, Serialize};

/// Why saved Rust editor window state failed to decode or validate.
#[derive(Debug, thiserror::Error)]
pub enum SavedWindowError {
    #[error("Invalid saved Rust window state: {0}")]
    DecodeState(#[source] serde_json::Error),
    #[error("Invalid saved Rust window fields: {0}")]
    InvalidFields(#[source] BinaryError),
    #[error("Invalid saved Rust window properties")]
    InvalidProperties,
}

/// The field bytes and window properties shared by reload and restart storage.
#[doc(hidden)]
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SavedWindow {
    pub id: String,
    pub declaration_id: String,
    pub fields: Vec<u8>,
    pub title: String,
    pub min_size: [f32; 2],
    pub max_size: [Option<f32>; 2],
    pub unsaved: bool,
    pub update_interval: Duration,
}

impl SavedWindow {
    #[cfg(feature = "plugin")]
    pub(crate) fn decode_state(state: &serde_json::Value) -> Result<Vec<Self>, SavedWindowError> {
        if state.is_null() {
            return Ok(Vec::new());
        }
        serde_json::from_value(state["windows"].clone()).map_err(SavedWindowError::DecodeState)
    }

    pub fn validate(&self) -> Result<(), SavedWindowError> {
        acacia_binary::binary_value::decode_table(&self.fields).map_err(SavedWindowError::InvalidFields)?;
        if !self.min_size.iter().all(|value| value.is_finite())
            || self.max_size.iter().flatten().any(|value| !value.is_finite())
            || self.update_interval.is_zero()
        {
            return Err(SavedWindowError::InvalidProperties);
        }
        Ok(())
    }
}
