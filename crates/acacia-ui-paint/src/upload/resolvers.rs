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

use acacia_ecs::{Resource, World};
use acacia_image::Texture;
use acacia_loader::AssetServer;

use crate::gpu_buffers::UIGpuBuffers;
use crate::instance::UIImageSource;
use crate::pipeline::UIPipelineRes;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ResolvedUIImage {
    pub uv_min: [f32; 2],
    pub uv_max: [f32; 2],
    /// Natural size of the source image in pixels `[width, height]`. Used to
    /// convert pixel-valued `border-image-slice` insets into source UV
    /// fractions for nine-slice batches. `[0.0, 0.0]` when unknown.
    pub size_px: [f32; 2],
}

/// One key being resolved, and everything a resolver may do about it.
pub struct UIImageResolveContext<'a> {
    world: &'a World,
    pub asset_server: &'a AssetServer,
    source: &'a UIImageSource,
    gpu: &'a acacia_gpu::GpuDevice,
    pipeline_res: &'a UIPipelineRes,
    gpu_buffers: &'a mut UIGpuBuffers,
}

impl<'a> UIImageResolveContext<'a> {
    pub(super) fn new(
        world: &'a World,
        asset_server: &'a AssetServer,
        source: &'a UIImageSource,
        gpu: &'a acacia_gpu::GpuDevice,
        pipeline_res: &'a UIPipelineRes,
        gpu_buffers: &'a mut UIGpuBuffers,
    ) -> Self {
        Self {
            world,
            asset_server,
            source,
            gpu,
            pipeline_res,
            gpu_buffers,
        }
    }

    /// The world being uploaded, for resolvers that read shared GPU texture
    /// caches such as sprite atlas tables.
    pub fn world(&self) -> &'a World {
        self.world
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
        match self
            .gpu_buffers
            .ensure_image_source_texture(self.gpu, self.pipeline_res, self.source, image)
        {
            Ok(resident) => resident,
            Err(error) => {
                tracing::warn!(%error, key = self.key(), "failed to upload a UI image");
                false
            }
        }
    }

    /// Upload `image` keyed by `asset_id` so multiple resolved keys (such as
    /// sprites sharing an atlas) bind the same engine GPU texture.
    pub fn upload_asset_texture(&mut self, asset_id: acacia_core::AssetId, image: &Texture) -> bool {
        match self.gpu_buffers.ensure_asset_image_source_texture(
            self.gpu,
            self.pipeline_res,
            self.source,
            asset_id,
            image,
        ) {
            Ok(resident) => resident,
            Err(error) => {
                tracing::warn!(%error, key = self.key(), "failed to upload a UI asset texture");
                false
            }
        }
    }

    /// Bind an engine texture already resident in the world's
    /// [`TextureStore`](acacia_gpu::TextureStore) without copying or uploading
    /// it again.
    pub fn bind_gpu_texture(&mut self, handle: acacia_gpu::GpuTextureId) -> bool {
        let Some(textures) = self.world.get_resource::<acacia_gpu::TextureStore>() else {
            return false;
        };
        match self
            .gpu_buffers
            .bind_gpu_texture(self.gpu, self.pipeline_res, self.source, &textures, handle)
        {
            Ok(bound) => bound,
            Err(error) => {
                tracing::warn!(%error, key = self.key(), "failed to bind a UI GPU texture");
                false
            }
        }
    }
}

pub type UIImageResolver = fn(context: &mut UIImageResolveContext<'_>) -> Option<ResolvedUIImage>;

#[derive(Default)]
pub struct UIImageResolvers {
    resolvers: Vec<UIImageResolver>,
}

impl Resource for UIImageResolvers {}

impl UIImageResolvers {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&mut self, resolver: UIImageResolver) {
        self.resolvers.push(resolver);
    }

    pub fn resolve(&self, context: &mut UIImageResolveContext<'_>) -> Option<ResolvedUIImage> {
        self.resolvers.iter().find_map(|resolver| resolver(context))
    }
}
