use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, thiserror::Error)]
pub enum ImageToleranceError {
    #[error("changed pixel ratio must be finite and between zero and one")]
    InvalidChangedPixelRatio { ratio: f64 },
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default, deny_unknown_fields)]
#[non_exhaustive]
pub struct ImageTolerance {
    pub channel_delta: u8,
    pub changed_pixel_ratio: f64,
}

impl ImageTolerance {
    /// Replaces [`Self::channel_delta`].
    pub fn with_channel_delta(mut self, channel_delta: u8) -> Self {
        self.channel_delta = channel_delta;
        self
    }

    /// Replaces [`Self::changed_pixel_ratio`].
    pub fn with_changed_pixel_ratio(mut self, changed_pixel_ratio: f64) -> Self {
        self.changed_pixel_ratio = changed_pixel_ratio;
        self
    }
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
