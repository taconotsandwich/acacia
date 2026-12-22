use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, thiserror::Error)]
pub enum ImageToleranceError {
    #[error("changed pixel ratio must be finite and between zero and one")]
    InvalidChangedPixelRatio { ratio: f64 },
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct ImageTolerance {
    pub channel_delta: u8,
    pub changed_pixel_ratio: f64,
}

impl ImageTolerance {
    pub(crate) fn validate(self) -> Result<(), ImageToleranceError> {
        if !self.changed_pixel_ratio.is_finite() || !(0.0..=1.0).contains(&self.changed_pixel_ratio) {
            return Err(ImageToleranceError::InvalidChangedPixelRatio {
                ratio: self.changed_pixel_ratio,
            });
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "tests/image/mod.rs"]
mod tests;
