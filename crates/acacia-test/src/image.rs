use std::fmt;

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ImageToleranceError {
    InvalidChangedPixelRatio { ratio: f64 },
}

impl fmt::Display for ImageToleranceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidChangedPixelRatio { .. } => {
                f.write_str("changed pixel ratio must be finite and between zero and one")
            }
        }
    }
}

impl std::error::Error for ImageToleranceError {}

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
