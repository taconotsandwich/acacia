//! Packages that know how to turn a catalog image into UVs.
//!
//! Most UI images are whole textures: the key or id names a file, the file is
//! the image, and its UV rect is the unit square. A package that packs images
//! differently -- a sprite atlas, say -- claims the asset instead and answers
//! with the sub-rect its own catalog puts the pixels in.
//!
//! A resolver never names a device. It is handed the asset server, the source
//! it is being asked about, the asset id that source names, and operations on
//! paint's texture table; whether a texture exists, how it is created and when
//! it is dropped stay here.

use acacia_core::AssetId;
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

/// The asset id a catalog key names: an `asset:<uuid>` key spells the id
/// itself, any other key is looked up in the catalog.
pub(crate) fn key_asset_id(server: &AssetServer, key: &str) -> Option<AssetId> {
    match key.split_once(':') {
        Some((scheme, id)) if scheme.eq_ignore_ascii_case("asset") => id.parse().ok(),
        _ => server.key_to_id(key),
    }
}

/// The asset id a catalog source names, or `None` for a key the catalog does
/// not hold and for a source that is not a catalog image.
pub(crate) fn source_asset_id(server: &AssetServer, source: &UIImageSource) -> Option<AssetId> {
    match source {
        UIImageSource::Key(key) => key_asset_id(server, key),
        UIImageSource::Id(id) => Some(*id),
        UIImageSource::Dynamic(_) => None,
    }
}

/// One catalog image being resolved, and everything a resolver may do about
/// it.
pub struct UIImageResolveContext<'a> {
    world: &'a World,
    pub asset_server: &'a AssetServer,
    source: &'a UIImageSource,
    asset_id: Option<AssetId>,
    gpu: &'a acacia_gpu::GpuDevice,
    pipeline_res: &'a UIPipelineRes,
    gpu_buffers: &'a mut UIGpuBuffers,
    claimed: bool,
}

impl<'a> UIImageResolveContext<'a> {
    pub(super) fn new(
        world: &'a World,
        asset_server: &'a AssetServer,
        source: &'a UIImageSource,
        asset_id: Option<AssetId>,
        gpu: &'a acacia_gpu::GpuDevice,
        pipeline_res: &'a UIPipelineRes,
        gpu_buffers: &'a mut UIGpuBuffers,
    ) -> Self {
        Self {
            world,
            asset_server,
            source,
            asset_id,
            gpu,
            pipeline_res,
            gpu_buffers,
            claimed: false,
        }
    }

    /// Claim this asset as belonging to a type this resolver serves.
    ///
    /// A resolver calls this when the asset is of a type it serves, also while
    /// the asset is still loading. A claimed id that later fails to load keeps
    /// its own load error and emits no wrong-type warning.
    pub fn claim(&mut self) {
        self.claimed = true;
    }

    /// Whether a resolver claimed this source during resolution.
    pub(super) fn is_claimed(&self) -> bool {
        self.claimed
    }

    /// The world being uploaded, for resolvers that read shared GPU texture
    /// caches such as sprite atlas tables.
    pub fn world(&self) -> &'a World {
        self.world
    }

    /// The catalog key this resolver is being asked about, or `""` when the
    /// source names an asset by id.
    pub fn key(&self) -> &str {
        self.source.asset_key().unwrap_or_default()
    }

    /// The asset this resolver is being asked about: the id of an id source,
    /// or what the catalog holds under a key source's key, looked up once per
    /// frame. `None` for a key the catalog does not hold.
    pub fn asset_id(&self) -> Option<AssetId> {
        self.asset_id
    }

    /// Whether this source's pixels are already resident.
    pub fn is_uploaded(&self) -> bool {
        self.gpu_buffers.has_image_source(self.source)
    }

    /// Upload `image` as this source's pixels if they are not resident already,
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
                tracing::warn!(%error, source = ?self.source, "failed to upload a UI image");
                false
            }
        }
    }

    /// Upload `image` keyed by `asset_id` so multiple resolved sources (such
    /// as sprites sharing an atlas) bind the same engine GPU texture.
    pub fn upload_asset_texture(&mut self, asset_id: AssetId, image: &Texture) -> bool {
        match self.gpu_buffers.ensure_asset_image_source_texture(
            self.gpu,
            self.pipeline_res,
            self.source,
            asset_id,
            image,
        ) {
            Ok(resident) => resident,
            Err(error) => {
                tracing::warn!(%error, source = ?self.source, "failed to upload a UI asset texture");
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
                tracing::warn!(%error, source = ?self.source, "failed to bind a UI GPU texture");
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
        for resolver in &self.resolvers {
            if let Some(resolved) = resolver(context) {
                return Some(resolved);
            }
            if context.is_claimed() {
                return None;
            }
        }
        None
    }
}
