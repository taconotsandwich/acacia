use serde::{Deserialize, Serialize};
use std::time::Duration;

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
    pub fn validate(&self) -> Result<(), String> {
        acacia_binary::binary_value::decode_table(&self.fields)
            .map_err(|error| format!("Invalid saved Rust window fields: {error}"))?;
        if !self.min_size.iter().all(|value| value.is_finite())
            || self
                .max_size
                .iter()
                .flatten()
                .any(|value| !value.is_finite())
            || self.update_interval.is_zero()
        {
            return Err("Invalid saved Rust window properties".into());
        }
        Ok(())
    }
}
