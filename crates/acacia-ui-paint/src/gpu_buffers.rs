use std::collections::HashMap;
use std::sync::Mutex;

use acacia_ecs::Resource;
use acacia_image::{ImageFormat, Texture};

use crate::clip::{ClipTree, UiClipMaskUniform};
use crate::dynamic_source::UiDynamicSourceId;
use crate::instance::{
    UiCompositeUniform, UiGradientGpuInstance, UiImageGpuInstance, UiImageSampler, UiImageSource,
    UiRectInstance, UiShadowInstance, UiTextInstance,
};
use crate::pipeline::UiPipelineRes;

mod allocation;
mod dynamic;
mod gradients;
pub(crate) mod images;
mod path;
mod planar;
mod uploads;

const INSTANCE_SIZE: usize = 48;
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

fn block_aligned_copy_extent(
    format: ImageFormat,
    mip_w: u32,
    mip_h: u32,
) -> acacia_gpu::api::Extent3d {
    let (block_w, block_h) = format.block_dimensions();
    acacia_gpu::api::Extent3d {
        width: mip_w.div_ceil(block_w) * block_w,
        height: mip_h.div_ceil(block_h) * block_h,
        depth_or_array_layers: 1,
    }
}

fn image_wgpu_format(format: ImageFormat) -> acacia_gpu::api::TextureFormat {
    match format {
        ImageFormat::Rgba8 => acacia_gpu::api::TextureFormat::Rgba8UnormSrgb,
        ImageFormat::Bc7 => acacia_gpu::api::TextureFormat::Bc7RgbaUnormSrgb,
        ImageFormat::Astc4x4 => acacia_gpu::api::TextureFormat::Astc {
            block: acacia_gpu::api::AstcBlock::B4x4,
            channel: acacia_gpu::api::AstcChannel::UnormSrgb,
        },
        ImageFormat::Etc2 => acacia_gpu::api::TextureFormat::Etc2Rgba8UnormSrgb,
    }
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
    pub view_buffer: Option<acacia_gpu::api::Buffer>,
    pub rect_buffer: Option<acacia_gpu::api::Buffer>,
    pub text_buffer: Option<acacia_gpu::api::Buffer>,
    pub shadow_buffer: Option<acacia_gpu::api::Buffer>,
    pub image_buffer: Option<acacia_gpu::api::Buffer>,
    pub path: path::UiPathGpuBuffer,
    pub gradient_buffer: Option<acacia_gpu::api::Buffer>,
    /// The uniforms every isolated layer of the frame is resolved through --
    /// its composite, and the two halves of the blur that may precede it --
    /// spaced by the device's uniform offset alignment. A pass binds one slice
    /// of this, not the whole of it.
    pub composite_buffer: Option<acacia_gpu::api::Buffer>,
    /// Every shape the frame's clips are cut with, one to a slot, spaced by the
    /// device's uniform offset alignment. A shape that a scissor rectangle
    /// already cuts exactly is not among them.
    pub clip_mask_buffer: Option<acacia_gpu::api::Buffer>,
    pub clip_point_buffer: Option<acacia_gpu::api::Buffer>,

    pub atlas_texture: Option<acacia_gpu::api::Texture>,
    pub atlas_view: Option<acacia_gpu::api::TextureView>,
    pub atlas_size: (u32, u32),

    pub rect_bg: Option<acacia_gpu::api::BindGroup>,
    pub text_bg: Option<acacia_gpu::api::BindGroup>,
    pub text_atlas_bg: Option<acacia_gpu::api::BindGroup>,
    pub shadow_bg: Option<acacia_gpu::api::BindGroup>,
    pub image_bg: Option<acacia_gpu::api::BindGroup>,
    pub gradient_bg: Option<acacia_gpu::api::BindGroup>,
    /// The view and the shape, both bound dynamically, so one group draws every
    /// mask of the frame.
    pub clip_mask_bg: Option<acacia_gpu::api::BindGroup>,

    pub rect_capacity: usize,
    pub text_capacity: usize,
    pub shadow_capacity: usize,
    pub image_capacity: usize,
    pub gradient_capacity: usize,
    pub view_capacity: usize,
    pub view_stride: u32,
    pub composite_capacity: usize,
    pub composite_stride: u32,
    pub clip_mask_capacity: usize,
    pub clip_point_capacity: usize,
    pub clip_mask_stride: u32,

    /// Every image the UI samples, under the one identity a batch names it by:
    /// a catalog key, or the dynamic source a mounted element owns. Each entry
    /// owns its own texture, so several images are presented in the same frame;
    /// a dynamic source's texture is reallocated only when its dimensions
    /// change, and a catalog image's is never reallocated at all.
    sources: HashMap<UiImageSource, ImageTextureEntry>,

    /// The layouts the cached bind groups above were created from.
    /// `UiPipelineRes` is rebuilt whenever the render target format changes,
    /// and a bind group only works with the layout it was created from, so
    /// every group is rebuilt when its layout is replaced.
    bound_view_layout: Option<acacia_gpu::api::BindGroupLayout>,
    bound_text_layout: Option<acacia_gpu::api::BindGroupLayout>,
    bound_clip_mask_layout: Option<acacia_gpu::api::BindGroupLayout>,

    upload_cache: Mutex<UiUploadCache>,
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

#[cfg(target_arch = "wasm32")]
unsafe impl Send for UiGpuBuffers {}

#[cfg(target_arch = "wasm32")]
unsafe impl Sync for UiGpuBuffers {}

impl Default for UiGpuBuffers {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
#[path = "tests/gpu_buffers/mod.rs"]
mod tests;
