use acacia_ecs::Resource;
use acacia_gpu::TextureFormat;

/// Native-backed render target settings shared by graph allocation and pipeline
/// descriptor creation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RenderTargetSettings {
    pub render_scale: f32,
    pub hdr_format: TextureFormat,
    pub ldr_format: TextureFormat,
    pub depth_format: TextureFormat,
    pub sample_count: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, thiserror::Error)]
pub enum RenderTargetSettingsError {
    #[error("render_scale must be finite and greater than zero, found {render_scale}")]
    InvalidRenderScale { render_scale: f32 },
    #[error("sample_count must be one of 1, 2, 4, or 8, found {sample_count}")]
    InvalidSampleCount { sample_count: u32 },
}

impl RenderTargetSettings {
    pub fn validate(&self) -> Result<(), RenderTargetSettingsError> {
        if !self.render_scale.is_finite() || self.render_scale <= 0.0 {
            return Err(RenderTargetSettingsError::InvalidRenderScale {
                render_scale: self.render_scale,
            });
        }
        if !matches!(self.sample_count, 1 | 2 | 4 | 8) {
            return Err(RenderTargetSettingsError::InvalidSampleCount {
                sample_count: self.sample_count,
            });
        }
        Ok(())
    }

    pub fn scaled_extent(&self, width: u32, height: u32) -> (u32, u32) {
        self.validate()
            .unwrap_or_else(|error| panic!("invalid render target settings: {error}"));
        let scale = self.render_scale;
        let scaled_width = ((width.max(1) as f32) * scale).round().max(1.0) as u32;
        let scaled_height = ((height.max(1) as f32) * scale).round().max(1.0) as u32;
        (scaled_width, scaled_height)
    }

    pub fn sample_count(&self) -> u32 {
        self.validate()
            .unwrap_or_else(|error| panic!("invalid render target settings: {error}"));
        self.sample_count
    }
}

impl Default for RenderTargetSettings {
    fn default() -> Self {
        Self {
            render_scale: 1.0,
            hdr_format: TextureFormat::Rgba16Float,
            ldr_format: TextureFormat::Rgba8UnormSrgb,
            depth_format: TextureFormat::Depth32Float,
            sample_count: 1,
        }
    }
}

impl Resource for RenderTargetSettings {}

#[cfg(test)]
#[path = "tests/target_settings/mod.rs"]
mod tests;
