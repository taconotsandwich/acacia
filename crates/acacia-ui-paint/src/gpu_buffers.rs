use std::collections::HashMap;
use std::sync::Mutex;

use acacia_ecs::Resource;
use acacia_image::{ImageFormat, Texture};
use acacia_ui_api::UiImageSampler;

use crate::clip::{ClipTree, UiClipMaskUniform};
use crate::dynamic_source::UiDynamicSourceId;
use crate::instance::{
    UiCompositeUniform, UiGradientGpuInstance, UiImageGpuInstance, UiImageSource, UiRectInstance, UiShadowInstance,
    UiTextGpuInstance,
};
use crate::pipeline::UiPipelineRes;

mod allocation;
mod dynamic;
mod frame;
mod gradients;
pub(crate) mod images;
mod path;
mod planar;
mod uploads;

pub use frame::UiFrameBuffers;

const INSTANCE_SIZE: usize = 48;
const TEXT_INSTANCE_SIZE: usize = std::mem::size_of::<UiTextGpuInstance>();
const IMAGE_INSTANCE_SIZE: usize = std::mem::size_of::<UiImageGpuInstance>();
/// A gradient instance carries a colour line and a ramp row on top of the
/// rounded box every background shares, so it has a stride of its own.
const GRADIENT_INSTANCE_SIZE: usize = std::mem::size_of::<UiGradientGpuInstance>();
/// Rect instances carry per-corner radii and per-side border widths, so they
/// are wider than the shared 48-byte text/shadow/image instance stride.
const RECT_INSTANCE_SIZE: usize = std::mem::size_of::<UiRectInstance>();
const VIEW_MATRIX_SIZE: u64 = 64;
const COMPOSITE_UNIFORM_SIZE: u64 = std::mem::size_of::<UiCompositeUniform>() as u64;
const CLIP_MASK_UNIFORM_SIZE: u64 = std::mem::size_of::<UiClipMaskUniform>() as u64;

pub(crate) fn block_aligned_copy_extent(format: ImageFormat, mip_w: u32, mip_h: u32) -> acacia_rhi::Extent3d {
    let (block_w, block_h) = format.block_dimensions();
    acacia_rhi::Extent3d {
        width: mip_w.div_ceil(block_w) * block_w,
        height: mip_h.div_ceil(block_h) * block_h,
        depth_or_array_layers: 1,
    }
}

pub(crate) fn image_wgpu_format_for_color_space(
    format: ImageFormat,
    color_space: acacia_core::TextureColorSpace,
) -> acacia_rhi::TextureFormat {
    match (format, color_space) {
        (ImageFormat::Rgba8, acacia_core::TextureColorSpace::Srgb) => acacia_rhi::TextureFormat::Rgba8UnormSrgb,
        (ImageFormat::Rgba8, acacia_core::TextureColorSpace::Linear) => acacia_rhi::TextureFormat::Rgba8Unorm,
        (ImageFormat::Bc7, acacia_core::TextureColorSpace::Srgb) => acacia_rhi::TextureFormat::Bc7RgbaUnormSrgb,
        (ImageFormat::Bc7, acacia_core::TextureColorSpace::Linear) => acacia_rhi::TextureFormat::Bc7RgbaUnorm,
        (ImageFormat::Astc4x4, color_space) => acacia_rhi::TextureFormat::Astc {
            block: acacia_rhi::AstcBlock::B4x4,
            channel: match color_space {
                acacia_core::TextureColorSpace::Srgb => acacia_rhi::AstcChannel::UnormSrgb,
                acacia_core::TextureColorSpace::Linear => acacia_rhi::AstcChannel::Unorm,
            },
        },
        (ImageFormat::Etc2, acacia_core::TextureColorSpace::Srgb) => acacia_rhi::TextureFormat::Etc2Rgba8UnormSrgb,
        (ImageFormat::Etc2, acacia_core::TextureColorSpace::Linear) => acacia_rhi::TextureFormat::Etc2Rgba8Unorm,
    }
}

fn image_wgpu_format(format: ImageFormat) -> acacia_rhi::TextureFormat {
    image_wgpu_format_for_color_space(format, acacia_core::TextureColorSpace::Srgb)
}

pub(crate) fn upload_2d_image_texture(
    gpu: &acacia_gpu::GpuDevice,
    label: &str,
    image: &acacia_image::Texture,
    texture_format: acacia_rhi::TextureFormat,
) -> Result<Option<(acacia_gpu::api::Texture, acacia_gpu::api::TextureView)>, acacia_gpu::GpuError> {
    if !image.is_data_complete() {
        return Ok(None);
    }
    let required_usages = acacia_rhi::TextureUsages::TEXTURE_BINDING | acacia_rhi::TextureUsages::COPY_DST;
    if !gpu
        .texture_format_capabilities(texture_format)
        .is_some_and(|capabilities| capabilities.allowed_usages.contains(required_usages))
    {
        return Ok(None);
    }
    let texture = gpu.create_texture(
        &acacia_rhi::TextureDescriptor::new(
            acacia_rhi::Extent3d {
                width: image.width,
                height: image.height,
                depth_or_array_layers: 1,
            },
            acacia_rhi::TextureDimension::D2,
            texture_format,
            required_usages,
        )
        .with_label(label)
        .with_mip_level_count(image.mip_count()),
    )?;
    for level in 0..image.mip_count() {
        let Some(mip) = image.mip_level(level) else {
            return Ok(None);
        };
        gpu.write_texture(
            acacia_gpu::api::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: level,
                origin: acacia_rhi::Origin3d::default(),
                aspect: acacia_rhi::TextureAspect::All,
            },
            mip.data,
            acacia_rhi::BufferDataLayout {
                offset: 0,
                bytes_per_row: Some(image.format.bytes_per_row(mip.width)),
                rows_per_image: Some(image.format.rows_per_image(mip.height)),
            },
            block_aligned_copy_extent(image.format, mip.width, mip.height),
        )?;
    }
    let view = texture.create_view(&acacia_rhi::TextureViewDescriptor::default());
    Ok(Some((texture, view)))
}
pub(crate) fn orthographic_2d(width: f32, height: f32) -> [f32; 16] {
    [
        2.0 / width,
        0.0,
        0.0,
        0.0,
        0.0,
        -2.0 / height,
        0.0,
        0.0,
        0.0,
        0.0,
        1.0,
        0.0,
        -1.0,
        1.0,
        0.0,
        1.0,
    ]
}

pub(crate) fn screen_rect_orthographic_2d(
    [x, y, width, height]: [i32; 4],
    target_width: u32,
    target_height: u32,
    layout_size: [f32; 2],
) -> [f32; 16] {
    let target_width = target_width.max(1) as f32;
    let target_height = target_height.max(1) as f32;
    let layout_width = layout_size[0].max(1.0);
    let layout_height = layout_size[1].max(1.0);
    let x = x as f32;
    let y = y as f32;
    let width = (width as f32).max(1.0);
    let height = (height as f32).max(1.0);
    [
        2.0 * width / (layout_width * target_width),
        0.0,
        0.0,
        0.0,
        0.0,
        -2.0 * height / (layout_height * target_height),
        0.0,
        0.0,
        0.0,
        0.0,
        1.0,
        0.0,
        2.0 * x / target_width - 1.0,
        1.0 - 2.0 * y / target_height,
        0.0,
        1.0,
    ]
}

fn view_matrix_key(matrix: &[f32; 16]) -> [u32; 16] {
    matrix.map(f32::to_bits)
}

fn cache_bytes_changed(cache: &mut Vec<u8>, bytes: &[u8]) -> bool {
    if cache.as_slice() == bytes {
        return false;
    }
    cache.clear();
    cache.extend_from_slice(bytes);
    true
}

/// One image's GPU residency: the texture its pixels live in, the bind groups
/// that sample it, and -- for a dynamic source -- the frame revision that was
/// last uploaded into it. A catalog image has no revisions and leaves that at
/// zero.
///
/// There is one bind group per sampler policy over the *same* texture and view,
/// indexed by [`UiImageSampler::index`]. Two elements that sample one image
/// differently therefore share its single upload; nothing about the pixels, the
/// residency or a dynamic source's revision depends on how they are filtered.
pub struct ImageTextureEntry {
    pub texture: acacia_gpu::api::Texture,
    pub view: acacia_gpu::api::TextureView,
    pub bind_groups: [acacia_gpu::api::BindGroup; 2],
    pub revision: Option<u64>,
    pub(crate) planar: Option<planar::PlanarImage>,
    /// For a texture source: the frame its texture was lent as.
    pub(crate) sampled: Option<SampledTexture>,
}

/// A frame a producer lent paint, handed back once a submission that comes
/// after every draw of it is known.
pub(crate) struct SampledTexture {
    consumer: acacia_gpu::TextureConsumer,
    generation: u64,
}

pub struct UiGpuBuffers {
    /// What every frame writes anew, in a copy for each frame the GPU may still
    /// be drawing when the next one is written.
    frames: acacia_gpu::FrameSlots<UiFrameBuffers>,

    pub atlas_texture: Option<acacia_gpu::api::Texture>,
    pub atlas_view: Option<acacia_gpu::api::TextureView>,
    pub atlas_size: (u32, u32),

    pub text_atlas_bg: Option<acacia_gpu::api::BindGroup>,

    /// Every image the UI samples, under the one identity a batch names it by:
    /// a catalog key, or the dynamic source a mounted element owns. Each entry
    /// owns its own texture, so several images are presented in the same frame;
    /// a dynamic source's texture is reallocated only when its dimensions
    /// change, and a catalog image's is never reallocated at all.
    sources: HashMap<UiImageSource, ImageTextureEntry>,

    /// The layout the atlas and image groups were created from. `UiPipelines`
    /// is rebuilt whenever the formats the UI draws into change, and a bind
    /// group only works with the layout it was created from, so every group is
    /// rebuilt when its layout is replaced.
    bound_text_layout: Option<acacia_gpu::api::BindGroupLayout>,
    pub filter_uniforms: acacia_render::FilterUniforms,
}

#[derive(Default)]
struct UiUploadCache {
    view_matrices: HashMap<usize, [u32; 16]>,
    rect_bytes: Vec<u8>,
    text_bytes: Vec<u8>,
    shadow_bytes: Vec<u8>,
    image_bytes: Vec<u8>,
    gradient_bytes: Vec<u8>,
    clip_mask_bytes: Vec<u8>,
}

impl UiUploadCache {
    fn clear(&mut self) {
        self.view_matrices.clear();
        self.rect_bytes.clear();
        self.text_bytes.clear();
        self.shadow_bytes.clear();
        self.image_bytes.clear();
        self.gradient_bytes.clear();
        self.clip_mask_bytes.clear();
    }
}

impl Resource for UiGpuBuffers {}

impl Default for UiGpuBuffers {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
#[path = "tests/gpu_buffers/mod.rs"]
mod tests;
