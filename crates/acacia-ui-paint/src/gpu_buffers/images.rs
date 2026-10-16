use super::*;

impl UiGpuBuffers {
    /// Upload `image` as the pixels `source` names, replacing whatever was
    /// resident under it.
    pub fn load_image_source_texture(
        &mut self,
        gpu: &acacia_gpu::GpuDevice,
        pipeline_res: &UiPipelineRes,
        source: &UiImageSource,
        image: &Texture,
    ) -> Result<(), acacia_gpu::GpuError> {
        if !image.is_data_complete() {
            return Ok(());
        }

        let texture_format = image_wgpu_format(image.format);
        let required_usages = acacia_gpu::api::TextureUsages::TEXTURE_BINDING
            | acacia_gpu::api::TextureUsages::COPY_DST;
        if !gpu
            .texture_format_capabilities(texture_format)
            .is_some_and(|capabilities| capabilities.allowed_usages.contains(required_usages))
        {
            return Ok(());
        }

        let texture = gpu.create_texture(&acacia_gpu::api::TextureDescriptor {
            label: Some("ui_bg_image"),
            size: acacia_gpu::api::Extent3d {
                width: image.width,
                height: image.height,
                depth_or_array_layers: 1,
            },
            mip_level_count: image.mip_count(),
            sample_count: 1,
            dimension: acacia_gpu::api::TextureDimension::D2,
            format: texture_format,
            usage: required_usages,
            view_formats: &[],
        })?;

        for level in 0..image.mip_count() {
            let Some(mip) = image.mip_level(level) else {
                return Ok(());
            };
            gpu.write_texture(
                acacia_gpu::api::TexelCopyTextureInfo {
                    texture: &texture,
                    mip_level: level,
                    origin: acacia_gpu::api::Origin3d::default(),
                    aspect: acacia_gpu::api::TextureAspect::All,
                },
                mip.data,
                acacia_gpu::api::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(image.format.bytes_per_row(mip.width)),
                    rows_per_image: Some(image.format.rows_per_image(mip.height)),
                },
                block_aligned_copy_extent(image.format, mip.width, mip.height),
            )?;
        }

        let view = texture.create_view(&acacia_gpu::api::TextureViewDescriptor::default());
        let bind_groups =
            image_source_bind_groups(gpu, pipeline_res, &view, "ui_image_texture_bg")?;

        self.sources.insert(
            source.clone(),
            ImageTextureEntry {
                texture,
                view,
                bind_groups,
                revision: None,
                planar: None,
                sampled: None,
            },
        );
        Ok(())
    }

    /// Make `source`'s pixels resident if they are not already, reporting
    /// whether they are resident afterwards.
    pub fn ensure_image_source_texture(
        &mut self,
        gpu: &acacia_gpu::GpuDevice,
        pipeline_res: &UiPipelineRes,
        source: &UiImageSource,
        image: &Texture,
    ) -> Result<bool, acacia_gpu::GpuError> {
        if self.sources.contains_key(source) {
            return Ok(true);
        }
        if !image.is_data_complete() {
            return Ok(false);
        }

        self.load_image_source_texture(gpu, pipeline_res, source, image)?;
        Ok(self.sources.contains_key(source))
    }

    /// Recreate every image's bind groups from `pipeline_res`'s current layout.
    /// The textures and their views are untouched, so no image is decoded or
    /// uploaded again.
    pub(super) fn rebuild_image_texture_bind_groups(
        &mut self,
        gpu: &acacia_gpu::GpuDevice,
        pipeline_res: &UiPipelineRes,
    ) -> Result<(), acacia_gpu::GpuError> {
        for entry in self.sources.values_mut() {
            if entry.planar.is_some() {
                continue;
            }
            entry.bind_groups =
                image_source_bind_groups(gpu, pipeline_res, &entry.view, "ui_image_texture_bg")?;
        }
        Ok(())
    }

    /// The bind group an image batch samples from: whichever kind of source it
    /// names, filtered however the batch asks.
    pub fn image_bind_group(
        &self,
        source: &UiImageSource,
        sampler: UiImageSampler,
    ) -> Option<&acacia_gpu::api::BindGroup> {
        self.sources
            .get(source)
            .map(|entry| &entry.bind_groups[sampler.index()])
    }

    /// The pixel size of the texture `source`'s pixels live in, when they are
    /// resident. For a dynamic source this is the size of the last frame its
    /// owner had admitted, which is the only place that size survives.
    pub fn image_source_size(&self, source: &UiImageSource) -> Option<[u32; 2]> {
        self.sources
            .get(source)
            .map(|entry| [entry.texture.width(), entry.texture.height()])
    }

    /// The view a mask reads `source` through.
    ///
    /// A mask is bound beside a layer's surface rather than in a group of its
    /// own, so it is the view that is wanted here and not the bind group an
    /// image batch would sample.
    pub fn image_source_view(
        &self,
        source: &UiImageSource,
    ) -> Option<&acacia_gpu::api::TextureView> {
        self.sources.get(source).map(|entry| &entry.view)
    }

    /// Whether `source`'s pixels are resident on the device.
    pub fn has_image_source(&self, source: &UiImageSource) -> bool {
        self.sources.contains_key(source)
    }
}

/// One bind group per sampler policy over the same view, in
/// [`UiImageSampler::index`] order.
///
/// Both are built up front rather than on demand: a bind group is a descriptor
/// over a texture that already exists, so the second one costs nothing worth
/// deferring, and building it here keeps every read of a source's bind group an
/// immutable lookup.
pub(crate) fn image_source_bind_groups(
    gpu: &acacia_gpu::GpuDevice,
    pipeline_res: &UiPipelineRes,
    view: &acacia_gpu::api::TextureView,
    label: &'static str,
) -> Result<[acacia_gpu::api::BindGroup; 2], acacia_gpu::GpuError> {
    let smooth = image_source_bind_group(gpu, pipeline_res, view, label, &pipeline_res.sampler)?;
    let pixelated = image_source_bind_group(
        gpu,
        pipeline_res,
        view,
        label,
        &pipeline_res.sampler_pixelated,
    )?;
    Ok([smooth, pixelated])
}

fn image_source_bind_group(
    gpu: &acacia_gpu::GpuDevice,
    pipeline_res: &UiPipelineRes,
    view: &acacia_gpu::api::TextureView,
    label: &'static str,
    sampler: &acacia_gpu::api::Sampler,
) -> Result<acacia_gpu::api::BindGroup, acacia_gpu::GpuError> {
    gpu.create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
        label: Some(label),
        layout: &pipeline_res.text_bg_layout,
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
