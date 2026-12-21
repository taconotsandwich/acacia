//! Engine-facing GPU helpers and state accessors that sit outside the game
//! script API.

use acacia_rhi::TextureFormat as RhiTextureFormat;

#[cfg(feature = "compute")]
use crate::compute_buffer::ComputeBufferType;
use crate::handle::GpuTextureId;
use crate::render_texture::RenderTexture;
use crate::runtime_texture::{RuntimeTexture, TextureFilterMode};
use crate::texture_format::TextureFormat;

/// Engine-only backing state for a [`RenderTexture`].
pub struct RenderTextureState {
    pub sample_count: u32,
    pub color_texture: Option<GpuTextureId>,
    pub(crate) depth_texture: Option<GpuTextureId>,
}

impl RenderTextureState {
    pub fn of(texture: &RenderTexture) -> &Self {
        &texture.state
    }

    pub fn of_mut(texture: &mut RenderTexture) -> &mut Self {
        &mut texture.state
    }
}

/// Engine-only CPU/GPU backing state for a [`RuntimeTexture`].
pub struct RuntimeTextureState {
    pub cpu_buffer: Vec<u8>,
    pub gpu_dirty: bool,
    pub gpu_texture: Option<GpuTextureId>,
}

impl RuntimeTextureState {
    pub fn of(texture: &RuntimeTexture) -> &Self {
        &texture.state
    }

    pub fn of_mut(texture: &mut RuntimeTexture) -> &mut Self {
        &mut texture.state
    }
}

/// Try to convert a `u8` discriminant into a [`TextureFormat`].
pub const fn texture_format_from_u8(v: u8) -> Option<TextureFormat> {
    match v {
        0 => Some(TextureFormat::Rgba8UnormSrgb),
        1 => Some(TextureFormat::Rgba16Float),
        2 => Some(TextureFormat::R32Float),
        3 => Some(TextureFormat::Rgba32Float),
        4 => Some(TextureFormat::Rg11B10Ufloat),
        5 => Some(TextureFormat::Rgba8Unorm),
        6 => Some(TextureFormat::Rg8Unorm),
        7 => Some(TextureFormat::R8Unorm),
        8 => Some(TextureFormat::Rg16Float),
        _ => None,
    }
}

/// Convert a [`TextureFormat`] into the corresponding RHI texture format.
pub const fn texture_format_to_rhi(format: TextureFormat) -> RhiTextureFormat {
    match format {
        TextureFormat::Rgba8UnormSrgb => RhiTextureFormat::Rgba8UnormSrgb,
        TextureFormat::Rgba16Float => RhiTextureFormat::Rgba16Float,
        TextureFormat::R32Float => RhiTextureFormat::R32Float,
        TextureFormat::Rgba32Float => RhiTextureFormat::Rgba32Float,
        TextureFormat::Rg11B10Ufloat => RhiTextureFormat::Rg11b10Ufloat,
        TextureFormat::Rgba8Unorm => RhiTextureFormat::Rgba8Unorm,
        TextureFormat::Rg8Unorm => RhiTextureFormat::Rg8Unorm,
        TextureFormat::R8Unorm => RhiTextureFormat::R8Unorm,
        TextureFormat::Rg16Float => RhiTextureFormat::Rg16Float,
    }
}

/// Convert an RHI texture format into a [`TextureFormat`], if it maps to one.
pub const fn texture_format_from_rhi(format: RhiTextureFormat) -> Option<TextureFormat> {
    match format {
        RhiTextureFormat::Rgba8UnormSrgb => Some(TextureFormat::Rgba8UnormSrgb),
        RhiTextureFormat::Rgba16Float => Some(TextureFormat::Rgba16Float),
        RhiTextureFormat::R32Float => Some(TextureFormat::R32Float),
        RhiTextureFormat::Rgba32Float => Some(TextureFormat::Rgba32Float),
        RhiTextureFormat::Rg11b10Ufloat => Some(TextureFormat::Rg11B10Ufloat),
        RhiTextureFormat::Rgba8Unorm => Some(TextureFormat::Rgba8Unorm),
        RhiTextureFormat::Rg8Unorm => Some(TextureFormat::Rg8Unorm),
        RhiTextureFormat::R8Unorm => Some(TextureFormat::R8Unorm),
        RhiTextureFormat::Rg16Float => Some(TextureFormat::Rg16Float),
        _ => None,
    }
}

/// Try to convert a `u8` discriminant into a [`TextureFilterMode`].
pub const fn texture_filter_mode_from_u8(v: u8) -> Option<TextureFilterMode> {
    match v {
        0 => Some(TextureFilterMode::Point),
        1 => Some(TextureFilterMode::Bilinear),
        2 => Some(TextureFilterMode::Trilinear),
        _ => None,
    }
}

/// Try to convert a `u8` discriminant into a [`ComputeBufferType`].
#[cfg(feature = "compute")]
pub const fn compute_buffer_type_from_u8(v: u8) -> Option<ComputeBufferType> {
    match v {
        0 => Some(ComputeBufferType::Default),
        1 => Some(ComputeBufferType::IndirectArguments),
        2 => Some(ComputeBufferType::Raw),
        _ => None,
    }
}
