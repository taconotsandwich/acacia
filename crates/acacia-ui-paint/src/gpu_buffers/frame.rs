use super::*;

#[derive(Default)]
pub struct StorageInstanceSlot {
    pub buffer: Option<acacia_gpu::api::Buffer>,
    pub bind_group: Option<acacia_gpu::api::BindGroup>,
    pub capacity: usize,
}

impl StorageInstanceSlot {
    pub(super) fn ensure(
        &mut self,
        gpu: &acacia_gpu::GpuDevice,
        count: usize,
        element_size: usize,
        label: &'static str,
    ) -> Result<bool, acacia_gpu::GpuError> {
        let needed = count.max(1);
        if needed <= self.capacity {
            return Ok(false);
        }
        let capacity = needed.next_power_of_two();
        self.buffer = Some(frame_buffer(
            gpu,
            label,
            (capacity * element_size) as u64,
            acacia_rhi::BufferUsages::STORAGE | acacia_rhi::BufferUsages::COPY_DST,
        )?);
        self.capacity = capacity;
        Ok(true)
    }

    pub(super) fn rebuild_bind_group(
        &mut self,
        gpu: &acacia_gpu::GpuDevice,
        view_bg_layout: &acacia_gpu::api::BindGroupLayout,
        view_buffer: Option<&acacia_gpu::api::Buffer>,
        label: &'static str,
    ) -> Result<(), acacia_gpu::GpuError> {
        let (Some(view_buf), Some(storage_buf)) = (view_buffer, &self.buffer) else {
            return Ok(());
        };
        self.bind_group = Some(gpu.create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
            label: Some(label),
            layout: view_bg_layout,
            lifetime: acacia_rhi::BindGroupLifetime::Persistent,
            entries: &[
                acacia_gpu::api::BindGroupEntry {
                    binding: 0,
                    resource: acacia_gpu::api::BindingResource::Buffer(acacia_gpu::api::BufferBinding {
                        buffer: view_buf,
                        offset: 0,
                        size: Some(VIEW_MATRIX_SIZE),
                    }),
                },
                acacia_gpu::api::BindGroupEntry {
                    binding: 1,
                    resource: storage_buf.as_entire_binding(),
                },
            ],
        })?);
        Ok(())
    }
}

/// What the UI writes anew every frame -- the views, the instances and path
/// vertices, the composites and the clip shapes -- and the groups that bind
/// them.
///
/// Its buffers live in memory the CPU writes often, and [`UIGpuBuffers`] keeps
/// a few copies of it so that each frame writes one no frame the GPU still
/// draws reads. Those writes then land in the buffers in place, rather than
/// being staged and copied behind the frames before.
#[derive(Default)]
pub struct UIFrameBuffers {
    pub view_buffer: Option<acacia_gpu::api::Buffer>,
    pub rect: StorageInstanceSlot,
    pub text: StorageInstanceSlot,
    pub shadow: StorageInstanceSlot,
    pub image: StorageInstanceSlot,
    pub path: path::UIPathGpuBuffer,
    pub gradient: StorageInstanceSlot,
    pub gradient_stops_buffer: Option<acacia_gpu::api::Buffer>,
    pub gradient_stops_bg: Option<acacia_gpu::api::BindGroup>,
    pub gradient_stops_capacity: usize,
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

    /// The view and the shape, both bound dynamically, so one group draws every
    /// mask of the frame.
    pub clip_mask_bg: Option<acacia_gpu::api::BindGroup>,

    pub view_capacity: usize,
    pub view_stride: u32,
    pub composite_capacity: usize,
    pub composite_stride: u32,
    pub clip_mask_capacity: usize,
    pub clip_point_capacity: usize,
    pub clip_mask_stride: u32,

    /// The layouts the cached bind groups above were created from.
    /// `UIPipelines` is rebuilt whenever the formats the UI draws into change,
    /// and a bind group only works with the layout it was created from, so
    /// every group is rebuilt when its layout is replaced.
    bound_view_layout: Option<acacia_gpu::api::BindGroupLayout>,
    bound_gradient_stops_layout: Option<acacia_gpu::api::BindGroupLayout>,
    bound_clip_mask_layout: Option<acacia_gpu::api::BindGroupLayout>,

    /// What these buffers hold, so an unchanged frame writes nothing.
    pub(super) upload_cache: Mutex<UIUploadCache>,
}

/// Creates one of the buffers a frame writes, in memory the CPU writes often.
pub(super) fn frame_buffer(
    gpu: &acacia_gpu::GpuDevice,
    label: &'static str,
    size: u64,
    usage: acacia_rhi::BufferUsages,
) -> Result<acacia_gpu::api::Buffer, acacia_gpu::GpuError> {
    gpu.create_buffer(
        &acacia_rhi::BufferDescriptor::labeled(label, size, usage).with_memory(acacia_rhi::MemoryIntent::CpuWriteOften),
    )
}

impl UIFrameBuffers {
    /// Whether every submission that used these buffers has completed.
    pub(super) fn idle(&self, gpu: &acacia_gpu::GpuDevice) -> Result<bool, acacia_gpu::GpuError> {
        let buffers = [
            &self.view_buffer,
            &self.rect.buffer,
            &self.text.buffer,
            &self.shadow.buffer,
            &self.image.buffer,
            &self.gradient.buffer,
            &self.gradient_stops_buffer,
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

    fn rebuild_storage_bind_groups(
        &mut self,
        gpu: &acacia_gpu::GpuDevice,
        view_bg_layout: &acacia_gpu::api::BindGroupLayout,
    ) -> Result<(), acacia_gpu::GpuError> {
        let view_buf = self.view_buffer.as_ref();
        for (slot, label) in [
            (&mut self.rect, "ui_rect_bg"),
            (&mut self.text, "ui_text_bg"),
            (&mut self.shadow, "ui_shadow_bg"),
            (&mut self.image, "ui_image_bg"),
            (&mut self.gradient, "ui_gradient_bg"),
        ] {
            slot.rebuild_bind_group(gpu, view_bg_layout, view_buf, label)?;
        }
        Ok(())
    }

    /// Rebuilds the groups whose layout has been replaced.
    pub(super) fn rebind(
        &mut self,
        gpu: &acacia_gpu::GpuDevice,
        pipeline_res: &UIPipelineRes,
    ) -> Result<(), acacia_gpu::GpuError> {
        if self.bound_view_layout.as_ref() != Some(&pipeline_res.view_bg_layout) {
            self.rebuild_storage_bind_groups(gpu, &pipeline_res.view_bg_layout)?;
            self.bound_view_layout = Some(pipeline_res.view_bg_layout.clone());
        }
        if self.bound_gradient_stops_layout.as_ref() != Some(&pipeline_res.gradient_stops_bg_layout) {
            self.rebuild_gradient_stops_bind_group(gpu, &pipeline_res.gradient_stops_bg_layout)?;
            self.bound_gradient_stops_layout = Some(pipeline_res.gradient_stops_bg_layout.clone());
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
        pipeline_res: &UIPipelineRes,
    ) -> Result<bool, acacia_gpu::GpuError> {
        use acacia_rhi::BufferUsages;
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
            .map(|(_, shape)| shape.polygon_points().map_or(0, |points| points.len()))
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

        changed |= self
            .rect
            .ensure(gpu, rect_count, RECT_INSTANCE_SIZE, "ui_rect_buffer")?;
        changed |= self
            .text
            .ensure(gpu, text_count, TEXT_INSTANCE_SIZE, "ui_text_buffer")?;
        changed |= self
            .shadow
            .ensure(gpu, shadow_count, SHADOW_INSTANCE_SIZE, "ui_shadow_buffer")?;
        changed |= self
            .image
            .ensure(gpu, image_count, IMAGE_INSTANCE_SIZE, "ui_image_buffer")?;
        changed |= self
            .gradient
            .ensure(gpu, gradient_count, GRADIENT_INSTANCE_SIZE, "ui_gradient_buffer")?;
        if self.gradient_stops_buffer.is_none() {
            self.ensure_gradient_stops(gpu, 1, pipeline_res)?;
        }

        if changed {
            self.path.invalidate_bind_group();
            self.upload_cache.lock().expect("ui upload cache poisoned").clear();
            self.rebuild_storage_bind_groups(gpu, &pipeline_res.view_bg_layout)?;
            self.rebuild_clip_mask_bind_group(gpu, pipeline_res)?;
            self.bound_view_layout = Some(pipeline_res.view_bg_layout.clone());
            self.bound_clip_mask_layout = Some(pipeline_res.clip_mask_bg_layout.clone());
        }

        Ok(changed)
    }

    pub(super) fn ensure_gradient_stops(
        &mut self,
        gpu: &acacia_gpu::GpuDevice,
        stop_count: usize,
        pipeline_res: &UIPipelineRes,
    ) -> Result<bool, acacia_gpu::GpuError> {
        let needed = stop_count.max(1);
        if self.gradient_stops_buffer.is_some() && needed <= self.gradient_stops_capacity {
            return Ok(false);
        }
        let capacity = needed.next_power_of_two();
        self.gradient_stops_buffer = Some(frame_buffer(
            gpu,
            "ui_gradient_stops_buffer",
            (capacity * GRADIENT_STOP_SIZE) as u64,
            acacia_rhi::BufferUsages::STORAGE | acacia_rhi::BufferUsages::COPY_DST,
        )?);
        self.gradient_stops_capacity = capacity;
        self.upload_cache
            .lock()
            .expect("ui upload cache poisoned")
            .gradient_stops_bytes
            .clear();
        self.rebuild_gradient_stops_bind_group(gpu, &pipeline_res.gradient_stops_bg_layout)?;
        self.bound_gradient_stops_layout = Some(pipeline_res.gradient_stops_bg_layout.clone());
        Ok(true)
    }

    fn rebuild_gradient_stops_bind_group(
        &mut self,
        gpu: &acacia_gpu::GpuDevice,
        layout: &acacia_gpu::api::BindGroupLayout,
    ) -> Result<(), acacia_gpu::GpuError> {
        let Some(buffer) = &self.gradient_stops_buffer else {
            return Ok(());
        };
        self.gradient_stops_bg = Some(gpu.create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
            label: Some("ui_gradient_stops_bg"),
            layout,
            lifetime: acacia_rhi::BindGroupLifetime::Persistent,
            entries: &[acacia_gpu::api::BindGroupEntry {
                binding: 0,
                resource: buffer.as_entire_binding(),
            }],
        })?);
        Ok(())
    }

    /// The group every clip mask of the frame is drawn through: the view a
    /// shape is projected by, and the shape itself, both bound dynamically so
    /// the group survives every canvas and every shape.
    fn rebuild_clip_mask_bind_group(
        &mut self,
        gpu: &acacia_gpu::GpuDevice,
        pipeline_res: &UIPipelineRes,
    ) -> Result<(), acacia_gpu::GpuError> {
        let (Some(view_buf), Some(mask_buf), Some(point_buf)) =
            (&self.view_buffer, &self.clip_mask_buffer, &self.clip_point_buffer)
        else {
            return Ok(());
        };

        self.clip_mask_bg = Some(gpu.create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
            label: Some("ui_clip_mask_bg"),
            layout: &pipeline_res.clip_mask_bg_layout,
            lifetime: acacia_rhi::BindGroupLifetime::Persistent,
            entries: &[
                acacia_gpu::api::BindGroupEntry {
                    binding: 2,
                    resource: acacia_gpu::api::BindingResource::Buffer(acacia_gpu::api::BufferBinding {
                        buffer: point_buf,
                        offset: 0,
                        size: None,
                    }),
                },
                acacia_gpu::api::BindGroupEntry {
                    binding: 0,
                    resource: acacia_gpu::api::BindingResource::Buffer(acacia_gpu::api::BufferBinding {
                        buffer: view_buf,
                        offset: 0,
                        size: Some(VIEW_MATRIX_SIZE),
                    }),
                },
                acacia_gpu::api::BindGroupEntry {
                    binding: 1,
                    resource: acacia_gpu::api::BindingResource::Buffer(acacia_gpu::api::BufferBinding {
                        buffer: mask_buf,
                        offset: 0,
                        size: Some(CLIP_MASK_UNIFORM_SIZE),
                    }),
                },
            ],
        })?);
        Ok(())
    }
}
