use std::collections::HashMap;
use std::sync::Mutex;

use acacia_ecs::Resource;
use acacia_image::Texture;
use acacia_ui_api::UIImageSampler;

use crate::clip::{ClipTree, UIClipMaskUniform};
use crate::dynamic_source::UIDynamicSourceId;
use crate::instance::{
    UICompositeUniform, UIGradientGpuInstance, UIGradientStopGpu, UIImageGpuInstance, UIImageSource, UIRectGpuInstance,
    UIShadowGpuInstance, UITextGpuInstance,
};
use crate::pipeline::UIPipelineRes;

mod allocation;
mod dynamic;
mod frame;
pub(crate) mod images;
mod path;
mod planar;
mod uploads;

pub use frame::UIFrameBuffers;
pub(crate) use planar::YuvSourceKind;

const TEXT_INSTANCE_SIZE: usize = std::mem::size_of::<UITextGpuInstance>();
const SHADOW_INSTANCE_SIZE: usize = std::mem::size_of::<UIShadowGpuInstance>();
const IMAGE_INSTANCE_SIZE: usize = std::mem::size_of::<UIImageGpuInstance>();
const GRADIENT_INSTANCE_SIZE: usize = std::mem::size_of::<UIGradientGpuInstance>();
const GRADIENT_STOP_SIZE: usize = std::mem::size_of::<UIGradientStopGpu>();
/// Rect instances carry per-corner radii, per-side border widths, per-side
/// colours and border styles, matching `UIRectInstance` in `ui_rect.wgsl`.
const RECT_INSTANCE_SIZE: usize = std::mem::size_of::<UIRectGpuInstance>();
const VIEW_MATRIX_SIZE: u64 = 64;
const COMPOSITE_UNIFORM_SIZE: u64 = std::mem::size_of::<UICompositeUniform>() as u64;
const CLIP_MASK_UNIFORM_SIZE: u64 = std::mem::size_of::<UIClipMaskUniform>() as u64;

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
    [x, y, width, height]: [f32; 4],
    target_width: u32,
    target_height: u32,
    layout_size: [f32; 2],
) -> [f32; 16] {
    let target_width = target_width.max(1) as f32;
    let target_height = target_height.max(1) as f32;
    let layout_width = layout_size[0].max(1.0);
    let layout_height = layout_size[1].max(1.0);
    let width = width.max(0.0001);
    let height = height.max(0.0001);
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

fn upload_if_changed(
    gpu: &acacia_gpu::GpuDevice,
    buffer: &acacia_gpu::api::Buffer,
    cache: &mut Vec<u8>,
    bytes: &[u8],
) -> Result<(), acacia_gpu::GpuError> {
    if cache.as_slice() == bytes {
        return Ok(());
    }
    gpu.write_buffer(buffer, 0, bytes)?;
    cache_bytes_changed(cache, bytes);
    Ok(())
}

/// One image's GPU residency: the texture its pixels live in, the bind groups
/// that sample it, and -- for a dynamic source -- the frame revision that was
/// last uploaded into it. A catalog image has no revisions and leaves that at
/// zero.
///
/// There is one bind group per sampler policy over the *same* texture and view,
/// indexed by [`UIImageSampler::index`]. Two elements that sample one image
/// differently therefore share its single upload; nothing about the pixels, the
/// residency or a dynamic source's revision depends on how they are filtered.
pub struct ImageTextureEntry {
    pub texture: acacia_gpu::api::Texture,
    pub view: acacia_gpu::api::TextureView,
    pub bind_groups: [acacia_gpu::api::BindGroup; 2],
    pub revision: Option<u64>,
    pub(crate) yuv: Option<planar::YuvImage>,
    /// For a texture or NV12 source: the frame its texture was lent as.
    pub(crate) sampled: Option<SampledTexture>,
}

/// A frame a producer lent paint, handed back once a submission that comes
/// after every draw of it is known.
pub(crate) struct SampledTexture {
    consumer: acacia_gpu::TextureConsumer,
    generation: u64,
}

impl SampledTexture {
    /// Mark `generation` lent on `consumer` and track it for release after the
    /// next GPU submission.
    pub(crate) fn lend(consumer: &acacia_gpu::TextureConsumer, generation: u64) -> Self {
        consumer.mark_lent(generation);
        Self {
            consumer: consumer.clone(),
            generation,
        }
    }
}

pub(crate) fn ensure_exchange_device(
    gpu: &acacia_gpu::GpuDevice,
    frame: &acacia_gpu::ExchangeFrame,
) -> Result<(), crate::dynamic_source::UIDynamicSourceError> {
    if frame.device != gpu.id() {
        return Err(crate::dynamic_source::UIDynamicSourceError::ForeignDevice);
    }
    Ok(())
}

pub struct UIGpuBuffers {
    /// What every frame writes anew, in a copy for each frame the GPU may still
    /// be drawing when the next one is written.
    frames: acacia_gpu::FrameSlots<UIFrameBuffers>,

    pub atlas_texture: Option<acacia_gpu::api::Texture>,
    pub atlas_view: Option<acacia_gpu::api::TextureView>,
    pub atlas_size: (u32, u32),

    pub text_atlas_bgs: Option<[acacia_gpu::api::BindGroup; 2]>,

    /// Every image the UI samples, under the one identity a batch names it by:
    /// a catalog key, or the dynamic source a mounted element owns. Several
    /// catalog sources naming the same `AssetId` (for example sprites sharing
    /// an atlas) share one uploaded GPU texture through `asset_textures`.
    sources: HashMap<UIImageSource, ImageTextureEntry>,

    /// Uploaded engine textures keyed by `AssetId`, shared across catalog keys
    /// and package-resolved sub-rects that refer to the same image asset.
    asset_textures: HashMap<acacia_core::AssetId, (acacia_gpu::api::Texture, acacia_gpu::api::TextureView)>,

    /// Cached `[smooth, pixelated]` bind groups per exchange slot texture for
    /// dynamic texture and single-texture NV12 sources, bounded to
    /// `MAX_TEXTURE_EXCHANGE_SLOTS` per source.
    dynamic_slot_bgs: dynamic::SlotBindGroupCache,

    /// The layout the atlas and image groups were created from. `UIPipelines`
    /// is rebuilt whenever the formats the UI draws into change, and a bind
    /// group only works with the layout it was created from, so every group is
    /// rebuilt when its layout is replaced.
    bound_text_layout: Option<acacia_gpu::api::BindGroupLayout>,
    pub filter_uniforms: acacia_render::FilterUniforms,
    /// `(stop_start, stop_count)` ranges for analytic gradient masks of the current frame,
    /// keyed by `NormalizedGradient::stops_key()`.
    mask_stop_ranges: HashMap<Box<[u8]>, (u32, u32)>,
}

#[derive(Default)]
struct UIUploadCache {
    view_matrices: HashMap<usize, [u32; 16]>,
    rect_bytes: Vec<u8>,
    text_bytes: Vec<u8>,
    shadow_bytes: Vec<u8>,
    image_bytes: Vec<u8>,
    gradient_bytes: Vec<u8>,
    gradient_stops_bytes: Vec<u8>,
    clip_mask_bytes: Vec<u8>,
}

impl UIUploadCache {
    fn clear(&mut self) {
        self.view_matrices.clear();
        self.rect_bytes.clear();
        self.text_bytes.clear();
        self.shadow_bytes.clear();
        self.image_bytes.clear();
        self.gradient_bytes.clear();
        self.gradient_stops_bytes.clear();
        self.clip_mask_bytes.clear();
    }
}

impl Resource for UIGpuBuffers {}

impl Default for UIGpuBuffers {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
#[path = "tests/gpu_buffers/mod.rs"]
mod tests;
