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
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        pipeline_res: &UiPipelineRes,
        upload: UiSurfaceRgbaUpload<'_>,
    ) {
        let UiSurfaceRgbaUpload {
            key,
            width,
            height,
            rgba,
        } = upload;
        if width == 0 || height == 0 || rgba.len() != (width as usize * height as usize * 4) {
            return;
        }

        let need_alloc = match self.video_surfaces.get(&key) {
            Some((texture, _)) => texture.width() != width || texture.height() != height,
            None => true,
        };

        if need_alloc {
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("ui_video_texture"),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8UnormSrgb,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            let view = texture.create_view(&wgpu::TextureViewDescriptor::default());

            self.image_bind_groups.insert(
                key,
                device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("ui_image_atlas_bg_video"),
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
                }),
            );

            self.video_surfaces.insert(key, (texture, view));
        }

        if let Some((texture, _)) = self.video_surfaces.get(&key) {
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                rgba,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(width * 4),
                    rows_per_image: Some(height),
                },
                wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
            );
        }
    }

    /// Drop video surface textures and bind groups whose key is no longer live
    /// (e.g. a `<Video>` node was removed), preventing per-key leaks. Key 0
    /// (static background images) is always retained.
    pub fn clear_unused_surfaces(&mut self, live_keys: &HashSet<u32>) {
        self.video_surfaces.retain(|k, _| live_keys.contains(k));
        self.image_bind_groups.retain(|k, _| live_keys.contains(k));
    }

    pub fn view_dynamic_offset(&self, index: usize) -> u32 {
        (index as u64 * u64::from(self.view_stride)) as u32
    }

    pub fn upload_view_matrix_at(&self, queue: &wgpu::Queue, index: usize, matrix: &[f32; 16]) {
        let Some(buf) = &self.view_buffer else {
            return;
        };
        let key = view_matrix_key(matrix);
        {
            let mut cache = self.upload_cache.lock().expect("ui upload cache poisoned");
            if cache.view_matrices.get(&index) == Some(&key) {
                return;
            }
            cache.view_matrices.insert(index, key);
        }
        queue.write_buffer(
            buf,
            u64::from(self.view_dynamic_offset(index)),
            bytemuck::cast_slice(matrix),
        );
    }

    pub fn upload_view_matrix(&self, queue: &wgpu::Queue, width: f32, height: f32) {
        let mat = orthographic_2d(width, height);
        self.upload_view_matrix_at(queue, 0, &mat);
    }

    pub fn upload_orthographic_view_matrix_at(
        &self,
        queue: &wgpu::Queue,
        index: usize,
        width: f32,
        height: f32,
    ) {
        let mat = orthographic_2d(width.max(1.0), height.max(1.0));
        self.upload_view_matrix_at(queue, index, &mat);
    }

    pub fn upload_screen_rect_view_matrix_at(
        &self,
        queue: &wgpu::Queue,
        index: usize,
        rect: [i32; 4],
        target_width: u32,
        target_height: u32,
        layout_size: [f32; 2],
    ) {
        let mat = screen_rect_orthographic_2d(rect, target_width, target_height, layout_size);
        self.upload_view_matrix_at(queue, index, &mat);
    }

    pub fn upload_rect_instances(&self, queue: &wgpu::Queue, instances: &[UiRectInstance]) {
        let Some(buf) = &self.rect_buffer else {
            return;
        };
        if instances.is_empty() {
            return;
        }
        let bytes = bytemuck::cast_slice(instances);
        let should_upload = {
            let mut cache = self.upload_cache.lock().expect("ui upload cache poisoned");
            cache_bytes_changed(&mut cache.rect_bytes, bytes)
        };
        if should_upload {
            queue.write_buffer(buf, 0, bytes);
        }
    }

    pub fn upload_shadow_instances(&self, queue: &wgpu::Queue, instances: &[UiShadowInstance]) {
        let Some(buf) = &self.shadow_buffer else {
            return;
        };
        if instances.is_empty() {
            return;
        }
        let bytes = bytemuck::cast_slice(instances);
        let should_upload = {
            let mut cache = self.upload_cache.lock().expect("ui upload cache poisoned");
            cache_bytes_changed(&mut cache.shadow_bytes, bytes)
        };
        if should_upload {
            queue.write_buffer(buf, 0, bytes);
        }
    }

    pub fn upload_text_instances(&self, queue: &wgpu::Queue, instances: &[UiTextInstance]) {
        let Some(buf) = &self.text_buffer else {
            return;
        };
        if instances.is_empty() {
            return;
        }
        let bytes = bytemuck::cast_slice(instances);
        let should_upload = {
            let mut cache = self.upload_cache.lock().expect("ui upload cache poisoned");
            cache_bytes_changed(&mut cache.text_bytes, bytes)
        };
        if should_upload {
            queue.write_buffer(buf, 0, bytes);
        }
    }

    pub fn upload_image_instances(&self, queue: &wgpu::Queue, instances: &[UiTextInstance]) {
        let Some(buf) = &self.image_buffer else {
            return;
        };
        if instances.is_empty() {
            return;
        }
        let bytes = bytemuck::cast_slice(instances);
        let should_upload = {
            let mut cache = self.upload_cache.lock().expect("ui upload cache poisoned");
            cache_bytes_changed(&mut cache.image_bytes, bytes)
        };
        if should_upload {
            queue.write_buffer(buf, 0, bytes);
        }
    }

    pub fn upload_atlas(&self, queue: &wgpu::Queue, data: &[u8], width: u32, height: u32) {
        let Some(tex) = &self.atlas_texture else {
            return;
        };
        if data.is_empty() || width == 0 || height == 0 {
            return;
        }
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            data,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width),
                rows_per_image: Some(height),
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
    }
}
