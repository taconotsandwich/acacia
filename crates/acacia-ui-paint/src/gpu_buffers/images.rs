use super::*;

impl UiGpuBuffers {
    #[allow(clippy::too_many_arguments)]
    pub fn load_image_texture(
        &mut self,
        gpu: &acacia_gpu::GpuDevice,
        pipeline_res: &UiPipelineRes,
        path: &str,
        data: &[u8],
        width: u32,
        height: u32,
    ) -> Result<(), acacia_gpu::GpuError> {
        if width == 0 || height == 0 || data.is_empty() {
            return Ok(());
        }

        let image = Texture {
            width,
            height,
            format: ImageFormat::Rgba8,
            data: data.to_vec(),
            mips: Vec::new(),
        };
        self.load_image_asset_texture(gpu, pipeline_res, path, &image)
    }

    pub fn load_image_asset_texture(
        &mut self,
        gpu: &acacia_gpu::GpuDevice,
        pipeline_res: &UiPipelineRes,
        key: &str,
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

        let bind_group = image_texture_bind_group(gpu, pipeline_res, &view)?;

        self.image_textures.insert(
            key.to_string(),
            ImageTextureEntry {
                texture,
                view,
                bind_group,
            },
        );
        Ok(())
    }

    pub fn ensure_image_texture(
        &mut self,
        gpu: &acacia_gpu::GpuDevice,
        pipeline_res: &UiPipelineRes,
        key: &str,
        image: &Texture,
    ) -> Result<bool, acacia_gpu::GpuError> {
        if self.image_textures.contains_key(key) {
            return Ok(true);
        }
        if !image.is_data_complete() {
            return Ok(false);
        }

        self.load_image_asset_texture(gpu, pipeline_res, key, image)?;
        Ok(self.image_textures.contains_key(key))
    }

    /// Recreate every loaded image texture's bind group from `pipeline_res`'s
    /// current layout. The textures and their views are untouched, so no image
    /// is decoded or uploaded again.
    pub(super) fn rebuild_image_texture_bind_groups(
        &mut self,
        gpu: &acacia_gpu::GpuDevice,
        pipeline_res: &UiPipelineRes,
    ) -> Result<(), acacia_gpu::GpuError> {
        for entry in self.image_textures.values_mut() {
            entry.bind_group = image_texture_bind_group(gpu, pipeline_res, &entry.view)?;
        }
        Ok(())
    }

    /// Resolve the image bind group for a draw-list `image_key`.
    ///
    /// Static background images are stored in `image_textures` keyed by path.
    /// A `<Video>` surface uses a `video:<n>` sentinel (see `video_surfaces`),
    /// in which case its per-frame texture is looked up in `image_bind_groups`
    /// by the parsed surface key.
    pub fn image_bind_group(&self, key: &str) -> Option<&acacia_gpu::api::BindGroup> {
        if let Some(surface_key) = key
            .strip_prefix("video:")
            .and_then(|n| n.parse::<u32>().ok())
        {
            return self.image_bind_groups.get(&surface_key);
        }
        self.image_textures.get(key).map(|entry| &entry.bind_group)
    }
}

fn image_texture_bind_group(
    gpu: &acacia_gpu::GpuDevice,
    pipeline_res: &UiPipelineRes,
    view: &acacia_gpu::api::TextureView,
) -> Result<acacia_gpu::api::BindGroup, acacia_gpu::GpuError> {
    gpu.create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
        label: Some("ui_image_texture_bg"),
        layout: &pipeline_res.text_bg_layout,
        entries: &[
            acacia_gpu::api::BindGroupEntry {
                binding: 0,
                resource: acacia_gpu::api::BindingResource::TextureView(view),
            },
            acacia_gpu::api::BindGroupEntry {
                binding: 1,
                resource: acacia_gpu::api::BindingResource::Sampler(&pipeline_res.sampler),
            },
        ],
    })
}
