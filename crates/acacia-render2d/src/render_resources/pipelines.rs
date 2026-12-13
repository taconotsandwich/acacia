use std::collections::HashMap;

use acacia_gpu::{GpuDevice, GpuError};
use acacia_shader::{ShaderError, ShaderLibrary};

use crate::pipeline::{
    SpritePipelineDescriptor, SpriteTargetSpace, compile_sprite_bindless_shader, compile_sprite_shader,
    create_sprite_fill_pipeline, create_sprite_pipeline,
};
#[cfg(feature = "lighting-2d")]
use crate::pipeline::{compile_sprite_lit_bindless_shader, compile_sprite_lit_shader};
use crate::sprite_asset::SpriteAlphaEncoding;

use super::{SpritePipelineLayouts, SpritePipelines};

pub(crate) fn is_pipeline_not_ready(error: &ShaderError) -> bool {
    matches!(error, ShaderError::Gpu(GpuError::PipelineNotReady))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SpritePipelineVariant {
    Premul,
    Straight,
    Bindless,
    #[cfg(feature = "lighting-2d")]
    PremulLit,
    #[cfg(feature = "lighting-2d")]
    StraightLit,
    #[cfg(feature = "lighting-2d")]
    BindlessLit,
    Fill,
    #[cfg(feature = "lighting-2d")]
    FillLit,
}

struct PipelineBatch {
    pending: bool,
    error: Option<ShaderError>,
}

impl PipelineBatch {
    fn new() -> Self {
        Self {
            pending: false,
            error: None,
        }
    }

    fn take<T, E: Into<ShaderError>>(&mut self, result: Result<T, E>) -> Option<T> {
        match result.map_err(Into::into) {
            Ok(value) => Some(value),
            Err(error) if is_pipeline_not_ready(&error) => {
                self.pending = true;
                None
            }
            Err(error) => {
                self.error.get_or_insert(error);
                None
            }
        }
    }

    fn finish(self) -> Result<(), ShaderError> {
        if let Some(error) = self.error {
            return Err(error);
        }
        if self.pending {
            return Err(ShaderError::Gpu(GpuError::PipelineNotReady));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct SpritePipelineBundle<P> {
    pub(super) premul: P,
    pub(super) straight: P,
    pub(super) bindless: Option<P>,
    #[cfg(feature = "lighting-2d")]
    premul_lit: P,
    #[cfg(feature = "lighting-2d")]
    straight_lit: P,
    #[cfg(feature = "lighting-2d")]
    bindless_lit: Option<P>,
    pub(super) fill: P,
    #[cfg(feature = "lighting-2d")]
    fill_lit: P,
}

pub(super) fn build_sprite_pipeline_bundle<P>(
    include_bindless: bool,
    #[cfg(feature = "lighting-2d")] include_bindless_lit: bool,
    mut build: impl FnMut(SpritePipelineVariant) -> Result<P, ShaderError>,
) -> Result<SpritePipelineBundle<P>, ShaderError> {
    let mut batch = PipelineBatch::new();
    let premul = batch.take(build(SpritePipelineVariant::Premul));
    let straight = batch.take(build(SpritePipelineVariant::Straight));
    let bindless = if include_bindless {
        batch.take(build(SpritePipelineVariant::Bindless))
    } else {
        None
    };
    #[cfg(feature = "lighting-2d")]
    let premul_lit = batch.take(build(SpritePipelineVariant::PremulLit));
    #[cfg(feature = "lighting-2d")]
    let straight_lit = batch.take(build(SpritePipelineVariant::StraightLit));
    #[cfg(feature = "lighting-2d")]
    let bindless_lit = if include_bindless_lit {
        batch.take(build(SpritePipelineVariant::BindlessLit))
    } else {
        None
    };
    let fill = batch.take(build(SpritePipelineVariant::Fill));
    #[cfg(feature = "lighting-2d")]
    let fill_lit = batch.take(build(SpritePipelineVariant::FillLit));

    batch.finish()?;

    Ok(SpritePipelineBundle {
        premul: premul.expect("ready batch built premul sprite pipeline"),
        straight: straight.expect("ready batch built straight sprite pipeline"),
        bindless,
        #[cfg(feature = "lighting-2d")]
        premul_lit: premul_lit.expect("ready batch built lit premul sprite pipeline"),
        #[cfg(feature = "lighting-2d")]
        straight_lit: straight_lit.expect("ready batch built lit straight sprite pipeline"),
        #[cfg(feature = "lighting-2d")]
        bindless_lit,
        fill: fill.expect("ready batch built fill sprite pipeline"),
        #[cfg(feature = "lighting-2d")]
        fill_lit: fill_lit.expect("ready batch built lit fill sprite pipeline"),
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum CachedTargetPipelines<T> {
    Pending,
    Ready(T),
    Failed,
}

pub(super) fn resolve_cached_target<K, T>(
    cache: &mut HashMap<K, CachedTargetPipelines<T>>,
    target: K,
    build: impl FnOnce() -> Result<T, ShaderError>,
    on_error: impl FnOnce(&ShaderError),
) -> Option<T>
where
    K: Eq + std::hash::Hash,
    T: Clone,
{
    match cache.get(&target) {
        Some(CachedTargetPipelines::Ready(pipelines)) => return Some(pipelines.clone()),
        Some(CachedTargetPipelines::Failed) => return None,
        Some(CachedTargetPipelines::Pending) | None => {}
    }
    match build() {
        Ok(pipelines) => {
            cache.insert(target, CachedTargetPipelines::Ready(pipelines.clone()));
            Some(pipelines)
        }
        Err(error) if is_pipeline_not_ready(&error) => {
            cache.insert(target, CachedTargetPipelines::Pending);
            None
        }
        Err(error) => {
            on_error(&error);
            cache.insert(target, CachedTargetPipelines::Failed);
            None
        }
    }
}

impl SpritePipelines {
    pub(super) fn new(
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
                    {
                        (lit && space == SpriteTargetSpace::SceneReferred).then_some(layouts.lighting)
                    }
                    #[cfg(not(feature = "lighting-2d"))]
                    {
                        None
                    }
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
            .map_err(ShaderError::from)
        };
        let shader_premul =
            compile_sprite_shader(gpu, shaders, color_format, SpriteAlphaEncoding::Premultiplied, space)?;
        let shader_straight = compile_sprite_shader(gpu, shaders, color_format, SpriteAlphaEncoding::Straight, space)?;
        let shader_bindless = if layouts.bindless_atlas.is_some() {
            Some(compile_sprite_bindless_shader(gpu, shaders, color_format, space)?)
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
        let shader_bindless_lit = if layouts.bindless_atlas.is_some() && layouts.bindless_normal.is_some() {
            Some(compile_sprite_lit_bindless_shader(gpu, shaders, space)?)
        } else {
            None
        };

        let bundle = build_sprite_pipeline_bundle(
            layouts.bindless_atlas.is_some(),
            #[cfg(feature = "lighting-2d")]
            (layouts.bindless_atlas.is_some() && layouts.bindless_normal.is_some()),
            |variant| match variant {
                SpritePipelineVariant::Premul => pipeline(
                    &shader_premul,
                    layouts.atlas,
                    None,
                    SpriteAlphaEncoding::Premultiplied,
                    false,
                ),
                SpritePipelineVariant::Straight => pipeline(
                    &shader_straight,
                    layouts.atlas,
                    None,
                    SpriteAlphaEncoding::Straight,
                    false,
                ),
                SpritePipelineVariant::Bindless => pipeline(
                    shader_bindless.as_ref().expect("bindless sprite shader compiled"),
                    layouts.bindless_atlas.expect("bindless atlas layout present"),
                    None,
                    SpriteAlphaEncoding::Premultiplied,
                    false,
                ),
                #[cfg(feature = "lighting-2d")]
                SpritePipelineVariant::PremulLit => pipeline(
                    &shader_premul_lit,
                    layouts.atlas,
                    Some(layouts.normal),
                    SpriteAlphaEncoding::Premultiplied,
                    true,
                ),
                #[cfg(feature = "lighting-2d")]
                SpritePipelineVariant::StraightLit => pipeline(
                    &shader_straight_lit,
                    layouts.atlas,
                    Some(layouts.normal),
                    SpriteAlphaEncoding::Straight,
                    true,
                ),
                #[cfg(feature = "lighting-2d")]
                SpritePipelineVariant::BindlessLit => pipeline(
                    shader_bindless_lit
                        .as_ref()
                        .expect("lit bindless sprite shader compiled"),
                    layouts.bindless_atlas.expect("bindless atlas layout present"),
                    Some(layouts.bindless_normal.expect("bindless normal layout present")),
                    SpriteAlphaEncoding::Premultiplied,
                    true,
                ),
                SpritePipelineVariant::Fill => {
                    create_sprite_fill_pipeline(gpu, &shader_premul, color_format, sample_count, depth_format, false)
                        .map_err(ShaderError::from)
                }
                #[cfg(feature = "lighting-2d")]
                SpritePipelineVariant::FillLit => {
                    create_sprite_fill_pipeline(gpu, &shader_premul_lit, color_format, sample_count, depth_format, true)
                        .map_err(ShaderError::from)
                }
            },
        )?;

        Ok(Self {
            premul: bundle.premul,
            straight: bundle.straight,
            bindless: bundle.bindless,
            #[cfg(feature = "lighting-2d")]
            premul_lit: bundle.premul_lit,
            #[cfg(feature = "lighting-2d")]
            straight_lit: bundle.straight_lit,
            #[cfg(feature = "lighting-2d")]
            bindless_lit: bundle.bindless_lit,
            fill: bundle.fill,
            #[cfg(feature = "lighting-2d")]
            fill_lit: bundle.fill_lit,
        })
    }

    /// Pick the bindless GPU-driven pipeline when available.
    pub(crate) fn sprite_bindless(&self, lit: bool) -> Option<&acacia_gpu::api::RenderPipeline> {
        #[cfg(feature = "lighting-2d")]
        if lit {
            return self.bindless_lit.as_ref();
        }
        #[cfg(not(feature = "lighting-2d"))]
        assert!(!lit, "lit sprite pipeline requires the acacia-light2d package");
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
        assert!(!lit, "lit sprite pipeline requires the acacia-light2d package");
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
        assert!(!lit, "lit sprite pipeline requires the acacia-light2d package");
        &self.fill
    }
}
