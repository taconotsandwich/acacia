use super::*;

impl UiGpuBuffers {
    pub fn new() -> Self {
        Self {
            path: super::path::UiPathGpuBuffer::default(),
            view_buffer: None,
            rect_buffer: None,
            text_buffer: None,
            shadow_buffer: None,
            image_buffer: None,
            gradient_buffer: None,
            composite_buffer: None,
            clip_mask_buffer: None,
            clip_point_buffer: None,
            atlas_texture: None,
            atlas_view: None,
            atlas_size: (0, 0),
            rect_bg: None,
            text_bg: None,
            text_atlas_bg: None,
            shadow_bg: None,
            image_bg: None,
            gradient_bg: None,
            clip_mask_bg: None,
            rect_capacity: 0,
            text_capacity: 0,
            shadow_capacity: 0,
            image_capacity: 0,
            gradient_capacity: 0,
            view_capacity: 0,
            view_stride: 0,
            composite_capacity: 0,
            composite_stride: 0,
            clip_mask_capacity: 0,
            clip_point_capacity: 0,
            clip_mask_stride: 0,
            sources: HashMap::new(),
            bound_view_layout: None,
            bound_text_layout: None,
            bound_clip_mask_layout: None,
            upload_cache: Mutex::new(UiUploadCache::default()),
        }
    }

    /// Rebuild every cached bind group whose layout has been replaced.
    ///
    /// `UiPipelineRes` is recreated whenever the render target format changes
    /// -- a project whose authored renderer draws the UI overlay into the graph
    /// output switches format once the authored pipeline is built -- and a bind
    /// group is only valid for the layout it was created from. Buffers and
    /// textures outlive that swap, so without this the next draw binds groups
    /// belonging to a dead layout.
    pub fn rebind_for_pipeline(
        &mut self,
        gpu: &acacia_gpu::GpuDevice,
        pipeline_res: &UiPipelineRes,
    ) -> Result<(), acacia_gpu::GpuError> {
        if self.bound_view_layout.as_ref() != Some(&pipeline_res.view_bg_layout) {
            self.rebuild_rect_bind_group(gpu, pipeline_res)?;
            self.rebuild_text_bind_group(gpu, pipeline_res)?;
            self.rebuild_shadow_bind_group(gpu, pipeline_res)?;
            self.rebuild_image_bind_group(gpu, pipeline_res)?;
            self.rebuild_gradient_bind_group(gpu, pipeline_res)?;
            self.bound_view_layout = Some(pipeline_res.view_bg_layout.clone());
        }
        if self.bound_clip_mask_layout.as_ref() != Some(&pipeline_res.clip_mask_bg_layout) {
            self.rebuild_clip_mask_bind_group(gpu, pipeline_res)?;
            self.bound_clip_mask_layout = Some(pipeline_res.clip_mask_bg_layout.clone());
        }
        if self.bound_text_layout.as_ref() != Some(&pipeline_res.text_bg_layout) {
            self.rebuild_text_atlas_bind_group(gpu, pipeline_res)?;
            // A dynamic source's texture holds only what its owner last sent,
            // so it is dropped rather than rebound: the owner's next frame
            // allocates against the new layout and uploads again. A catalog
            // image's pixels are still the catalog's, so it keeps its texture
            // and only its bind group is rebuilt.
            self.clear_dynamic_sources();
            self.rebuild_image_texture_bind_groups(gpu, pipeline_res)?;
            self.bound_text_layout = Some(pipeline_res.text_bg_layout.clone());
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn ensure_buffers(
        &mut self,
        gpu: &acacia_gpu::GpuDevice,
        view_matrix_count: usize,
        composite_count: usize,
        clips: &ClipTree,
        rect_count: usize,
        text_count: usize,
        shadow_count: usize,
        image_count: usize,
        gradient_count: usize,
        pipeline_res: &UiPipelineRes,
    ) -> Result<bool, acacia_gpu::GpuError> {
        let mut changed = false;

        let needed_view = view_matrix_count.max(1);
        if self.view_buffer.is_none()
            || self.view_stride != pipeline_res.view_matrix_stride
            || needed_view > self.view_capacity
        {
            let capacity = needed_view.next_power_of_two();
            let size = capacity as u64 * u64::from(pipeline_res.view_matrix_stride);
            self.view_buffer = Some(gpu.create_buffer(&acacia_gpu::api::BufferDescriptor {
                label: Some("ui_view_buffer"),
                size: size.max(VIEW_MATRIX_SIZE),
                usage: acacia_gpu::api::BufferUsages::UNIFORM
                    | acacia_gpu::api::BufferUsages::COPY_DST,
            })?);
            self.view_capacity = capacity;
            self.view_stride = pipeline_res.view_matrix_stride;
            changed = true;
        }

        let needed_composite = composite_count.max(1);
        if self.composite_buffer.is_none()
            || self.composite_stride != pipeline_res.composite_stride
            || needed_composite > self.composite_capacity
        {
            let capacity = needed_composite.next_power_of_two();
            let size = capacity as u64 * u64::from(pipeline_res.composite_stride);
            self.composite_buffer =
                Some(gpu.create_buffer(&acacia_gpu::api::BufferDescriptor {
                    label: Some("ui_composite_buffer"),
                    size: size.max(COMPOSITE_UNIFORM_SIZE),
                    usage: acacia_gpu::api::BufferUsages::UNIFORM
                        | acacia_gpu::api::BufferUsages::COPY_DST,
                })?);
            self.composite_capacity = capacity;
            self.composite_stride = pipeline_res.composite_stride;
            changed = true;
        }

        let needed_clip_points = clips
            .mask_shapes()
            .map(|(_, shape)| match shape {
                crate::clip::ClipShape::Polygon { points, .. } => points.len(),
                _ => 0,
            })
            .sum::<usize>()
            .max(1);
        if self.clip_point_buffer.is_none() || needed_clip_points > self.clip_point_capacity {
            let capacity = needed_clip_points.next_power_of_two();
            self.clip_point_buffer =
                Some(gpu.create_buffer(&acacia_gpu::api::BufferDescriptor {
                    label: Some("ui_clip_point_buffer"),
                    size: capacity as u64 * 8,
                    usage: acacia_gpu::api::BufferUsages::STORAGE
                        | acacia_gpu::api::BufferUsages::COPY_DST,
                })?);
            self.clip_point_capacity = capacity;
            changed = true;
        }
        let needed_clip_mask = clips.mask_count().max(1);
        if self.clip_mask_buffer.is_none()
            || self.clip_mask_stride != pipeline_res.clip_mask_stride
            || needed_clip_mask > self.clip_mask_capacity
        {
            let capacity = needed_clip_mask.next_power_of_two();
            let size = capacity as u64 * u64::from(pipeline_res.clip_mask_stride);
            self.clip_mask_buffer =
                Some(gpu.create_buffer(&acacia_gpu::api::BufferDescriptor {
                    label: Some("ui_clip_mask_buffer"),
                    size: size.max(CLIP_MASK_UNIFORM_SIZE),
                    usage: acacia_gpu::api::BufferUsages::UNIFORM
                        | acacia_gpu::api::BufferUsages::COPY_DST,
                })?);
            self.clip_mask_capacity = capacity;
            self.clip_mask_stride = pipeline_res.clip_mask_stride;
            changed = true;
        }

        let needed_rect = rect_count.max(1);
        if needed_rect > self.rect_capacity {
            let capacity = needed_rect.next_power_of_two();
            self.rect_buffer = Some(gpu.create_buffer(&acacia_gpu::api::BufferDescriptor {
                label: Some("ui_rect_buffer"),
                size: (capacity * RECT_INSTANCE_SIZE) as u64,
                usage: acacia_gpu::api::BufferUsages::STORAGE
                    | acacia_gpu::api::BufferUsages::COPY_DST,
            })?);
            self.rect_capacity = capacity;
            changed = true;
        }

        let needed_text = text_count.max(1);
        if needed_text > self.text_capacity {
            let capacity = needed_text.next_power_of_two();
            self.text_buffer = Some(gpu.create_buffer(&acacia_gpu::api::BufferDescriptor {
                label: Some("ui_text_buffer"),
                size: (capacity * INSTANCE_SIZE) as u64,
                usage: acacia_gpu::api::BufferUsages::STORAGE
                    | acacia_gpu::api::BufferUsages::COPY_DST,
            })?);
            self.text_capacity = capacity;
            changed = true;
        }

        let needed_shadow = shadow_count.max(1);
        if needed_shadow > self.shadow_capacity {
            let capacity = needed_shadow.next_power_of_two();
            self.shadow_buffer = Some(gpu.create_buffer(&acacia_gpu::api::BufferDescriptor {
                label: Some("ui_shadow_buffer"),
                size: (capacity * INSTANCE_SIZE) as u64,
                usage: acacia_gpu::api::BufferUsages::STORAGE
                    | acacia_gpu::api::BufferUsages::COPY_DST,
            })?);
            self.shadow_capacity = capacity;
            changed = true;
        }

        let needed_image = image_count.max(1);
        if needed_image > self.image_capacity {
            let capacity = needed_image.next_power_of_two();
            self.image_buffer = Some(gpu.create_buffer(&acacia_gpu::api::BufferDescriptor {
                label: Some("ui_image_buffer"),
                size: (capacity * IMAGE_INSTANCE_SIZE) as u64,
                usage: acacia_gpu::api::BufferUsages::STORAGE
                    | acacia_gpu::api::BufferUsages::COPY_DST,
            })?);
            self.image_capacity = capacity;
            changed = true;
        }

        let needed_gradient = gradient_count.max(1);
        if needed_gradient > self.gradient_capacity {
            let capacity = needed_gradient.next_power_of_two();
            self.gradient_buffer = Some(gpu.create_buffer(&acacia_gpu::api::BufferDescriptor {
                label: Some("ui_gradient_buffer"),
                size: (capacity * GRADIENT_INSTANCE_SIZE) as u64,
                usage: acacia_gpu::api::BufferUsages::STORAGE
                    | acacia_gpu::api::BufferUsages::COPY_DST,
            })?);
            self.gradient_capacity = capacity;
            changed = true;
        }

        if changed {
            self.path.group = None;
            self.upload_cache
                .lock()
                .expect("ui upload cache poisoned")
                .clear();
            self.rebuild_rect_bind_group(gpu, pipeline_res)?;
            self.rebuild_text_bind_group(gpu, pipeline_res)?;
            self.rebuild_shadow_bind_group(gpu, pipeline_res)?;
            self.rebuild_image_bind_group(gpu, pipeline_res)?;
            self.rebuild_gradient_bind_group(gpu, pipeline_res)?;
            self.rebuild_clip_mask_bind_group(gpu, pipeline_res)?;
            self.bound_view_layout = Some(pipeline_res.view_bg_layout.clone());
            self.bound_clip_mask_layout = Some(pipeline_res.clip_mask_bg_layout.clone());
        }

        Ok(changed)
    }

    pub fn ensure_atlas(
        &mut self,
        gpu: &acacia_gpu::GpuDevice,
        atlas_width: u32,
        atlas_height: u32,
        pipeline_res: &UiPipelineRes,
    ) -> Result<bool, acacia_gpu::GpuError> {
        if atlas_width == 0 || atlas_height == 0 {
            return Ok(false);
        }

        if self.atlas_size == (atlas_width, atlas_height) && self.atlas_texture.is_some() {
            return Ok(false);
        }

        let texture = gpu.create_texture(&acacia_gpu::api::TextureDescriptor {
            label: Some("ui_glyph_atlas"),
            size: acacia_gpu::api::Extent3d {
                width: atlas_width,
                height: atlas_height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: acacia_gpu::api::TextureDimension::D2,
            format: acacia_gpu::api::TextureFormat::R8Unorm,
            usage: acacia_gpu::api::TextureUsages::TEXTURE_BINDING
                | acacia_gpu::api::TextureUsages::COPY_DST,
            view_formats: &[],
        })?;

        let view = texture.create_view(&acacia_gpu::api::TextureViewDescriptor::default());

        self.atlas_texture = Some(texture);
        self.atlas_view = Some(view);
        self.atlas_size = (atlas_width, atlas_height);

        self.rebuild_text_atlas_bind_group(gpu, pipeline_res)?;
        self.bound_text_layout = Some(pipeline_res.text_bg_layout.clone());

        Ok(true)
    }

    /// The group every clip mask of the frame is drawn through: the view a
    /// shape is projected by, and the shape itself, both bound dynamically so
    /// the group survives every canvas and every shape.
    pub fn rebuild_clip_mask_bind_group(
        &mut self,
        gpu: &acacia_gpu::GpuDevice,
        pipeline_res: &UiPipelineRes,
    ) -> Result<(), acacia_gpu::GpuError> {
        let (Some(view_buf), Some(mask_buf), Some(point_buf)) = (
            &self.view_buffer,
            &self.clip_mask_buffer,
            &self.clip_point_buffer,
        ) else {
            return Ok(());
        };

        self.clip_mask_bg = Some(
            gpu.create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
                label: Some("ui_clip_mask_bg"),
                layout: &pipeline_res.clip_mask_bg_layout,
                entries: &[
                    acacia_gpu::api::BindGroupEntry {
                        binding: 2,
                        resource: acacia_gpu::api::BindingResource::Buffer(
                            acacia_gpu::api::BufferBinding {
                                buffer: point_buf,
                                offset: 0,
                                size: None,
                            },
                        ),
                    },
                    acacia_gpu::api::BindGroupEntry {
                        binding: 0,
                        resource: acacia_gpu::api::BindingResource::Buffer(
                            acacia_gpu::api::BufferBinding {
                                buffer: view_buf,
                                offset: 0,
                                size: acacia_gpu::api::BufferSize::new(VIEW_MATRIX_SIZE),
                            },
                        ),
                    },
                    acacia_gpu::api::BindGroupEntry {
                        binding: 1,
                        resource: acacia_gpu::api::BindingResource::Buffer(
                            acacia_gpu::api::BufferBinding {
                                buffer: mask_buf,
                                offset: 0,
                                size: acacia_gpu::api::BufferSize::new(CLIP_MASK_UNIFORM_SIZE),
                            },
                        ),
                    },
                ],
            })?,
        );
        Ok(())
    }

    pub fn rebuild_rect_bind_group(
        &mut self,
        gpu: &acacia_gpu::GpuDevice,
        pipeline_res: &UiPipelineRes,
    ) -> Result<(), acacia_gpu::GpuError> {
        let (Some(view_buf), Some(rect_buf)) = (&self.view_buffer, &self.rect_buffer) else {
            return Ok(());
        };

        self.rect_bg = Some(
            gpu.create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
                label: Some("ui_rect_bg"),
                layout: &pipeline_res.view_bg_layout,
                entries: &[
                    acacia_gpu::api::BindGroupEntry {
                        binding: 0,
                        resource: acacia_gpu::api::BindingResource::Buffer(
                            acacia_gpu::api::BufferBinding {
                                buffer: view_buf,
                                offset: 0,
                                size: acacia_gpu::api::BufferSize::new(VIEW_MATRIX_SIZE),
                            },
                        ),
                    },
                    acacia_gpu::api::BindGroupEntry {
                        binding: 1,
                        resource: rect_buf.as_entire_binding(),
                    },
                ],
            })?,
        );
        Ok(())
    }

    pub fn rebuild_text_bind_group(
        &mut self,
        gpu: &acacia_gpu::GpuDevice,
        pipeline_res: &UiPipelineRes,
    ) -> Result<(), acacia_gpu::GpuError> {
        let (Some(view_buf), Some(text_buf)) = (&self.view_buffer, &self.text_buffer) else {
            return Ok(());
        };

        self.text_bg = Some(
            gpu.create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
                label: Some("ui_text_bg"),
                layout: &pipeline_res.view_bg_layout,
                entries: &[
                    acacia_gpu::api::BindGroupEntry {
                        binding: 0,
                        resource: acacia_gpu::api::BindingResource::Buffer(
                            acacia_gpu::api::BufferBinding {
                                buffer: view_buf,
                                offset: 0,
                                size: acacia_gpu::api::BufferSize::new(VIEW_MATRIX_SIZE),
                            },
                        ),
                    },
                    acacia_gpu::api::BindGroupEntry {
                        binding: 1,
                        resource: text_buf.as_entire_binding(),
                    },
                ],
            })?,
        );
        Ok(())
    }

    pub fn rebuild_shadow_bind_group(
        &mut self,
        gpu: &acacia_gpu::GpuDevice,
        pipeline_res: &UiPipelineRes,
    ) -> Result<(), acacia_gpu::GpuError> {
        let (Some(view_buf), Some(shadow_buf)) = (&self.view_buffer, &self.shadow_buffer) else {
            return Ok(());
        };

        self.shadow_bg = Some(
            gpu.create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
                label: Some("ui_shadow_bg"),
                layout: &pipeline_res.view_bg_layout,
                entries: &[
                    acacia_gpu::api::BindGroupEntry {
                        binding: 0,
                        resource: acacia_gpu::api::BindingResource::Buffer(
                            acacia_gpu::api::BufferBinding {
                                buffer: view_buf,
                                offset: 0,
                                size: acacia_gpu::api::BufferSize::new(VIEW_MATRIX_SIZE),
                            },
                        ),
                    },
                    acacia_gpu::api::BindGroupEntry {
                        binding: 1,
                        resource: shadow_buf.as_entire_binding(),
                    },
                ],
            })?,
        );
        Ok(())
    }

    pub fn rebuild_text_atlas_bind_group(
        &mut self,
        gpu: &acacia_gpu::GpuDevice,
        pipeline_res: &UiPipelineRes,
    ) -> Result<(), acacia_gpu::GpuError> {
        let Some(atlas_view) = &self.atlas_view else {
            return Ok(());
        };

        self.text_atlas_bg = Some(gpu.create_bind_group(
            &acacia_gpu::api::BindGroupDescriptor {
                label: Some("ui_text_atlas_bg"),
                layout: &pipeline_res.text_bg_layout,
                entries: &[
                    acacia_gpu::api::BindGroupEntry {
                        binding: 0,
                        resource: acacia_gpu::api::BindingResource::TextureView(atlas_view),
                    },
                    acacia_gpu::api::BindGroupEntry {
                        binding: 1,
                        resource: acacia_gpu::api::BindingResource::Sampler(&pipeline_res.sampler),
                    },
                ],
            },
        )?);
        Ok(())
    }

    pub fn rebuild_gradient_bind_group(
        &mut self,
        gpu: &acacia_gpu::GpuDevice,
        pipeline_res: &UiPipelineRes,
    ) -> Result<(), acacia_gpu::GpuError> {
        let (Some(view_buf), Some(gradient_buf)) = (&self.view_buffer, &self.gradient_buffer)
        else {
            return Ok(());
        };

        self.gradient_bg = Some(
            gpu.create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
                label: Some("ui_gradient_bg"),
                layout: &pipeline_res.view_bg_layout,
                entries: &[
                    acacia_gpu::api::BindGroupEntry {
                        binding: 0,
                        resource: acacia_gpu::api::BindingResource::Buffer(
                            acacia_gpu::api::BufferBinding {
                                buffer: view_buf,
                                offset: 0,
                                size: acacia_gpu::api::BufferSize::new(VIEW_MATRIX_SIZE),
                            },
                        ),
                    },
                    acacia_gpu::api::BindGroupEntry {
                        binding: 1,
                        resource: gradient_buf.as_entire_binding(),
                    },
                ],
            })?,
        );
        Ok(())
    }

    pub fn rebuild_image_bind_group(
        &mut self,
        gpu: &acacia_gpu::GpuDevice,
        pipeline_res: &UiPipelineRes,
    ) -> Result<(), acacia_gpu::GpuError> {
        let (Some(view_buf), Some(image_buf)) = (&self.view_buffer, &self.image_buffer) else {
            return Ok(());
        };

        self.image_bg = Some(
            gpu.create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
                label: Some("ui_image_bg"),
                layout: &pipeline_res.view_bg_layout,
                entries: &[
                    acacia_gpu::api::BindGroupEntry {
                        binding: 0,
                        resource: acacia_gpu::api::BindingResource::Buffer(
                            acacia_gpu::api::BufferBinding {
                                buffer: view_buf,
                                offset: 0,
                                size: acacia_gpu::api::BufferSize::new(VIEW_MATRIX_SIZE),
                            },
                        ),
                    },
                    acacia_gpu::api::BindGroupEntry {
                        binding: 1,
                        resource: image_buf.as_entire_binding(),
                    },
                ],
            })?,
        );
        Ok(())
    }
}
