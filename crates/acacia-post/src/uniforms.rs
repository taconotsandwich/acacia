// Upload bytes are always cleared before encoding: encase skips alignment gaps.
use encase::ShaderSize;
use glam::Vec2;
#[cfg(feature = "post3d")]
use glam::{Mat4, UVec2, Vec3};

#[derive(Clone, Copy, encase::ShaderType)]
pub(crate) struct TonemapParamsGpu {
    pub(crate) contrast: f32,
    pub(crate) _padding0: f32,
    pub(crate) _padding1: Vec2,
}

impl TonemapParamsGpu {
    pub(crate) fn encode(&self) -> [u8; Self::SHADER_SIZE.get() as usize] {
        let mut bytes = [0; Self::SHADER_SIZE.get() as usize];
        encase::UniformBuffer::new(bytes.as_mut_slice())
            .write(self)
            .expect("fixed uniform buffer matches shader size");
        bytes
    }
}

#[derive(Clone, Copy, encase::ShaderType)]
pub(crate) struct BloomPrefilterParamsGpu {
    pub(crate) threshold: f32,
    pub(crate) knee: f32,
    pub(crate) _padding: Vec2,
}

impl BloomPrefilterParamsGpu {
    pub(crate) fn encode(&self) -> [u8; Self::SHADER_SIZE.get() as usize] {
        let mut bytes = [0; Self::SHADER_SIZE.get() as usize];
        encase::UniformBuffer::new(bytes.as_mut_slice())
            .write(self)
            .expect("fixed uniform buffer matches shader size");
        bytes
    }
}

#[derive(Clone, Copy, encase::ShaderType)]
pub(crate) struct BloomBlurParamsGpu {
    pub(crate) texel_size: Vec2,
    pub(crate) radius: f32,
    pub(crate) _padding: f32,
}

impl BloomBlurParamsGpu {
    pub(crate) fn encode(&self) -> [u8; Self::SHADER_SIZE.get() as usize] {
        let mut bytes = [0; Self::SHADER_SIZE.get() as usize];
        encase::UniformBuffer::new(bytes.as_mut_slice())
            .write(self)
            .expect("fixed uniform buffer matches shader size");
        bytes
    }
}

#[derive(Clone, Copy, encase::ShaderType)]
pub(crate) struct BloomCombineParamsGpu {
    pub(crate) intensity: f32,
    pub(crate) scatter: f32,
    pub(crate) _padding: Vec2,
}

impl BloomCombineParamsGpu {
    pub(crate) fn encode(&self) -> [u8; Self::SHADER_SIZE.get() as usize] {
        let mut bytes = [0; Self::SHADER_SIZE.get() as usize];
        encase::UniformBuffer::new(bytes.as_mut_slice())
            .write(self)
            .expect("fixed uniform buffer matches shader size");
        bytes
    }
}

#[derive(Clone, Copy, encase::ShaderType)]
pub(crate) struct AntiAliasingParamsGpu {
    pub(crate) texel_size: Vec2,
    pub(crate) quality: f32,
    pub(crate) sharpness: f32,
}

impl AntiAliasingParamsGpu {
    pub(crate) fn encode(&self) -> [u8; Self::SHADER_SIZE.get() as usize] {
        let mut bytes = [0; Self::SHADER_SIZE.get() as usize];
        encase::UniformBuffer::new(bytes.as_mut_slice())
            .write(self)
            .expect("fixed uniform buffer matches shader size");
        bytes
    }
}

#[derive(Clone, Copy, encase::ShaderType)]
pub(crate) struct ColorGradingParamsGpu {
    pub(crate) post_exposure: f32,
    pub(crate) contrast: f32,
    pub(crate) saturation: f32,
    pub(crate) temperature: f32,
    pub(crate) tint: f32,
    pub(crate) _pad0: f32,
    pub(crate) _pad1: f32,
    pub(crate) _pad2: f32,
}

impl ColorGradingParamsGpu {
    pub(crate) fn encode(&self) -> [u8; Self::SHADER_SIZE.get() as usize] {
        let mut bytes = [0; Self::SHADER_SIZE.get() as usize];
        encase::UniformBuffer::new(bytes.as_mut_slice())
            .write(self)
            .expect("fixed uniform buffer matches shader size");
        bytes
    }
}

#[cfg(feature = "post3d")]
#[derive(Clone, Copy, encase::ShaderType)]
pub(crate) struct HiZParamsGpu {
    pub(crate) src_offset: u32,
    pub(crate) dst_offset: u32,
    pub(crate) src_dims: UVec2,
    pub(crate) dst_dims: UVec2,
}

#[cfg(feature = "post3d")]
impl HiZParamsGpu {
    pub(crate) fn encode(&self) -> [u8; 32] {
        // Preserve the existing 32-byte upload; WGSL consumes the first 24.
        let mut bytes = [0; 32];
        encase::UniformBuffer::new(bytes.as_mut_slice())
            .write(self)
            .expect("fixed uniform buffer matches shader size");
        bytes
    }
}

#[cfg(feature = "post3d")]
#[derive(Clone, Copy, encase::ShaderType)]
pub(crate) struct ExposureHistogramParamsGpu {
    pub(crate) grid: UVec2,
    pub(crate) min_log2: f32,
    pub(crate) log2_range: f32,
    // The `ExposureMetering` index: how much each point counts.
    pub(crate) metering: u32,
}

#[cfg(feature = "post3d")]
impl ExposureHistogramParamsGpu {
    pub(crate) fn encode(&self) -> [u8; Self::SHADER_SIZE.get() as usize] {
        let mut bytes = [0; Self::SHADER_SIZE.get() as usize];
        encase::UniformBuffer::new(bytes.as_mut_slice())
            .write(self)
            .expect("fixed uniform buffer matches shader size");
        bytes
    }
}

#[cfg(feature = "post3d")]
#[derive(Clone, Copy, encase::ShaderType)]
pub(crate) struct SsaoParamsGpu {
    pub(crate) inv_proj: Mat4,
    pub(crate) proj: Mat4,
    // GBuffer normals are written in world space (see shaders/pbr/gbuffer.wgsl);
    // the SSAO shader needs the view matrix to transform them into the
    // view-space frame used by the hemisphere kernel dot product.
    pub(crate) view: Mat4,
    pub(crate) radius: f32,
    pub(crate) bias: f32,
    pub(crate) sample_count: u32,
    pub(crate) viewport_size: Vec2,
    pub(crate) _padding: Vec2,
}

#[cfg(feature = "post3d")]
impl SsaoParamsGpu {
    pub(crate) fn encode(&self) -> [u8; Self::SHADER_SIZE.get() as usize] {
        let mut bytes = [0; Self::SHADER_SIZE.get() as usize];
        encase::UniformBuffer::new(bytes.as_mut_slice())
            .write(self)
            .expect("fixed uniform buffer matches shader size");
        bytes
    }
}

#[cfg(feature = "post3d")]
#[derive(Clone, Copy, encase::ShaderType)]
pub(crate) struct SsaoTemporalParamsGpu {
    pub(crate) view_proj: Mat4,
    pub(crate) inv_view_proj: Mat4,
    pub(crate) prev_view_proj: Mat4,
    pub(crate) inv_prev_view_proj: Mat4,
    pub(crate) viewport_size: Vec2,
    pub(crate) history_weight: f32,
    pub(crate) depth_reject: f32,
}

#[cfg(feature = "post3d")]
impl SsaoTemporalParamsGpu {
    pub(crate) fn encode(&self) -> [u8; Self::SHADER_SIZE.get() as usize] {
        let mut bytes = [0; Self::SHADER_SIZE.get() as usize];
        encase::UniformBuffer::new(bytes.as_mut_slice())
            .write(self)
            .expect("fixed uniform buffer matches shader size");
        bytes
    }
}

#[cfg(feature = "post3d")]
#[derive(Clone, Copy, encase::ShaderType)]
pub(crate) struct SsrParamsGpu {
    pub(crate) proj: Mat4,
    pub(crate) inv_proj: Mat4,
    pub(crate) inv_view: Mat4,
    // GBuffer normals are written in world space (see shaders/pbr/gbuffer.wgsl);
    // the SSR shader needs the view matrix to transform them into the
    // view-space frame used by the screen-space ray march.
    pub(crate) view: Mat4,
    pub(crate) viewport_size: Vec2,
    pub(crate) max_steps: u32,
    pub(crate) thickness: f32,
    pub(crate) max_distance: f32,
    pub(crate) env_intensity: f32,
    // `prefilter_mip_count - 1`, used to scale roughness into the
    // prefiltered cube's mip range on miss. 0.0 collapses the shader to
    // mip 0 -- exactly the pre-IBL behavior -- which is what happens
    // when only a raw skybox cube is bound.
    pub(crate) env_mip_max: f32,
    // Number of mip levels in the bound HiZ pyramid. 0 disables HiZ
    // traversal and selects the linear-march fallback in the shader.
    pub(crate) hiz_mip_count: u32,
}

#[cfg(feature = "post3d")]
impl SsrParamsGpu {
    pub(crate) fn encode(&self) -> [u8; Self::SHADER_SIZE.get() as usize] {
        let mut bytes = [0; Self::SHADER_SIZE.get() as usize];
        encase::UniformBuffer::new(bytes.as_mut_slice())
            .write(self)
            .expect("fixed uniform buffer matches shader size");
        bytes
    }
}

#[cfg(feature = "post3d")]
#[derive(Clone, Copy, encase::ShaderType)]
pub(crate) struct SsrTemporalParamsGpu {
    pub(crate) view_proj: Mat4,
    pub(crate) inv_view_proj: Mat4,
    pub(crate) prev_view_proj: Mat4,
    pub(crate) inv_prev_view_proj: Mat4,
    pub(crate) viewport_size: Vec2,
    pub(crate) history_weight: f32,
    pub(crate) depth_reject: f32,
}

#[cfg(feature = "post3d")]
impl SsrTemporalParamsGpu {
    pub(crate) fn encode(&self) -> [u8; Self::SHADER_SIZE.get() as usize] {
        let mut bytes = [0; Self::SHADER_SIZE.get() as usize];
        encase::UniformBuffer::new(bytes.as_mut_slice())
            .write(self)
            .expect("fixed uniform buffer matches shader size");
        bytes
    }
}

#[cfg(feature = "post3d")]
#[derive(Clone, Copy, Debug, PartialEq, encase::ShaderType)]
pub(crate) struct DepthOfFieldParamsGpu {
    pub(crate) coc_scale: f32,
    pub(crate) focus_distance: f32,
    pub(crate) max_radius: f32,
    pub(crate) near: f32,
    pub(crate) far: f32,
    pub(crate) blade_count: u32,
    pub(crate) blade_angle: f32,
    pub(crate) _padding: f32,
}

#[cfg(feature = "post3d")]
impl DepthOfFieldParamsGpu {
    pub(crate) fn encode(&self) -> [u8; Self::SHADER_SIZE.get() as usize] {
        let mut bytes = [0; Self::SHADER_SIZE.get() as usize];
        encase::UniformBuffer::new(bytes.as_mut_slice())
            .write(self)
            .expect("fixed uniform buffer matches shader size");
        bytes
    }
}

#[cfg(feature = "post3d")]
#[derive(Clone, Copy, Debug, PartialEq, encase::ShaderType)]
pub(crate) struct TemporalAaParamsGpu {
    pub(crate) inv_view_proj: Mat4,
    pub(crate) unjittered_view_proj: Mat4,
    pub(crate) prev_view_proj: Mat4,
    pub(crate) camera_position: Vec3,
    pub(crate) perspective: u32,
    pub(crate) jitter: Vec2,
    pub(crate) texel_size: Vec2,
    pub(crate) current_frame_weight: f32,
    pub(crate) sharpness: f32,
    pub(crate) anti_flicker: f32,
    pub(crate) exposure_ratio: f32,
    pub(crate) quality: u32,
    pub(crate) history_valid: u32,
    pub(crate) has_motion: u32,
    pub(crate) has_reactive: u32,
    pub(crate) output_texel_size: Vec2,
    pub(crate) upscale: u32,
    pub(crate) _padding: u32,
}

#[cfg(feature = "post3d")]
impl TemporalAaParamsGpu {
    pub(crate) fn encode(&self) -> [u8; Self::SHADER_SIZE.get() as usize] {
        let mut bytes = [0; Self::SHADER_SIZE.get() as usize];
        encase::UniformBuffer::new(bytes.as_mut_slice())
            .write(self)
            .expect("fixed uniform buffer matches shader size");
        bytes
    }
}

#[cfg(feature = "post3d")]
#[derive(Clone, Copy, Debug, PartialEq, encase::ShaderType)]
pub(crate) struct MotionBlurParamsGpu {
    pub(crate) inv_view_proj: Mat4,
    pub(crate) unjittered_view_proj: Mat4,
    pub(crate) prev_view_proj: Mat4,
    pub(crate) camera_position: Vec3,
    pub(crate) perspective: u32,
    pub(crate) view_size: Vec2,
    pub(crate) jitter_uv: Vec2,
    pub(crate) amount: f32,
    pub(crate) max_radius: f32,
    pub(crate) sample_count: u32,
    pub(crate) has_motion: u32,
    pub(crate) has_reactive: u32,
    pub(crate) tile_size: u32,
    pub(crate) near: f32,
    pub(crate) far: f32,
}

#[cfg(feature = "post3d")]
impl MotionBlurParamsGpu {
    pub(crate) fn encode(&self) -> [u8; Self::SHADER_SIZE.get() as usize] {
        let mut bytes = [0; Self::SHADER_SIZE.get() as usize];
        encase::UniformBuffer::new(bytes.as_mut_slice())
            .write(self)
            .expect("fixed uniform buffer matches shader size");
        bytes
    }
}

#[cfg(test)]
#[path = "tests/uniforms/mod.rs"]
mod tests;
