impl SpritePipelines {
    fn new(
        gpu: &GpuDevice,
        shaders: &ShaderLibrary,
        layouts: SpritePipelineLayouts<'_>,
        color_format: acacia_gpu::api::TextureFormat,
        sample_count: u32,
        depth_format: Option<acacia_gpu::api::TextureFormat>,
        space: SpriteTargetSpace,
    ) -> Result<Self, ShaderError> {
        let pipeline = |shader: &acacia_gpu::api::ShaderModule,
                        normal: Option<&acacia_gpu::api::BindGroupLayout>,
                        alpha_mode: SpriteAlphaEncoding,
                        lit: bool| {
            create_sprite_pipeline(
                gpu,
                shader,
                layouts.view,
                layouts.atlas,
                normal,
                {
                    #[cfg(feature = "lighting-2d")]
                    { (lit && space == SpriteTargetSpace::SceneReferred).then_some(layouts.lighting) }
                    #[cfg(not(feature = "lighting-2d"))]
                    { None }
                },
                SpritePipelineDescriptor {
                    motion_layout: None,
                    color_format,
                    sample_count,
                    depth_format,
                    alpha_mode,
                    lit,
                },
            )
        };
        let shader_premul =
            compile_sprite_shader(gpu, shaders, color_format, SpriteAlphaEncoding::Premultiplied, space)?;
        let shader_straight =
            compile_sprite_shader(gpu, shaders, color_format, SpriteAlphaEncoding::Straight, space)?;
        #[cfg(feature = "lighting-2d")]
        let shader_premul_lit =
            compile_sprite_lit_shader(gpu, shaders, color_format, SpriteAlphaEncoding::Premultiplied, space)?;
        #[cfg(feature = "lighting-2d")]
        let shader_straight_lit =
            compile_sprite_lit_shader(gpu, shaders, color_format, SpriteAlphaEncoding::Straight, space)?;
        Ok(Self {
            premul: pipeline(&shader_premul, None, SpriteAlphaEncoding::Premultiplied, false)?,
            straight: pipeline(&shader_straight, None, SpriteAlphaEncoding::Straight, false)?,
            #[cfg(feature = "lighting-2d")]
            premul_lit: pipeline(
                &shader_premul_lit,
                Some(layouts.normal),
                SpriteAlphaEncoding::Premultiplied,
                true,
            )?,
            #[cfg(feature = "lighting-2d")]
            straight_lit: pipeline(
                &shader_straight_lit,
                Some(layouts.normal),
                SpriteAlphaEncoding::Straight,
                true,
            )?,
            fill: create_sprite_fill_pipeline(
                gpu,
                &shader_premul,
                color_format,
                sample_count,
                depth_format,
                false,
            )?,
            #[cfg(feature = "lighting-2d")]
            fill_lit: create_sprite_fill_pipeline(
                gpu,
                &shader_premul_lit,
                color_format,
                sample_count,
                depth_format,
                true,
            )?,
        })
    }

    /// Pick the alpha mode and lighting pipeline. Lit sprites bind their
    /// normal map at group(2). World lighting writes scene colour directly;
    /// the Camera2D variant also writes the normal attachment.
    pub fn sprite(&self, alpha_mode: SpriteAlphaEncoding, lit: bool) -> &acacia_gpu::api::RenderPipeline {
        #[cfg(feature = "lighting-2d")]
        if lit {
            return match alpha_mode {
                SpriteAlphaEncoding::Premultiplied => &self.premul_lit,
                SpriteAlphaEncoding::Straight => &self.straight_lit,
            };
        }
        #[cfg(not(feature = "lighting-2d"))]
        assert!(
            !lit,
            "lit sprite pipeline requires the acacia-light2d package"
        );
        match alpha_mode {
            SpriteAlphaEncoding::Premultiplied => &self.premul,
            SpriteAlphaEncoding::Straight => &self.straight,
        }
    }

    /// The pipeline that fills a camera's viewport with the blend constant.
    pub fn fill(&self, lit: bool) -> &acacia_gpu::api::RenderPipeline {
        #[cfg(feature = "lighting-2d")]
        if lit {
            return &self.fill_lit;
        }
        #[cfg(not(feature = "lighting-2d"))]
        assert!(
            !lit,
            "lit sprite pipeline requires the acacia-light2d package"
        );
        &self.fill
    }
}
