use super::*;

impl UiGpuBuffers {
    pub fn view_dynamic_offset(&self, index: usize) -> u32 {
        (index as u64 * u64::from(self.view_stride)) as u32
    }

    /// Where composite `index` sits in the composite buffer.
    ///
    /// The binding is not a dynamic one -- a composite builds a bind group of
    /// its own anyway, because the surface it samples belongs to the render
    /// graph -- so the offset is baked into that group and still has to respect
    /// the device's uniform alignment, which is what the stride is.
    pub fn composite_offset(&self, index: usize) -> u64 {
        index as u64 * u64::from(self.composite_stride)
    }

    /// Write one composite's uniform ahead of the pass that draws it.
    pub fn record_composite_at(
        &self,
        pass: &mut acacia_gpu::api::RenderPass<'_>,
        index: usize,
        uniform: &UiCompositeUniform,
    ) {
        let Some(buffer) = &self.composite_buffer else {
            return;
        };
        pass.write_buffer_before(
            buffer,
            self.composite_offset(index),
            bytemuck::bytes_of(uniform),
        );
    }

    /// The group one step of resolving a layer draws through: its own slice of
    /// the uniform buffer, the surface it reads, the sampler that reads it, and
    /// the mask that covers it.
    ///
    /// A layer with no mask passes `None` and the surface is bound in its
    /// place, which the shader never reads: one layout serves a masked layer
    /// and an unmasked one, and a blur step, so there is one group to build.
    ///
    /// Built per step rather than cached, because the surface belongs to the
    /// render graph and is handed out fresh on every frame it is used.
    pub fn composite_bind_group(
        &self,
        gpu: &acacia_gpu::GpuDevice,
        pipeline_res: &UiPipelineRes,
        index: usize,
        view: &acacia_gpu::api::TextureView,
        mask: Option<&acacia_gpu::api::TextureView>,
    ) -> Option<acacia_gpu::api::BindGroup> {
        let buffer = self.composite_buffer.as_ref()?;
        if index >= self.composite_capacity {
            return None;
        }
        gpu.create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
            label: Some("ui_composite_bg"),
            layout: &pipeline_res.composite_bg_layout,
            entries: &[
                acacia_gpu::api::BindGroupEntry {
                    binding: 0,
                    resource: acacia_gpu::api::BindingResource::Buffer(
                        acacia_gpu::api::BufferBinding {
                            buffer,
                            offset: self.composite_offset(index),
                            size: acacia_gpu::api::BufferSize::new(COMPOSITE_UNIFORM_SIZE),
                        },
                    ),
                },
                acacia_gpu::api::BindGroupEntry {
                    binding: 1,
                    resource: acacia_gpu::api::BindingResource::TextureView(view),
                },
                acacia_gpu::api::BindGroupEntry {
                    binding: 2,
                    resource: acacia_gpu::api::BindingResource::Sampler(&pipeline_res.sampler),
                },
                acacia_gpu::api::BindGroupEntry {
                    binding: 3,
                    resource: acacia_gpu::api::BindingResource::TextureView(mask.unwrap_or(view)),
                },
            ],
        })
        .ok()
    }

    /// Where clip shape `index` sits in the mask buffer.
    pub fn clip_mask_offset(&self, index: u32) -> u32 {
        index.saturating_mul(self.clip_mask_stride)
    }

    /// Write every shape the frame's clips are cut with.
    ///
    /// A shape is stated in canvas pixels and holds still for the whole frame,
    /// so this happens once, ahead of every pass: the mask draws that follow
    /// pick a shape out of it by the slot the clip tree gave it.
    pub fn upload_clip_masks(
        &self,
        gpu: &acacia_gpu::GpuDevice,
        clips: &ClipTree,
    ) -> Result<(), acacia_gpu::GpuError> {
        let (Some(buffer), Some(point_buffer)) = (&self.clip_mask_buffer, &self.clip_point_buffer)
        else {
            return Ok(());
        };
        let mut masks = Vec::new();
        let mut points: Vec<[f32; 2]> = Vec::new();
        for (slot, shape) in clips.mask_shapes() {
            if let Some(mask) = UiClipMaskUniform::of(shape, points.len() as u32) {
                masks.push((slot, mask));
                if let crate::clip::ClipShape::Polygon {
                    points: outline, ..
                } = shape
                {
                    points.extend_from_slice(outline);
                }
            }
        }
        let mut bytes: Vec<u8> = Vec::with_capacity(masks.len() * CLIP_MASK_UNIFORM_SIZE as usize);
        for (_, mask) in &masks {
            bytes.extend_from_slice(bytemuck::bytes_of(mask));
        }
        bytes.extend_from_slice(bytemuck::cast_slice(&points));
        let mut cache = self.upload_cache.lock().expect("ui upload cache poisoned");
        if !cache_bytes_changed(&mut cache.clip_mask_bytes, &bytes) {
            return Ok(());
        }
        for (slot, mask) in &masks {
            gpu.write_buffer(
                buffer,
                u64::from(self.clip_mask_offset(*slot)),
                bytemuck::bytes_of(mask),
            )?;
        }
        if !points.is_empty() {
            gpu.write_buffer(point_buffer, 0, bytemuck::cast_slice(&points))?;
        }
        Ok(())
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
        // Pass-local projections overwrite the same slots as canvas uploads.
        // A later frame may assign this slot back to a canvas, so its cached
        // upload no longer describes the buffer. Do not cache the recorded
        // value either: the encoder has not necessarily been submitted yet.
        self.upload_cache
            .lock()
            .expect("ui upload cache poisoned")
            .view_matrices
            .remove(&index);
        pass.write_buffer_before(
            buffer,
            u64::from(self.view_dynamic_offset(index)),
            bytemuck::cast_slice(matrix),
        );
        // The slot no longer holds what an upload last put there. Slots are
        // numbered afresh every frame, so the canvas given this one next may be
        // a window opened since, whose view the upload would otherwise skip as
        // already written, leaving it drawn through this matrix.
        self.upload_cache
            .lock()
            .expect("ui upload cache poisoned")
            .view_matrices
            .remove(&index);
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

    pub fn upload_gradient_instances(
        &self,
        gpu: &acacia_gpu::GpuDevice,
        instances: &[UiGradientGpuInstance],
    ) -> Result<(), acacia_gpu::GpuError> {
        let Some(buf) = &self.gradient_buffer else {
            return Ok(());
        };
        if instances.is_empty() {
            return Ok(());
        }
        let bytes = bytemuck::cast_slice(instances);
        let mut cache = self.upload_cache.lock().expect("ui upload cache poisoned");
        if cache.gradient_bytes.as_slice() == bytes {
            return Ok(());
        }
        gpu.write_buffer(buf, 0, bytes)?;
        cache_bytes_changed(&mut cache.gradient_bytes, bytes);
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
