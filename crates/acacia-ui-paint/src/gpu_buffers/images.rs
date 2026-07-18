use super::*;

impl UiGpuBuffers {
    #[allow(clippy::too_many_arguments)]
    pub fn load_image_texture(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        pipeline_res: &UiPipelineRes,
        path: &str,
        data: &[u8],
        width: u32,
        height: u32,
    ) {
        if width == 0 || height == 0 || data.is_empty() {
            return;
        }

        let image = Image {
            width,
            height,
            format: ImageFormat::Rgba8,
            data: data.to_vec(),
            mips: Vec::new(),
        };
        self.load_image_asset_texture(device, queue, pipeline_res, path, &image);
    }

    pub fn load_image_asset_texture(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        pipeline_res: &UiPipelineRes,
        key: &str,
        image: &Image,
    ) {
        if !image.is_data_complete() {
            return;
        }

        let texture_format = image_wgpu_format(image.format);
        if !device
            .features()
            .contains(texture_format.required_features())
        {
            return;
        }

        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("ui_bg_image"),
            size: wgpu::Extent3d {
                width: image.width,
                height: image.height,
                depth_or_array_layers: 1,
            },
            mip_level_count: image.mip_count(),
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: texture_format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });

        for level in 0..image.mip_count() {
            let Some(mip) = image.mip_level(level) else {
                return;
            };
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &texture,
                    mip_level: level,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                mip.data,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(image.format.bytes_per_row(mip.width)),
                    rows_per_image: Some(image.format.rows_per_image(mip.height)),
                },
                block_aligned_copy_extent(image.format, mip.width, mip.height),
            );
        }

        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());

        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("ui_image_texture_bg"),
            layout: &pipeline_res.text_bg_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&pipeline_res.sampler),
                },
            ],
        });

        self.image_textures.insert(
            key.to_string(),
            ImageTextureEntry {
                texture,
                view,
                bind_group,
            },
        );
    }

    pub fn ensure_image_texture(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        pipeline_res: &UiPipelineRes,
        key: &str,
        image: &Image,
    ) -> bool {
        if self.image_textures.contains_key(key) {
            return true;
        }
        if !image.is_data_complete() {
            return false;
        }

        self.load_image_asset_texture(device, queue, pipeline_res, key, image);
        self.image_textures.contains_key(key)
    }

    /// Resolve the image bind group for a draw-list `image_key`.
    ///
    /// Static background images are stored in `image_textures` keyed by path.
    /// A `<Video>` surface uses a `video:<n>` sentinel (see `video_surfaces`),
    /// in which case its per-frame texture is looked up in `image_bind_groups`
    /// by the parsed surface key.
    pub fn image_bind_group(&self, key: &str) -> Option<&wgpu::BindGroup> {
        if let Some(surface_key) = key
            .strip_prefix("video:")
            .and_then(|n| n.parse::<u32>().ok())
        {
            return self.image_bind_groups.get(&surface_key);
        }
        self.image_textures.get(key).map(|entry| &entry.bind_group)
    }
}
