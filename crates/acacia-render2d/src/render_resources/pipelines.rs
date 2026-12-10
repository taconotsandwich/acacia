impl SpritePipelines {
    fn new(
        gpu: &GpuDevice,
        shaders: &ShaderLibrary,
        layouts: SpritePipelineLayouts<'_>,
        color_format: acacia_rhi::TextureFormat,
        sample_count: u32,
        depth_format: Option<acacia_rhi::TextureFormat>,
        space: SpriteTargetSpace,
    ) -> Result<Self, ShaderError> {
        let pipeline = |shader: &acacia_gpu::api::ShaderModule,
                        atlas_bgl: &acacia_gpu::api::BindGroupLayout,
                        normal: Option<&acacia_gpu::api::BindGroupLayout>,
                        alpha_mode: SpriteAlphaEncoding,
                        lit: bool| {
            create_sprite_pipeline(
                gpu,
                shader,
                layouts.view,
                atlas_bgl,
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
        let bindless = if let Some(bindless_atlas) = layouts.bindless_atlas {
            let shader_bindless = compile_sprite_bindless_shader(gpu, shaders, color_format, space)?;
            Some(pipeline(
                &shader_bindless,
                bindless_atlas,
                None,
                SpriteAlphaEncoding::Premultiplied,
                false,
            )?)
        } else {
            None
        };
        #[cfg(feature = "lighting-2d")]
        let shader_premul_lit =
            compile_sprite_lit_shader(gpu, shaders, color_format, SpriteAlphaEncoding::Premultiplied, space)?;
        #[cfg(feature = "lighting-2d")]
        let shader_straight_lit =
            compile_sprite_lit_shader(gpu, shaders, color_format, SpriteAlphaEncoding::Straight, space)?;
        #[cfg(feature = "lighting-2d")]
        let bindless_lit = if let (Some(bindless_atlas), Some(bindless_normal)) =
            (layouts.bindless_atlas, layouts.bindless_normal)
        {
            let shader_bindless_lit = compile_sprite_lit_bindless_shader(gpu, shaders, space)?;
            Some(pipeline(
                &shader_bindless_lit,
                bindless_atlas,
                Some(bindless_normal),
                SpriteAlphaEncoding::Premultiplied,
                true,
            )?)
        } else {
            None
        };
        Ok(Self {
            premul: pipeline(&shader_premul, layouts.atlas, None, SpriteAlphaEncoding::Premultiplied, false)?,
            straight: pipeline(&shader_straight, layouts.atlas, None, SpriteAlphaEncoding::Straight, false)?,
            bindless,
            #[cfg(feature = "lighting-2d")]
            premul_lit: pipeline(
                &shader_premul_lit,
                layouts.atlas,
                Some(layouts.normal),
                SpriteAlphaEncoding::Premultiplied,
                true,
            )?,
            #[cfg(feature = "lighting-2d")]
            straight_lit: pipeline(
                &shader_straight_lit,
                layouts.atlas,
                Some(layouts.normal),
                SpriteAlphaEncoding::Straight,
                true,
            )?,
            #[cfg(feature = "lighting-2d")]
            bindless_lit,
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

    /// Pick the bindless GPU-driven pipeline when available.
    pub(crate) fn sprite_bindless(&self, lit: bool) -> Option<&acacia_gpu::api::RenderPipeline> {
        #[cfg(feature = "lighting-2d")]
        if lit {
            return self.bindless_lit.as_ref();
        }
        #[cfg(not(feature = "lighting-2d"))]
        assert!(
            !lit,
            "lit sprite pipeline requires the acacia-light2d package"
        );
        self.bindless.as_ref()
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
