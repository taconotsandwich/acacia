//! Engine-facing GPU helpers and state accessors that sit outside the game
//! script API.

use std::sync::atomic::AtomicU64;

use acacia_rhi::TextureFormat as RhiTextureFormat;

use crate::compute_handle::{ComputeInput, ComputeKernel};
use crate::handle::GpuTextureId;
use crate::readback::ReadbackError;
use crate::runtime_render_texture::{RuntimeRenderTextureEntry, RuntimeRenderTextureError};
use crate::runtime_texture::{RuntimeTextureEntry, RuntimeTextureError};
use crate::texture_format::TextureFormat;

/// Engine-only backing state for a [`RuntimeRenderTextureEntry`].
pub struct RuntimeRenderTextureState {
    pub sample_count: u32,
    pub color_texture: Option<GpuTextureId>,
    pub(crate) depth_texture: Option<GpuTextureId>,
    pub(crate) gpu_backing: Option<(crate::device::GpuDevice, crate::api::Texture)>,
    pub(crate) revision: AtomicU64,
}

impl RuntimeRenderTextureState {
    pub fn of(texture: &RuntimeRenderTextureEntry) -> &Self {
        &texture.state
    }

    pub fn of_mut(texture: &mut RuntimeRenderTextureEntry) -> &mut Self {
        &mut texture.state
    }
}

/// Engine-only CPU/GPU backing state for a [`RuntimeTextureEntry`].
pub struct RuntimeTextureState {
    pub cpu_buffer: Vec<u8>,
    pub gpu_dirty: bool,
    pub gpu_texture: Option<GpuTextureId>,
    pub revision: u64,
}

impl RuntimeTextureState {
    pub fn of(texture: &RuntimeTextureEntry) -> &Self {
        &texture.state
    }

    pub fn of_mut(texture: &mut RuntimeTextureEntry) -> &mut Self {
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
        9 => Some(TextureFormat::Depth32Float),
        10 => Some(TextureFormat::Depth24Plus),
        11 => Some(TextureFormat::Depth24PlusStencil8),
        _ => None,
    }
}

/// Whether `format` is a depth or depth-stencil format.
pub const fn texture_format_is_depth(format: TextureFormat) -> bool {
    matches!(
        format,
        TextureFormat::Depth32Float | TextureFormat::Depth24Plus | TextureFormat::Depth24PlusStencil8
    )
}

/// Whether `format` supports `TextureUsages::STORAGE_BINDING` on every portable backend.
pub const fn texture_format_supports_storage(format: TextureFormat) -> bool {
    matches!(
        format,
        TextureFormat::Rgba8Unorm | TextureFormat::Rgba16Float | TextureFormat::R32Float | TextureFormat::Rgba32Float
    )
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
        TextureFormat::Depth32Float => RhiTextureFormat::Depth32Float,
        TextureFormat::Depth24Plus => RhiTextureFormat::Depth24Plus,
        TextureFormat::Depth24PlusStencil8 => RhiTextureFormat::Depth24PlusStencil8,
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
        RhiTextureFormat::Depth32Float => Some(TextureFormat::Depth32Float),
        RhiTextureFormat::Depth24Plus => Some(TextureFormat::Depth24Plus),
        RhiTextureFormat::Depth24PlusStencil8 => Some(TextureFormat::Depth24PlusStencil8),
        _ => None,
    }
}

/// The place of `error` in C# `RuntimeTextureError`.
pub const fn runtime_texture_error_code(error: RuntimeTextureError) -> u8 {
    match error {
        RuntimeTextureError::ZeroSize { .. } => 0,
        RuntimeTextureError::UnsupportedFormat { .. } => 1,
        RuntimeTextureError::SizeOverflow { .. } => 2,
        RuntimeTextureError::SideOverLimit { .. } => 3,
        RuntimeTextureError::Allocation { .. } => 4,
        RuntimeTextureError::InvalidHandle => 5,
        RuntimeTextureError::PixelOutOfBounds { .. } => 6,
        RuntimeTextureError::DataLengthMismatch { .. } => 7,
        RuntimeTextureError::MissingResource(_) => 8,
    }
}

/// The place of `error` in C# `RuntimeRenderTextureError`.
pub const fn runtime_render_texture_error_code(error: RuntimeRenderTextureError) -> u8 {
    match error {
        RuntimeRenderTextureError::ZeroSize { .. } => 0,
        RuntimeRenderTextureError::UnsupportedFormat { .. } => 1,
        RuntimeRenderTextureError::SideOverLimit { .. } => 2,
        RuntimeRenderTextureError::InvalidSampleCount { .. } => 3,
        RuntimeRenderTextureError::InvalidHandle => 4,
        RuntimeRenderTextureError::MissingResource(_) => 5,
    }
}

/// The place of `error` in C# `ReadbackError`.
pub const fn readback_error_code(error: ReadbackError) -> u8 {
    error as u8
}

/// A compute shader that a dispatch can name: the compute package's
/// `ComputeShader`, for the crates below it that take one.
pub trait ComputeShaderRef {
    /// The bits of the shader's registry handle.
    fn compute_shader_bits(&self) -> u64;
}

/// The shader handle bits and the slot in that shader of `kernel`.
pub const fn compute_kernel_to_parts(kernel: ComputeKernel) -> (u64, u32) {
    (kernel.shader, kernel.slot)
}

/// The kernel in `slot` of the shader whose handle bits are `shader`, as
/// [`compute_kernel_to_parts`] took it apart.
pub const fn compute_kernel_from_parts(shader: u64, slot: u32) -> ComputeKernel {
    ComputeKernel { shader, slot }
}

/// The shader handle bits and the slot in that shader of `input`.
pub const fn compute_input_to_parts(input: ComputeInput) -> (u64, u32) {
    (input.shader, input.slot)
}

/// The input in `slot` of the shader whose handle bits are `shader`, as
/// [`compute_input_to_parts`] took it apart.
pub const fn compute_input_from_parts(shader: u64, slot: u32) -> ComputeInput {
    ComputeInput { shader, slot }
}
