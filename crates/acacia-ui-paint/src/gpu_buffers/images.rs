use super::*;
impl UIGpuBuffers {
    /// Bind an existing engine GPU `texture` and `view` under `source` with
    /// smooth and pixelated sampler bind groups.
    pub fn bind_image_source_texture(
        &mut self,
        gpu: &acacia_gpu::GpuDevice,
        pipeline_res: &UIPipelineRes,
        source: &UIImageSource,
        texture: acacia_gpu::api::Texture,
        view: acacia_gpu::api::TextureView,
        label: &'static str,
    ) -> Result<(), acacia_gpu::GpuError> {
        let bind_groups = image_source_bind_groups(gpu, pipeline_res, &view, label)?;
        self.sources.insert(
            source.clone(),
            ImageTextureEntry {
                texture,
                view,
                bind_groups,
                revision: None,
                yuv: None,
                sampled: None,
            },
        );
        Ok(())
    }

    /// Bind an engine texture resident in `textures` under `source` without
    /// duplicating its GPU storage.
    pub fn bind_gpu_texture(
        &mut self,
        gpu: &acacia_gpu::GpuDevice,
        pipeline_res: &UIPipelineRes,
        source: &UIImageSource,
        textures: &acacia_gpu::TextureStore,
        handle: acacia_gpu::GpuTextureId,
    ) -> Result<bool, acacia_gpu::GpuError> {
        let (Ok(texture), Ok(view)) = (textures.texture(handle), textures.view(handle)) else {
            return Ok(false);
        };
        self.bind_image_source_texture(
            gpu,
            pipeline_res,
            source,
            texture.clone(),
            view.clone(),
            "ui_image_texture_bg",
        )?;
        Ok(true)
    }

    /// Upload `image` as the pixels `source` names, replacing whatever was
    /// resident under it.
    pub fn load_image_source_texture(
        &mut self,
        gpu: &acacia_gpu::GpuDevice,
        pipeline_res: &UIPipelineRes,
        source: &UIImageSource,
        image: &Texture,
    ) -> Result<(), acacia_gpu::GpuError> {
        let Some((texture, view)) = acacia_render::texture_upload::upload_owned_image_texture(
            gpu,
            "ui_bg_image",
            image,
            acacia_core::TextureColorSpace::Srgb,
        )?
        else {
            return Ok(());
        };
        self.bind_image_source_texture(gpu, pipeline_res, source, texture, view, "ui_image_texture_bg")
    }

    /// Make `source`'s pixels resident if they are not already, reporting
    /// whether they are resident afterwards.
    pub fn ensure_image_source_texture(
        &mut self,
        gpu: &acacia_gpu::GpuDevice,
        pipeline_res: &UIPipelineRes,
        source: &UIImageSource,
        image: &Texture,
    ) -> Result<bool, acacia_gpu::GpuError> {
        if self.sources.contains_key(source) {
            return Ok(true);
        }
        if !acacia_image::engine::texture_is_data_complete(image) {
            return Ok(false);
        }

        self.load_image_source_texture(gpu, pipeline_res, source, image)?;
        Ok(self.sources.contains_key(source))
    }

    /// Make `source`'s pixels resident for `asset_id`, reusing an already
    /// uploaded engine texture when another source references the same asset.
    pub fn ensure_asset_image_source_texture(
        &mut self,
        gpu: &acacia_gpu::GpuDevice,
        pipeline_res: &UIPipelineRes,
        source: &UIImageSource,
        asset_id: acacia_core::AssetId,
        image: &Texture,
    ) -> Result<bool, acacia_gpu::GpuError> {
        if self.sources.contains_key(source) {
            return Ok(true);
        }
        if asset_id == acacia_core::AssetId::NIL {
            return self.ensure_image_source_texture(gpu, pipeline_res, source, image);
        }
        if let Some((texture, view)) = self.asset_textures.get(&asset_id).cloned() {
            self.bind_image_source_texture(gpu, pipeline_res, source, texture, view, "ui_image_texture_bg")?;
            return Ok(true);
        }
        if !acacia_image::engine::texture_is_data_complete(image) {
            return Ok(false);
        }
        let Some((texture, view)) = acacia_render::texture_upload::upload_owned_image_texture(
            gpu,
            "ui_bg_image",
            image,
            acacia_core::TextureColorSpace::Srgb,
        )?
        else {
            return Ok(false);
        };
        self.asset_textures.insert(asset_id, (texture.clone(), view.clone()));
        self.bind_image_source_texture(gpu, pipeline_res, source, texture, view, "ui_image_texture_bg")?;
        Ok(true)
    }

    /// Recreate every image's bind groups from `pipeline_res`'s current layout.
    /// The textures and their views are untouched, so no image is decoded or
    /// uploaded again.
    pub(super) fn rebuild_image_texture_bind_groups(
        &mut self,
        gpu: &acacia_gpu::GpuDevice,
        pipeline_res: &UIPipelineRes,
    ) -> Result<(), acacia_gpu::GpuError> {
        for entry in self.sources.values_mut() {
            if entry.yuv.is_some() {
                continue;
            }
            entry.bind_groups = image_source_bind_groups(gpu, pipeline_res, &entry.view, "ui_image_texture_bg")?;
        }
        Ok(())
    }

    /// The bind group an image batch samples from: whichever kind of source it
    /// names, filtered however the batch asks.
    pub fn image_bind_group(
        &self,
        source: &UIImageSource,
        sampler: UIImageSampler,
    ) -> Option<&acacia_gpu::api::BindGroup> {
        self.sources
            .get(source)
            .map(|entry| &entry.bind_groups[sampler.index()])
    }

    /// The pixel size of the texture `source`'s pixels live in, when they are
    /// resident. For a dynamic source this is the size of the last frame its
    /// owner had admitted, which is the only place that size survives.
    pub fn image_source_size(&self, source: &UIImageSource) -> Option<[u32; 2]> {
        self.sources
            .get(source)
            .map(|entry| [entry.texture.width(), entry.texture.height()])
    }

    /// The view a mask reads `source` through.
    ///
    /// A mask is bound beside a layer's surface rather than in a group of its
    /// own, so it is the view that is wanted here and not the bind group an
    /// image batch would sample.
    pub fn image_source_view(&self, source: &UIImageSource) -> Option<&acacia_gpu::api::TextureView> {
        self.sources.get(source).map(|entry| &entry.view)
    }

    /// Whether `source`'s pixels are resident on the device.
    pub fn has_image_source(&self, source: &UIImageSource) -> bool {
        self.sources.contains_key(source)
    }
}

/// One bind group per sampler policy over the same view, in
/// [`UIImageSampler::index`] order.
///
/// Both are built up front rather than on demand: a bind group is a descriptor
/// over a texture that already exists, so the second one costs nothing worth
/// deferring, and building it here keeps every read of a source's bind group an
/// immutable lookup.
pub(crate) fn image_source_bind_groups(
    gpu: &acacia_gpu::GpuDevice,
    pipeline_res: &UIPipelineRes,
    view: &acacia_gpu::api::TextureView,
    label: &'static str,
) -> Result<[acacia_gpu::api::BindGroup; 2], acacia_gpu::GpuError> {
    let smooth = image_source_bind_group(gpu, pipeline_res, view, label, &pipeline_res.sampler)?;
    let pixelated = image_source_bind_group(gpu, pipeline_res, view, label, &pipeline_res.sampler_pixelated)?;
    Ok([smooth, pixelated])
}

fn image_source_bind_group(
    gpu: &acacia_gpu::GpuDevice,
    pipeline_res: &UIPipelineRes,
    view: &acacia_gpu::api::TextureView,
    label: &'static str,
    sampler: &acacia_gpu::api::Sampler,
) -> Result<acacia_gpu::api::BindGroup, acacia_gpu::GpuError> {
    gpu.create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
        label: Some(label),
        layout: &pipeline_res.text_bg_layout,
        lifetime: acacia_rhi::BindGroupLifetime::Persistent,
        entries: &[
            acacia_gpu::api::BindGroupEntry {
                binding: 0,
                resource: acacia_gpu::api::BindingResource::TextureView(view),
            },
            acacia_gpu::api::BindGroupEntry {
                binding: 1,
                resource: acacia_gpu::api::BindingResource::Sampler(sampler),
            },
        ],
    })
}
