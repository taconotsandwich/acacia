use super::*;

impl UiGpuBuffers {
    pub fn new() -> Self {
        Self {
            view_buffer: None,
            rect_buffer: None,
            text_buffer: None,
            shadow_buffer: None,
            image_buffer: None,
            atlas_texture: None,
            atlas_view: None,
            atlas_size: (0, 0),
            rect_bg: None,
            text_bg: None,
            text_atlas_bg: None,
            shadow_bg: None,
            image_bg: None,
            image_bind_groups: HashMap::new(),
            rect_capacity: 0,
            text_capacity: 0,
            shadow_capacity: 0,
            image_capacity: 0,
            view_capacity: 0,
            view_stride: 0,
            image_textures: HashMap::new(),
            video_surfaces: HashMap::new(),
            upload_cache: Mutex::new(UiUploadCache::default()),
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn ensure_buffers(
        &mut self,
        device: &wgpu::Device,
        view_matrix_count: usize,
        rect_count: usize,
        text_count: usize,
        shadow_count: usize,
        image_count: usize,
        pipeline_res: &UiPipelineRes,
    ) -> bool {
        let mut changed = false;

        let needed_view = view_matrix_count.max(1);
        if self.view_buffer.is_none()
            || self.view_stride != pipeline_res.view_matrix_stride
            || needed_view > self.view_capacity
        {
            let capacity = needed_view.next_power_of_two();
            let size = capacity as u64 * u64::from(pipeline_res.view_matrix_stride);
            self.view_buffer = Some(device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("ui_view_buffer"),
                size: size.max(VIEW_MATRIX_SIZE),
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
            self.view_capacity = capacity;
            self.view_stride = pipeline_res.view_matrix_stride;
            changed = true;
        }

        let needed_rect = rect_count.max(1);
        if needed_rect > self.rect_capacity {
            let capacity = needed_rect.next_power_of_two();
            self.rect_buffer = Some(device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("ui_rect_buffer"),
                size: (capacity * RECT_INSTANCE_SIZE) as u64,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
            self.rect_capacity = capacity;
            changed = true;
        }

        let needed_text = text_count.max(1);
        if needed_text > self.text_capacity {
            let capacity = needed_text.next_power_of_two();
            self.text_buffer = Some(device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("ui_text_buffer"),
                size: (capacity * INSTANCE_SIZE) as u64,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
            self.text_capacity = capacity;
            changed = true;
        }

        let needed_shadow = shadow_count.max(1);
        if needed_shadow > self.shadow_capacity {
            let capacity = needed_shadow.next_power_of_two();
            self.shadow_buffer = Some(device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("ui_shadow_buffer"),
                size: (capacity * INSTANCE_SIZE) as u64,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
            self.shadow_capacity = capacity;
            changed = true;
        }

        let needed_image = image_count.max(1);
        if needed_image > self.image_capacity {
            let capacity = needed_image.next_power_of_two();
            self.image_buffer = Some(device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("ui_image_buffer"),
                size: (capacity * INSTANCE_SIZE) as u64,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
            self.image_capacity = capacity;
            changed = true;
        }

        if changed {
            self.upload_cache
                .lock()
                .expect("ui upload cache poisoned")
                .clear();
            self.rebuild_rect_bind_group(device, pipeline_res);
            self.rebuild_text_bind_group(device, pipeline_res);
            self.rebuild_shadow_bind_group(device, pipeline_res);
            self.rebuild_image_bind_group(device, pipeline_res);
        }

        changed
    }

    pub fn ensure_atlas(
        &mut self,
        device: &wgpu::Device,
        atlas_width: u32,
        atlas_height: u32,
        pipeline_res: &UiPipelineRes,
    ) -> bool {
        if atlas_width == 0 || atlas_height == 0 {
            return false;
        }

        if self.atlas_size == (atlas_width, atlas_height) && self.atlas_texture.is_some() {
            return false;
        }

        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("ui_glyph_atlas"),
            size: wgpu::Extent3d {
                width: atlas_width,
                height: atlas_height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });

        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());

        self.atlas_texture = Some(texture);
        self.atlas_view = Some(view);
        self.atlas_size = (atlas_width, atlas_height);

        self.rebuild_text_atlas_bind_group(device, pipeline_res);

        true
    }

    pub fn rebuild_rect_bind_group(&mut self, device: &wgpu::Device, pipeline_res: &UiPipelineRes) {
        let (Some(view_buf), Some(rect_buf)) = (&self.view_buffer, &self.rect_buffer) else {
            return;
        };

        self.rect_bg = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("ui_rect_bg"),
            layout: &pipeline_res.view_bg_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: view_buf,
                        offset: 0,
                        size: wgpu::BufferSize::new(VIEW_MATRIX_SIZE),
                    }),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: rect_buf.as_entire_binding(),
                },
            ],
        }));
    }

    pub fn rebuild_text_bind_group(&mut self, device: &wgpu::Device, pipeline_res: &UiPipelineRes) {
        let (Some(view_buf), Some(text_buf)) = (&self.view_buffer, &self.text_buffer) else {
            return;
        };

        self.text_bg = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("ui_text_bg"),
            layout: &pipeline_res.view_bg_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: view_buf,
                        offset: 0,
                        size: wgpu::BufferSize::new(VIEW_MATRIX_SIZE),
                    }),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: text_buf.as_entire_binding(),
                },
            ],
        }));
    }

    pub fn rebuild_shadow_bind_group(
        &mut self,
        device: &wgpu::Device,
        pipeline_res: &UiPipelineRes,
    ) {
        let (Some(view_buf), Some(shadow_buf)) = (&self.view_buffer, &self.shadow_buffer) else {
            return;
        };

        self.shadow_bg = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("ui_shadow_bg"),
            layout: &pipeline_res.view_bg_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: view_buf,
                        offset: 0,
                        size: wgpu::BufferSize::new(VIEW_MATRIX_SIZE),
                    }),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: shadow_buf.as_entire_binding(),
                },
            ],
        }));
    }

    pub fn rebuild_text_atlas_bind_group(
        &mut self,
        device: &wgpu::Device,
        pipeline_res: &UiPipelineRes,
    ) {
        let Some(atlas_view) = &self.atlas_view else {
            return;
        };

        self.text_atlas_bg = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("ui_text_atlas_bg"),
            layout: &pipeline_res.text_bg_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(atlas_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&pipeline_res.sampler),
                },
            ],
        }));
    }

    pub fn rebuild_image_bind_group(
        &mut self,
        device: &wgpu::Device,
        pipeline_res: &UiPipelineRes,
    ) {
        let (Some(view_buf), Some(image_buf)) = (&self.view_buffer, &self.image_buffer) else {
            return;
        };

        self.image_bg = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("ui_image_bg"),
            layout: &pipeline_res.view_bg_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: view_buf,
                        offset: 0,
                        size: wgpu::BufferSize::new(VIEW_MATRIX_SIZE),
                    }),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: image_buf.as_entire_binding(),
                },
            ],
        }));
    }
}
