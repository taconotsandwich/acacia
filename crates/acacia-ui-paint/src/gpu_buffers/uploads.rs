use super::*;

impl UiGpuBuffers {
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
