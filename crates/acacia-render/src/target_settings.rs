use acacia_ecs::Resource;

/// Native-backed render target settings shared by graph allocation and pipeline
/// descriptor creation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RenderTargetSettings {
    pub render_scale: f32,
    pub hdr_format: wgpu::TextureFormat,
    pub ldr_format: wgpu::TextureFormat,
    pub depth_format: wgpu::TextureFormat,
    pub sample_count: u32,
}

impl RenderTargetSettings {
    pub fn scaled_extent(&self, width: u32, height: u32) -> (u32, u32) {
        let scale = self.valid_render_scale();
        let scaled_width = ((width.max(1) as f32) * scale).round().max(1.0) as u32;
        let scaled_height = ((height.max(1) as f32) * scale).round().max(1.0) as u32;
        (scaled_width, scaled_height)
    }

    pub fn valid_sample_count(&self) -> u32 {
        match self.sample_count {
            1 | 2 | 4 | 8 => self.sample_count,
            _ => Self::default().sample_count,
        }
    }

    fn valid_render_scale(&self) -> f32 {
        if self.render_scale.is_finite() && self.render_scale > 0.0 {
            self.render_scale
        } else {
            Self::default().render_scale
        }
    }
}

impl Default for RenderTargetSettings {
    fn default() -> Self {
        Self {
            render_scale: 1.0,
            hdr_format: wgpu::TextureFormat::Rgba16Float,
            ldr_format: wgpu::TextureFormat::Rgba8UnormSrgb,
            depth_format: wgpu::TextureFormat::Depth32Float,
            sample_count: 1,
        }
    }
}

impl Resource for RenderTargetSettings {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scaled_extent_applies_render_scale() {
        let settings = RenderTargetSettings {
            render_scale: 0.5,
            ..Default::default()
        };
        assert_eq!(settings.scaled_extent(1920, 1080), (960, 540));
    }

    #[test]
    fn scaled_extent_clamps_to_one_pixel() {
        let settings = RenderTargetSettings {
            render_scale: 0.01,
            ..Default::default()
        };
        assert_eq!(settings.scaled_extent(1, 1), (1, 1));
    }

    #[test]
    fn invalid_render_scale_uses_default() {
        let settings = RenderTargetSettings {
            render_scale: f32::NAN,
            ..Default::default()
        };
        assert_eq!(settings.scaled_extent(100, 50), (100, 50));
    }

    #[test]
    fn default_sample_count_is_single_sampled() {
        assert_eq!(RenderTargetSettings::default().sample_count, 1);
    }

    #[test]
    fn valid_sample_count_accepts_supported_msaa_values() {
        for sample_count in [1, 2, 4, 8] {
            let settings = RenderTargetSettings {
                sample_count,
                ..Default::default()
            };
            assert_eq!(settings.valid_sample_count(), sample_count);
        }
    }

    #[test]
    fn invalid_sample_count_uses_default() {
        let settings = RenderTargetSettings {
            sample_count: 3,
            ..Default::default()
        };
        assert_eq!(settings.valid_sample_count(), 1);
    }
}
