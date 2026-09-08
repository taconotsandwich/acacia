//! Packages that know how to turn a catalog key into UVs.
//!
//! Most UI images are whole textures: the key names a file, the file is the
//! image, and its UV rect is the unit square. A package that packs images
//! differently -- a sprite atlas, say -- claims the key instead and answers
//! with the sub-rect its own catalog puts the pixels in.
//!
//! A resolver never names a device. It is handed the asset server, the key it
//! is being asked about, and two operations on paint's texture table; whether
//! a texture exists, how it is created and when it is dropped stay here.

use acacia_ecs::Resource;
use acacia_image::Texture;
use acacia_loader::AssetServer;

use crate::gpu_buffers::UiGpuBuffers;
use crate::instance::UiImageSource;
use crate::pipeline::UiPipelineRes;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ResolvedUiImage {
    pub uv_min: [f32; 2],
    pub uv_max: [f32; 2],
    /// Natural size of the source image in pixels `[width, height]`. Used to
    /// convert pixel-valued `border-image-slice` insets into source UV
    /// fractions for nine-slice batches. `[0.0, 0.0]` when unknown.
    pub size_px: [f32; 2],
}

/// One key being resolved, and everything a resolver may do about it.
pub struct UiImageResolveContext<'a> {
    pub asset_server: &'a AssetServer,
    source: &'a UiImageSource,
    gpu: &'a acacia_gpu::GpuDevice,
    pipeline_res: &'a UiPipelineRes,
    gpu_buffers: &'a mut UiGpuBuffers,
}

impl<'a> UiImageResolveContext<'a> {
    pub(super) fn new(
        asset_server: &'a AssetServer,
        source: &'a UiImageSource,
        gpu: &'a acacia_gpu::GpuDevice,
        pipeline_res: &'a UiPipelineRes,
        gpu_buffers: &'a mut UiGpuBuffers,
    ) -> Self {
        Self {
            asset_server,
            source,
            gpu,
            pipeline_res,
            gpu_buffers,
        }
    }

    /// The catalog key this resolver is being asked about.
    pub fn key(&self) -> &str {
        self.source.asset_key().unwrap_or_default()
    }

    /// Whether this key's pixels are already resident.
    pub fn is_uploaded(&self) -> bool {
        self.gpu_buffers.has_image_source(self.source)
    }

    /// Upload `image` as this key's pixels if they are not resident already,
    /// reporting whether they are resident afterwards. A device that refuses
    /// the texture is reported as "not resident", which is what a caller does
    /// with it anyway.
    pub fn upload_texture(&mut self, image: &Texture) -> bool {
        match self.gpu_buffers.ensure_image_source_texture(
            self.gpu,
            self.pipeline_res,
            self.source,
            image,
        ) {
            Ok(resident) => resident,
            Err(error) => {
                tracing::warn!(%error, key = self.key(), "failed to upload a UI image");
                false
            }
        }
    }
}

pub type UiImageResolver = fn(context: &mut UiImageResolveContext<'_>) -> Option<ResolvedUiImage>;

#[derive(Default)]
pub struct UiImageResolvers {
    resolvers: Vec<UiImageResolver>,
}

impl Resource for UiImageResolvers {}

impl UiImageResolvers {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&mut self, resolver: UiImageResolver) {
        self.resolvers.push(resolver);
    }

    pub fn resolve(&self, context: &mut UiImageResolveContext<'_>) -> Option<ResolvedUiImage> {
        self.resolvers.iter().find_map(|resolver| resolver(context))
    }
}
