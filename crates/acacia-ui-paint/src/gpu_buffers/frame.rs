use super::*;

/// What the UI writes anew every frame -- the views, the instances and path
/// vertices, the composites and the clip shapes -- and the groups that bind
/// them.
///
/// Its buffers live in memory the CPU writes often, and [`UiGpuBuffers`] keeps
/// a few copies of it so that each frame writes one no frame the GPU still
/// draws reads. Those writes then land in the buffers in place, rather than
/// being staged and copied behind the frames before.
#[derive(Default)]
pub struct UiFrameBuffers {
    pub view_buffer: Option<acacia_gpu::api::Buffer>,
    pub rect_buffer: Option<acacia_gpu::api::Buffer>,
    pub text_buffer: Option<acacia_gpu::api::Buffer>,
    pub shadow_buffer: Option<acacia_gpu::api::Buffer>,
    pub image_buffer: Option<acacia_gpu::api::Buffer>,
    pub path: path::UiPathGpuBuffer,
    pub gradient_buffer: Option<acacia_gpu::api::Buffer>,
    /// The uniforms every isolated layer of the frame is resolved through --
    /// its composite, and the two halves of the blur that may precede it --
    /// spaced by the device's uniform offset alignment. A pass binds one slice
    /// of this, not the whole of it.
    pub composite_buffer: Option<acacia_gpu::api::Buffer>,
    /// Every shape the frame's clips are cut with, one to a slot, spaced by the
    /// device's uniform offset alignment. A shape that a scissor rectangle
    /// already cuts exactly is not among them.
    pub clip_mask_buffer: Option<acacia_gpu::api::Buffer>,
    pub clip_point_buffer: Option<acacia_gpu::api::Buffer>,

    pub rect_bg: Option<acacia_gpu::api::BindGroup>,
    pub text_bg: Option<acacia_gpu::api::BindGroup>,
    pub shadow_bg: Option<acacia_gpu::api::BindGroup>,
    pub image_bg: Option<acacia_gpu::api::BindGroup>,
    pub gradient_bg: Option<acacia_gpu::api::BindGroup>,
    /// The view and the shape, both bound dynamically, so one group draws every
    /// mask of the frame.
    pub clip_mask_bg: Option<acacia_gpu::api::BindGroup>,

    pub rect_capacity: usize,
    pub text_capacity: usize,
    pub shadow_capacity: usize,
    pub image_capacity: usize,
    pub gradient_capacity: usize,
    pub view_capacity: usize,
    pub view_stride: u32,
    pub composite_capacity: usize,
    pub composite_stride: u32,
    pub clip_mask_capacity: usize,
    pub clip_point_capacity: usize,
    pub clip_mask_stride: u32,

    /// The layouts the cached bind groups above were created from.
    /// `UiPipelines` is rebuilt whenever the formats the UI draws into change,
    /// and a bind group only works with the layout it was created from, so
    /// every group is rebuilt when its layout is replaced.
    bound_view_layout: Option<acacia_gpu::api::BindGroupLayout>,
    bound_clip_mask_layout: Option<acacia_gpu::api::BindGroupLayout>,

    /// What these buffers hold, so an unchanged frame writes nothing.
    pub(super) upload_cache: Mutex<UiUploadCache>,
}

/// Creates one of the buffers a frame writes, in memory the CPU writes often.
pub(super) fn frame_buffer(
    gpu: &acacia_gpu::GpuDevice,
    label: &'static str,
    size: u64,
    usage: acacia_gpu::api::BufferUsages,
) -> Result<acacia_gpu::api::Buffer, acacia_gpu::GpuError> {
    gpu.create_buffer_with_memory(
        &acacia_gpu::api::BufferDescriptor {
            label: Some(label),
            size,
            usage,
        },
        Some(acacia_gpu::MemoryIntent::CpuWriteOften),
    )
}

impl UiFrameBuffers {
    /// Whether every submission that used these buffers has completed.
    pub(super) fn idle(&self, gpu: &acacia_gpu::GpuDevice) -> Result<bool, acacia_gpu::GpuError> {
        let buffers = [
            &self.view_buffer,
            &self.rect_buffer,
            &self.text_buffer,
            &self.shadow_buffer,
            &self.image_buffer,
            &self.gradient_buffer,
            &self.composite_buffer,
            &self.clip_mask_buffer,
            &self.clip_point_buffer,
        ];
        for buffer in buffers.into_iter().flatten().chain(self.path.buffer()) {
            if !gpu.buffer_idle(buffer)? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// Rebuilds the groups whose layout has been replaced.
    pub(super) fn rebind(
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
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn ensure(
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
        use acacia_gpu::api::BufferUsages;
        let mut changed = false;

        let needed_view = view_matrix_count.max(1);
        if self.view_buffer.is_none()
            || self.view_stride != pipeline_res.view_matrix_stride
            || needed_view > self.view_capacity
        {
            let capacity = needed_view.next_power_of_two();
            let size = capacity as u64 * u64::from(pipeline_res.view_matrix_stride);
            self.view_buffer = Some(frame_buffer(
                gpu,
                "ui_view_buffer",
                size.max(VIEW_MATRIX_SIZE),
                BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            )?);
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
            self.composite_buffer = Some(frame_buffer(
                gpu,
                "ui_composite_buffer",
                size.max(COMPOSITE_UNIFORM_SIZE),
                BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            )?);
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
            self.clip_point_buffer = Some(frame_buffer(
                gpu,
                "ui_clip_point_buffer",
                capacity as u64 * 8,
                BufferUsages::STORAGE | BufferUsages::COPY_DST,
            )?);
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
            self.clip_mask_buffer = Some(frame_buffer(
                gpu,
                "ui_clip_mask_buffer",
                size.max(CLIP_MASK_UNIFORM_SIZE),
                BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            )?);
            self.clip_mask_capacity = capacity;
            self.clip_mask_stride = pipeline_res.clip_mask_stride;
            changed = true;
        }

        let needed_rect = rect_count.max(1);
        if needed_rect > self.rect_capacity {
            let capacity = needed_rect.next_power_of_two();
            self.rect_buffer = Some(frame_buffer(
                gpu,
                "ui_rect_buffer",
                (capacity * RECT_INSTANCE_SIZE) as u64,
                BufferUsages::STORAGE | BufferUsages::COPY_DST,
            )?);
            self.rect_capacity = capacity;
            changed = true;
        }

        let needed_text = text_count.max(1);
        if needed_text > self.text_capacity {
            let capacity = needed_text.next_power_of_two();
            self.text_buffer = Some(frame_buffer(
                gpu,
                "ui_text_buffer",
                (capacity * INSTANCE_SIZE) as u64,
                BufferUsages::STORAGE | BufferUsages::COPY_DST,
            )?);
            self.text_capacity = capacity;
            changed = true;
        }

        let needed_shadow = shadow_count.max(1);
        if needed_shadow > self.shadow_capacity {
            let capacity = needed_shadow.next_power_of_two();
            self.shadow_buffer = Some(frame_buffer(
                gpu,
                "ui_shadow_buffer",
                (capacity * INSTANCE_SIZE) as u64,
                BufferUsages::STORAGE | BufferUsages::COPY_DST,
            )?);
            self.shadow_capacity = capacity;
            changed = true;
        }

        let needed_image = image_count.max(1);
        if needed_image > self.image_capacity {
            let capacity = needed_image.next_power_of_two();
            self.image_buffer = Some(frame_buffer(
                gpu,
                "ui_image_buffer",
                (capacity * IMAGE_INSTANCE_SIZE) as u64,
                BufferUsages::STORAGE | BufferUsages::COPY_DST,
            )?);
            self.image_capacity = capacity;
            changed = true;
        }

        let needed_gradient = gradient_count.max(1);
        if needed_gradient > self.gradient_capacity {
            let capacity = needed_gradient.next_power_of_two();
            self.gradient_buffer = Some(frame_buffer(
                gpu,
                "ui_gradient_buffer",
                (capacity * GRADIENT_INSTANCE_SIZE) as u64,
                BufferUsages::STORAGE | BufferUsages::COPY_DST,
            )?);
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

    /// The group every clip mask of the frame is drawn through: the view a
    /// shape is projected by, and the shape itself, both bound dynamically so
    /// the group survives every canvas and every shape.
    fn rebuild_clip_mask_bind_group(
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

    fn rebuild_rect_bind_group(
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

    fn rebuild_text_bind_group(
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

    fn rebuild_shadow_bind_group(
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

    fn rebuild_gradient_bind_group(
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

    fn rebuild_image_bind_group(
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
