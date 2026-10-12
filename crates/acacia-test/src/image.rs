use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct ImageTolerance {
    pub channel_delta: u8,
    pub changed_pixel_ratio: f64,
}

impl ImageTolerance {
    pub fn validate(self) -> Result<(), String> {
        if !self.changed_pixel_ratio.is_finite() || !(0.0..=1.0).contains(&self.changed_pixel_ratio)
        {
            return Err("changed pixel ratio must be finite and between zero and one".into());
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "tests/image/mod.rs"]
mod tests;
