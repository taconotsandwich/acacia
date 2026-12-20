use super::*;
/// The frame the CPU writes, and two the GPU may still be drawing.
const FRAMES_IN_FLIGHT: usize = 3;

impl UIGpuBuffers {
    pub fn new() -> Self {
        Self {
            frames: acacia_gpu::FrameSlots::new(UIFrameBuffers::default(), FRAMES_IN_FLIGHT),
            atlas_texture: None,
            atlas_view: None,
            atlas_size: (0, 0),
            text_atlas_bg: None,
            sources: HashMap::new(),
            asset_textures: HashMap::new(),
            bound_text_layout: None,
            filter_uniforms: acacia_render::FilterUniforms::new("ui_layer_filter_uniforms"),
            mask_stop_ranges: HashMap::new(),
        }
    }

    pub fn set_mask_stop_ranges(&mut self, ranges: HashMap<Box<[u8]>, (u32, u32)>) {
        self.mask_stop_ranges = ranges;
    }

    pub fn mask_stop_range(&self, gradient: &crate::gradient::NormalizedGradient) -> Option<(u32, u32)> {
        self.mask_stop_ranges.get(&gradient.stops_key()).copied()
    }

    /// What the current frame writes and draws through.
    pub fn frame(&self) -> &UIFrameBuffers {
        self.frames.current()
    }

    /// Hands the frame about to be written a copy of the per-frame buffers that
    /// no submission still uses, so its writes land in them in place. Runs once
    /// a frame, before anything of the frame is written.
    pub fn begin_frame(&mut self, gpu: &acacia_gpu::GpuDevice) -> Result<(), acacia_gpu::GpuError> {
        self.frames
            .advance(|frame| frame.idle(gpu), || Ok(UIFrameBuffers::default()))?;
        Ok(())
    }

    /// Rebuild every cached bind group whose layout has been replaced.
    ///
    /// `UIPipelines` is recreated whenever the formats the UI draws into change
    /// -- a project whose authored renderer draws the UI overlay into the graph
    /// output adds a format once the authored pipeline is built -- and a bind
    /// group is only valid for the layout it was created from. Buffers and
    /// textures outlive that swap, so without this the next draw binds groups
    /// belonging to a dead layout.
    pub fn rebind_for_pipeline(
        &mut self,
        gpu: &acacia_gpu::GpuDevice,
        pipeline_res: &UIPipelineRes,
    ) -> Result<(), acacia_gpu::GpuError> {
        for frame in self.frames.iter_mut() {
            frame.rebind(gpu, pipeline_res)?;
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
        pipeline_res: &UIPipelineRes,
    ) -> Result<bool, acacia_gpu::GpuError> {
        self.frames.current_mut().ensure(
            gpu,
            view_matrix_count,
            composite_count,
            clips,
            rect_count,
            text_count,
            shadow_count,
            image_count,
            gradient_count,
            pipeline_res,
        )
    }

    pub fn ensure_gradient_stops(
        &mut self,
        gpu: &acacia_gpu::GpuDevice,
        stop_count: usize,
        pipeline_res: &UIPipelineRes,
    ) -> Result<bool, acacia_gpu::GpuError> {
        self.frames
            .current_mut()
            .ensure_gradient_stops(gpu, stop_count, pipeline_res)
    }

    pub fn ensure_atlas(
        &mut self,
        gpu: &acacia_gpu::GpuDevice,
        atlas_width: u32,
        atlas_height: u32,
        pipeline_res: &UIPipelineRes,
    ) -> Result<bool, acacia_gpu::GpuError> {
        if atlas_width == 0 || atlas_height == 0 {
            return Ok(false);
        }

        if self.atlas_size == (atlas_width, atlas_height) && self.atlas_texture.is_some() {
            return Ok(false);
        }

        let texture = gpu.create_texture(
            &acacia_rhi::TextureDescriptor::new(
                acacia_rhi::Extent3d {
                    width: atlas_width,
                    height: atlas_height,
                    depth_or_array_layers: 1,
                },
                acacia_rhi::TextureDimension::D2,
                acacia_rhi::TextureFormat::R8Unorm,
                acacia_rhi::TextureUsages::TEXTURE_BINDING | acacia_rhi::TextureUsages::COPY_DST,
            )
            .with_label("ui_glyph_atlas"),
        )?;

        let view = texture.create_view(&acacia_rhi::TextureViewDescriptor::default());

        self.atlas_texture = Some(texture);
        self.atlas_view = Some(view);
        self.atlas_size = (atlas_width, atlas_height);

        self.rebuild_text_atlas_bind_group(gpu, pipeline_res)?;
        self.bound_text_layout = Some(pipeline_res.text_bg_layout.clone());

        Ok(true)
    }

    pub fn rebuild_text_atlas_bind_group(
        &mut self,
        gpu: &acacia_gpu::GpuDevice,
        pipeline_res: &UIPipelineRes,
    ) -> Result<(), acacia_gpu::GpuError> {
        let Some(atlas_view) = &self.atlas_view else {
            return Ok(());
        };

        self.text_atlas_bg = Some(gpu.create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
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
        })?);
        Ok(())
    }
}
