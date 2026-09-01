use super::*;

impl UiGpuBuffers {
    /// Upload raw RGBA8 pixels into the image slot identified by `key`, reusing
    /// a persistent GPU texture across frames.
    ///
    /// Each `key` owns its own texture, so multiple image nodes (e.g. several
    /// `<Video>` elements) can be presented in the same frame. The texture is
    /// allocated once per key and only reallocated when its dimensions change,
    /// so this is safe to call every frame. The texture is `Rgba8UnormSrgb`, so
    /// callers should provide sRGB-encoded bytes (as decoders typically do).
    pub fn upload_surface_rgba(
        &mut self,
        gpu: &acacia_gpu::GpuDevice,
        pipeline_res: &UiPipelineRes,
        upload: UiSurfaceRgbaUpload<'_>,
    ) -> Result<(), acacia_gpu::GpuError> {
        let UiSurfaceRgbaUpload {
            key,
            width,
            height,
            rgba,
        } = upload;
        if width == 0 || height == 0 || rgba.len() != (width as usize * height as usize * 4) {
            return Ok(());
        }

        let need_alloc = match self.video_surfaces.get(&key) {
            Some((texture, _)) => texture.width() != width || texture.height() != height,
            None => true,
        };

        if need_alloc {
            let texture = gpu.create_texture(&acacia_gpu::api::TextureDescriptor {
                label: Some("ui_video_texture"),
                size: acacia_gpu::api::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: acacia_gpu::api::TextureDimension::D2,
                format: acacia_gpu::api::TextureFormat::Rgba8UnormSrgb,
                usage: acacia_gpu::api::TextureUsages::TEXTURE_BINDING
                    | acacia_gpu::api::TextureUsages::COPY_DST,
                view_formats: &[],
            })?;
            let view = texture.create_view(&acacia_gpu::api::TextureViewDescriptor::default());

            self.image_bind_groups.insert(
                key,
                gpu.create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
                    label: Some("ui_image_atlas_bg_video"),
                    layout: &pipeline_res.text_bg_layout,
                    entries: &[
                        acacia_gpu::api::BindGroupEntry {
                            binding: 0,
                            resource: acacia_gpu::api::BindingResource::TextureView(&view),
                        },
                        acacia_gpu::api::BindGroupEntry {
                            binding: 1,
                            resource: acacia_gpu::api::BindingResource::Sampler(
                                &pipeline_res.sampler,
                            ),
                        },
                    ],
                })?,
            );

            self.video_surfaces.insert(key, (texture, view));
        }

        if let Some((texture, _)) = self.video_surfaces.get(&key) {
            gpu.write_texture(
                acacia_gpu::api::TexelCopyTextureInfo {
                    texture,
                    mip_level: 0,
                    origin: acacia_gpu::api::Origin3d::default(),
                    aspect: acacia_gpu::api::TextureAspect::All,
                },
                rgba,
                acacia_gpu::api::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(width * 4),
                    rows_per_image: Some(height),
                },
                acacia_gpu::api::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
            )?;
        }
        Ok(())
    }

    /// Drop video surface textures and bind groups whose key is no longer live
    /// (e.g. a `<Video>` node was removed), preventing per-key leaks. Key 0
    /// (static background images) is always retained.
    pub fn clear_unused_surfaces(&mut self, live_keys: &HashSet<u32>) {
        self.video_surfaces.retain(|k, _| live_keys.contains(k));
        self.image_bind_groups.retain(|k, _| live_keys.contains(k));
    }

    /// Whether both GPU objects required to draw a keyed RGBA surface exist.
    pub fn has_surface_rgba(&self, key: u32) -> bool {
        self.video_surfaces.contains_key(&key) && self.image_bind_groups.contains_key(&key)
    }

    /// Drop all keyed RGBA surfaces, for example when their bind-group layout
    /// is replaced with a newly-created pipeline layout.
    pub fn clear_surface_rgba(&mut self) {
        self.video_surfaces.clear();
        self.image_bind_groups.clear();
    }

    pub fn view_dynamic_offset(&self, index: usize) -> u32 {
        (index as u64 * u64::from(self.view_stride)) as u32
    }

    pub fn upload_view_matrix_at(
        &self,
        gpu: &acacia_gpu::GpuDevice,
        index: usize,
        matrix: &[f32; 16],
    ) -> Result<(), acacia_gpu::GpuError> {
        let Some(buf) = &self.view_buffer else {
            return Ok(());
        };
        let key = view_matrix_key(matrix);
        let mut cache = self.upload_cache.lock().expect("ui upload cache poisoned");
        if cache.view_matrices.get(&index) == Some(&key) {
            return Ok(());
        }
        gpu.write_buffer(
            buf,
            u64::from(self.view_dynamic_offset(index)),
            bytemuck::cast_slice(matrix),
        )?;
        cache.view_matrices.insert(index, key);
        Ok(())
    }

    pub fn upload_view_matrix(
        &self,
        gpu: &acacia_gpu::GpuDevice,
        width: f32,
        height: f32,
    ) -> Result<(), acacia_gpu::GpuError> {
        let mat = orthographic_2d(width, height);
        self.upload_view_matrix_at(gpu, 0, &mat)
    }

    pub fn upload_orthographic_view_matrix_at(
        &self,
        gpu: &acacia_gpu::GpuDevice,
        index: usize,
        width: f32,
        height: f32,
    ) -> Result<(), acacia_gpu::GpuError> {
        let mat = orthographic_2d(width.max(1.0), height.max(1.0));
        self.upload_view_matrix_at(gpu, index, &mat)
    }

    pub fn upload_screen_rect_view_matrix_at(
        &self,
        gpu: &acacia_gpu::GpuDevice,
        index: usize,
        rect: [i32; 4],
        target_width: u32,
        target_height: u32,
        layout_size: [f32; 2],
    ) -> Result<(), acacia_gpu::GpuError> {
        let mat = screen_rect_orthographic_2d(rect, target_width, target_height, layout_size);
        self.upload_view_matrix_at(gpu, index, &mat)
    }

    pub fn record_view_matrix_at(
        &self,
        pass: &mut acacia_gpu::api::RenderPass<'_>,
        index: usize,
        matrix: &[f32; 16],
    ) {
        let Some(buffer) = &self.view_buffer else {
            return;
        };
        pass.write_buffer_before(
            buffer,
            u64::from(self.view_dynamic_offset(index)),
            bytemuck::cast_slice(matrix),
        );
    }

    pub fn record_screen_rect_view_matrix_at(
        &self,
        pass: &mut acacia_gpu::api::RenderPass<'_>,
        index: usize,
        rect: [i32; 4],
        target_width: u32,
        target_height: u32,
        layout_size: [f32; 2],
    ) {
        let matrix = screen_rect_orthographic_2d(rect, target_width, target_height, layout_size);
        self.record_view_matrix_at(pass, index, &matrix);
    }

    pub fn upload_rect_instances(
        &self,
        gpu: &acacia_gpu::GpuDevice,
        instances: &[UiRectInstance],
    ) -> Result<(), acacia_gpu::GpuError> {
        let Some(buf) = &self.rect_buffer else {
            return Ok(());
        };
        if instances.is_empty() {
            return Ok(());
        }
        let bytes = bytemuck::cast_slice(instances);
        let mut cache = self.upload_cache.lock().expect("ui upload cache poisoned");
        if cache.rect_bytes.as_slice() == bytes {
            return Ok(());
        }
        gpu.write_buffer(buf, 0, bytes)?;
        cache_bytes_changed(&mut cache.rect_bytes, bytes);
        Ok(())
    }

    pub fn upload_shadow_instances(
        &self,
        gpu: &acacia_gpu::GpuDevice,
        instances: &[UiShadowInstance],
    ) -> Result<(), acacia_gpu::GpuError> {
        let Some(buf) = &self.shadow_buffer else {
            return Ok(());
        };
        if instances.is_empty() {
            return Ok(());
        }
        let bytes = bytemuck::cast_slice(instances);
        let mut cache = self.upload_cache.lock().expect("ui upload cache poisoned");
        if cache.shadow_bytes.as_slice() == bytes {
            return Ok(());
        }
        gpu.write_buffer(buf, 0, bytes)?;
        cache_bytes_changed(&mut cache.shadow_bytes, bytes);
        Ok(())
    }

    pub fn upload_text_instances(
        &self,
        gpu: &acacia_gpu::GpuDevice,
        instances: &[UiTextInstance],
    ) -> Result<(), acacia_gpu::GpuError> {
        let Some(buf) = &self.text_buffer else {
            return Ok(());
        };
        if instances.is_empty() {
            return Ok(());
        }
        let bytes = bytemuck::cast_slice(instances);
        let mut cache = self.upload_cache.lock().expect("ui upload cache poisoned");
        if cache.text_bytes.as_slice() == bytes {
            return Ok(());
        }
        gpu.write_buffer(buf, 0, bytes)?;
        cache_bytes_changed(&mut cache.text_bytes, bytes);
        Ok(())
    }

    pub fn upload_image_instances(
        &self,
        gpu: &acacia_gpu::GpuDevice,
        instances: &[UiImageGpuInstance],
    ) -> Result<(), acacia_gpu::GpuError> {
        let Some(buf) = &self.image_buffer else {
            return Ok(());
        };
        if instances.is_empty() {
            return Ok(());
        }
        let bytes = bytemuck::cast_slice(instances);
        let mut cache = self.upload_cache.lock().expect("ui upload cache poisoned");
        if cache.image_bytes.as_slice() == bytes {
            return Ok(());
        }
        gpu.write_buffer(buf, 0, bytes)?;
        cache_bytes_changed(&mut cache.image_bytes, bytes);
        Ok(())
    }

    pub fn upload_atlas(
        &self,
        gpu: &acacia_gpu::GpuDevice,
        data: &[u8],
        width: u32,
        height: u32,
    ) -> Result<(), acacia_gpu::GpuError> {
        let Some(tex) = &self.atlas_texture else {
            return Ok(());
        };
        if data.is_empty() || width == 0 || height == 0 {
            return Ok(());
        }
        gpu.write_texture(
            acacia_gpu::api::TexelCopyTextureInfo {
                texture: tex,
                mip_level: 0,
                origin: acacia_gpu::api::Origin3d::default(),
                aspect: acacia_gpu::api::TextureAspect::All,
            },
            data,
            acacia_gpu::api::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width),
                rows_per_image: Some(height),
            },
            acacia_gpu::api::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        )?;
        Ok(())
    }
}
